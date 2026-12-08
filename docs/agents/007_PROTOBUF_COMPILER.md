# Human - Protobuf Compiler

The protobuf library is reflective but *compiled*: a version is included at compile time, then it
is detected at runtime. When protocol data needs to be written to the network, the writing part is
already compiled.

is the space for **your custom protobuf library** just like how Starlight does protobuf all custom.
You would have `open-shen-proto` as the entire submodule, with `Open-Shen-Protocol` being a crate
that is submodule'd into the repository.

Custom library for everything

Gate decodes

Ticket + first-packet fallback, mixed worlds allowed

---

# Agent - Protobuf Compiler

## Scope

Builds `crates/open-shen-protobuf-compiler`, a library called from build scripts. It parses
`.proto` files, correlates each client version's schema to the base schema by name, and emits Rust
for one part of the protocol per call: the base part (message structs once, the base codec,
`MessageKind`, `Packet`, descriptors and JSON), one version part per client version (that version's
codecs, cmd id tables and descriptors, each in its own crate) and the facade (`Version` over the
enabled version crates). It also compiles internal schemas in the version-independent role
(010_INTERNAL_MESSAGES), writes and checks the schema lock files, and, behind its `runtime`
feature, loads a version's `.proto` files at runtime for the reflective slow path. Every schema
problem becomes a build error or a summarised warning.

Also builds `crates/open-shen-protobuf-fixtures` (agent), a test-only set of crates whose build
scripts run the compiler over synthetic schemas, as Starlight's `Starlight.Protobuf.Fixtures`
does, so the generated code is tested in the same crate layout as the real protocol without it.

Out of scope: wire primitives, `Mask`, the entity id arithmetic and the reflective engine
(006_PROTOBUF_RUNTIME), the repository layout, manifest contents, pipeline scripts and hand-written
parts of `open-shen-proto` (008_PROTO_REPO), producing the v72 schema (009_PROTO_V72), naming and
evolution rules for internal schemas (010_INTERNAL_MESSAGES), splitting `UnionCmdNotify` into its
inner packets, which the gate does (026_GATE_SESSION), and the operator commands that remap fields
or load a runtime schema (026_GATE_SESSION).

## Depends on

- 006_PROTOBUF_RUNTIME: `Reader`, `Message`, `UnknownFields`, `Mask`, `MaskStep`, `CmdId`,
  `DecodeError`, `open_shen_protobuf::{encode, entity_id, reflect, json}`.
- 008_PROTO_REPO: the manifest format (`protocol.toml`) this crate parses. Names assumed there:
  `[base] dir, shared, crate_prefix`, `[[version]] name, client, first_packets, entity_id_shift,
  entity_index_bits, client_entity_mark`.
- External, checked on crates.io on 2026-11-16: `protox` 0.10.0 (re-exports `prost_reflect`
  0.16), `heck` 0.5.0, `serde` 1.0 with `derive`, `toml` 1.2, `thiserror` 2.0. All are
  build-time only for every crate that uses this one, except through the `runtime` feature
  (below).

## Design

### Parser choice

`protox` 0.10.0 (human: "protox with prost as build-time-only dependency is fine"): pure Rust, no
`protoc` binary, links imports, reports `file:line:col` errors, and its
`Compiler::descriptor_pool()` gives a `prost_reflect::DescriptorPool` whose
`FieldDescriptor::options()`, `MessageDescriptor::options()` and `EnumValueDescriptor::options()`
return custom extension values. A probe on 2026-11-16 parsed Starlight-Protocol's Base (3855
messages including nested) in about 50 ms and each of V65, V66 and V70 in under 50 ms, reading all
27 to 30 masks per version through `get_extension`. protox brings `prost`, `prost-types` and
`prost-reflect` into the build graph of the crates that build-depend on this one; no generated code
and no runtime crate uses prost.

protox is stricter than Starlight's protobuf-net: it rejects enum value names repeated in one
package and proto3 fields whose names collide once underscores and case are dropped. The probe found
five such cases; the base schema was fixed for them when it was ported (008_PROTO_REPO).

No text pre-pass: the version files the sort pipeline writes spell a mask as a bare
`[mask = "..."]` and a cmd id as a `// CmdId: N` comment. protox parses each file, the bare option
staying uninterpreted, and `spelling::normalize` rewrites both into the bundled custom options
before protox links the pool (see Options).

### Bundled options

`src/options.proto`, served to protox under the import name `open_shen/options.proto` by an
in-memory `FileResolver`, so no repository needs a copy:

```proto
syntax = "proto3";
package open_shen;
import "google/protobuf/descriptor.proto";

extend google.protobuf.MessageOptions {
  uint32 command = 50100;
  uint32 cmd_id = 50101;
  bool standalone = 50102;
}
extend google.protobuf.FieldOptions {
  string mask = 50110;
  repeated string alts = 50111;
  string payload_by = 50112;
  bool entity_id = 50113;
}
extend google.protobuf.EnumValueOptions {
  string payload = 50120;
}
```

| Option | Where | Meaning |
|---|---|---|
| `(open_shen.command) = N` | base message | A client command; `N` is its stable command id and `MessageKind` value |
| `(open_shen.cmd_id) = N` | version message | Its cmd id in that version |
| `(open_shen.standalone) = true` | base message | Encoded per version outside a packet (dispatch bodies) |
| `(open_shen.mask) = "..."` | version field | Value mask, real to wire |
| `(open_shen.alts) = "name"` | base field | Another version field name that pairs with it |
| `(open_shen.payload_by) = "field"` | base `bytes` field | Holds a message chosen by that enum sibling |
| `(open_shen.entity_id) = true` | base `uint32` field or `map<uint32, _>` | An entity id (the key, on a map): neutral in structs, shifted per version |
| `(open_shen.payload) = "Msg"` | base enum value | Message carried for this selector value |

A version file may instead write `// CmdId: N` (key in any case) directly above a message and a
bare `[mask = "..."]`. Both are read as the options; a misplaced, repeated, malformed or
disagreeing one is an `OptionSpelling` error.

### Roles

```rust
pub(crate) enum Role {
    Base,     // structs, base codec, MessageKind for `command` messages
    Shared,   // structs and one codec used by base and every version; unknown fields re-emitted
    Version,  // codecs and cmd ids only, correlated to Base by name
    Internal, // structs and one codec; unknown fields re-emitted (010)
}
```

Starlight's `Reference` and `Import` roles disappear: a version group is always parsed with the base
directory on its include path, and only `Shared` files may be imported from it. A version file that
imports a non-shared base file is an error (`ImportOutsideVersion`), because base messages would
then enter the version pool and resolve silently.

### Crate layout

```
crates/open-shen-protobuf-compiler/
  src/lib.rs           ProtocolBuild, Part, InternalBuild, Report, emit_cargo
  src/options.proto
  src/manifest.rs      Manifest, BaseSection, VersionSection (serde)
  src/load.rs          one protox Compiler per group, options and common resolver, import checks
  src/ir.rs            Schema IR built from a DescriptorPool
  src/names.rs         marker stripping, Rust identifiers, collision checks
  src/correlate.rs     base to version pairing, producing a Numbering
  src/mask.rs          mask expression parser
  src/payload.rs       payload_by and payload resolution
  src/boxing.rs        recursion detection, which fields get Box
  src/lock.rs          schema lock rendering, comparison and blessing
  src/runtime.rs       runtime schema loading (feature `runtime`)
  src/diag.rs          Diagnostic, Severity, DiagnosticKind
  src/emit/mod.rs      indenting String writer
  src/emit/types.rs    structs, enums, oneof and payload enums, Message impls
  src/emit/codec.rs    encode_/len_/merge_/fresh_ functions for one Numbering
  src/emit/dynamic.rs  descriptor sets, to_dynamic/from_dynamic, remap gates
  src/emit/packet.rs   MessageKind, Packet, Command, StandaloneRef
  src/emit/version.rs  one version crate's codecs, tables and entry points
  src/emit/facade.rs   Version over the enabled version crates
```

### Public API

```rust
pub enum Part {
    Base,
    Version(String),                      // a manifest version name, "v72"
    Facade,
}

pub struct ProtocolBuild {
    manifest_path: PathBuf,
    out_dir: PathBuf,
    part: Part,
    enabled_versions: Vec<String>,        // Facade only
}

impl ProtocolBuild {
    /// Reads OUT_DIR and, for the facade, the CARGO_FEATURE_<VERSION> variables.
    pub fn from_cargo_env(manifest_path: impl Into<PathBuf>, part: Part)
        -> Result<Self, CompileError>;
    pub fn new(manifest_path: PathBuf, out_dir: PathBuf, part: Part, enabled_versions: Vec<String>)
        -> Self;
    pub fn run(&self) -> Result<Report, CompileError>;
}

pub struct InternalBuild {
    proto_dir: PathBuf,
    out_dir: PathBuf,
    common_dir: Option<PathBuf>,          // from DEP_OPEN_SHEN_COMMON_PROTO_DIR (010)
}

impl InternalBuild {
    /// Compiles every `*.proto` directly under `proto_dir`, in sorted order.
    pub fn from_cargo_env(proto_dir: impl Into<PathBuf>) -> Result<Self, CompileError>;
    pub fn run(&self) -> Result<Report, CompileError>;
}

pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    pub inputs: Vec<PathBuf>,
}

/// Prints rerun-if-changed per input file and directory, a warning summary per version, errors.
pub fn emit_cargo(result: &Result<Report, CompileError>);

pub mod lock {
    /// Test helper: compares the checked-in lock with the build's, or rewrites it when
    /// OPEN_SHEN_BLESS_LOCK=1 and nothing breaks the evolution rules. Panics with the violations.
    /// OPEN_SHEN_UNRESERVE_LOCK=<package>.<Message>.<number> frees one reserved number first.
    pub fn check(lock_path: &Path, generated: &str);
    pub fn compare(old: &str, new: &str) -> Vec<LockViolation>;
}

#[derive(Debug, thiserror::Error)]
pub enum CompileError {
    #[error("reading {}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },
    #[error("manifest {}: {source}", path.display())]
    Manifest { path: PathBuf, source: toml::de::Error },
    #[error("{0} is not set; call this from a build script")]
    MissingEnv(&'static str),
}
```

A build script is three lines (`build.rs` in 008_PROTO_REPO), one per crate of the protocol.
When any diagnostic is an error, `run` writes no output file and `emit_cargo` prints
`cargo::error=` lines (checked with cargo 1.100 nightly: the build fails with "build script
logged errors"), so rustc never reaches a stale or missing `include!`.

### Pipeline for a protocol build

1. Parse the manifest; validate names (`v` plus digits), unique versions, existing directories,
   `first_packets` naming base messages, and the entity id layout of every version (below). The
   three layout keys are required; a version without one is a `Manifest` error.
2. Load the base group (base dir, options) and build the IR for `Base` and `Shared` files.
3. Resolve payload annotations, compute boxing, check Rust name collisions and command ids.
4. `Part::Base`: emit `base.rs` (structs, base codec, `MessageKind`, `Packet`, base descriptor
   set, `ENTITY_MAX_INDEX`, `ENTITY_CLIENT_MARK`, `client_entity_mark`, `client_codes`) and
   `schema.lock` into `OUT_DIR`. `client_codes` reads each manifest version's optional
   `<name>/client_codes.toml` (009); an entry without `read`, or a code repeated in its family, is
   a `Manifest` error.
5. `Part::Version(name)`: load that version's group (version dir, base dir for shared imports,
   options), correlate it to the IR, producing a `Numbering`; emit `<name>.rs` and
   `<name>.report.txt` listing every warning.
6. `Part::Facade`: emit `facade.rs` with `Version` over the enabled versions; it reads only the
   manifest and loads no `.proto` file.

Each part reparses base (about 50 ms), so a version crate needs nothing from the base crate's
build but its public items.

### IR

```rust
pub(crate) struct Schema {
    pub messages: Vec<MessageIr>,         // sorted by full proto name
    pub enums: Vec<EnumIr>,
    pub by_name: HashMap<String, MessageId>,
}

pub(crate) struct MessageIr {
    pub full_name: String,                // "open_shen.proto.SceneEntityInfo"
    pub role: Role,
    pub rust_path: Vec<String>,           // ["scene_entity_info", "Motion"] for nested types
    pub fields: Vec<FieldIr>,
    pub oneofs: Vec<OneofIr>,
    pub command_id: Option<u16>,
    pub standalone: bool,
}

pub(crate) struct FieldIr {
    pub proto_name: String,
    pub rust_name: String,
    pub number: u32,                      // base number
    pub ty: FieldType,
    pub label: Label,
    pub oneof: Option<usize>,
    pub alts: Vec<String>,
    pub payload: Option<PayloadIr>,
    pub entity_id: bool,
    pub boxed: bool,
}

pub(crate) enum FieldType {
    Scalar(Scalar),
    Enum(EnumId),
    Message(MessageId),
    Map { key: Scalar, value: Box<FieldType> },
    Placeholder,                          // UnknownMessage / UnknownType: field not emitted
}

pub(crate) enum Label { Implicit, Optional, Repeated }

pub(crate) struct Numbering {
    pub name: String,                     // "base" or "v72"
    pub messages: HashMap<MessageId, MessageNumbers>,
    pub cmd_ids: BTreeMap<MessageId, u16>,
    pub entity_id_shift: Option<u32>,     // None for base
}

pub(crate) struct MessageNumbers {
    pub fields: Vec<Option<WireField>>,   // parallel to MessageIr::fields; None = absent
}

pub(crate) struct WireField {
    pub number: u32,
    pub mask: Option<Vec<MaskStep>>,
}
```

### Stable command ids

Every base command carries a hand-maintained id, `(open_shen.command) = N`, so a gate and a game
server built from different protocol revisions agree on what each `MessageKind` means and a region
can upgrade one server at a time (human: "Stable cross-build numbering").

- `N` is in `1..=65535` (`CommandIdRange`) and unique in base (`DuplicateCommandId`).
- `MessageKind`'s discriminant is `N`, so `MessageKind::to_u16` and `from_u16` mean the same thing
  in every build. `from_u16` of an id this build lacks is `None`; the caller treats it as a command
  from a newer build.
- An id is never reused. The base schema lock (below) keeps a removed command's id as a reserved
  line, and blessing a lock that gives a reserved id to another command fails.
- New commands take the next id after the highest one in the lock, retired ids included.

Base field numbers are already structural and fixed (008), and the same lock pins them, so the
base numbering a tunnel or `GamePayload` carries is the same in every build that knows the field.

### Correlation (one version)

1. Index version messages by marker-stripped name (`_AkaFesDetailInfo` is `AkaFesDetailInfo`), top
   level and nested separately per parent. Two version types stripping to one name in the same
   scope are an error (`NameCollision`); Starlight broke the tie by field overlap, here the schema
   is fixed instead (agent).
2. Pair each base message with the version message of the same stripped name in the paired parent
   scope. Unpaired base messages are absent in this version.
3. A version message that redefines a `Shared` message's name is an error (`SharedRedefined`):
   the type must move from shared to base if its numbering ever differs (009_PROTO_V72 checks).
4. For each base field, skipping placeholders: take the version field with the same stripped
   name, else the first stripped `alts` name that exists. Stripped field names must be unique in
   the version message (`NameCollision`).
5. Shape check on each pair (`FieldShapeMismatch` on failure): same scalar kind; same
   repeatedness; both maps or neither, with equal key kind and value shape; for enum and message
   types, equal stripped simple referent names. Not compared (agent, as Starlight): proto3
   `optional` versus implicit presence, oneof membership and enum value tables. The base decides
   presence and oneof semantics; enum values go on the wire as base numbers.
6. A paired message field whose base referent is a `Base` message must find that referent paired
   in this version (`ReferencedMessageMissing`); shared referents use the shared codec.
7. Two base fields landing on one version number is an error (`DuplicateWireNumber`).
8. `cmd_id` on a version message: its base counterpart must be a `command` (`CmdIdOnNonCommand`);
   ids are unique within the version (`DuplicateCmdId`). A version command with no base
   counterpart is a warning (`VersionOnlyCommand`).
9. `mask`: parsed by `mask.rs`; allowed only on a paired singular integer field (`MaskOnUnsupported`
   otherwise) and only in version files (`MaskOutsideVersion`).

`correlate.rs` works on a small view (names, numbers, shapes, options) that is built from the IR at
build time and from a base descriptor set at runtime, so the runtime loader pairs by exactly these
rules. 006's descriptors carry what the view needs beyond names and shapes: `MessageDescriptor::
command` (the stable command id), `MessageDescriptor::shared` (`Role::Shared`, so the reflective
codec passes its unknown fields raw as the shared codec does) and `FieldDescriptor::alts`. Shared
messages are the ones the base crate's `SHARED_FILES` define (agent).

Missing things are not errors (warnings, counted in the summary):

| Situation | Build | Runtime |
|---|---|---|
| Base field absent in version | `FieldMissing` warning | Not written; decodes as default |
| Version field with no base counterpart | counted | Lands in `unknown_fields` |
| Command absent or without cmd id | `CommandMissing` warning | `ProtoError::NotInVersion` on encode |
| Unknown cmd id from the client | none | `ProtoError::UnknownCmdId` on decode |
| Payload message absent in version | `PayloadTypeMissing` | `Raw` on decode; empty bytes on encode |

Starlight writes a missing command as cmd id 0 with an empty body; here it is a typed error the gate
logs (agent).

### Mask grammar

`expr := 'value' | '(' expr ')' | expr op INTEGER`, `op := '+' | '-' | '^'`, left-deep only, with an
optional leading `-` on the integer. `(value - 7) ^ 555` gives `[Sub(7), Xor(555)]`. A right operand
that is an expression, a second `value`, or any other token is `MaskGrammar`. Since every
left-deep chain of these operators is invertible, Starlight's separate non-invertible diagnostic is
not needed (agent).

### Entity id fields

A base field marked `(open_shen.entity_id) = true` holds the neutral id (006) in its struct and in
the base codec. Each version codec converts it with that version's `entity_id_shift` from the
manifest, with exactly the arithmetic of 003's `EntityId::to_wire` and `from_wire`: neutral
`category << 27 | index` to `category << shift | index` on encode, before the mask, and back on
decode, after unmasking. A wire id `from_wire` refuses fails the whole message's decode with
`DecodeError::InvalidEntityId`. The base marks the fields (008); a version file never carries the
option (`OptionOutsideRole`).

- Allowed on singular, optional and repeated `uint32` fields, and on a map field whose key is
  `uint32`, where it marks the key (`EntityIdOnUnsupported` otherwise).
- Payload messages are typed, so ids inside every mapped invoke payload convert too; `Raw`
  payloads stay in their sender's layout and are only delivered to the same version (below).
- The encoder stays infallible. An id `to_wire` refuses (its index or category does not fit the
  receiver's layout) is never truncated, since that would name another entity: it is left out, as
  a `Raw` entry for another version is (a repeated field skips it, a map skips the entry, a
  singular field is written as absent), `len_` skips the same, and the version crate counts it in
  `encode_drops`. Server indexes stay at or below `ENTITY_MAX_INDEX`, so a count there is an
  allocation bug or a client-allocated id forwarded to a narrower version; the gate logs it (027).
  A remapped message counts the same through the `EncodeDrops` that `encode_dynamic` returns.
- A version whose shift equals `NEUTRAL_SHIFT` gets no conversion code: every wire value is
  already a valid neutral id and every neutral id fits.

Manifest layout keys, per `[[version]]` (008):

- `entity_id_shift` in `1..=NEUTRAL_SHIFT`.
- `entity_index_bits` in `1..=entity_id_shift`: the index width that layout leaves the server.
- `client_entity_mark`: an any-bit mask over the index field the client sets non-zero on ids it
  allocates itself (its peer; 7.2's is 0x7E00000), below `1 << entity_index_bits`; 0 while the
  mark is not recovered. The index passes through the conversion as it is, so a neutral id
  carries its sender's peer: every non-zero mark in the manifest must be equal (`Manifest` error
  otherwise), and a version with a different mark needs the conversion extended before it is
  added, as 003 says of the peer layout.

The base part generates two constants and a lookup from every manifest version, enabled or not, so
a game server built without version features allocates ids every gate's versions can carry and
judges each sender's ids by its own version:

- `ENTITY_MAX_INDEX`: the smallest `(1 << entity_index_bits) - 1`, lowered below the lowest set bit
  of a non-zero `ENTITY_CLIENT_MARK`, so a server id never looks client-allocated.
- `ENTITY_CLIENT_MARK`: the common non-zero `client_entity_mark`, else 0. An id whose index sets
  any of its bits is client-allocated (003's `is_client_allocated`). It is the fallback for a
  sender whose version is unknown (no name from the gate, or one the manifest lacks).
- `client_entity_mark(version)`: one manifest version's mark by name ("v72"), `None` for a name the
  manifest lacks. The gate carries the session's version name to the game (013), so 048 judges a
  sender's client ids by its own version's mark; a zero-mark version marks nothing until its
  allocator is recovered.

### Naming

- Marker: a leading `_` is stripped from message, enum and field names before anything else.
- Types keep the stripped proto spelling (`GCGDuelChallenge` stays as is) so Rust and proto grep
  the same (agent). The generated root module allows `clippy::upper_case_acronyms` and
  `non_camel_case_types` with a one-line comment naming why.
- Nested types live in a module named by the parent's `heck` snake case:
  `scene_entity_info::Motion`.
- Fields use `heck` snake case (`performID` is `perform_id`). Rust keywords become raw identifiers
  (`r#type`); `self`, `super`, `crate` and `Self` get a trailing `_`. Two fields or two modules
  that collide after conversion, or a field named `unknown_fields`, are `NameCollision` errors.
- Enum constants drop the enum's shouty prefix (`ENTER_TYPE_ENTER_SELF` in `EnterType` is
  `EnterType::ENTER_SELF`) unless that leaves an empty name or a leading digit. An open enum's
  `name()` returns that Rust constant name, prefix stripped: `Retcode::SUCC.name() == Some("SUCC")`
  (003's retcode pin test relies on it).
- Codec functions: `encode_`, `len_`, `merge_`, `fresh_` plus the snake case path joined by `__`
  (`encode_scene_entity_info__motion`).
- Generated code names std types by absolute path (`::core::option::Option`), so a proto message
  called `Option` or `Vec` cannot shadow them.

### Emitted shapes

```rust
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneEntityInfo {
    pub entity_type: ProtEntityType,                                   // enum: open newtype
    pub entity_id: u32,                                                // neutral layout
    pub motion_info: ::core::option::Option<MotionInfo>,               // singular message
    pub prop_list: ::std::vec::Vec<PropPair>,
    pub fight_prop_map: ::std::collections::BTreeMap<u32, f32>,        // deterministic order
    pub entity: ::core::option::Option<scene_entity_info::Entity>,     // oneof
    pub unknown_fields: ::open_shen_protobuf::UnknownFields,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnterType(pub i32);

impl EnterType {
    pub const ENTER_NONE: Self = Self(0);
    pub const ENTER_SELF: Self = Self(1);
    pub const fn name(self) -> ::core::option::Option<&'static str>;
}
```

- Proto3 `optional` is `Option<T>`; a singular message is `Option<T>`, boxed only when `boxing.rs`
  finds it inside its own strongly connected component of singular, oneof and payload edges (agent).
- Maps are `BTreeMap` so encoding is deterministic and golden tests are stable (agent).
- Enums are open newtypes, so values the base does not list survive a decode and re-encode
  (agent). `Debug` prints the name when known, the number otherwise.
- Oneofs are an `Option` of an enum in the message module, one variant per member field.

### Embedded payloads

`CombatInvokeEntry.combat_data` and `AbilityInvokeEntry.ability_data` are `bytes` holding another
message whose type is chosen by a sibling enum (`argument_type`), and those inner messages are
numbered per version. The gate must re-encode them per receiver, so the compiler makes them typed
(agent):

```proto
message CombatInvokeEntry {
  bytes combat_data = 1 [(open_shen.payload_by) = "argument_type"];
  CombatTypeArgument argument_type = 2;
}
enum CombatTypeArgument {
  COMBAT_TYPE_ARGUMENT_NONE = 0;
  COMBAT_TYPE_ARGUMENT_EVT_BEING_HIT = 1 [(open_shen.payload) = "EvtBeingHitInfo"];
}
```

```rust
pub struct CombatInvokeEntry {
    pub combat_data: combat_invoke_entry::CombatData, // argument_type is folded in
    pub unknown_fields: ::open_shen_protobuf::UnknownFields,
}

pub mod combat_invoke_entry {
    pub enum CombatData {
        /// `bytes` are in version `origin` (`v72` is 72); 0 is base, which no client reads.
        Raw { argument: super::CombatTypeArgument, origin: u16, bytes: ::std::vec::Vec<u8> },
        EvtBeingHit(super::EvtBeingHitInfo),
    }
    impl CombatData {
        pub fn argument(&self) -> super::CombatTypeArgument;
        /// False for a non-empty `Raw` from another version.
        pub fn deliverable_to(&self, origin: u16) -> bool;
    }
}
```

- The selector field leaves the struct; the variant decides it, so the two cannot disagree. The
  default is `Raw` with argument 0, origin 0 and no bytes. Variants are the enum constants in
  camel case (`EVT_BEING_HIT` is `EvtBeingHit`), one per mapped number.
- Encode writes the selector and the payload in field order like any other field (human), with
  the proto3 default rule: the selector when the argument is non-zero, the payload when its bytes
  are non-empty, so an empty default payload writes nothing (human). The bytes are the raw bytes,
  or the inner encode under the target numbering; a typed variant whose message the target
  version lacks writes none. A packet decoded from v70 and encoded for v72 is therefore
  re-numbered without any gate code.
- Decode keeps the payload's nested reader and the selector (they may arrive in either order),
  then decodes the inner message with the same numbering's `merge_` function at that reader's
  depth. An argument with no `payload` mapping, or whose message the version lacks, stays `Raw`,
  tagged with the decoding version's origin; an empty `Raw` gets origin 0, since it carries no
  numbering. A malformed inner payload fails the whole decode (agent). A version that keeps the
  selector but not the payload field decodes the selector as an empty payload of that argument,
  typed when mapped, as if the bytes were absent.
- A later chunk of the same message that carries the selector without the payload, with the
  argument the payload already has, keeps the payload, as proto3 keeps a `bytes` field a chunk
  leaves out. The same chunk with another argument starts an empty payload of that argument,
  typed when mapped (human, Open questions 3).
- `Raw` bytes keep the sender's numbering, so they are delivered only to receivers on the same
  version (human: "Drop for other-version receivers"). A version codec leaves out every entry
  that is not `deliverable_to` its own origin: a repeated field skips the entry, a map skips the
  entry, a singular, oneof or payload field is written as absent (a typed payload whose message
  is not deliverable writes no bytes, its selector stays), `len_` skips the same entries, and
  each one left out is counted in `encode_drops`, also inside a typed payload whose inner encode
  then writes nothing. Same-version receivers still get the raw bytes unchanged; an empty `Raw`
  is deliverable everywhere. A non-empty `Raw` with origin 0 is in base numbering, which no
  client reads, so every version leaves it out and counts it; raw bytes the server writes for a
  client carry that client's version tag as their origin.
- `Packet::encode_base` and `decode_base` keep `origin`, so a `Raw` entry still names the version
  it was decoded under after the tunnel: the base codec writes it as varint field
  `MAX_FIELD_NUMBER` of the payload-bearing message, last, only for a non-empty `Raw` with a
  non-zero origin. `decode_base` keeps a payload read with an origin as `Raw`, since its bytes are
  in that version's numbering and a typed variant has no origin to keep. An origin above
  `u16::MAX` fails the decode with `DecodeError::InvalidOrigin` (006). Version codecs never write
  it and ignore it on decode.
- `to_dynamic` puts a `Value::Payload` in the payload's slot and leaves the selector's slot `None`
  (006). A version's descriptor set lists only the mappings whose message that version has.
- `payload_by` must name a singular enum sibling, every `payload` must name a Base or Shared
  message, two constants of one number (`allow_alias`) cannot both name one, and a version that
  keeps the payload field must keep its selector (`PayloadInvalid`). A variant named `Raw`, or two
  constants with one camel name, is `NameCollision`.
- The compiler still refuses with `PayloadInvalid` a payload field that is not an implicit
  `bytes` outside a oneof, a selector that is not an implicit enum outside a oneof, a second
  `payload_by` in one message, and a `payload_by` on a `command` or `standalone` message: the
  human asked for them to be supported, and each still needs a decision Open questions 2 lists.
- The gate counts the `Raw` entries it forwards per argument, which is the list of mappings the
  base schema still lacks (008), and reads the drops per receiver version from
  `Version::encode_drops` (027).

### Codec emission per numbering

For every message reachable in a numbering, `emit/codec.rs` writes:

```rust
pub(crate) fn len_ping_req(m: &PingReq) -> usize;
pub(crate) fn encode_ping_req(m: &PingReq, out: &mut ::std::vec::Vec<u8>);
pub(crate) fn merge_ping_req(m: &mut PingReq, r: &mut Reader<'_>) -> Result<(), DecodeError>;
pub(crate) fn fresh_ping_req() -> PingReq; // only for messages with masked fields
```

- Fields are written in base field order with precomputed tag bytes; implicit-presence scalars are
  skipped at their default; `Option`s are written when `Some`; an active oneof member is written
  even at its default; repeated numerics are written packed; map entries write key 1 and value 2.
- `len_` mirrors `encode_` exactly; a nested message's length is computed by its `len_` before its
  body is written, as prost does. Two passes over nested data, no buffer shifting (agent).
- Masked fields follow 006: always written as `mask.encode(real)`; `fresh_` sets them to
  `mask.decode(0)` before `merge_` runs, so an absent field reads as the client would read it.
- Entity id fields are shifted as above; the presence check runs on the neutral value, and an id
  that does not fit is left out before it.
- `Shared` and `Internal` codecs write `unknown_fields` back. A version codec tags the unknown
  fields of a `Base` message with `crate::ORIGIN` after `merge_` and writes back only those of its
  own origin; the base codec writes a version's fields in `CARRIER_FIELD` and reads them back
  (006), so a client's unknown fields reach receivers on its own version only.
- A version codec referencing a shared type calls the shared codec in the base crate; there is
  one per shared type. Those functions are `#[doc(hidden)] pub` in a `__codec` module so version
  crates can reach them.
- Every version codec function first checks its message's remap gate (below) and, when set, hands
  the message to the reflective path; the encoder adds the drops `encode_dynamic` returns to the
  version's totals.

### Reflective slow path

The compiled codecs stay the only write path until an operator acts (001: "No reflection on the
write path"). Live field-number remapping and runtime `.proto` loading are built in, as in
Starlight (human: "Build them in"), on 006's descriptor engine.

What `emit/dynamic.rs` writes:

- In the base part: the base `DescriptorSet` as a `static` (names, kinds, base numbers, entity id
  flags, payload tables), and per message `to_dynamic`/`from_dynamic` inside its `Message` impl.
  These two are the only per-message code the reflective path needs; they convert by field index,
  so one pair serves every numbering. `Packet::to_json` dispatches to the inner message.
- In each version part: that version's `DescriptorSet`, parallel to base (number 0 for absent
  fields, the version's masks), a `static GATES: [AtomicBool; N]` and a
  `static REMAP: RemapState`, and the entry points below.

Live remap: the operator names a version, a base message and field, and a wire number. The
version crate clones its current set, changes the numbers, checks the result has no duplicate
number in any message it touched, and publishes it with the changed message indexes. From then on
those messages encode by `to_dynamic` plus `encode_dynamic` and decode by `merge_dynamic` plus
`from_dynamic`; every other message stays compiled. `clear_remaps` restores the compiled path. A
remap changes field numbers only, as Starlight's `Remap` does; cmd ids change through a runtime
schema.

Runtime schema (feature `runtime`, `src/runtime.rs`): the operator points a version at a directory
of `.proto` files in that version's format. The loader parses them with protox and the bundled
options, correlates them onto the base descriptor set by the rules above, and produces a full
replacement set for the version plus a cmd id table. Base messages it covers take its numbers and
masks; commands it gives cmd ids become decodable and encodable even where the compiled version
lacked them; messages base lacks are appended after the base indices and decode only for the
inspector, never into a `Packet`. Correlation errors refuse the load and leave the version as it
was; warnings come back in a `LoadReport`, like a build's report file. Starlight's
`ReflectionRegistry` was a first-stop resolver in front of the compiled registries; here the loaded
set is published through the same `RemapState`, so decode consults it first and falls through to
the compiled tables for anything it does not cover.

```rust
#[cfg(feature = "runtime")]
pub fn load_version_schema(
    base: &DescriptorSet,                 // the base crate's DESCRIPTORS
    shared_files: &[(&str, &str)],        // the base crate's SHARED_FILES: import name, text
    compiled: &CompiledVersion<'_>,
    version_dir: &Path,
) -> Result<LoadOutcome, LoadError>;

pub struct CompiledVersion<'a> {         // (agent)
    pub name: &'a str,                    // "v72", the diagnostics' scope
    pub set: &'a DescriptorSet,           // the version crate's DESCRIPTORS
    pub first_packets: &'a [(u16, u16)],  // FIRST_PACKETS: (base command, compiled cmd id)
}

pub struct LoadOutcome {
    pub schema: LoadedSchema,             // 006's type, handed to the version crate
    pub report: LoadReport,
}

pub struct LoadReport {
    pub warnings: Vec<Diagnostic>,        // what the build's report file lists
    pub unpaired_fields: usize,
}

pub enum LoadError {
    Read(CompileError),                   // the directory or a file could not be read
    Refused { errors: Vec<Diagnostic> },  // parse or correlation errors
}
```

Agent decisions where the design above said nothing:

- Version files import shared base files by name (`import "define.proto"`), so the base crate
  emits `SHARED_FILES` and the loader compiles the directory beside them, as the build does. A
  version file importing a non-shared base file fails as `Parse` (the file is not there) rather
  than `ImportOutsideVersion`.
- The plan's `shift` parameter is dropped: nothing in the loaded set depends on it, since the
  version crate's `Numbering` carries `ENTITY_ID_SHIFT`.
- The loaded set starts from the compiled version set, not base: a base message the directory
  does not pair keeps its compiled numbers, so its gate stays shut and a directory holding part of
  a version only changes what it covers. Shared messages take base's numbers, which every
  version imports unchanged. Payload targets are base's, kept when the load pairs them or the
  compiled set already listed them.
- A directory with no `.proto` files is refused (`Manifest`). A first packet is refused only when
  it would answer no cmd id once installed: the loaded table gives it none and gives its compiled
  id to another message. One the directory omits or strips of its id keeps the compiled id, so a
  partial directory loads. `CompiledVersion` carries each first packet's base command number and
  compiled cmd id; the facade fills it from the version crate's `FIRST_PACKETS`.
- Appended messages carry no masks, entity id marks or payloads, and only the version enums they
  use are appended; a field whose type is outside the version and shared files is left out.
  A version-only command's cmd id is kept in `cmd_ids` at its appended index, where `kind` finds
  no `MessageKind`, so its decode is `UnknownCmdId`.
- In the version crate, `kind`, `cmd_id`, `decode` and `encode` consult the installed schema's
  `cmd_ids` first (a linear scan) and fall through to the compiled tables, except for a compiled
  pair the loaded table broke: a compiled id it gives another kind, or a kind it gives another id,
  answers `None`, `UnknownCmdId` or `NotInVersion`. A remap-only schema has no `cmd_ids`, so it
  falls through everywhere. A command the compiled
  version lacks is read under the loaded numbering with `merge_dynamic`, re-encoded in base
  numbering and read with `Packet::decode_base` (and the reverse on encode), so base needs no
  per-command dynamic conversion; its version-only unknown fields cross base in the carrier.
  `install_schema` opens the reflective gate of every message whose descriptor differs from the
  compiled one.

The `runtime` feature reuses protox (human ruling), so it pulls protox, and with it prost, into
the binary that enables it; no generated code uses prost. It is off by default, and the only
path to it is the gate's own `runtime-schema` feature, also off by default (026), which enables
`open-shen-proto/runtime-schema` (008) and through it this feature. A default gate links no
prost.

### Generated files and the host contract

Three crate kinds host generated code, each including one file at its root:

```rust
include!(concat!(env!("OUT_DIR"), "/base.rs"));    // the base crate
include!(concat!(env!("OUT_DIR"), "/v72.rs"));     // a version crate
include!(concat!(env!("OUT_DIR"), "/facade.rs"));  // the facade
```

The manifest's `crate_prefix` names them (`open_shen_proto` gives `open_shen_proto_base`,
`open_shen_proto_v72` and `open_shen_proto`), so generated code reaches the base crate by absolute
path. Hosts depend on `open-shen-protobuf` and `thiserror`; a version crate and the facade also on
the base crate, and the facade on each version crate behind the feature of the same name.

The base crate emits:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u16)]
pub enum MessageKind { GetPlayerTokenReq = 117, PingReq = 2401 /* stable ids, sorted by name */ }

impl MessageKind {
    pub const ALL: &'static [MessageKind];
    pub const fn name(self) -> &'static str;
    pub const fn to_u16(self) -> u16;
    pub fn from_u16(value: u16) -> ::core::option::Option<MessageKind>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Packet { GetPlayerTokenReq(Box<game::GetPlayerTokenReq>), PingReq(Box<game::PingReq>) }

impl Packet {
    pub fn kind(&self) -> MessageKind;
    pub fn encode_base(&self, out: &mut Vec<u8>);
    pub fn decode_base(kind: MessageKind, body: &[u8]) -> Result<Packet, DecodeError>;
    /// Field numbers in the inner message's top-level `unknown_fields`, wire order, deduplicated.
    pub fn unknown_field_numbers(&self) -> Vec<u32>;
    pub fn to_json(&self) -> String;
}

pub trait Command: Message + Into<Packet> + TryFrom<Packet, Error = Packet> {
    const KIND: MessageKind;
}

// One per command, for handler dispatch (020): unboxes the matching variant, else the packet back.
impl ::core::convert::TryFrom<Packet> for game::PingReq {
    type Error = Packet;
    fn try_from(packet: Packet) -> Result<Self, Packet>;
}

/// Every message marked `standalone`, by reference, for per-version encoding outside a packet.
pub enum StandaloneRef<'a> {
    QueryCurrRegionHttpRsp(&'a game::QueryCurrRegionHttpRsp),
}

/// Largest index every manifest version can carry, below the client mark (039 allocates to it).
pub const ENTITY_MAX_INDEX: u32;
/// Index bits of which a client sets at least one on ids it allocates; 0 marks nothing (048).
pub const ENTITY_CLIENT_MARK: u32;
/// `client_entity_mark` of one manifest version by name, enabled or not; `None` if not listed.
pub fn client_entity_mark(version: &str) -> Option<u32>;

/// 006's type: `raw_entries` and `entity_ids` a version's encoders left out.
pub use ::open_shen_protobuf::reflect::EncodeDrops;

/// A recovered client enum code; `family` is "activity_type", "activity_cond_type", "gacha_type".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientCode { pub family: &'static str, pub name: &'static str, pub code: u32 }

/// Codes of one manifest version by name ("v72"), enabled or not; empty for an unknown name.
pub fn client_codes(version: &str) -> &'static [ClientCode];

/// This build's base schema lock, for the lock test.
pub const SCHEMA_LOCK: &str;

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("{version} has no command with cmd id {}", cmd_id.0)]
    UnknownCmdId { version: &'static str, cmd_id: CmdId },
    #[error("{message} does not exist in {version}")]
    NotInVersion { version: &'static str, message: &'static str },
    #[error("decoding {kind:?}: {source}")]
    Decode { kind: MessageKind, source: DecodeError },
}
```

A version crate emits (names fixed, so the facade can call them):

```rust
pub const NAME: &str = "v72";
pub const CLIENT: &str = "7.2";
pub const ORIGIN: u16 = 72;
pub const ENTITY_ID_SHIFT: u32 = 27;
pub const ENTITY_INDEX_BITS: u32 = 27;
pub const CLIENT_ENTITY_MARK: u32;
pub const FIRST_PACKETS: &[(MessageKind, CmdId)];
pub fn kind(cmd_id: CmdId) -> Option<MessageKind>;
pub fn cmd_id(kind: MessageKind) -> Option<CmdId>;
pub fn decode(cmd_id: CmdId, body: &[u8]) -> Result<Packet, ProtoError>;
pub fn encode(packet: &Packet, out: &mut Vec<u8>) -> Result<CmdId, ProtoError>;
pub fn encode_standalone(message: StandaloneRef<'_>, out: &mut Vec<u8>) -> Result<(), ProtoError>;
/// Totals since start; relaxed atomics bumped by the encoders.
pub fn encode_drops() -> EncodeDrops;
pub fn remap(entries: &[FieldRemap<'_>]) -> Result<(), RemapError>;
pub fn clear_remaps();
pub fn install_schema(schema: LoadedSchema);
```

`FieldRemap`, `RemapError` and `LoadedSchema` are 006's types, so a version crate never depends on
this one at runtime. `install_schema` takes the `schema` of a `load_version_schema` outcome;
`clear_remaps` also removes an installed schema.

The facade emits:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Version { V72 /* one variant per enabled version */ }

impl Version {
    pub const ALL: &'static [Version];
    pub const fn name(self) -> &'static str;
    pub const fn origin(self) -> u16;
    pub fn from_name(name: &str) -> Option<Version>;
    pub fn from_client_version(client_version: &str) -> Option<Version>;
    pub fn first_packet_candidates(cmd_id: CmdId) -> Vec<Version>;
    pub fn kind(self, cmd_id: CmdId) -> Option<MessageKind>;
    pub fn cmd_id(self, kind: MessageKind) -> Option<CmdId>;
    pub fn decode(self, cmd_id: CmdId, body: &[u8]) -> Result<Packet, ProtoError>;
    pub fn encode(self, packet: &Packet, out: &mut Vec<u8>) -> Result<CmdId, ProtoError>;
    pub fn encode_standalone(self, message: StandaloneRef<'_>, out: &mut Vec<u8>)
        -> Result<(), ProtoError>;
    pub fn encode_drops(self) -> EncodeDrops;
    pub fn remap(self, entries: &[FieldRemap<'_>]) -> Result<(), RemapError>;
    pub fn clear_remaps(self);
    #[cfg(feature = "runtime-schema")]
    pub fn load_schema(self, dir: &Path) -> Result<LoadReport, LoadError>;
}
```

- `MessageKind` discriminants are the stable command ids, valid between any two builds.
- `encode_standalone` is the per-version encoder for a base message that is not a command: dispatch
  encodes `QueryCurrRegionHttpRsp`, `RegionInfo` inside it, with the client's version (025).
- `from_client_version` takes the dispatch `version` parameter (for example `OSRELWin7.2.0`),
  reads the first `major.minor` after the leading letters, and matches the manifest `client` value.
- `first_packet_candidates` keeps each enabled version whose live `kind(cmd_id)` is one of its
  `FIRST_PACKETS` kinds, so a loaded schema that moves a first packet moves its detection too
  (agent; it was a `OnceLock` table of compiled cmd ids).
- With no version enabled, `Version` is an empty enum and every method compiles to `match self {}`
  or an empty table, so `open-shen-game` builds against base only.

### Internal builds

`InternalBuild` loads the directory's files with the options resolver, requires one proto package
per build (`open_shen.<crate>`), rejects `command`, `cmd_id`, `standalone`, `mask`, `entity_id` and
`payload` options, and writes `<package>.rs` (for example `open_shen.transport.rs`) holding
structs, enums, `Message` impls, the package's descriptor set and `SCHEMA_LOCK`.

The one cross-crate import is the common package `open_shen.common` (010_INTERNAL_MESSAGES): when
the build script sees `DEP_OPEN_SHEN_COMMON_PROTO_DIR` (set by cargo because the crate depends on
`open-shen-common`, whose manifest says `links = "open_shen_common"`), the resolver serves
`open_shen/common.proto` from that directory, and references to its messages are emitted as
`::open_shen_common::proto::<Name>`, encoded and decoded through their `Message` impls. Any other
import of a file outside the crate's own `proto/` is `ImportOutsideCrate`.

### Schema lock files

Every package's numbering is pinned by a checked-in lock file, compared by a test (human:
"Checked-in lock file + test"). The compiler renders the lock text of what it built; each crate
with schemas has one test that hands it, with the checked-in path, to `lock::check`.

```
# open_shen.transport; regenerate with OPEN_SHEN_BLESS_LOCK=1 cargo test
message GamePayload
  field 1 kind uint32 implicit
  field 2 body bytes implicit
  reserved 3
enum ReplyStatus
  value 0 REPLY_STATUS_NONE
```

- Lines are sorted by message, then number, so a diff reads like the schema. The base lock also
  lists `command <id> <Message>` lines and keeps `reserved` lines for removed commands.
- `compare(old, new)` matches by message name and number and reports each violation of 010's
  evolution rules: a number that vanished without a `reserved` line, a reserved number in use
  again, a changed type or label, a field moved into or out of a oneof, a removed enum value, a
  reused command id. A field name change is allowed (renames are).
- A message or enum that vanished while another with identical lines appeared is a rename; its
  referents' type names follow it.
- `check` fails when the files differ; with `OPEN_SHEN_BLESS_LOCK=1` it rewrites the file instead,
  as long as `compare` finds nothing, turning every removed field and command into a `reserved`
  line. So an additive change updates the lock in the same commit, and a breaking one cannot be
  blessed.
- A number reserved for a field that never carried data can be freed (human: "accept; add a
  sanctioned unreserve command to the schema compiler"):
  `OPEN_SHEN_UNRESERVE_LOCK=<package>.<Message>.<number> OPEN_SHEN_BLESS_LOCK=1 cargo test -p
  <crate>` makes `check` drop that number from the message's `reserved` lines in the checked-in
  lock before comparing, splitting every range that holds it (bless can leave overlapping ranges),
  so the schema may give it to a new field. `-p <crate>` is required: several crates can share a
  package (`open_shen.proto` and `open_shen.common` each have a fixture lock beside the real one),
  so a workspace-wide run fails in the sibling lock or frees the number in both. A target in
  another package leaves the lock alone; a message the lock lacks, a number it does not reserve
  or a malformed target fails the check. A number a removed field wrote is never
  freed: saved data still carries it under the old type. Retired command ids stay retired.
- Version numberings are not locked: they follow the client.

### Diagnostics

```rust
pub struct Diagnostic {
    pub severity: Severity,
    pub kind: DiagnosticKind,
    pub scope: Scope,          // Base, Version(String), Internal
    pub location: String,      // "file:line:col" from protox, or "Message.field"
    pub message: String,
}
pub enum Severity { Error, Warning }
pub enum DiagnosticKind {
    Parse, Manifest, ImportOutsideVersion, ImportOutsideCrate, NameCollision, SharedRedefined,
    FieldShapeMismatch, ReferencedMessageMissing, DuplicateWireNumber, CmdIdOnNonCommand,
    DuplicateCmdId, DuplicateCommandId, CommandIdRange, MaskGrammar, MaskOnUnsupported,
    MaskOutsideVersion, EntityIdOnUnsupported, PayloadInvalid, OptionOutsideRole, OptionSpelling,
    FieldMissing, CommandMissing, VersionOnlyCommand, PayloadTypeMissing,
}
```

Errors are printed one per line. Warnings are summarised as one `cargo::warning=` per version
("v72: 412 base fields, 37 commands missing; see .../v72.report.txt"), since a version legitimately
lacks hundreds of fields and per-field warnings would bury real ones (agent).

### Compile time

- Each client version's codecs are their own crate inside the protocol repository (human: "Split
  now"), so versions build in parallel and a change to one version's files rebuilds only that
  crate and the facade. `open-shen-game` depends on the facade without version features and
  builds the base crate only.
- Output is written with `std::fmt::Write`, no `syn`, `quote` or `prettyplease`: about 11 000 base
  fields at roughly ten lines per field per codec is over 200 000 lines for base plus one version,
  and formatting that on every build buys nothing for an `include!` (agent).
- No generics or trait objects in codecs; every call is a direct call to a named function, the
  remap gate helpers below excepted.
- No closure per field or per command: `to_dynamic` builds lists and maps with loops and optional
  values with a `match`, and version `decode` matches each `merge_` result instead of `map_err`.
  Each closure is its own body and generic instance, and they added up to seconds. Exceptions left
  as they are: payload codecs still emit closures for each payload field (the origin's `map_err`,
  the argument check's `is_some_and`), and `merge_` still passes a closure to `get_or_insert_with`
  for each boxed message field.
- A version's remap gates are three generic helpers per crate (`remap_len`, `remap_encode`,
  `remap_merge`), so each `len_`, `encode_` and `merge_` opens with one call, not the inline path.
- A descriptor field with no oneof, mask, entity id or payload is built by a generated `const fn`,
  which the static's const evaluation handles faster than the full struct literal.
- Budget (agent): a clean debug build of the base crate plus `open-shen-proto-v72` under 60 s on
  the development machine; a task measures it and records the figure. The human chose "Optimise
  codegen now" over raising the budget. With `cargo build -j8` the trimmed compiler took 48.2 s to
  50.8 s and the previous one 54.6 s to 55.0 s in the same session, both under 60 s: the trim saved
  about 5 to 6 s (about 10%). Outside LLVM, base went from 239.9 to 224.2 billion instructions and
  the v72 frontend from 81.4 to 55.6 billion.

## Persistence

None. The lock files are checked-in build inputs, not saved state.

## Events and intents

None.

## Packets

No handler. The compiler gives `CombatInvokeEntry` and `AbilityInvokeEntry` typed payloads; the
mapping tables live in the base schema (008_PROTO_REPO) and are consumed by 043_WORLD_COMBAT_DAMAGE
and 044_WORLD_ABILITY_RUNTIME.

## Data

None.

## Tests

Compiler unit tests run on inline schemas through the in-memory resolver:

- `mask_expression_parses_into_left_to_right_steps`
- `mask_with_a_negative_operand_parses`
- `right_nested_mask_expression_is_rejected`
- `mask_with_a_foreign_token_is_rejected`
- `leading_underscore_marker_is_stripped_for_correlation`
- `two_version_types_stripping_to_one_name_are_an_error`
- `version_field_matches_a_base_field_through_alts`
- `field_with_a_different_scalar_type_in_the_version_is_an_error`
- `field_with_a_different_label_in_the_version_is_an_error`
- `message_field_with_a_different_referent_name_is_an_error`
- `paired_field_whose_referent_has_no_counterpart_is_an_error`
- `base_field_missing_in_a_version_is_a_warning`
- `cmd_id_on_a_non_command_base_message_is_an_error`
- `duplicate_cmd_id_within_a_version_is_an_error`
- `duplicate_command_id_in_base_is_an_error`
- `command_id_above_65535_is_an_error`
- `mask_on_a_repeated_or_non_integer_field_is_an_error`
- `mask_in_a_base_or_shared_file_is_an_error`
- `entity_id_on_a_non_uint32_field_is_an_error`
- `entity_id_on_a_map_with_a_uint32_key_marks_the_key`
- `entity_id_in_a_version_file_is_an_error`
- `entity_id_shift_above_the_neutral_shift_is_a_manifest_error`
- `version_without_an_entity_layout_key_is_a_manifest_error`
- `index_bits_wider_than_the_shift_are_a_manifest_error`
- `two_different_non_zero_client_marks_are_a_manifest_error`
- `entity_max_index_is_the_smallest_index_range_in_the_manifest`
- `entity_max_index_stays_below_the_client_mark`
- `client_code_without_a_read_note_is_a_manifest_error`
- `client_code_repeated_in_its_family_is_a_manifest_error`
- `shared_message_redefined_in_a_version_is_an_error`
- `version_file_importing_a_non_shared_base_file_is_an_error`
- `internal_file_importing_outside_its_crate_is_an_error`
- `common_package_import_resolves_to_the_common_crate_path`
- `self_recursive_singular_fields_are_boxed_and_repeated_ones_are_not`
- `rust_keywords_become_raw_identifiers`
- `fields_colliding_after_snake_case_are_an_error`
- `enum_prefix_is_stripped_unless_it_leaves_a_leading_digit`
- `payload_naming_a_missing_message_is_an_error`
- `payload_on_two_aliases_of_one_number_is_an_error`
- `payload_by_on_a_command_or_twice_in_one_message_is_an_error`
- `payload_variants_are_the_camel_cased_constants_of_each_mapped_value`
- `version_keeping_a_payload_without_its_selector_is_an_error`
- `payload_message_absent_in_a_version_is_a_warning`
- `payload_variant_in_its_owners_component_is_boxed`
- `manifest_rejects_duplicate_version_names`
- `internal_build_reads_every_proto_file_in_its_directory_in_sorted_order`
- `lock_renders_fields_sorted_by_message_and_number`
- `lock_compare_accepts_an_added_field_and_a_renamed_field`
- `lock_compare_rejects_a_renumbered_field`
- `lock_compare_rejects_a_changed_type_or_label`
- `lock_compare_rejects_reuse_of_a_reserved_number`
- `lock_compare_rejects_reuse_of_a_retired_command_id`
- `lock_compare_treats_an_identical_renamed_message_as_a_rename`
- `unreserve_frees_a_reserved_number_for_a_new_field`
- `unreserve_splits_a_reserved_range_around_the_number`
- `unreserve_splits_every_range_holding_the_number`
- `unreserve_leaves_a_lock_of_another_package_alone`
- `unreserve_refuses_a_number_the_message_does_not_reserve`
- `unreserve_refuses_a_message_the_lock_lacks`
- `unreserve_refuses_a_target_without_a_number`

Golden tests in `crates/open-shen-protobuf-fixtures/tests/`, over a synthetic base and two
versions `v98` (entity id shift 21) and `v99` (shift 27) with shuffled numbers, each in its own
crate as the real protocol is (ported from Starlight's fixtures):

- `version_encode_uses_version_field_numbers` (`PingReq.seq` 150 at v99 number 4 is `20 96 01`)
- `base_encode_uses_base_field_numbers` (same value at base number 2 is `10 96 01`)
- `repeated_scalars_are_written_packed` (`32 03 01 02 03`)
- `unpacked_repeated_scalars_are_accepted_on_decode`
- `proto3_defaults_are_omitted`
- `proto3_optional_zero_is_written`
- `oneof_member_at_its_default_is_written`
- `oneof_last_occurrence_wins_on_decode`
- `map_entries_encode_in_key_order`
- `version_only_fields_land_in_unknown_fields`
- `unknown_fields_cross_base_back_to_the_version_that_numbered_them_only`
- `internal_message_re_emits_unknown_fields`
- `masked_field_is_written_even_when_its_real_value_is_zero`
- `absent_masked_field_decodes_to_the_inverse_of_zero`
- `entity_id_is_shifted_per_version_and_neutral_in_base` (neutral `(Avatar, 1)`, `0x0800_0001`, is
  `0x0800_0001` at v99 and `0x0020_0001` at v98, 003's golden values)
- `masked_entity_id_is_shifted_before_masking`
- `entity_ids_in_repeated_fields_and_map_keys_are_shifted`
- `entity_id_inside_a_mapped_payload_is_shifted`
- `wire_entity_id_with_a_category_above_31_fails_the_decode`
- `entity_id_too_wide_for_the_receiver_is_left_out_and_counted`
- `combat_payload_decodes_to_its_typed_variant`
- `unmapped_payload_argument_stays_raw_with_the_decoding_versions_origin`
- `raw_payload_from_another_version_is_left_out_of_the_receivers_encoding` (and counted in
  `encode_drops`)
- `raw_payload_is_kept_for_a_receiver_on_the_same_version`
- `base_numbered_raw_payload_reaches_no_version`
- `raw_payload_origin_survives_a_base_round_trip`
- `unknown_fields_inside_a_typed_payload_cross_base_back_to_their_version`
- `payload_decoded_from_one_version_re_encodes_with_the_other_versions_numbers`
- `empty_default_payload_writes_nothing`
- `payload_and_selector_are_written_in_field_order`
- `shared_payload_message_is_written_in_its_one_numbering_in_every_version`
- `entity_id_left_out_of_an_otherwise_empty_payload_is_counted_on_both_paths`
- `raw_payload_from_another_version_inside_a_typed_payload_is_left_out`
- `selector_only_chunk_keeps_the_earlier_payload`
- `version_without_the_payload_field_decodes_the_selector_as_an_empty_payload`
- `base_origin_wider_than_16_bits_fails_the_decode`
- `remapped_encoder_counts_left_out_ids_and_raw_entries`
- `shared_message_uses_one_numbering_in_every_version`
- `recursive_message_round_trips`
- `command_missing_in_a_version_returns_not_in_version`
- `unknown_cmd_id_returns_unknown_cmd_id`
- `every_kind_decodes_from_an_empty_body_in_every_version`
- `message_kind_values_are_the_declared_command_ids`
- `first_packet_candidates_lists_every_version_sharing_a_cmd_id`
- `client_version_string_selects_by_major_and_minor`
- `try_from_packet_returns_the_command_or_the_original_packet`
- `unknown_field_numbers_lists_version_only_fields`
- `open_enum_name_is_the_prefix_stripped_constant_name`
- `standalone_message_encodes_with_each_versions_numbers`
- `reflective_encode_matches_the_compiled_codec_for_every_fixture_message`
- `remapped_field_is_written_and_read_at_its_new_number`
- `remap_leaves_other_messages_on_the_compiled_path`
- `clear_remaps_restores_the_compiled_numbers`
- `remap_to_a_number_already_used_in_the_message_is_refused`
- `runtime_loader_correlates_by_the_same_rules_as_the_build` (feature `runtime-schema`)
- `runtime_loader_refuses_a_schema_with_a_correlation_error` (feature `runtime-schema`)
- `installed_schema_gives_a_missing_command_a_cmd_id` (feature `runtime-schema`)
- `runtime_loader_refuses_a_directory_with_no_proto_files` (feature `runtime-schema`)
- `runtime_loader_refuses_a_schema_that_leaves_a_first_packet_without_a_cmd_id` (feature
  `runtime-schema`)
- `installed_schema_renumbers_a_compiled_commands_field_until_cleared` (feature `runtime-schema`)
- `installed_schema_keeps_compiled_numbers_for_a_command_it_omits` (feature `runtime-schema`)
- `installed_schema_moves_a_compiled_command_to_a_new_cmd_id_until_cleared` (feature
  `runtime-schema`)
- `installed_cmd_table_hides_compiled_ids_it_moved_or_reassigned` (feature `runtime-schema`)
- `installed_schema_keeps_the_compiled_cmd_id_of_a_command_it_strips` (feature `runtime-schema`)
- `installed_partial_directory_leaves_omitted_first_packets_on_their_compiled_cmd_ids` (feature
  `runtime-schema`)
- `first_packet_candidates_follow_an_installed_cmd_table_until_cleared` (feature
  `runtime-schema`)
- `packet_to_json_names_fields_and_lists_unknown_ones`
- `fixture_schemas_match_their_lock_files`

In-game checks: none here; the generated v72 codecs are checked in 009_PROTO_V72.

## References

- Starlight: `Libraries/Starlight.Protobuf.Compiler/Generator/ProtobufCompiler.cs` (roles,
  correlation by stripped name, overlap tie-break, nested pairing).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Generator/ProtobufCompiler.Parsing.cs` (cmd id
  scan, suppressed option errors).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Generator/FieldCorrelation.cs` (shape rule).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Generator/ProtobufCompiler.Registry.cs`
  (registry switches, `KnownFirst`).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Emission/CodeEmitter.Serializer.cs`,
  `CodeEmitter.Transform.cs` (codec emission, mask parsing, alts).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Emission/CodeEmitter.Descriptor.cs`
  (per-version descriptor tables behind the remap path).
- Starlight: `Libraries/Starlight.Protobuf.Reflection/ReflectionSchema.cs`,
  `ReflectionRegistry.cs`, `DynamicMessage.cs` (runtime `.proto` loading, first-stop resolver).
- Starlight: `Tests/Starlight.Protobuf.Fixtures/` and `Tests/Starlight.Protobuf.Tests/` (fixture
  layout and golden cases, `RemapTests.cs`, `ReflectionRegistryTests.cs`).
- Starlight-Protocol: `Starlight.Protocol.Base/extra.proto` (option numbers),
  `Starlight.Protocol.V70/cmd_scene.proto` (`// CmdId:` and `[mask = ...]` usage).
- hk4e-sources: `gameserver/src/handler/fight_handler.cpp` (combat argument to message dispatch),
  `gameserver/src/ability/ability_comp.cpp` (ability argument dispatch).
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/recv/`
  `HandlerCombatInvocationsNotify.java` (payload parsing by argument type).

## Tasks

- [x] Add `protox`, `heck`, `serde`, `toml` and the new crates to `[workspace.dependencies]` in
  sorted position; create the compiler and fixture crate folders with `Cargo.toml` and
  `src/lib.rs` in one change.
- [x] `mask.rs`: tests first, then the parser.
- [x] `manifest.rs`: tests first, then serde types and validation (entity id layout keys, crate
  prefix).
- [x] `load.rs`: options and common resolver, per-group loading; test the import rules.
- [x] `ir.rs`, `names.rs`, `boxing.rs`: tests first, then implementation, including command id and
  entity id checks.
- [x] `correlate.rs` and `payload.rs`: the correlation tests first, then implementation over the
  shared view.
- [x] `emit/types.rs` and `emit/codec.rs` for the base numbering; create the fixture base crate;
  write the base golden tests and make them pass.
- [x] Add the `v98`/`v99` fixture crates, `emit/packet.rs`, `emit/version.rs` and
  `emit/facade.rs`; version golden tests, entity id tests.
- [x] Payload fixtures and tests, including the raw payload delivery rule; masked field fixtures
  and tests.
- [x] `emit/dynamic.rs`: descriptor sets, `to_dynamic`/`from_dynamic`, remap gates; the
  reflective and JSON fixture tests.
- [x] `lock.rs`: tests first, then rendering, comparison and `check`; lock files for the fixtures.
- [x] `InternalBuild` with a fixture internal proto, a fixture common import and the re-emission
  test.
- [x] `runtime.rs` behind the `runtime` feature, with its tests.
- [x] `emit_cargo` and the per-version report file; check a deliberate error fails the build.
- [x] Run against the ported Starlight-Protocol (008_PROTO_REPO) with all versions; record build
  time against the budget in this file's progress notes.
- [x] Full gate from `rust.md`.

## Open questions

Numbering is kept so the references above and in the progress notes stay valid.

2. Payload placement. The rules above say only that `payload_by` names a singular enum sibling.
   The compiler refuses the shapes the codecs do not handle: an `optional` selector (is an
   argument of 0 then written, and how does presence survive the selector leaving the struct?),
   a selector or payload in a oneof, a payload that is not implicit `bytes`, two payloads in one
   message (the base origin is one field, `MAX_FIELD_NUMBER`; which number would the second
   take?), and a payload on a `command` or `standalone` message (a top-level message has no
   enclosing field to leave out under the delivery rule: drop only the payload, or refuse the
   packet?). Recommended: keep refusing them until a real schema needs one, since
   `CombatInvokeEntry` and `AbilityInvokeEntry` fit. Answered (human, 11-28-2026): "Support them
   now", no note. Not built yet, since each shape needs a decision the answer did not make: an
   `optional` selector (is argument 0 written, where does presence live once the selector
   leaves the struct), a selector or payload in a oneof (which side of the oneof holds the
   folded variant), a payload other than implicit `bytes` (which types, and the presence of an
   `optional bytes`), a second payload (which number carries its origin, `MAX_FIELD_NUMBER - 1`
   or another), and a payload on a `command` or `standalone` message (a raw payload from another
   version leaves out the whole entry today, which a top-level message cannot: drop only the
   payload and keep the selector, or refuse the packet).
3. A later chunk carrying the selector with another argument and no payload. proto3 keeps the
   earlier bytes and re-reads them under the new argument, but a typed payload no longer holds
   its bytes: re-encode it in the decoding numbering and decode that, or start an empty payload
   of the new argument, as the decoders do now? Recommended: the empty payload, since no client
   splits a payload-bearing message. Answered (human, 11-28-2026): "Empty payload (recommended)",
   no note. Kept as built; `selector_only_chunk_with_another_argument_starts_an_empty_payload`
   pins it.

## Progress

- [11-16-2026] (06:59:01) M1 slice built on `feat/protobuf-compiler`. Done: manifest and client
  codes, mask grammar, protox loading with the bundled options and import rules, IR with name,
  command id and entity id checks, boxing, correlation, base, version and facade emission
  (structs, codecs, masks, entity id shifts and `encode_drops`, `Packet`, `Command`,
  `StandaloneRef`, tables, `Version`), descriptor sets with `to_dynamic`/`from_dynamic`, remap
  gates with `remap`/`clear_remaps`, schema locks, `InternalBuild` with the common import, and
  `emit_cargo` with the report file (a deliberate shape error fails `cargo build` with "build
  script logged errors"). Fixtures: `crates/open-shen-protobuf-fixtures` (`base`, `v98`, `v99`,
  `common`, `internal`).
- Not built, open: typed embedded payloads (`payload_by` is validated, then refused with
  `PayloadInvalid`), because the selector order, whether an empty default `Raw` is written and how
  the reflective path reports drops are undecided (006 Open questions 1 and 2). So
  `EncodeDrops::raw_entries` is always 0, the remapped path counts no entity id drops, and the
  five payload golden tests plus `entity_id_inside_a_mapped_payload_is_shifted` are not written.
- Not built: `runtime.rs`, `install_schema`, `Version::load_schema` and their tests (Open
  questions 1). The correlation therefore works on the IR and the version pool directly; the
  shared view for the runtime loader is left for that task.
- Not run: the ported Starlight-Protocol build and its time budget; 008 does not exist yet.
- Deviations: parse errors carry the file name only, not `line:col` (protox exposes the span
  through `miette`, which is not a listed dependency). `InternalBuild::new` exists beside
  `from_cargo_env` so the fixture can pass the common directory without `links`.
- [11-16-2026] (07:30:19) Review fixes. The generated code now compiles for an enum or float in a
  oneof, packed fixed-width repeats and masked `fixed32` fields, and for a facade with no version
  enabled. An absent masked entity id whose unmasked zero is not a valid wire id fails the decode
  as the reflective path does (per `merge_` call, so a message split across two chunks would fail
  on a chunk without it). New build errors: a field type outside the schema, colliding codec
  names and `MessageKind`/`StandaloneRef` variants, a name that is only the marker, a first packet
  with no cmd id in its version, version digits starting with 0, an internal package that is not
  `open_shen.<crate>`. The lock refuses a command moved to a new id and a field moved between
  oneofs. The fixtures gained `MiscNotify`, `EntityOwner` and a common lock test; the root
  `members` line is back to the globs.
- The emitter golden tests and the internal-build tests of the first slice were written after
  the code and never seen failing; the tests added in the review round were.
- Open, not built: `remap` of a `Shared` message and of a number outside `1..=MAX_FIELD_NUMBER`
  still returns Ok, since refusing them needs new `RemapError` variants in 006; a
  `client_codes.toml` created after the first build is not picked up, since watching the version
  directory would rebuild base on every version change; a message removed from a lock is
  forgotten on bless, since the evolution rules say nothing of whole messages; the common import
  still bypasses `links`, since a fixture claiming `links = "open_shen_common"` would clash with
  the real crate.
- [11-16-2026] (07:41:38) Cross-branch critique. `toml` is now required as `1.2.1`, as on main.
  The first slice's golden and internal-build tests were seen failing by breaking the emitter
  after the fact: a wrong tag value failed most golden tests and two of the three internal ones,
  dropping unknown fields from encode failed both re-emission tests, reversing the file order and
  renaming the common path failed the two internal-build unit tests. Kept as they are: `payload_by`
  stays an error, since emitting the field as plain bytes would hand other-version numbering to
  receivers, which "Drop for other-version receivers" forbids, so 008's payload annotations wait
  on 006 Open questions 1 and 2; the fixture crates stay nested and in `[workspace.dependencies]`,
  mirroring `open-shen-proto`'s submodule layout, with `base` shared by three crates; the
  `links` path stays for 010 to exercise, since a fixture owning `links = "open_shen_common"`
  would fail the workspace resolve once the real crate exists.
- [11-16-2026] (12:47:30) Embedded payloads built on `feat/protobuf-payloads`, after the human
  settled field order, the empty default payload and reflective drop counting. Done: `payload_by`
  resolution into payload enums (variants boxed inside their component), selector and payload
  codecs in base and version numberings, the base origin field, the delivery rule for repeated,
  singular, oneof and map values with `raw_entries` counted, `PayloadTypeMissing` and the
  kept-payload-without-selector check, payload descriptor tables, `to_dynamic`/`from_dynamic`,
  and the remapped encoders adding the `EncodeDrops` that `encode_dynamic` now returns. Fixtures:
  `CombatInvocationsNotify` with `CombatInvokeEntry`, `EntityMoveInfo` absent in `v98`, a shared
  `Vector` payload; `tests/payload.rs`.
- Build time: the workspace gate builds `open-shen-proto` with v65, v66, v70 and v72. Rebuilding
  `open-shen-protobuf`, the compiler, `open-shen-proto-base` and `open-shen-proto-v72` with every
  other dependency cached took 59.0 s, inside the 60 s budget with no margin.
- Rules added beyond the human's answers (agent): no `payload_by` on a `command` or `standalone`
  message, at most one per message, implicit selector and bytes fields only, and `decode_base`
  keeps a payload carrying an origin as `Raw`.
- Still open: `runtime.rs`, `install_schema` and `Version::load_schema` (Open questions 1), and
  with them the shared correlation view, so the `correlate.rs` task stays unticked.
- [11-16-2026] (13:40:00) Review fixes on `feat/protobuf-payloads`. An id or `Raw` entry left out
  inside a typed payload whose inner encode writes nothing is now counted in the compiled codecs,
  as the reflective path did. The delivery rule now applies in payload position on both paths. A
  chunk carrying only the payload's current argument keeps the payload, a version without the
  payload field decodes the selector as an empty typed payload as the reflective path did, a base
  origin above `u16::MAX` fails with the new `DecodeError::InvalidOrigin`, and a second `payload`
  on an aliased number is `PayloadInvalid`. Fixture `PayloadNode` (its own payload message, no
  payload field in `v98`) covers them; the new tests were seen failing first. The placement
  rules the previous entry called agent decisions are Open questions 2.
- Build time: a clean debug build of `open-shen-proto-base` and `open-shen-proto-v72`, in a fresh
  target directory with every dependency built from scratch, took 55.6 s, 62 s and 57.1 s in
  three runs, with other agents' builds sharing the machine: at the 60 s budget, not under it.
  The ported protocol carries no `payload_by` yet (008), so this build emits no payload codecs.
- [11-16-2026] (13:28:28) Cross-branch critique on `feat/protobuf-payloads`. A non-empty `Raw`
  with origin 0 is base-numbered, so every version leaves it out and counts it; the design now
  says so and `base_numbered_raw_payload_reaches_no_version` pins it, seen failing against a
  rule that delivered origin 0. The build time above excludes payload codecs; re-measure it once
  008's payload annotation task lands.
- [11-16-2026] (15:13:15) Build time re-measured once 008's payload annotations landed (55
  mappings, payload codecs included): a clean debug build of `open-shen-proto-base` and
  `open-shen-proto-v72` in a fresh target directory took 74 s and 76 s starting at load 2 and
  58.7 s starting at load 13; without the annotations, 82 s starting at load 12. Over the 60 s
  budget in three of four runs; Open questions 4.
- [11-17-2026] (15:56:34) Open questions 1 settled by the human: runtime schema loading reuses
  protox behind the gate's off-by-default `runtime-schema` feature. `runtime.rs`,
  `install_schema` and `Version::load_schema` are unblocked.
- [11-17-2026] (23:15:33) Open questions 4 settled by the human ("Optimise codegen now") and
  closed: every run in the next entry is under 60 s, though see its caveat on jobs. Profiled with
  rustc's self-profile on instruction counts, which other agents' load does not skew. No single
  item dominated; per-body overhead did. Cut: the per-field closures in `to_dynamic` (loops and
  `match` instead), the per-command `map_err` closure in version `decode`, the inline remap gates
  (now `remap_len`, `remap_encode`, `remap_merge` once per version crate) and the full literal of
  every plain descriptor field (a generated `const fn`). The generated code behaves the same; every
  existing test passes unchanged. Outside LLVM, the base crate went from 239.9 to 224.2 billion
  instructions; the `open-shen-proto-v72` frontend went from 81.4 to 55.6 billion.
- [11-17-2026] (23:15:33) Build time: a clean debug build of `open-shen-proto-base` and
  `open-shen-proto-v72` with `cargo build -j8` in a fresh target directory took 48.2 s, 48.5 s and
  50.8 s (one-minute load 10.9, 5.8 and 4.3 at the start), against 54.8 s, 54.6 s and 55.0 s for
  the previous compiler in the same session (load 3.2, 2.5 and 2.5). The base frontend is 30 s of
  that and the critical path; v72 starts when its metadata lands and takes 11.5 s. Under the 60 s
  budget, by about 10 s. These runs used 8 jobs; the earlier entries used the default jobs on 32
  threads, where the old compiler took 74 s and 76 s starting at load 2. The budget names a plain
  clean debug build, so a default-jobs run under load is still to be done.
- [11-17-2026] (23:15:33) Tried and dropped, no or little gain on instruction counts:
  `TryFrom<Packet>` through one `Box<dyn Any>` match (each impl still pays for `Packet`'s 1723
  variants in borrowck), `from_dynamic` as one `match` over the field index, `?` replaced with
  explicit matches in `merge_` (under 2%), and descriptor field arrays split into one static per
  message. Left as they are: the derives (`Clone`, `Debug`, `PartialEq`, `Default`), about 31 of
  base's 224 billion, and the codecs, about 50; rustc's frontend runs the base crate on one thread
  while the other build jobs wait on its metadata.
- [11-18-2026] (20:00:35) Shared correlation view and runtime schema loading built on
  `feat/protobuf-compiler-runtime-schema`. `correlate.rs` now pairs against `BaseView` (names,
  shapes, referents, payload targets, `alts`, shared and command flags), built from the IR by the
  build and from the base descriptor set by `runtime.rs`; every existing compiler test passed
  unchanged after the move. `payload.rs` needed no change: its resolution is base-only, and the
  version-side `check_payloads` lives in `correlate.rs` over the view. 006's
  `MessageDescriptor` gained `command` and `FieldDescriptor` gained `alts`, emitted into every
  base and version set (`alts` makes a field non-plain). `runtime.rs` (feature `runtime`):
  `load_version_schema`, `LoadOutcome`, `LoadReport`, `LoadError`; the base crate emits
  `SHARED_FILES`, each version crate `install_schema` and the loaded-schema entry points, the
  facade `Version::load_schema` behind its host's `runtime-schema` feature. The agent decisions
  are listed under the runtime design above.
- The four runtime tests live in the fixture crate's `tests/runtime.rs`, not in the compiler's
  unit tests, so they compare the runtime result with the compiled `v98` and `v99` sets; all four
  were seen failing on a `todo!()` loader. The fourth renumbers a field of a compiled command; no
  test moved a cmd id until the review fixes below. 008's
  `v72_loaded_at_runtime_matches_the_compiled_numbering` does the same for the real v72. None run
  in the default workspace gate (the features are off); workspace CI runs them in a separate
  clippy and test step.
- [11-18-2026] (20:21:41) Review fixes on `feat/protobuf-compiler-runtime-schema`: the loader
  takes a `CompiledVersion` (name, compiled set, first packets) and starts from the compiled set,
  refuses an empty directory and a first packet left without a cmd id, and the loaded cmd table
  hides compiled pairs it moved or reassigned. Five new fixture tests, each seen failing first.
- [11-18-2026] (20:44:34) Second review fixes: a first packet passes while its compiled cmd id
  stays free, `first_packet_candidates` reads the live cmd tables, shared messages take base's
  numbers, and the runtime tests pass a zeroed compiled set so every number comes from the load.
  The partial-directory and candidates tests were seen failing first.
- [11-20-2026] (05:40:20) `fix/world-combat-forward-raw-invokes`: official 3.4 `onCombatInvocationsNotify` forwards
  each entry it does not read as the client sent it, and parses, edits and re-serialises a hit,
  its C++ message keeping the client's unknown fields. Ours re-encoded every typed payload and
  dropped them, so the 7.2 client's hit effects (`AttackResult` fields 6, 8, 15, 550, 778, 801,
  1384, 1900 and the unnamed ones inside) never came back to the attacker. Fixed at the shared
  point, the codec: `emit/codec.rs`'s `unknown_code` writes a `Base` message's unknown fields for
  their own version and carries them through base (006's carrier), and version `merge_` tags
  them. The handlers still parse and edit what they read, and the forward keeps everything else.
  Fixture tests `unknown_fields_cross_base_back_to_the_version_that_numbered_them_only` (replacing
  `base_encode_never_re_emits_unknown_fields_captured_by_a_version`) and
  `unknown_fields_inside_a_typed_payload_cross_base_back_to_their_version`, both seen failing
  first; world-scene's `a_hit_with_unknown_fields_echoes_byte_identical_through_the_tunnel` sends
  a 7.2 hit through decode, the tunnel both ways, the invoke router and encode, and was seen
  failing on the old codec. Byte identity holds for input in our encoder's field order with the
  unknown fields last; a client writing another order gets the same fields back, reordered.
- [11-20-2026] (06:12:00) Review fix: `emit/dynamic.rs` emits `shared` on every `MessageDescriptor`
  (the runtime loader copies it from the compiled set, version-only messages get false), so the
  reflective path no longer tags a shared message's unknown fields with a version origin or wraps
  them in `CARRIER_FIELD` (006).
- [11-20-2026] (13:24:34) `ENTITY_CLIENT_MARK` is documented as an any-bit mask (003); the manifest
  rules and `entity_limits` already held for it, so only the emitted doc line changed. Human answer
  on 046's hand-edited lock (2026-11-19, "accept; add a sanctioned unreserve command to the schema
  compiler"): `OPEN_SHEN_UNRESERVE_LOCK=<package>.<Message>.<number>` makes `check` free that
  reserved number before comparing, as the Schema lock files section says. Six `unreserve_*` tests,
  each seen failing on `todo!()` first. Agent pick: an environment variable beside
  `OPEN_SHEN_BLESS_LOCK` rather than a binary, since `check` is the only writer of a lock.
- [11-20-2026] (13:49:12) Review fixes: `unreserve` splits every reserved range holding the number, since bless
  keeps overlapping ranges (`unreserve_splits_every_range_holding_the_number`, seen failing first).
  The Schema lock files section and the unreserve panics say `-p <crate>` is required, as
  `open_shen.proto` and `open_shen.common` each have a fixture lock too; the earlier claim that a
  package-qualified target keeps a workspace-wide run out of other crates' locks was wrong.
  `ENTITY_CLIENT_MARK` states that zero-mark versions' client ids are refused.
- [11-21-2026] (14:19:46) From 048's per-sender client mark: the base part also emits
  `client_entity_mark(version: &str) -> Option<u32>` over every manifest version, and
  `ENTITY_CLIENT_MARK` is now only the fallback for a sender of unknown version. The rule that every
  non-zero mark be equal stays: `ENTITY_MAX_INDEX` and the gate's id conversion still assume one.
- [11-28-2026] (16:40:00) Open question 3 answered (human): a selector re-sent with another
  argument and no payload starts an empty payload, as built. Fixture test
  `selector_only_chunk_with_another_argument_starts_an_empty_payload` pins it on the compiled and
  the reflective decoder (it passes as written, the behaviour predates the answer).
- [11-28-2026] (17:10:00) Open question 2 answered (human: "Support them now"), nothing built:
  a payload on a command looked settled by the delivery rule, but a fixture showed the rule
  leaves out the whole payload-bearing entry, so a top-level message needs its own decision like
  the other four shapes (Open questions 2). The fixture and the compiler change were dropped.
