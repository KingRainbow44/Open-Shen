# Human - Protocol Repository

is the space for **your custom protobuf library** just like how Starlight does protobuf all custom.
You would have `open-shen-proto` as the entire submodule, with `Open-Shen-Protocol` being a crate
that is submodule'd into the repository.

This is what Starlight uses. You will have to port it to a Rust-friendly format.

7.2: add V72 first

Gate decodes

Ticket + first-packet fallback, mixed worlds allowed

Public, AGPL-3.0-only

Port, off by default

Add to base when a milestone needs it

Agent proposes, recorded as unofficial

---

# Agent - Protocol Repository

## Scope

Defines the `Open-Shen-Protocol` repository, checked out as the git submodule
`crates/open-shen-proto`. The repository root is the facade crate `open-shen-proto`; inside it sit
the base crate `open-shen-proto-base` and one crate per client version (`open-shen-proto-v72` and
so on). Covers the directory layout, the `protocol.toml` manifest that replaces
Starlight-Protocol's `.csproj` roles, the stable command ids and the base schema lock, the entity
id marks and per-version shifts, the dispatch messages in the base role, the one-off port script
from Starlight-Protocol, every crate's `Cargo.toml` and `build.rs`, the public API (version
detection, cmd id tables, base-numbered encoding for the tunnel, per-version encoding of dispatch
bodies, live remapping and runtime schemas, JSON), the payload mapping tables in the base schema,
how the Open Shen workspace behaves when the submodule is missing, and CI.

Left to other plans: the code generator (007_PROTOBUF_COMPILER), producing `v72/`
(009_PROTO_V72), the dispatch ticket format, its signature and where the gate calls `detect`
(025_DISPATCH, 026_GATE_SESSION), the operator commands that remap or load a schema
(026_GATE_SESSION), the tunnel that carries base-numbered packets (013_TRANSPORT_TUNNEL), internal
schemas (010_INTERNAL_MESSAGES).

## Depends on

- 006_PROTOBUF_RUNTIME: `CmdId`, `DecodeError`, `Message`, `entity_id::NEUTRAL_SHIFT`,
  `reflect::{FieldRemap, RemapError}`.
- 007_PROTOBUF_COMPILER: `ProtocolBuild`, `Part`, `emit_cargo`, `lock::check`, the bundled
  options, and every generated name re-stated below (`MessageKind`, `Packet`, `Command`,
  `Version`, `ProtoError`, `StandaloneRef`, `EncodeDrops`, `ENTITY_MAX_INDEX`,
  `ENTITY_CLIENT_MARK`, `client_entity_mark`, `SCHEMA_LOCK`, the `game` module, the version crate
  entry points).
- 009_PROTO_V72 for the contents of `v72/`; until it lands, the default feature has nothing to
  build, so the port lands with `default = []` and 009 switches it to `["v72"]`.
- Names assumed from plans not yet written: 025_DISPATCH puts the client version in the gate
  ticket and signs it; 026_GATE_SESSION decodes `GetPlayerTokenReq.ticket`, verifies it and
  calls `detect`.

## Design

### Repository layout

```
Open-Shen-Protocol/                 checked out at crates/open-shen-proto
  Cargo.toml                        open-shen-proto, the facade
  build.rs                          Part::Facade
  protocol.toml
  package.json  bun.lock  .prettierrc.json   bun workspace over scripts/
  names.toml                        Open Shen names and their aliases (below)
  README.md                         provenance, licence, how to add a version
  LICENSE
  src/lib.rs
  src/detect.rs
  tests/versions.rs                 manifest, tables and empty-body checks
  base/                             open-shen-proto-base
    Cargo.toml
    build.rs                        Part::Base
    src/lib.rs
    proto/                          package open_shen.proto
      cmd_*.proto                   Base role, one file per feature area (62 files)
      dispatch.proto                Base role, `QueryCurrRegionHttpRsp` and `RegionInfo`
      define_base.proto             Base role, the define types versions number apart (009)
      define.proto                  Shared role
      retcode.proto                 Shared role
      packet_head.proto             Shared role, PacketHead only
      schema.lock                   stable command ids and base numbering
    tests/lock.rs
  v65/  v66/  v70/                  open-shen-proto-v65 ..., ported from Starlight-Protocol
  v72/                              open-shen-proto-v72, produced by 009_PROTO_V72
    Cargo.toml
    build.rs                        Part::Version("v72")
    src/lib.rs
    proto/                          package open_shen.proto.v72
    client_codes.toml               7.2 enum codes recovered from the client (009)
    tests/golden.rs                 009's golden tests
  scripts/
    package.json  tsconfig.json
    port-starlight.ts               the one-off port
    v72/                            009_PROTO_V72 tooling
  .github/workflows/ci.yml
```

Each client version's codecs are a crate of their own (human: "Split now"). Version files keep the
base file names (`v72/proto/cmd_scene.proto` holds the v72 counterparts of
`base/proto/cmd_scene.proto`), as Starlight-Protocol does, so a diff between versions reads file
by file. Nothing generated is committed.

The repository is public and `LICENSE` is `AGPL-3.0-only` (human: "Public, AGPL-3.0-only").
`README.md` credits Starlight-Protocol as the origin of the base schema and AstaPS for the numbers
v72 derives from it (009).

Base gains a message that only 7.2 has when a plan in the current milestone handles it, with
structural field numbers; older versions lack it (human: "Add to base when a milestone needs it";
the rule is 009's "Base gaps"). A name that only exists obfuscated is proposed by the agent and
recorded in `names.toml` as an Open Shen name, not an official one (human: "Agent proposes,
recorded as unofficial"):

```toml
[[name]]
name = "ExampleInfoNotify"       # the base spelling, in official naming style
kind = "message"                 # message, field (Message.field) or enum
v72 = "ABCDEFGHIJK"              # the obfuscated 7.2 name it stands for
guessed = true                   # only when the meaning itself is a guess
evidence = "how its use was read (009)"
aliases = []                     # earlier Open Shen names, kept when renamed
```

Renaming one later edits base, moves the old name into `aliases` and regenerates the version
files (009). `README.md` says which names are official and points to `names.toml` for the rest.

Packages (agent): base and shared files declare `package open_shen.proto;`, the crate's name under
010_INTERNAL_MESSAGES's package rule; version files declare `package open_shen.proto.vNN;`. Version
files refer to shared types unqualified, and proto scoping walks from `open_shen.proto.v72` up to
`open_shen.proto`, so `Vector` resolves to the shared definition while version messages never
collide with base messages of the same name. The generated Rust module is still `game`.

### Manifest (`protocol.toml`)

```toml
format = 1
crate_prefix = "open_shen_proto"

[base]
dir = "base/proto"
shared = ["define.proto", "retcode.proto", "packet_head.proto"]

[[version]]
name = "v72"
client = "7.2"
first_packets = ["GetPlayerTokenReq"]
entity_id_shift = 27
entity_index_bits = 27
client_entity_mark = 0x7E00000 # the peer field, 7.2 client allocator (048)

[[version]]
name = "v70"
client = "7.0"
first_packets = ["GetPlayerTokenReq"]
entity_id_shift = 21
entity_index_bits = 21
client_entity_mark = 0
```

| Starlight-Protocol | Open-Shen-Protocol |
|---|---|
| `SLProtoRole="Base"` on `cmd_*.proto` | every `base/proto/` file not listed in `shared` |
| `SLProtoRole="Independent"` on define, retcode, extra | `shared` list |
| `SLProtoRole="Reference"` and `"Import"` | not needed: version groups see `base/proto/` |
| `SLProtoRole="Version"`, `_meta.proto` package | `[[version]]`; `name` is the crate dir and feature |
| hardcoded `KnownFirst` names | `first_packets` |
| `// CmdId: N` comments | `option (open_shen.cmd_id) = N;` |
| `[mask = "..."]` | `[(open_shen.mask) = "..."]` |
| `raw/` and `autogenerated/` `nameTranslation.txt` | `vNN/name_translation.toml` (below) |
| `mask.json`, the rest of `raw/` and `autogenerated/` | not kept (the masks are already inline) |

Rules: `name` is `v` plus digits and unique, and its digits are the version's payload origin tag
(007); `client` is `major.minor` and unique; the directory `name/proto/` exists; every
`first_packets` entry is a base command; the three entity id layout keys are required:
`entity_id_shift` in `1..=27` (`open_shen_protobuf::entity_id::NEUTRAL_SHIFT`),
`entity_index_bits` in `1..=entity_id_shift` (the index width, equal to the shift for every layout
on record) and `client_entity_mark` (an any-bit mask over the index field the client sets
non-zero on ids it allocates itself, its peer: an id setting any of its bits is client-allocated;
below `1 << entity_index_bits`, 0 while not recovered; every non-zero mark must be equal). 007's
manifest parser enforces them.

Entity id shifts (human: "The entity ID bitshift is 27 for 7.2. This bitshift changes between
versions, so it has to be defined in the protocol"): v72 is 27. v70 is 21, from Starlight
(kitkat-multiverse)'s 7.0 `World.NextEntityId`. v65 and v66 have no source; they take 21 as the
nearest known value and are marked unverified in `README.md`, like the rest of those ported
versions. The 7.2 client mark is the peer field of the 7.2 client's own id allocator,
`category << 27 | peer << 21 | 0x100000 | sequence` (048), so v72 records 0x7E00000 (human: "PEER
NON-ZERO via per-version any-bit mask in 003/008 (7.2: 0x7E00000), as official"). v65, v66 and
v70 keep 0: no allocator of theirs is on record, and 7.1's puts the peer above a 21-bit index
(`peer << 26 | category << 21`), where no index mask reaches. 048 checks the sender's own
version mark, `client_entity_mark(name)` of the session's version name the gate carries in
`TunnelSessionOpen.protocol_version` (013), so a v65, v66 or v70 client's gadget ids pass while
v72's mark is set; it falls back to the common `ENTITY_CLIENT_MARK` for a session without a known
name.

### Stable command ids and the base lock

Every base command carries its stable id, `option (open_shen.command) = N;`, so gate, game and
multi built from different protocol revisions interoperate and a region upgrades one server at a
time (human: "Stable cross-build numbering"). There is no schema hash and no build-equality check
anywhere.

- The port assigns the first ids once, `1..=n` over the commands in name order, and writes them
  into `base/proto/schema.lock` with every base and shared message's numbering.
- After that the ids are hand-maintained: a new command takes the next id after the highest in
  the lock, a removed command's id stays in the lock as reserved, and nothing is renumbered.
- `base/tests/lock.rs` runs `lock::check` against `SCHEMA_LOCK` (007). A base change updates the
  lock in the same commit with `OPEN_SHEN_BLESS_LOCK=1 cargo test -p open-shen-proto-base`; a
  change that renumbers a field, changes its type or reuses an id cannot be blessed.
- `MessageKind` numbers are these ids, so `MessageKind::to_u16` names the same command in every
  build, and the tunnel (013) carries it as is.
- Base field numbers are append-only: a new field takes a number no field of that message has
  used, a removed one leaves a `reserved` line, and the lock refuses anything else.
- What a mixed region tolerates: a command only the newer build has decodes as `None` from
  `MessageKind::from_u16` on the older side and is dropped there with a log line; a base field only
  the newer build has arrives at the older one as an unknown field and is dropped there, because
  base codecs do not re-emit unknown fields (007).

### Entity id marks

The base schema marks every entity id field `[(open_shen.entity_id) = true]`, so each version crate
shifts it between the neutral layout logic holds and that version's layout (human: "Whenever a
packet goes to write the ID to a message, it should call some kind of entity ID getter which will
appropriately shift the ID to the correct version"). Players on versions with different shifts
share a world, because the gate re-encodes per receiver.

- The mark goes on singular and repeated `uint32` fields and on maps keyed by an entity id (it
  marks the key, 007).
- Shared types carry no entity id: 007 refuses the mark on a shared field, whose one codec serves
  every version, so a define type with an entity id lives in `define_base.proto` with a
  counterpart in every version (human; 009's "Shared types moved to base"). The 18 such ids the
  port found there, `SceneEntityInfo.entity_id` among them, are marked.
- The port marks `uint32` fields named `entity_id`, ending in `_entity_id`, `entity_id_list`,
  `_entity_list` or `entity_ids`, or exactly `entity_list` (240 fields in Starlight-Protocol's
  base), maps with a `uint32` key whose name contains `entity_id`, plus the hand list in its fix
  table for entity ids under other names, starting with `AttackResult.attacker_id` and
  `defense_id`. `entity_type`, `entity_num` and the other counts do not match the patterns.
- `base/tests/entity_ids.rs` walks the base descriptor set and fails for any field whose snake
  case name contains `entity_id` that carries no mark and is not on the test's `EXEMPT` list of
  `Message.field` names, each with a one-line reason (a count, a config id).
- A plan that finds another entity id field marks it by a base edit; the mark does not change the
  lock.
- `ENTITY_MAX_INDEX` (007) is the largest index every manifest version can carry, below the client
  mark: `0x1F_FFFF` today, from v70's 21 index bits. It covers every manifest version, enabled or
  not, because the game builds without version features and cannot know which versions its gates
  serve; the game puts it into `GameData` as 039's `EntityIdAlloc` `max_index`.
- `ENTITY_CLIENT_MARK` (007) is the common client mark, an any-bit mask, for 048's check on a
  client-chosen id from a sender whose version is unknown.
- `client_entity_mark(name)` (007) is one manifest version's mark by name ("v72"), enabled or
  not, `None` for a name the manifest lacks; 048 judges each sender by its own.

### Dispatch messages in the base role

`RegionInfo` and the `QueryCurrRegionHttpRsp` that carries it are Base-role messages in
`base/proto/dispatch.proto`, not shared, so a 7.2-only `RegionInfo` field can be added like any
other base field and each version encodes them with its own numbering (human: "Move to Base
now"). The port moves both out of `define.proto`. What they reference (`ResVersionConfig`,
`StopServerInfo`, `ForceUpdateInfo`) and the region list bodies (`QueryRegionListHttpRsp`,
`RegionSimpleInfo`) stay shared, with one numbering, which 009's shared check confirms for 7.2.
`QueryCurrRegionHttpRsp` carries `option (open_shen.standalone) = true;`, so dispatch encodes it,
`RegionInfo` included, with `Version::encode_standalone` for the version the client's `version`
parameter names (025). Today's numbers are kept as the base numbers.
Its `force_update` field takes `[(open_shen.alts) = "force_udpate"]`, the misspelling the version
files use.

### Crate files

```toml
# Cargo.toml (facade)
[package]
name = "open-shen-proto"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[features]
default = ["v72"]
all-versions = ["v65", "v66", "v70", "v72"]
v65 = ["dep:open-shen-proto-v65"]
v66 = ["dep:open-shen-proto-v66"]
v70 = ["dep:open-shen-proto-v70"]
v72 = ["dep:open-shen-proto-v72"]
runtime-schema = ["dep:open-shen-protobuf-compiler", "open-shen-protobuf-compiler/runtime"]

[dependencies]
open-shen-proto-base = { path = "base" }
open-shen-proto-v65 = { path = "v65", optional = true }
open-shen-proto-v66 = { path = "v66", optional = true }
open-shen-proto-v70 = { path = "v70", optional = true }
open-shen-proto-v72 = { path = "v72", optional = true }
open-shen-protobuf = { workspace = true }
open-shen-protobuf-compiler = { workspace = true, optional = true }
thiserror = { workspace = true }

[build-dependencies]
open-shen-protobuf-compiler = { workspace = true }
```

```toml
# v72/Cargo.toml; base/Cargo.toml has the same shape without the base dependency, plus
# open-shen-protobuf-compiler under [dev-dependencies] for its lock test
[package]
name = "open-shen-proto-v72"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
open-shen-proto-base = { path = "../base" }
open-shen-protobuf = { workspace = true }
thiserror = { workspace = true }

[build-dependencies]
open-shen-protobuf-compiler = { workspace = true }
```

v65, v66 and v70 are ported, behind their Cargo features and compiled in CI; only v72 is on by
default and verified in-game (human: "Port, off by default"). `runtime-schema` is off by default;
only the gate enables it (026, 007 Reflective slow path).

```rust
// build.rs of the facade; the base and version crates pass Part::Base and Part::Version("v72")
fn main() {
    let result = open_shen_protobuf_compiler::ProtocolBuild::from_cargo_env(
        "protocol.toml",
        open_shen_protobuf_compiler::Part::Facade,
    )
    .and_then(|build| build.run());
    open_shen_protobuf_compiler::emit_cargo(&result);
}
```

```rust
// src/lib.rs of the facade
include!(concat!(env!("OUT_DIR"), "/facade.rs"));

mod detect;

pub use detect::{DetectError, TicketReading, detect};
pub use open_shen_proto_base::*;
pub use open_shen_protobuf::{CmdId, DecodeError, Message};
pub use open_shen_protobuf::reflect::{FieldRemap, RemapError};
```

The root `Cargo.toml` gains `open-shen-proto = { path = "crates/open-shen-proto",
default-features = false }` in `[workspace.dependencies]`, and `crates/open-shen-proto/base` and
`crates/open-shen-proto/v*` in `members`. A crate that speaks to clients (the gate, and dispatch
for the region bodies) enables the versions it serves, normally `features = ["default"]`;
`open-shen-game` and every logic crate take no version features and see base types only. The crates
depend on the workspace for versions and dependencies, so they build only inside an Open Shen
checkout (agent). Every version crate is a workspace member, so the full gate builds all of them;
which ones a server serves is still its features.

### Public API

All generated except `detect`; exact signatures are in 007_PROTOBUF_COMPILER.

| Item | Use |
|---|---|
| `game::*` | Every base and shared message and enum, one struct per message |
| `MessageKind` | One variant per base command; its value is the stable command id |
| `Packet` | One boxed variant per command; what the gate forwards and the game's outbox holds |
| `Command` | Implemented by each command struct; `KIND`, `Into<Packet>`, `TryFrom<Packet>` |
| `Packet::encode_base`, `Packet::decode_base` | Base-numbered body for the tunnel and `GamePayload` |
| `Packet::unknown_field_numbers` | Version-only field numbers, for the gate's v72 gap trace (009) |
| `Packet::to_json`, `Message::to_json` | The JSON inspector (006) for traces and the operator console |
| `StandaloneRef` | `QueryCurrRegionHttpRsp`, for `Version::encode_standalone` |
| `ENTITY_MAX_INDEX` | Largest index every manifest version can carry, for 039's allocator |
| `ENTITY_CLIENT_MARK` | Index bits of which a client sets at least one on ids it allocates (048) |
| `client_entity_mark` | One manifest version's client mark by name, for 048's per-sender check |
| `client_codes`, `ClientCode` | Recovered client enum codes per manifest version (009; 062, 063) |
| `Version` | One variant per enabled version; `decode`, `encode`, `kind`, `cmd_id`, `origin` |
| `Version::from_client_version` | Dispatch `version` parameter (`OSRELWin7.2.0`) to a version |
| `Version::first_packet_candidates` | Versions whose live cmd table reads a cmd id as a first packet |
| `Version::encode_standalone` | `QueryCurrRegionHttpRsp` under one version's numbering |
| `Version::encode_drops` | `Raw` entries and entity ids one version's encoders left out (027) |
| `Version::remap`, `Version::clear_remaps` | Live field-number overrides for one version |
| `Version::load_schema` | Runtime `.proto` files for one version (feature `runtime-schema`) |
| `ProtoError` | `UnknownCmdId`, `NotInVersion`, `Decode` |
| `detect`, `TicketReading`, `DetectError` | Hand-written, below |

Inbound at the gate: `Version::decode(cmd_id, body)` then `Packet::encode_base` onto the tunnel.
Outbound: `Packet::decode_base(kind, body)` from the tunnel, then `Version::encode` for the
receiving session's version. A world with players on two versions works because the game only sees
`Packet`; the gate re-encodes per receiver, typed invoke payloads and entity ids included, and
leaves out raw invoke payloads from another version (007).

### Version detection (`src/detect.rs`)

The dispatch ticket reaches the gate inside the first packet (`GetPlayerTokenReq.ticket`), and
that packet can only be decoded once a version is chosen. So the gate decodes the first packet
under each candidate version, verifies the ticket it finds against the server key (025 signs it;
a ticket that does not verify counts as no ticket, 026), and hands the readings to a pure
function (agent):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TicketReading {
    pub decoded_as: Version,
    pub ticket: Option<Version>, // version named by a verified ticket found under that decode
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DetectError {
    #[error("cmd id {} is not a first packet of any enabled version", .0 .0)]
    Unknown(CmdId),
    #[error("the ticket names {ticket:?} but the packet only decodes as {packet:?}")]
    TicketMismatch { ticket: Version, packet: Version },
    #[error("cmd id {} fits {candidates:?} and no ticket picks one", cmd_id.0)]
    Ambiguous { cmd_id: CmdId, candidates: Vec<Version> },
}

pub fn detect(cmd_id: CmdId, readings: &[TicketReading]) -> Result<Version, DetectError>;
```

1. The gate takes `Version::first_packet_candidates(cmd_id)`, decodes the body under each, drops
   candidates whose decode fails, and builds one `TicketReading` per survivor.
2. No readings: `Unknown`.
3. One reading: no ticket means the cmd id fallback, `Ok(decoded_as)`; a ticket naming the same
   version is `Ok`; a ticket naming another version is `TicketMismatch`.
4. Several readings: exactly one whose ticket names itself is `Ok`; otherwise `Ambiguous`, which
   001 says is rejected. The version is then fixed for the session.

### The port script (`scripts/port-starlight.ts`)

Run once with bun against a Starlight-Protocol checkout (pinned commit `163eb6f`, recorded in
`README.md`), writing `base/proto/`, `v65/proto/`, `v66/proto/`, `v70/proto/`, the three version
crates' `Cargo.toml`, `build.rs` and `src/lib.rs`, `protocol.toml` and the first
`base/proto/schema.lock`. TypeScript because `.claude/rules/typescript.md` names it the
repository's scripting language and Starlight-Protocol's own tooling is bun. Steps, in order:

1. Copy `Starlight.Protocol.Base/cmd_*.proto`, `define.proto` and `retcode.proto` into
   `base/proto/`. Write `PacketHead` from `extra.proto` into `base/proto/packet_head.proto`; drop
   the rest of `extra.proto` (its option extensions are replaced by the bundled ones, its tunnel
   messages are Starlight's own).
2. Move `QueryCurrRegionHttpRsp` and `RegionInfo` from `define.proto` into
   `base/proto/dispatch.proto` ("Dispatch messages in the base role").
3. From each `Starlight.Protocol.V65`, `V66`, `V70` copy `cmd_*.proto` only, skipping `raw/`,
   `mask.json`, `_meta.proto` and the `.csproj`. From its `autogenerated/all.proto` take only
   `QueryCurrRegionHttpRsp` and `RegionInfo`, written as `dispatch.proto`.
4. In every file: strip the byte order mark, `// <auto-generated/>` and `option csharp_namespace`;
   insert the package line after `syntax`; insert `import "open_shen/options.proto";` where an
   option is used.
5. Version files: turn each `// CmdId: N` directly above `message X {` into
   `option (open_shen.cmd_id) = N;` as the body's first line; turn `[mask = "..."]` into
   `[(open_shen.mask) = "..."]`.
6. Mark `option (open_shen.command) = N;` on every base message whose marker-stripped name
   carries a cmd id in any ported version, numbering them `1..=n` in name order. Mark
   `QueryCurrRegionHttpRsp` standalone and add the `force_udpate` alternative.
7. Mark entity id fields by the patterns and hand list in "Entity id marks". Each hand list
   entry must name one field. Two entries name types 009 moved into `define_base.proto`
   (`SceneEntityAiInfo.ai_threat_map`, `SceneMonsterInfo.attack_target_id`); that file carries
   their marks by hand, so the port only checks that each names one field in the shared
   `define.proto` it reads.
8. Apply the fix table; each entry must match exactly once or the script fails. The protox probe of
   2026-11-16 found these, all of which protobuf-net accepted:
   - `base/proto/cmd_widget.proto`: drop the duplicate enum `WIDGET_EXTRA_CD_TYPE`; its values
     repeat `WidgetExtraCdType`'s in the same package.
   - `base/proto/cmd_fight.proto`, `EvtAvatarStandUpNotify`: drop `perform_id = 3`; every version
     names the field `performID`, which correlates to the remaining base field.
   - `base/proto/cmd_scene.proto`, `BeginCameraSceneLookNotify`: drop `is_set_screenXY = 21`,
     which collides with `is_set_screen_xy` once case and underscores are ignored.
   - `v65/proto/cmd_gallery.proto`: drop `SceneGalleryInfo.custom_gallery_info = 492` and the
     message `CustomGalleryInfo` it references, which collide with the curated
     `_CustomGalleryInfo` once the marker is stripped.
9. Write `protocol.toml` with `v65`, `v66` and `v70` (`client` 6.5, 6.6, 7.0; shift and index
   bits 21, client mark 0).
10. Build with `--features v65,v66,v70`; any compiler error not covered above is added to the fix
    table, never patched by hand in the output. Then bless the first lock with
    `OPEN_SHEN_BLESS_LOCK=1 cargo test -p open-shen-proto-base`.

The port is not rerun: `base/proto/` and the ported trees have been edited by hand since (the
payload tables below, 009's `define_base.proto` move and M1 additions), and a rerun would undo
those edits. Its hand list stays the record of entity ids under other names, and
`base/tests/entity_ids.rs` fails on any entry left unmarked.

Starlight-Protocol's `mask.ts` is not ported (agent). Its `info.ts` and `sort.ts`, which sort the
comparer's deobfuscated `all.proto` into per-file protos, are ported as the comparer's `sort`
command (below) and write the `sorted/*.proto` that 009_PROTO_V72's `scripts/v72/` reads, with a
hand-written `extra.proto` and `cmdids.json`; `scripts/v72/` stays the 7.2 tool and writes only
`v72/proto/` (human: the scripts' structure is acceptable as is).

### Name translations (`vNN/name_translation.toml`)

Starlight-Protocol's `nameTranslation.txt` files and its comparing step are brought over (human,
asked whether both are: "Yes, both, now"). Upstream, each of `Starlight.Protocol.V65`, `V66` and
`V70` holds two copies:

- `raw/nameTranslation.txt`: the names the obfuscated dump `raw/all.proto` came with, one
  `OBFUSCATED⇨name` per line (V70's starts with a byte order mark).
- `autogenerated/nameTranslation.txt`: what the compare stage of `ci/version-pipeline.yml` wrote
  after correlating `raw/all.proto` against `Starlight.Protocol.Base/*.proto`: a one-line header,
  then every raw entry unchanged plus the names it worked out (V65 6876 to 6955 entries, V66 6601
  to 6719, V70 7172 to 7584). The pair stage (`info.ts`, `sort.ts`) then applies them to sort the
  dump into the version's `cmd_*.proto`.

Open Shen keeps both copies as one file per version, `vNN/name_translation.toml`, which a Rust
crate reads with `toml` and a script with `Bun.TOML`:

```toml
# Obfuscated 7.0 client names and the base names they stand for; see README.md.
format = 1

[dump]
AAAANOIIFBO = "start_scene_time"

[compared]
AAACKOBPMNK = "vote_record_list"
```

- `[dump]` is the raw copy: the names the dump came with. `[compared]` is the autogenerated copy
  minus the raw one: the names the comparer worked out. A key sits in one table only.
- Keys are the client's obfuscated names, 11 letters `A` to `P`; values are proto identifiers in
  the base spelling of when the file was made, `_` marker included. Messages, enums, fields and
  oneofs share one key space, since every obfuscated name stands for one symbol in a dump.
- Keys are sorted within each table, so a regenerated file diffs line by line.
- Nothing in the build reads the files; they hold what is known about a version's obfuscated
  names, for the comparer's next run and for reading a dump or a packet log by hand.
- `v65`, `v66` and `v70` are converted from Starlight-Protocol at `163eb6f` by the comparer's
  `import` command. `v72` is generated by its `compare` command from the maintainer-supplied 7.2
  obfuscated dump and the names it came with. Where those names give one key twice, the first
  value is kept, as upstream does, and the run reports how many it dropped.

### The comparer (`scripts/compare/`)

A TypeScript port of the comparer upstream's compare stage runs from a container image, so a new
client version is onboarded from an obfuscated dump with nothing but bun (agent: the scripting
language and runner already in `scripts/`):

```sh
bun scripts/compare/main.ts compare --dump <all.proto> [--names <nameTranslation.txt>] \
    --out vNN/name_translation.toml [--deobfuscated <all.proto>]
bun scripts/compare/main.ts import --dump-names <raw.txt> --compared-names <autogenerated.txt> \
    --out vNN/name_translation.toml
bun scripts/compare/main.ts sort --deobfuscated <all.proto> --out <dump>/sorted
bun scripts/compare/main.ts check
```

`compare` reads `base/proto/` and one obfuscated `all.proto`, seeds the translation with the
dump's names (`--names`, upstream's arrow format: split on a space, a comma or `⇨`, the last dotted
part of each side kept, and a line that is not one obfuscated key and one name skipped and
counted, as upstream skips it), runs the analyzers below, writes the TOML and,
with `--deobfuscated`, the dump with every translated name put back (an obfuscated name is
replaced wherever no other capital letter touches it, so `ABCDEFGHIJK_VALUE` enum values follow
their enum). Run statistics go to stderr. `import` converts an upstream raw and autogenerated
pair and fails when an autogenerated entry contradicts a raw one.

`sort` (`sort.ts`) is the sorting step of upstream's pair stage (`info.ts`, `sort.ts`; human:
"port ... the sorting step ... now"). It reads a `--deobfuscated` dump and writes the `sorted/`
folder `scripts/v72/` reads: one file per base file, named like it. A top-level type goes to the
base file that defines its name; a type no base file names joins the file of the first sorted
message that refers to it, transitively; a type nothing sorted reaches is left out and counted,
as upstream leaves it out. Each type keeps its source text, `// CmdId: N` and nested `CmdId`
included. It clears the folder's `*.proto` first, naming each, and refuses a folder git tracks
files in. Deviations (agent): the groups are base's files instead of upstream's hand-kept
`defs.json`, which base's files were sorted by; define types stay in, since `scripts/v72/`
correlates them; imports, the cycle breaking that keeps them acyclic and the `mask.json` masks
are left out, since `scripts/v72/` resolves types across the folder and carries masks itself.
`extra.proto` and `cmdids.json` stay maintainer inputs.

Model (`schema.ts`), as upstream reads a schema: top-level messages, top-level enums and enums
nested in a top-level message, on both sides; a nested message is renamed only through the flat
map. Files are parsed by `v72/load.ts`. A dump message is a packet when it carries a
`// CmdId: N` comment or a nested `CmdId` enum (Starlight-Protocol's V70 dump has only the comment,
the 7.2 dump both), and neither enum is read as a type; a base message is one when it carries
`(open_shen.command)`. A define message, numbered the same in every version, is one from base
`define.proto`, plus `FriendBrief` and `SocialDetail`. A field is a
scalar, a message, an enum or a map (key scalar, value any), resolved by proto scoping over its
own side; it records its number, whether it repeats and the oneof it sits in.

Translation (`names.ts`; the file formats are `translation.ts`): a forward map (obfuscated to name)
and a reverse map. An entry is refused when the key is not obfuscated, when a worked-out value is
`unknown_N`, `UnknownMessage`, `UnknownType` or itself obfuscated (base keeps 22 obfuscated names
from Starlight-Protocol; the dump's own names are taken as given), when the value is empty, when the
key already holds a name, when the value is a base message another key already holds, or when the
value is a field or oneof name another key of the same label already holds. Labels are read from
the dump: singular, repeated, map or oneof. The 7.2 client obfuscates a member name the same way
wherever it sits, and the dump names a repeated or map field after its codec, so a name stands for
one key per label; upstream has no such rule. No key of the 7.2 dump is used under two labels;
Starlight-Protocol's V70 dump has 30 such keys, and a key under two labels gets no label, so the
rule skips it. Each binding carries upstream's confidence: the dump's own names above all,
`CERTAIN`, or `CORROBORATED` for `uniqueScalarField` and `soleReference`. A key's name, or a base
message another key holds, changes hands only to a strictly more confident claim, so first write
wins between equal claims there. Two keys of one label claiming one name equally sure lose it
both, whichever came first, and no later claim of that name at that tier or below binds it; a more
confident claim still can. A dump name is never taken away.

Analyzers (`analyzers/`), in upstream's order. One pass runs each over the names still obfuscated;
passes repeat until one adds nothing, then a quiescent pass lets the shape matcher run, and the
loop goes round again if it named anything.

| Analyzer | Needs | Names |
|---|---|---|
| `uniqueField` | message named | a field alone in its wire type (outside oneofs), or alone in its full type once the type is named, on both sides; a field whose name is known or given in clear names its type after the base field of that name, when both repeat, sit in a oneof, are maps and hold an enum or a message alike |
| `uniqueMap` | message named | the only map on both sides; maps of equal hash; then maps of equal shape ignoring numbers |
| `incremental` | define message named | every field by number |
| `givenOneOfs` | | a message, its oneof and the oneof's fields from the oneof's given field names and types, the best-scoring claimant per base message |
| `genericClasses` | message named | a message-typed field's type, by equal use counts and equal anonymous field multisets |
| `genericEnums` | message named | an enum-typed field's type, by its first two value names |
| `knownFieldNames` | message and field named | the field's type |
| `knownAllFields` | every field named | the message, by its sorted named fields |
| `knownAllTypes` | message named | a field whose named type and label occur once among the base fields left |
| `exactMatch` | | a message by its numbered field hash (guarded by reference counts and diversity), a one-field message by its named type, and in the quiescent pass by its unnumbered shape |
| `nestedEnums` | | a nested enum by its value spellings, then its parent by repeated field count |
| `inferredOneOfs` | quiescent pass | an unnamed oneof type from its given label, by the label-to-type rule at least two named entries of the same oneof agree on and fewer contradict; in a second sweep, a family of five or more unanchored labels sharing a first or last word, taken as is; a longer free base message that spells the name out wins |
| `uniqueScalarField` | message named, equal field counts | at `CORROBORATED`, a scalar alone in its wire type and label on both sides |
| `soleReference` | | from the reference graph, at `CORROBORATED`: down, the one type a named message alone mentions, once struck-off agreed pairs leave one on each side; up, the unnamed message that alone mentions a named type, when the base message alone mentioning its counterpart is free, every such pair points at it and no other message reaches it in the same pass; both bind the mentioning field when its label, oneof and map shape agree and its base name is no placeholder |

Deviations from upstream (agent):

- Two confidence tiers are kept, `CERTAIN` and `CORROBORATED` (human, 11-17-2026: port the sole
  reference and inferred oneof matchers now); `Derived` and `Heuristic` belonged to the binary
  matchers left out below.
- Not ported: the field fingerprint matcher and the call graph tie-break in `nestedEnums` read
  signals recovered from the client binary, which a dump does not carry (a tie takes the first
  candidate, upstream's own fallback); the validation log.
- The same-label refusal is new, from the 7.2 client (above), and so is dropping both keys of an
  equally sure same-label conflict (agent): first write would let analyzer order pick the
  survivor.
- `uniqueField` names a type from a known or clear field name only when the two fields have one
  shape (agent); upstream binds the type of any base field of that name.
- Define messages come from `define.proto` only. Upstream takes every base file whose name
  contains `define`, which held while its base had one; here that would take `define_base.proto`,
  which 009_PROTO_V72 made for the types 7.2 numbers differently, and pair their fields by number.
- `genericClasses` compares the two field multisets exactly; upstream compares an XOR of their
  hash codes, which two different multisets can share.
- Upstream's given enum matcher is left out: it binds the base enum's name as the key and the
  obfuscated one as the value, which the obfuscated-key rule refuses, so it never names anything.
- The obfuscated-value and empty-value refusals are new: upstream would bind a field to base's
  `EHHHNEBOJIL`, or to the empty type name of a scalar.

Tests (`compare/compare.test.ts`, bun, inline fixtures of a few messages each, one `describe` per
analyzer with a case that names and a case that refuses; plus the translation rules, the TOML
round trip, the import contradiction check and the deobfuscated rewrite). The binding rules gain
a same-label refusal, a repeated and a singular key sharing a name, a certain claim replacing a
corroborated name and taking a base message from a corroborated holder, a corroborated claim
leaving a certain name, two equally sure same-label claims losing the name in either order, a
certain claim taking a name two corroborated claims contested, and a dump name kept against a
certain claim. `dumpLabels` leaves out a key under two labels. `uniqueField` names no type from a
clear label whose base field has another shape; `uniqueScalarField` binds at `CORROBORATED`.
`soleReference`: names a privately owned type and its field downwards, strikes off agreed pairs
among several owned types, names the parent upwards, refuses a placeholder mention, a repeated or
map mismatch and two messages reaching one base parent; a full `compare` run lets a certain claim
in a later pass take a base message it guessed. `inferredOneOfs`: names an entry by a rule two
anchors agree on, names nothing outside the quiescent pass or with one anchor, guesses a
five-label family that shares a word, and prefers a longer free base message spelling the name
out. `sort`: puts a type in its base file, pulls a referenced unnamed type into its referrer's
file, leaves out and counts a type nothing reaches, keeps a `CmdId` comment a blank line above
its message and a brace on the next line, and refuses an `--out` holding tracked files. The
facade's `tests/versions.rs` parses every manifest version's `name_translation.toml` with `toml`.

Wiring: `package.json` gains `compare`; the scripts CI job already runs `bun test` over them and
gains `bun run compare check`, which parses every `vNN/name_translation.toml` the manifest lists
and fails on a malformed one. `README.md` gains a "Name translations" section: the format, where
each file came from, and how to onboard a version from an obfuscated dump.

### Payload mapping tables

After the port, a hand edit to `base/proto/cmd_fight.proto` and `base/proto/cmd_ability.proto` adds
`(open_shen.payload_by) = "argument_type"` to `CombatInvokeEntry.combat_data` and
`AbilityInvokeEntry.ability_data`, and `(open_shen.payload) = "<Message>"` to each
`CombatTypeArgument` and `AbilityInvokeArgument` value whose message is known
(`COMBAT_TYPE_ARGUMENT_EVT_BEING_HIT` is `EvtBeingHitInfo`, `COMBAT_TYPE_ARGUMENT_ENTITY_MOVE` is
`EntityMoveInfo`, and so on). The mapping comes from the dispatch switches in hk4e-sources and
Grasscutter (References); an `ABILITY_MIXIN_` value takes the message its mixin's
`handleMixinInvokeEntry` in hk4e-sources parses (`ABILITY_MIXIN_COST_STAMINA` is
`AbilityMixinCostStamina`, `ABILITY_MIXIN_ATTACK_RESULT_CREATE_COUNT` is `AttackResultCreateCount`),
and a mixin whose handler parses nothing stays unmapped. Values without a known message stay
unmapped and decode as `Raw`, which reaches only receivers on the sender's version (007); the gate's
per-argument count of forwarded `Raw` entries (027) lists the arguments worth mapping next.

### Workspace behaviour without the submodule

The workspace globs `crates/*`. An uninitialised submodule is an empty directory, so every cargo
command fails with "failed to load manifest for workspace member `crates/open-shen-proto`". That
is the empty crate folder `rust.md` forbids, and it stays as the one exception to that rule: every
server needs the crate, so there is no useful partial build, and the error names the directory to
fix. The first step of `docs/wiki/DEV_SETUP.md` checks `git submodule status crates/open-shen-proto`
and, when the line starts with `-`, prints the fix: `git submodule update --init` (clone with
`--recurse-submodules` to skip it). The submodule entry uses `update = checkout` and follows
`main`.

Changing the protocol takes two commits: merge in Open-Shen-Protocol, then bump the pointer in
Open Shen with `chore(proto): bump open-shen-proto to <short sha>`. With stable command ids and the
lock, servers built before and after the bump keep talking, so a region can roll the change out
one server at a time.

### CI

`Open-Shen-Protocol/.github/workflows/ci.yml` on every push and pull request:

1. Check out Open Shen `main` without submodules, then this repository into
   `crates/open-shen-proto`.
2. Install the toolchain pinned by Open Shen's `rust-toolchain.toml`.
3. `cargo fmt -p open-shen-proto -p open-shen-proto-base -p open-shen-proto-v65
   -p open-shen-proto-v66 -p open-shen-proto-v70 -p open-shen-proto-v72 --check`, then
   `cargo clippy` on the same packages with `--all-targets
   --features open-shen-proto/all-versions,open-shen-proto/runtime-schema -- -D warnings`.
4. `cargo test` on the same packages with default features and again with
   `--features open-shen-proto/all-versions,open-shen-proto/runtime-schema`.
   `OPEN_SHEN_BLESS_LOCK` is never set in CI, so an unblessed base change fails the lock test.
5. In `scripts/`: `bun install --frozen-lockfile`, `bunx prettier --check .`, `bunx tsc --noEmit`.

Open Shen's own CI, when it exists, checks out with submodules (`submodules: recursive`) and needs
read access to this repository.

## Persistence

None. A save never holds a client message in any numbering (010_INTERNAL_MESSAGES). The lock file
is a checked-in build input.

## Events and intents

None.

## Packets

- `PacketHead` (shared) is decoded by the gate from every client frame; its numbering is the same
  in every version.
- `GetPlayerTokenReq` is the only `first_packets` entry (agent); Starlight also listed `PingReq`.
  Adding it raises the chance of a cmd id collision between versions and nothing needs it unless
  the 7.2 client is seen pinging first.
- `UnionCmdNotify` carries other packets with version cmd ids inside; the gate splits it into its
  inner packets before forwarding (026_GATE_SESSION), so nothing in this crate special-cases it.
- `CombatInvokeEntry` and `AbilityInvokeEntry` carry typed payloads (above).
- `QueryCurrRegionHttpRsp` is not a packet; dispatch sends it over HTTP, encoded per version as a
  standalone message. `QueryRegionListHttpRsp` stays shared and is encoded with `Message::encode`.

## Data

None. No resource pack tables are read.

## Tests

Unit tests in `src/detect.rs`:

- `single_reading_without_a_ticket_is_accepted`
- `single_reading_whose_ticket_names_the_same_version_is_accepted`
- `single_reading_whose_ticket_names_another_version_is_rejected`
- `no_reading_is_rejected_as_unknown`
- `two_readings_are_resolved_by_the_one_whose_ticket_names_itself` (needs two enabled versions;
  gated on `all(feature = "v70", feature = "v72")`, so the `all-versions` CI run covers it)
- `two_readings_without_a_deciding_ticket_are_rejected_as_ambiguous` (same gate)

`base/tests/lock.rs`:

- `base_schema_matches_the_lock_file`

`base/tests/entity_ids.rs`:

- `every_base_field_named_like_an_entity_id_is_marked_or_exempt`

Integration tests in `tests/versions.rs`:

- `manifest_versions_match_the_cargo_features_and_crates`
- `every_enabled_version_has_a_cmd_id_for_each_first_packet`
- `every_command_kind_decodes_from_an_empty_body_in_every_enabled_version`
- `client_version_of_each_manifest_entry_maps_back_to_it`
- `combat_and_ability_entries_have_payload_mappings` (every mapped argument and the message
  hk4e-sources parses it as; a dropped or retyped mapping fails to build)
- `entity_max_index_fits_every_manifest_version`
- `v72_entity_id_shift_is_27` (a value the human stated for the 7.2 client)
- `v72_client_mark_is_the_peer_field` (0x7E00000, the 7.2 client's allocator; 048)
- `v72_encodes_the_neutral_avatar_one_as_0x0800_0001` (`(Avatar, 1)`, `0x0800_0001`, in a
  `SceneEntityInfo`; must match the 7.2 client)
- `query_curr_region_http_rsp_encodes_in_every_enabled_version`

In the v70 crate, `v70/tests/shift.rs`, so the default `cargo test --workspace` runs it:

- `a_shift_21_version_encodes_the_neutral_avatar_one_as_0x0020_0001` (in a `SceneEntityInfo`, so
  it fails while that id is shared)

Port script: one bun test, `port_applies_every_fix_exactly_once`, over a two-file fixture, and
`port_marks_entity_ids_by_pattern_and_hand_list`.

In-game checks live in `docs/CATALOGUE.md` (14.17) under the feature each proves:

- Version detection with default features and with `all-versions`: PLT-190.
- A gate and a game from neighbouring protocol revisions: PLT-188.

## References

- Starlight-Protocol: `Starlight.Protocol.Base/Starlight.Protocol.Base.csproj`,
  `Starlight.Protocol.V70/Starlight.Protocol.V70.csproj` (roles the manifest replaces).
- Starlight-Protocol: `Starlight.Protocol.V70/_meta.proto` (version from package).
- Starlight-Protocol: `Starlight.Protocol.Base/extra.proto` (`PacketHead`, option extensions),
  `Starlight.Protocol.Base/README.txt` (base numbers are structural).
- Starlight-Protocol: `Starlight.Protocol.Base/define.proto` (the dispatch messages),
  `Starlight.Protocol.V70/autogenerated/all.proto` (their v70 counterparts, `force_udpate`).
- Starlight-Protocol: `.gitlab-ci.yml`, `ci/version-pipeline.yml`, `scripts/sort.ts`,
  `scripts/mask.ts` (upstream pipeline; its compare stage is ported as `scripts/compare/`).
- Starlight-Protocol: `scripts/local-ci.ts` (the comparer's inputs and outputs),
  `Starlight.Protocol.V65/raw/nameTranslation.txt`, `.../autogenerated/nameTranslation.txt` and the
  V66 and V70 copies (the translations ported).
- Starlight: `Libraries/Starlight.Protobuf/Registry/ProtocolRegistryProvider.cs` (first-packet
  detection, newest-wins collision rule that `detect` replaces with rejection).
- Starlight: `Source/Starlight.Gate/Session/StarlightSession.cs` (registry fixed after packet one).
- Starlight: `Source/Starlight.SDK/Services/DispatchRegionCache.cs` (`connect_gate_ticket` in the
  region response).
- Starlight (kitkat-multiverse): `Game/Starlight.Game.World/World.cs` (`NextEntityId`, the 7.0
  shift of 21).
- AstaPS: `src/main/java/emu/grasscutter/GameConstants.java` (`ENTITY_ID_BIT_SHIFT = 27` on 7.2).
- hk4e-sources: `gameserver/src/handler/fight_handler.cpp`,
  `gameserver/src/ability/ability_comp.cpp`, `gameserver/src/ability/ability_mixin.cpp`
  (argument to payload message mapping),
  `gameserver/src/handler/player_handler.cpp` (`onUnionCmdNotify`).
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/recv/`:
  `HandlerCombatInvocationsNotify.java`, `HandlerAbilityInvocationsNotify.java`,
  `HandlerUnionCmdNotify.java`.

## Tasks

- [ ] Create the public `Open-Shen-Protocol` repository with `README.md` (Starlight-Protocol
  credit), an `AGPL-3.0-only` `LICENSE`, the facade's `Cargo.toml`, `build.rs` and `src/lib.rs`,
  the base crate's files, an empty `protocol.toml` and an empty `names.toml`. Every file exists in
  the local repository; publishing it waits for the end of the project (PLT-195).
- [x] Add it as the submodule `crates/open-shen-proto`, the workspace dependency line and the
  `members` entries.
- [x] Write `scripts/port-starlight.ts` and its fixture tests; run it; commit the output.
- [x] Build with `--features v65,v66,v70` until the compiler reports no errors; record the warning
  summary per version in this file's progress notes.
- [x] Bless the first `base/proto/schema.lock` and add `base/tests/lock.rs`.
- [x] Write `base/tests/entity_ids.rs`; mark or exempt every field it reports.
- [x] Add the payload mapping annotations; check the compiler accepts them.
- [x] Write the `detect` tests with a `todo!()` body, watch them fail, implement.
- [x] Write `tests/versions.rs`. Built: `crates/open-shen-proto/tests/versions.rs`.
- [x] Add `.github/workflows/ci.yml`. Built: `crates/open-shen-proto/.github/workflows/ci.yml`.
- [x] Add the submodule check and the cloning line to `docs/wiki/DEV_SETUP.md` (coordinate with
  038_COMPOSE_DEPLOY, which owns the wiki stubs). Built: DEV_SETUP's prerequisites.
- [x] Report to the lead that `rust.md`'s empty crate folder rule needs its submodule exception
  written down by whoever owns that file.
- [x] Write `scripts/compare/` (model, translation, the analyzers above, `compare`, `import`,
  `check`) test first, with the fixture tests above.
- [x] Convert Starlight-Protocol's V65, V66 and V70 translations into `vNN/name_translation.toml`.
- [x] Generate `v72/name_translation.toml` from the 7.2 obfuscated dump.
- [x] Parse every manifest version's translation in `tests/versions.rs`.
- [x] Wire `compare` into `package.json` and CI; document it in `README.md`.
- [x] Port the sole reference and inferred oneof matchers with the `CERTAIN` and `CORROBORATED`
  tiers, and the sorting step as `sort`, test first; regenerate `v72/name_translation.toml`.
- [x] Check the 12 compared names that differed from upstream's output against the 7.2 client,
  as far as static evidence allows: only the maintainer-supplied 7.2 version dump could be read,
  which settles five; seven stay unresolved until a source spells the 7.2 names (progress,
  11-17-2026 22:22:17).
- [x] After 009_PROTO_V72 lands: set `default = ["v72"]`, run the in-game checks above. Built:
  `crates/open-shen-proto/Cargo.toml`; the checks are PLT-190's, still unrun.

## Open questions

1. Plan 008 gives the pointer bump subject as `chore(proto): bump open-shen-proto to <short sha>`,
   the history on Open Shen's `main` as `feat(proto): pin the protocol commits that ...` (or
   `fix`), and `commits.md` says the history wins. Which one? Answered (human, 11-28-2026):
   "Plan's chore form", with the note "Can choose to rewrite local history, as there isn’t a
   public release yet". Pointer commits from now on are
   `chore(proto): bump open-shen-proto to <short sha>`. Nothing needs a rewrite for that, so
   neither history is rewritten.
2. Checked against the maintainer-supplied 7.2 version dump, base spells three things the
   comparer then copies. The dump gives `HomePictureFrameInfo`'s field (3.4's `picture_id`) and `ProfilePicture` field 3 two
   different keys, so base's `ProfilePicture.picture_id` is not the client's name, and its real
   name is unknown (upstream and AstaPS guess `profile_picture_id`, `frame_id` likewise).
   `AllShareCDDataNotify`'s 7.2 map value holds a repeated message and a `uint32`, the shape of
   base `ShareCDBriefInfo`, while base maps to `ShareCDInfo`. Base models the same UGC types
   twice (`UgcTeamInfo`, `UgcTeam`, `EnterUgcDungeon` and `UgcDungeonCandidateTeamInfo`,
   `UgcDungeonBrief`, `EnterUgcDungeonType`). Change base? Recommended: retype the share cd map
   value, since the shape is the client's, and leave the names until a source settles them.
   Answered (human, 11-28-2026): "Retype the share cd value only (recommended)", no note. Base
   `AllShareCDDataNotify.share_cd_info_map` is `map<uint32, ShareCDBriefInfo>` at 2, its old
   number 1 reserved, since the lock refuses a changed type; v72 pairs it at 1, and v65, v66 and
   v70 rename their own map value message, which already had the brief's shape, to
   `ShareCDBriefInfo` through the port's fix table. `ProfilePicture` and the UGC twins stay.
3. Should names `inferredOneOfs` builds from a oneof label bind below `CERTAIN`? 16 of the 50
   compared names that differ from upstream's output are such `XxxInfo` names where upstream has
   `XxxSettleInfo` (`CookGameInfo` for `CookGameSettleInfo`, `CatcafeInfo`, `FruitPickInfo`, ...),
   and they are likely wrong: base lacks the `XxxSettleInfo` messages, so the label rule builds a
   name base never had, and at `CERTAIN` no later claim can correct it. Recommended: bind a built
   name that is not a base message at `CORROBORATED`, and one base defines at `CERTAIN` as now.
   Alternative: keep `CERTAIN` and add the missing `XxxSettleInfo` messages to base, which lets
   `reconcile` pick them. Answered (human, 11-28-2026): "Keep CERTAIN, add the SettleInfo
   messages to base", no note. Base `cmd_activity.proto` gains the 16 as empty messages, since no
   source names their fields; a plan that handles one adds its fields. The comparer binds a
   label-built `XxxInfo` to a free base `XxxSettleInfo` and learns from an anchor bound that way
   as from its `XxxInfo`, so all 16 bind on the 7.2 dump and `v72/name_translation.toml` holds
   them (11-28-2026 progress entries).
4. Should two equally sure same-label claims keep losing the name both? On the 7.2 dump seven
   names are contested at `CERTAIN` (`reason`, `value` as a field and as a oneof, `born_pos`,
   `card_list`, `route_points`, `extra_item_list`), which drops 7 names the first claim held and
   30 that followed from them, most of the `GCGSkillPreview` family; upstream's output agrees
   with 7 of the 37. Upstream gives both keys one name in four of the seven, so it is no evidence
   there; in the other two it backs the first claim (`DJCELAIEOLN` is its `stop_reason`,
   `MHEBAHMLDON` its `extral_item_list`). Recommended: keep dropping both, since a name two
   certain matchers dispute is not certain. Alternative: break the tie by upstream's analyzer
   order, the earlier analyzer winning and one analyzer's own conflicts dropping both, which keeps
   `reason`, `card_list`, `route_points` and `extra_item_list` on their first holders.

## Progress

- [11-16-2026] (08:24:05) M1 slice. Open-Shen-Protocol exists as a local repository only (signed
  commits on `main`, no remote); its first task stays unticked until the repository is published.
  The submodule's committed url is `../Open-Shen-Protocol.git`. Default features are empty.
- Port: 66 base files, 61 per version, 1660 stable command ids, 224 entity id marks. The fix
  table grew past the four protox cases to clear the compiler: masked v65, v66 and v70
  `PlayerEnterSceneNotify` fields with no base counterpart are dropped; v65 types spelled
  differently from base are renamed (typos and obfuscated names, 14 renames over v65 and v66);
  v65's two `ChannelerSlabActivityDetailInfo` fields pointing at the `Channeller` family are
  dropped; v70's 13 flattened nested types are nested back. Warning summary with
  `--features v65,v66,v70`: v65 1002 base fields and 113 commands missing, 1424 unpaired version
  fields; v66 1091, 215, 1539; v70 1074, 20, 1447. A cold build of the three versions took about
  a minute.
- Open: the 18 entity id fields in `define.proto` stay unmarked (the compiler takes the mark on
  base-role fields only), listed in `entity_ids.rs`'s `EXEMPT`; `SceneEntityInfo` is one of them,
  so the shift test uses `AbilityChangeNotify`. The payload annotations wait on 006 Open questions
  1 and 2, `runtime-schema` on the compiler's `runtime` feature, the `v72` tests and feature on
  009. The two-version `detect` tests and the mismatch test run on `v66` and `v70`. The
  generated version code fails `clippy::needless_return` (empty remap gates); base works around
  `clippy::match_single_binding` on `client_codes` with a module. `DEV_SETUP.md` waits on 038.
- [11-16-2026] (08:51:03) Review fixes. The hand list gains `AbilityInvokeEntryHead.target_id`,
  `EvtBeingHealedNotify.source_id` and `target_id` and `EvtDoSkillSuccNotify.caster_id`, each
  used as an entity by hk4e-sources, Grasscutter or AstaPS; `entity_ids.rs` checks every hand list
  entry is marked. The 18 shared ids move from `EXEMPT` to `UNMARKED_SHARED`: they go out
  unshifted, so a shift-21 session sees one entity under two ids until the shared mark is decided.
  CI reads Open Shen's repository from the `OPEN_SHEN_REPOSITORY` variable instead of a guessed
  owner. Deviations from the test list, forced by `v72` not existing yet: the single-reading
  `detect` tests run on `v70`, the two-version and mismatch tests on `v66` and `v70`, and with
  default features empty `cargo test --workspace` runs only `no_reading_is_rejected_as_unknown`
  and loops `tests/versions.rs` over an empty `Version::ALL`; the `all-versions` run covers them.
- Blocked: the workspace clippy gate stays red on the 007 generator's trailing `return;` in empty
  version encoders, so nothing in this slice can merge or be committed green until 007 fixes it.
  The branch must not merge before Open-Shen-Protocol is published, since the relative submodule
  url resolves to nothing until then.
- [11-16-2026] (09:02:46) Critique fixes. The review round above was only in the submodule's
  working tree; it is now six signed commits on Open-Shen-Protocol's `main` and the superproject
  pins them. The shared entity id gap is Open question 1. Kept as is: the relative submodule url
  and the empty default features (both as instructed), the 007 generator's `needless_return` in
  the version crates (rust.md: a gate failing in code this slice didn't write is reported, not
  fixed), and the `kitkat-multiverse` qualifier, which predates this slice and appears across the
  plans.
- [11-16-2026] (12:46:47) Open question 1 answered by the human: the define types carrying an entity
  id (and those 7.2 numbers differently) moved to base `define_base.proto` under 009, so the 18
  shared ids are marked and `UNMARKED_SHARED` is gone. The v70 shift test uses `SceneEntityInfo`
  again, as the test list asks.
- [11-16-2026] (13:18:16) Review fixes under 009. The hand list gains
  `EvtSetAttackTargetInfo.attack_target_id`, `SceneMonsterInfo.attack_target_id` and the
  `ai_threat_map` keys of `AiThreatInfo` and `SceneEntityAiInfo`, each read as an entity id by
  hk4e-sources. The shift-21 test moved to `v70/tests/shift.rs`: gated on `v70` in
  `tests/versions.rs`, the default gate never ran it.
- [11-16-2026] (14:27:03) Name translations and payload mappings. `scripts/compare/` is written
  test first (38 bun tests, each seen failing against `todo` stubs). `v65`, `v66` and `v70` hold
  Starlight-Protocol's translations (6876 dump and 79 compared names, 6601 and 118, 7172 and
  412). `v72` was compared from the 7.2 obfuscated dump: 1159 dump names (77 repeated keys
  dropped) and 3232 compared. Against the translation the dump came with from upstream's
  comparer, 2924 of the 2961 names both hold agree; most of the 37 that differ are typos Open
  Shen's base corrects (`Channeller`, `equiped`), 271 are names only this port found, and 951
  upstream names are missing, which the left-out matchers (Open questions 1) and the binary
  signals would have to supply; not measured per matcher. Run on Starlight-Protocol's V70 dump,
  it finds 224 of upstream's 412 added names, all equal, plus 10 more.
- Payload mappings, from hk4e-sources: `fight_handler.cpp`'s switch on `argument_type` gives the
  17 `CombatTypeArgument` messages (`BEING_HEALED_NTF` has no case, so it stays unmapped);
  `AbilityComp::metaRemoteInvokeHandler` gives 17 `ABILITY_META_` messages (`REMOVE_ABILITY`
  parses none), and the action handlers that parse `ability_data` give 7 `ABILITY_ACTION_`
  messages of the same name (`CREATE_GADGET`, `SUMMON`, `GENERATE_ELEM_BALL`,
  `SET_RANDOM_OVERRIDE_MAP_VALUE`, `SET_CRASH_DAMAGE`, `SERVER_MONSTER_LOG`, `DEDUCT_STAMINA`);
  the mixins share one handler and stay unmapped. The compiler accepts them, the lock is
  unchanged (blessing writes no diff), regenerating `v72/proto/` writes no diff, and no Open
  Shen crate outside the protocol reads `combat_data` or `ability_data`.
- Build time: a clean debug build of `open-shen-proto-base` and `open-shen-proto-v72` in a fresh
  target directory, payload codecs included, took 78.2 s, 65.3 s and 65.0 s on 32 threads with
  other agents' builds holding the load at 10 to 16; the same build without the annotations, run
  right after at load 18, took 83.3 s. Over the 60 s budget, and the load swamps the difference.
- [11-16-2026] (15:13:15) Review fixes. `incremental` took every base file named like `define`,
  so it paired `define_base.proto`'s renumbered types by number (7.2 `Quest` field 14, a singular
  `uint32`, was bound to `repeated lacked_place_list`). It takes `define.proto` only now, and no
  pair left differs from base in type or label (530 pairs). Regenerated `v72`: 3125 compared
  names (was 3232). Against upstream's comparer output for the same dump, 2832 agree, 36 differ,
  257 are only here and 1044 only upstream. Of the 36, 24 are spellings base corrects or keeps
  (`Channeller` 7 times, `equiped`, `argee`, `paraVal`, `timeRange`, the dropped
  `WIDGET_EXTRA_CD_TYPE`, ...) and 12 are other names nobody has checked: `BFCCFGHNPML`,
  `CEIAJCNCHAA`, `DBHDPLNDIBM`, `DJCELAIEOLN`, `DMENPKCICPH`, `DPPMOIMHGFP`, `EGEBHCGPOJO`,
  `FODLKJPGPHO`, `KIFPOBNPMNI`, `LPHBCLBCEJG`, `PEKPHDNJNHE`, `PNPIBJGDAMD`. The entry above
  called most of the 37 typos; it counted none of these. `EGEBHCGPOJO` stays
  `cand_skill_depot_id_list`, now from shared `AvatarInfo` field 36, so it follows 009 Open
  question 3. On Starlight-Protocol's V70 dump: 223 of upstream's 412, all equal, plus 10.
- Dump names are read with upstream's separators and skipping rule; the ported files do not
  change. The field hash uses the port's own tokens; the `v72` output is the same byte for byte.
- Payload mappings: the entry above was wrong that the mixins share one handler.
  `serverCommonInvokeHandler` dispatches to each mixin's `handleMixinInvokeEntry`, and 14 parse
  their own message: `AVATAR_STEER_BY_CAMERA`, `COST_STAMINA`, `ELEMENT_SHIELD`, `GLOBAL_SHIELD`,
  `SHIELD_BAR`, `WIND_SEED_SPAWNER`, `FIELD_ENTITY_COUNT_CHANGE`, `SCENE_PROP_SYNC`,
  `DO_ACTION_BY_SELF_MODIFIER_ELEMENT_DURABILITY_RATIO`, `FIREWORKS_LAUNCHER`,
  `ATTACK_RESULT_CREATE_COUNT`, `AVATAR_COMBAT`, `ERASE_BRICK_ACTIVITY`, `BREAKOUT`. That makes
  55 (17 combat, 38 ability), all pinned by the facade test. Not every version has each message,
  so fewer are typed there: v72 41, v65 48, v66 49, v70 50. The other 14 in v72 decode as `Raw`:
  `AbilityMetaSpecialFloatArgument`, `AbilityMetaReInitOverrideMap`, `AbilityMetaSetKilledState`,
  `AbilityMetaAddAbility`, `AbilityMetaSetModifierApplyEntityId`, `AttackResultCreateCount` and
  eight combat events (`EvtSyncEntityPositionInfo`, `EvtCombatSteerMotionInfo`,
  `EvtCombatForceSetPosInfo`, `EvtCompensatePosDiffInfo`, `EvtMonsterDoBlink`,
  `EvtFixedRushMove`, `EvtSyncTransform`, `EvtGrapplingHookMove`). The entry above did not say
  so. The lock and `v72/proto/` are unchanged.
- Build time with the 55 mappings, clean debug build of base and v72: 74 s and 76 s starting at
  load 2, and 58.7 s starting at load 13; without the annotations, 82 s starting at load 12. The
  runs spread more than the annotations could account for, and every one but one is over the
  60 s budget. Recorded in 007 with an Open question there.
- Kept as is: the earlier commits that put design changes into a progress note commit, since
  rewriting them means rewriting the branch history; this round's design went in first, on its
  own.
- [11-17-2026] (16:20:12) Client recovery under 009. `names.toml` holds its first entry,
  `PlayerEnterSceneNotify.extra_pos_scene_id`, with the new `guessed = true` marker (human:
  "Create a guessed name for the extra name."); `README.md` documents it. Base renames
  `cand_skill_depot_id_list` to the 7.2 client's `unlocked_skill_depot_id_list` in base and every
  version file, and `v72/name_translation.toml`'s `EGEBHCGPOJO` follows, which settles the open
  name of the 15:13:15 entry. The port's fix table is unchanged: v70's 673 and 831 were never in
  it, and the masked drops it lists are 009's open question 1.
- [11-17-2026] (22:16:27) Comparer answers (human: port the sole reference and inferred oneof
  matchers and the sorting step now; check the 12 differing names against the 7.2 client; the
  scripts' structure stays). `soleReference` and `inferredOneOfs` are ported with the
  `CERTAIN` and `CORROBORATED` tiers, `sort` ports the sorting step, all test first (14 new bun
  tests seen failing against stubs). Two comparer bugs found on the way, each test first:
  `uniqueField`'s oneof branch never fired, since it took only translated field names and the
  dump gives oneof labels in clear, so `inferredOneOfs` invented `ClientGadget` where base has
  `ClientGadgetInfo`; and nothing stopped one field name landing on two keys, which the 7.2
  client never does within a label (the same-label rule above). Regenerated `v72`: 3959 compared
  names (was 3125); against upstream's output 3590 agree, 51 differ, 318 are only here and 271
  only upstream (was 1044). Of the 51, 16 are `XxxInfo` names `inferredOneOfs` builds from a
  oneof label where upstream's base had an `XxxSettleInfo`, which ours lacks; they are likely
  wrong (Open questions 3). On
  Starlight-Protocol's V70 dump: 404 of upstream's 412, all equal, plus 17 (was 223 and 10).
  `v72/proto/` regenerated from the maintainer-supplied 7.2 version dump writes no diff,
  `names.toml` gains nothing, and the lock is unchanged. `sort` on the regenerated dump writes 63
  files with 3157 types and leaves out 6710, and `scripts/v72/` reads them until an override
  keyed to the maintainer dump's own names stops it, as expected of a dump named by another
  base. The pointer bump also carries 63c9b66, another agent's v70 `ticket` rename.
- [11-17-2026] (22:22:17) The 12 names, checked against the maintainer-supplied 7.2 version dump
  only: the 7.2 client's metadata could not be read and no IL2CPP type dump of the 7.2 client
  exists on this machine, so the evidence is what the dump carries (keys, labels, field types and
  numbers, enum values, oneof labels in clear, and the names it came with). The rule that one name
  is one key per label settles four. `PNPIBJGDAMD` is `shape`, as ours says: the key is
  `ObstacleInfo`'s only `ShapeType` field, which 3.4 calls `shape`. `EGEBHCGPOJO` is
  `unlocked_skill_depot_id_list`, one key in `AvatarInfo`, `SceneAvatarInfo` and
  `AvatarSkillDepotChangeNotify`, which base took on at 16:20:12. `DJCELAIEOLN` is not `reason`,
  which `BBAODGPBJLN` holds in dozens of messages 3.4 calls `reason`. `FODLKJPGPHO` is not
  `picture_id`, which `HomePictureFrameInfo` holds under another key, so base's
  `ProfilePicture.picture_id` is wrong (Open questions 2). A fifth is settled by shape:
  `PEKPHDNJNHE`, the map value of `AllShareCDDataNotify`, holds a repeated message and a `uint32`,
  base `ShareCDBriefInfo`'s shape, so base's `ShareCDInfo` is wrong there (Open questions 2).
  Seven stay unresolved, since the dump cannot spell them: `BFCCFGHNPML` (the dump gives the
  request's and the response's lists different keys, and base has only the response's),
  `CEIAJCNCHAA` and `DPPMOIMHGFP` (base models them twice), `DBHDPLNDIBM` and `KIFPOBNPMNI`
  (`CHANGE_HP_DEBTS_` values fit either name, 3.4 drops a `Reason` suffix from its values 14
  times of 19), `DMENPKCICPH` and `LPHBCLBCEJG`. `DMENPKCICPH` is `ProfilePicture` field 4: no
  other key of the dump holds `frame_id` or `profile_frame_id`, both names are guesses, and field
  3 shows base's `ProfilePicture` names are not the client's, so ours is likely wrong too.
  `LPHBCLBCEJG` is the type of `GalleryStartNotify`'s oneof entry `electrohercules_start_param`:
  base has two types of that one-field shape, `GalleryElectroherculesBattleStartParam`, which
  base's `GalleryStartNotify` uses and Starlight-Protocol's V70 output names too, and the unused
  `ElectroherculesStartParam`; the 7.2 type name is obfuscated, so ours follows base's reference
  and upstream's 7.2 output picks the twin, and neither is checked. Settling the seven needs a
  source that spells the 7.2 names. Side effect of the rule: base spells `PlayerCookRsp`'s 3.4
  `extral_item_list` as `extra_item_list`, so its key and `AvatarExpeditionItemData`'s both claim
  that name; here the first claim kept it (changed at 22:51:41).
- [11-17-2026] (22:51:41) Review fixes, each test first (11 new bun tests, 119 in all; the
  three that pin existing behaviour, strike-off among several owned types, a repeated or map
  mention mismatch and a later certain claim in a full run, passed before any change).
  `uniqueScalarField` binds at `CORROBORATED`, as upstream's does. Two keys of one label claiming
  one name equally sure now both lose it in either order, and a dump name is never taken away.
  `dumpLabels` leaves a key under two labels unlabelled instead of keeping its last label. The
  type `uniqueField` names from a known or clear field name needs both fields to have one shape.
  `sort` keeps a `// CmdId` comment a blank line above its message and a message whose brace
  opens on the next line, names each file it clears and refuses an `--out` holding tracked files.
  The port's fix table gains v70's `gate_ticket` to `ticket` rename, which 63c9b66 made by hand
  in `v70/proto/`, so a re-run reproduces the committed `cmd_player.proto`; the port as a whole
  stops earlier, on two hand list entries (`SceneEntityAiInfo.ai_threat_map`,
  `SceneMonsterInfo.attack_target_id`) no base-role field matches since 009, reported and not
  fixed here. `v70/name_translation.toml` keeps 63c9b66's hand edit, which `import` would undo.
- Regenerated `v72` from the maintainer-supplied 7.2 version dump: 3922 compared names (was
  3959), none new. All 37 lost come from dropping both keys of a contest (Open questions 4); the
  shape check and `uniqueScalarField`'s tier change nothing on this dump. Against upstream's
  output 3583 agree (was 3590), 50 differ (`MHEBAHMLDON` left), 289 are only here (318) and 279
  only upstream (271). On Starlight-Protocol's V70 dump: 403 of upstream's 412, all equal, plus
  18 (was 404 and 17). `v72/proto/` regenerated writes no diff and the lock is unchanged. `sort`
  on the regenerated dump writes 63 files and leaves out 6727 types, and `scripts/v72/` reading
  them stops at the `SkipPlayerGameTimeReq` override, as the README now says. Of the 50 that
  differ, the 16 label-built `XxxInfo` names (`LoliJumpInfo`, `CookGameInfo`,
  `BirdBallClientInfo`, `FloatToyInfo`, `LanternRiteV6DanmakuInfo`, `BirdBallInfo`,
  `FilmfestShootingInfo`, `NatlanDrillCollectInfo`, `FairyTalesFlyppyHatInfo`,
  `GreatFestivalV2SheetRestoreInfo`, `CatcafeInfo`, `AquariumSellInfo`, `CeremonyDoodleInfo`,
  `DreamSwitchingInfo`, `FruitPickInfo`, `HolidayResortAdventureInfo`) are likely wrong (Open
  questions 3).
- [11-18-2026] (20:00:35) `runtime-schema` built on `feat/protobuf-compiler-runtime-schema`, as
  designed above: the feature enables the optional `open-shen-protobuf-compiler` dependency with its
  `runtime` feature, the generated facade emits `Version::load_schema(self, dir)` behind it (007),
  and `src/lib.rs` re-exports `LoadError` and `LoadReport` behind it. The base crate also emits
  `SHARED_FILES` (each shared file's import name and text), which the loader needs to resolve a
  version file's `import "define.proto"`. `tests/versions.rs` gained
  `v72_loaded_at_runtime_matches_the_compiled_numbering` (features `runtime-schema` and `v72`):
  `v72/proto` loaded at runtime gives the compiled v72 descriptor set and cmd ids exactly. The CI
  workflow's clippy and second test line now pass `open-shen-proto/runtime-schema` with
  `all-versions`; until Open Shen's `main` has the compiler's `runtime` feature, that CI run fails
  to resolve the feature.
- [11-18-2026] (20:21:41) `v72_loaded_at_runtime_matches_the_compiled_numbering` now compares
  every base `(message index, cmd id)` pair with `Version::V72.cmd_id`, not their count (seen
  failing with two cmd ids swapped), and passes 007's new `CompiledVersion` argument.
- [11-18-2026] (20:44:34) The same test passes a zeroed copy of the compiled v72 set and the
  version crate's `FIRST_PACKETS`, so every number it compares comes from the runtime load.
- [11-20-2026] (13:24:34) v72's `client_entity_mark` is 0x7E00000, the 7.2 client's peer field, read
  as an any-bit mask (human answer, 2026-11-20; 003, 048). `ENTITY_MAX_INDEX` stays 0x1FFFFF, below
  the mask's lowest bit. Test `v72_client_mark_is_the_peer_field` in `tests/versions.rs`, seen
  failing with the mark at 0. v65, v66 and v70 keep 0: no allocator of theirs is on record.
- [11-20-2026] (13:49:12) Review fix: the v65/v66/v70 paragraph and `ENTITY_CLIENT_MARK` say those versions' client
  gadget ids are refused while v72's mark is set, since 048 checks the common mark; carrying the
  session's protocol version to the game is a follow-up.
- [11-20-2026] (13:44:26) 053's follow-up batch made no protocol change: `ShowTemplateReminderNotify`'s
  `is_revoke` and `is_need_cache` were already mapped by 009, and `StopReminderNotify` and
  `SetLimitOptimizationNotify` have no 7.2 command id (009), so neither joins v72.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: 007 emits
  `client_entity_mark(version: &str) -> Option<u32>` in the base crate over every manifest version,
  so the game, built without version features, judges a client id by the sender's mark. The rule
  that every non-zero mark be equal stays (the common mark is still the fallback). Tests:
  `every_manifest_version_has_its_client_mark_by_name` (golden: v65, v66, v70 0, v72 0x7E00000)
  and the fixtures' `client_codes_are_listed_per_manifest_version`.
- [11-22-2026] (11:03:58) Task boxes synced with main (submodule `f8f732e`): `tests/versions.rs` and
  `.github/workflows/ci.yml` ticked, both in `crates/open-shen-proto/`. Left open: the public
  repository (it exists with every listed file but is not published yet); `DEV_SETUP.md`, which has
  the cloning line and `git submodule update --init` but not the `git submodule status` check;
  `default = ["v72"]`, which is set in `crates/open-shen-proto/Cargo.toml` while the in-game checks
  above are still unticked in `crates/open-shen-proto/INDEX.md`. Docs only.
- [11-28-2026] (09:32:35) Coverage sweep of the 6 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`).
  - DONE, built in this sweep: DEV_SETUP's prerequisites now run `git submodule status
    crates/open-shen-proto` and name the fix for a `-` line (`docs:` commit, no code).
  - DONE: `default = ["v72"]` in `crates/open-shen-proto/Cargo.toml` (no test pins the
    default); its in-game checks are PLT-190's.
  - STALE, the 3 `**In-game:**` items of the Tests list: copies of PLT-190 and PLT-188 in
    `docs/CATALOGUE.md`, where their state lives (all unticked, none run in this task). The list
    now names the catalogue features.
  - BLOCKED, kept open: the public repository. Every listed file is in the local repository
    (README with the Starlight-Protocol credit, AGPL-3.0 `LICENSE`, facade, base, manifests); it
    is published at the end of the project, and the pointer subject waits on open question 1
    (PLT-195).
- [11-28-2026] (16:35:13) Open question 1 answered (human): pointer commits take the chore form
  above. PLT-195 keeps only the publication open. Docs only.
- [11-28-2026] (17:10:00) Human answers to open questions 2 and 3 (11-28-2026); question 4 is
  re-asked with more context.
  - Question 2: base retypes `AllShareCDDataNotify.share_cd_info_map` to `ShareCDBriefInfo` at a
    new number 2, 1 reserved (lock blessed); the v72 generator now pairs it at 1, and v65, v66 and
    v70 rename their map value message through the port's fix table. Golden test
    `v72_all_share_cd_data_notify_maps_each_group_to_a_brief_at_1` seen failing first.
  - Question 3: base `cmd_activity.proto` gains the 16 `XxxSettleInfo` messages, empty (lock
    blessed). A fresh compare of the 7.2 dump then binds `LanternRiteV6DanmakuSettleInfo`,
    `NatlanDrillCollectSettleInfo`, `FairyTalesFlyppyHatSettleInfo`,
    `GreatFestivalV2SheetRestoreSettleInfo` and `HolidayResortAdventureSettleInfo`; `CookGame`,
    `BirdBallClient`, `Catcafe` and `DreamSwitching` lose their `XxxInfo` name and stay unnamed;
    `LoliJump`, `FloatToy`, `BirdBall`, `FilmfestShooting`, `AquariumSell`, `CeremonyDoodle` and
    `FruitPick` keep `XxxInfo`, since `reconcile` takes only predicted names of 4 or more words.
    The same run also names `PEKPHDNJNHE` `ShareCDBriefInfo`. `v72/name_translation.toml` is not
    regenerated here: a fresh run also carries 82 changed lines from base growth since its last
    regeneration.
  - Question 4: re-run on today's base, nine names are contested (`detail` and
    `player_info_list` are new) and dropping both keys loses 39; the re-ask goes to the human with
    each claim's analyzer, upstream's names and 3.4's.
- [11-28-2026] (17:59:01) Review fixes to question 3. The comparer's `inferredOneOfs` binds a
  predicted `XxxInfo` that base lacks to a free base `XxxSettleInfo`, and reads an anchor whose
  type is `XxxSettleInfo` under a label without `settle` as `XxxInfo` when it learns a oneof's
  rule (7.2 drops `settle` from the labels of both result oneofs). Two bun tests, seen failing
  first. `v72/name_translation.toml` is regenerated from the maintainer-supplied 7.2 version
  dump: all 16 `XxxSettleInfo` bind, `PEKPHDNJNHE` is `ShareCDBriefInfo`, and the base growth
  since the last regeneration adds 80 names and drops 4 (`AvatarExpeditionGetRewardReq`,
  `ClientPauseNotify`, and the contested `detail` and `player_info_list`, which another key now
  holds or loses). 3364 stays out of `BartenderGetFormulaRsp`, as ff2972f left it. Generator
  `--check` clean.
- [11-28-2026] (23:24:56) The port runs again against Starlight-Protocol `163eb6f`. Its two hand
  list entries on shared `define.proto` types, which 009 moved to `define_base.proto` and marks by
  hand there, are now checked against the shared files and left unmarked, so the port output is
  unchanged. Bun test `markBaseEntityIds` seen failing first.
- [12-08-2026] (03:21:12) The protocol repository moved to `Open-Shen/protocol`, so the relative
  url no longer resolves from the superproject. `.gitmodules` now names
  `https://github.com/Open-Shen/protocol.git`.
