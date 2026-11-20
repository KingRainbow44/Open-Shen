# Human - Protobuf Runtime

The protobuf library is reflective but *compiled*: a version is included at compile time, then it
is detected at runtime. When protocol data needs to be written to the network, the writing part is
already compiled.

is the space for **your custom protobuf library** just like how Starlight does protobuf all custom.
You would have `open-shen-proto` as the entire submodule, with `Open-Shen-Protocol` being a crate
that is submodule'd into the repository.

Custom library for everything

---

# Agent - Protobuf Runtime

## Scope

Builds `crates/open-shen-protobuf`: the runtime every generated message calls into. It owns the
wire primitives (varint, zigzag, fixed, length-delimited, tags, skipping), the `Reader` used by
generated decoders, unknown field retention, the `Message` trait for messages with one canonical
numbering, mask arithmetic for value-obfuscated fields, the entity id transform between the
version-neutral layout and a version's layout, the reflective slow path (descriptors,
`DynamicMessage`, descriptor-driven encode and decode, the remap state), the JSON inspector, the
`CmdId` newtype, and `DecodeError`.

It does not parse `.proto` files, correlate versions or emit code (007_PROTOBUF_COMPILER, which
also owns loading `.proto` files at runtime). It has no notion of client versions, `MessageKind` or
`Packet` (008_PROTO_REPO). It defines no schemas (008_PROTO_REPO for the client protocol,
010_INTERNAL_MESSAGES for server-to-server messages).

Unlike Starlight, which wraps Google.Protobuf's coded streams, this crate hand-writes the wire
layer (agent): generated code must not call `prost::encoding`, which prost marks as internal, and
the human ruled out prost outside the admin server.

## Depends on

- 001_ARCHITECTURE (crate table: `open-shen-protobuf` depends on nothing in the workspace).
- External: `thiserror` 2.0 (workspace dependency). Nothing else, including no `bytes`, `serde`
  or base64 crate (agent): buffers are `&[u8]` in and `Vec<u8>` out, which is what the KCP and
  tunnel layers hand over, and the JSON writer and base64 encoder are a few dozen lines each.

## Design

### Module layout

```
crates/open-shen-protobuf/
  Cargo.toml
  src/lib.rs        re-exports; no logic
  src/wire.rs       WireType, tag helpers, limits
  src/encode.rs     put_* functions and *_len size functions over Vec<u8>
  src/decode.rs     Reader<'a>
  src/unknown.rs    UnknownFields, UnknownField, UnknownValue
  src/mask.rs       Mask, MaskStep
  src/entity_id.rs  NEUTRAL_SHIFT, to_wire, from_wire
  src/reflect.rs    DescriptorSet, MessageDescriptor, FieldDescriptor, Value, DynamicMessage,
                    encode_dynamic, merge_dynamic, RemapState, LoadedSchema, FieldRemap
  src/json.rs       JSON writer over DynamicMessage, base64
  src/message.rs    Message trait, CmdId
  src/error.rs      DecodeError
```

`lib.rs` re-exports `Reader`, `Message`, `CmdId`, `DecodeError`, `Mask`, `MaskStep`,
`UnknownFields`, `UnknownField`, `UnknownValue`, `WireType`, and keeps `encode`, `wire`,
`entity_id`, `reflect` and `json` as public modules, since generated code calls
`open_shen_protobuf::encode::put_varint` by path.

### Wire primitives (`wire.rs`, `encode.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WireType {
    Varint = 0,
    Fixed64 = 1,
    LengthDelimited = 2,
    StartGroup = 3,
    EndGroup = 4,
    Fixed32 = 5,
}

impl WireType {
    pub const fn from_bits(bits: u8) -> Option<Self>;
}

pub const MAX_FIELD_NUMBER: u32 = (1 << 29) - 1;
/// Where the base codec carries a version's unknown fields, with the origin that numbered them.
pub const CARRIER_FIELD: u32 = MAX_FIELD_NUMBER - 1;   // (agent)
/// Deeper nesting is rejected; a hostile client could otherwise overflow the gate's stack.
pub const RECURSION_LIMIT: u32 = 100;

pub const fn tag(field: u32, wire_type: WireType) -> u32;
pub const fn tag_field(tag: u32) -> u32;

// encode.rs: every writer appends; nothing here can fail.
pub fn put_varint(out: &mut Vec<u8>, value: u64);
pub fn put_raw(out: &mut Vec<u8>, bytes: &[u8]);
pub fn put_fixed32(out: &mut Vec<u8>, value: u32);
pub fn put_fixed64(out: &mut Vec<u8>, value: u64);
pub fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]);
pub const fn varint_len(value: u64) -> usize;
pub const fn bytes_len(len: usize) -> usize;
pub const fn zigzag32(value: i32) -> u32;
pub const fn zigzag64(value: i64) -> u64;
pub const fn unzigzag32(value: u32) -> i32;
pub const fn unzigzag64(value: u64) -> i64;
```

Encoding rules the generated code relies on (all standard proto3, written down so tests can pin
them):

- `int32` and enum values are sign-extended to 64 bits before the varint: `-1` is ten bytes.
  Generated code writes `put_varint(out, value as i64 as u64)`.
- `sint32`/`sint64` go through zigzag; `fixed*`, `sfixed*`, `float` and `double` are
  little-endian fixed width; `bool` is a one-byte varint.
- Tags are precomputed by the compiler and written with `put_raw`, as Starlight's
  `WriteRawTag` does. The runtime exposes `tag` only for the compiler, the reflective path and
  tests.
- A float or double counts as default only when its bit pattern is zero, so `-0.0` is written
  (matches the reference implementation).

### Reader (`decode.rs`)

```rust
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    depth: u32,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self;
    pub fn is_empty(&self) -> bool;
    pub fn offset(&self) -> usize;
    /// The unread rest of the buffer; a payload decodes from it at its nested reader's depth.
    pub fn remaining(&self) -> &'a [u8];
    /// Validated raw tag: field number in 1..=MAX_FIELD_NUMBER, wire type known, not a group.
    pub fn read_tag(&mut self) -> Result<u32, DecodeError>;
    pub fn read_varint(&mut self) -> Result<u64, DecodeError>;
    pub fn read_fixed32(&mut self) -> Result<u32, DecodeError>;
    pub fn read_fixed64(&mut self) -> Result<u64, DecodeError>;
    pub fn read_bytes(&mut self) -> Result<&'a [u8], DecodeError>;
    pub fn read_string(&mut self, field: u32) -> Result<&'a str, DecodeError>;
    /// Length-delimited sub-reader one level deeper; fails past RECURSION_LIMIT.
    pub fn nested(&mut self) -> Result<Reader<'a>, DecodeError>;
    /// Length-delimited sub-reader at the same depth, for packed repeated scalars.
    pub fn packed(&mut self) -> Result<Reader<'a>, DecodeError>;
    pub fn skip(&mut self, tag: u32) -> Result<(), DecodeError>;
    pub fn read_unknown(&mut self, tag: u32, into: &mut UnknownFields) -> Result<(), DecodeError>;
}
```

Decoding rules (agent where marked):

- The generated decoder matches on the full raw tag (`match reader.read_tag()? { 0x20 => .. }`),
  so a known field number arriving with an unexpected wire type falls through to
  `read_unknown` instead of failing (agent, same as Starlight). Obfuscated clients drift, and a
  lenient decode keeps the session alive while the unknown is logged.
- Repeated numeric and enum fields accept both packed (wire type 2) and unpacked encodings; the
  compiler emits two match arms. Strings, bytes and messages are never packed.
- `read_varint` rejects an eleventh byte and a tenth byte above `0x01` (`VarintOverflow`).
- `int32` from a varint is the low 32 bits (`value as i32`), matching the reference decoder for
  sign-extended input. `bool` is `value != 0`.
- Groups (wire types 3 and 4) are rejected with `DecodeError::Group` (agent). No client message
  uses them, and skipping them correctly needs a nesting walk nobody will exercise.
- Strings must be UTF-8 (`InvalidUtf8`), as proto3 requires.
- Offsets in errors are relative to the innermost length-delimited value being read. Good enough
  to find a field in a hex dump; the gate logs the cmd id beside it.

### Unknown fields (`unknown.rs`)

```rust
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnknownFields(Option<Box<Vec<UnknownField>>>);

#[derive(Clone, Debug, PartialEq)]
pub struct UnknownField {
    pub field: u32,
    pub value: UnknownValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UnknownValue {
    Varint(u64),
    Fixed64(u64),
    LengthDelimited(Vec<u8>),
    Fixed32(u32),
}

impl UnknownFields {
    pub fn is_empty(&self) -> bool;
    pub fn iter(&self) -> impl Iterator<Item = &UnknownField>;
    pub fn push(&mut self, field: UnknownField);
    pub fn encode(&self, out: &mut Vec<u8>);
    pub fn encoded_len(&self) -> usize;
    // The version origin of the captured fields, 0 for base or a single numbering (agent).
    pub fn origin(&self) -> u16;
    pub fn set_origin(&mut self, origin: u16);
    pub fn encode_for(&self, origin: u16, out: &mut Vec<u8>);
    pub fn encoded_len_for(&self, origin: u16) -> usize;
    pub fn encode_carried(&self, out: &mut Vec<u8>);
    pub fn carried_len(&self) -> usize;
    pub fn merge_carried(&mut self, r: &mut Reader<'_>) -> Result<(), DecodeError>;
}
```

- The slot is one pointer wide and allocates on the first capture only, like Starlight's lazy
  `UnknownFieldSet`. Every generated struct carries one, named `unknown_fields`.
- Capture order is wire order. `encode` writes fields back in that order with their original
  field numbers.
- Who re-emits is decided by the compiler, not here (agent): codecs for messages with a single
  numbering (internal messages, shared client types) write `unknown_fields` back on encode, so a
  server built from an older schema passes newer fields through. Numbers captured under one
  numbering mean nothing under another, so a version codec tags what it captures with its origin
  (`set_origin`) and writes back only fields of its own origin (`encode_for`); the base codec
  carries a version's fields in `wire::CARRIER_FIELD` (`MAX_FIELD_NUMBER - 1`, length-delimited:
  the origin varint, then the fields) and reads them back (`merge_carried`), as official's C++
  messages keep a client's unknown fields when the server forwards them. Starlight never
  re-emits; the internal-message rule is new.

### Mask arithmetic (`mask.rs`)

Some client fields are value-obfuscated: the wire carries `f(real)` for a short chain of add,
subtract and xor steps. Starlight-Protocol writes these as `[mask = "(value - 49379) ^ 11523"]`.
The chain is applied left to right from the real value to the wire value; AstaPS's hand-written
7.2 packets compute exactly that direction (for example `(sceneId - 49379) ^ 11523` for
`PlayerEnterSceneNotify.scene_id`).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskStep {
    Add(u64),
    Sub(u64),
    Xor(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mask(&'static [MaskStep]);

impl Mask {
    pub const fn new(steps: &'static [MaskStep]) -> Self;
    /// Real value to wire value, steps left to right, wrapping.
    pub const fn encode(self, real: u64) -> u64;
    /// Wire value to real value, inverse steps right to left, wrapping.
    pub const fn decode(self, wire: u64) -> u64;
}
```

- All arithmetic is wrapping in `u64`. Operands are the expression's integer literals as two's
  complement (`Add(-123i64 as u64)` is legal). Generated code widens with `as u64` and narrows
  with `as T`: add, subtract and xor modulo 2^64 agree with the same operations modulo 2^32 on
  the low 32 bits, so one implementation serves `u32`, `i32`, `u64` and `i64` (agent; a test pins
  it against 32-bit wrapping arithmetic).
- Every chain of these three steps is invertible, so there is no runtime failure. Parsing the
  expression and rejecting anything else is the compiler's job (007_PROTOBUF_COMPILER), which
  emits `const` masks: `const M_SCENE_ID: Mask = Mask::new(&[MaskStep::Sub(49379), ..]);`. A
  schema loaded at runtime (007) leaks the few step slices it parses into `&'static`; loads are
  rare operator actions.
- Presence rule for masked fields (agent, differs from Starlight): a masked field is written on
  every encode, even when its real value is zero, and an absent masked field decodes to
  `mask.decode(0)`. Starlight omits a real zero, which breaks if the client unmasks the raw wire
  value in its getter: an absent field would read as `decode(0)`, not zero. AstaPS writes the
  masked zero retcode explicitly (`(0 ^ 27936) - 48812`), which points the same way. The two
  rules live in generated code; they are recorded here because they decide what `Mask` must offer.
  009_PROTO_V72 carries the in-game check that settles them.

### Entity ids (`entity_id.rs`)

The client reads an entity's category from the high bits of its runtime id, and the number of
index bits changes between client versions (human: "This bitshift changes between versions, so it
has to be defined in the protocol"). Logic only ever holds the version-neutral layout; each
version's codec shifts it on the way out and back on the way in (human: "Whenever a packet goes to
write the ID to a message, it should call some kind of entity ID getter which will appropriately
shift the ID to the correct version").

```rust
/// Version-neutral layout: `category << NEUTRAL_SHIFT | index`.
pub const NEUTRAL_SHIFT: u32 = 27;
/// Neutral id to a version's layout; None when its index or category does not fit there.
pub const fn to_wire(neutral: u32, shift: u32) -> Option<u32>;
/// A version's layout to the neutral id; None when the category exceeds 31.
pub const fn from_wire(wire: u32, shift: u32) -> Option<u32>;
```

- `NEUTRAL_SHIFT` is 27, the same as 003_TYPES' `EntityId::NEUTRAL_SHIFT`: the widest index any
  known client uses (7.2, human: "The entity ID bitshift is 27 for 7.2"), so every index a client
  sends survives `from_wire` and the v72 transform is the identity. Categories go up to 13, which
  five bits hold. A version needing more than 27 index bits raises both constants.
- A wire id whose category does not fit five bits is malformed: the generated decoder fails the
  message with `DecodeError::InvalidEntityId`, like any other malformed field.
- `0` maps to `0` under every shift, so an unset id stays unset.
- Which fields are entity ids, and each version's shift, are schema facts (007 and 008); this
  module only does the arithmetic. Its tests pin the same golden values as 003's
  `EntityId::to_wire` and `from_wire`, so neither crate depends on the other for it.
- `to_wire` never truncates: dropping index bits would alias another entity. Server-allocated
  indexes stay at or below `open_shen_proto::ENTITY_MAX_INDEX` (008), which every manifest version
  can carry, so a `None` is an allocation bug or a client-allocated id forwarded to a peer on a
  narrower version; what the generated encoder does then is 007's.

### Reflective slow path (`reflect.rs`)

The compiled codecs are the write path (001: "No reflection on the write path"). Next to them,
every generated numbering also ships a descriptor table, and this module encodes and decodes
against it. Messages route here only when an operator has remapped one of their fields or loaded a
runtime schema covering them (007), and the JSON inspector renders through it. Starlight's
`ReflectiveEngine` and `MessageDescriptor` are the model (human: "Build them in").

```rust
pub struct DescriptorSet {
    pub messages: Cow<'static, [MessageDescriptor]>,
    pub enums: Cow<'static, [EnumDescriptor]>,
}

pub struct MessageDescriptor {
    pub name: Cow<'static, str>,          // base proto name, "SceneEntityInfo"
    pub command: Option<u16>,             // base command id, None off commands (agent)
    pub shared: bool,                     // one numbering everywhere: unknowns pass raw (agent)
    pub fields: Cow<'static, [FieldDescriptor]>,
}

pub struct FieldDescriptor {
    pub name: Cow<'static, str>,          // base proto field name
    pub alts: Cow<'static, [Cow<'static, str>]>, // base `alt` names, for pairing (agent)
    pub number: u32,                      // in this set's numbering; 0 = absent
    pub kind: FieldKind,
    pub rule: FieldRule,
    pub oneof: Option<u16>,
    pub mask: Option<Mask>,
    pub entity_id: bool,
    pub payload: Option<PayloadDescriptor>,
}

pub enum FieldKind {
    Double, Float, Int32, Int64, UInt32, UInt64, SInt32, SInt64,
    Fixed32, Fixed64, SFixed32, SFixed64, Bool, String, Bytes,
    Enum(u32),                            // index into `enums`
    Message(u32),                         // index into `messages`
}

pub enum FieldRule { Implicit, Optional, Repeated, Map { key: FieldKind } }

pub struct PayloadDescriptor {
    pub selector: u16,                    // field index of the enum sibling
    pub messages: Cow<'static, [(i32, u32)]>, // selector value to message index
}

pub struct EnumDescriptor {
    pub name: Cow<'static, str>,
    pub values: Cow<'static, [(i32, Cow<'static, str>)]>, // prefix-stripped names (007)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    I32(i32), I64(i64), U32(u32), U64(u64), F32(f32), F64(f64), Bool(bool), Enum(i32),
    String(String), Bytes(Vec<u8>), Message(Box<DynamicMessage>),
    Payload { argument: i32, origin: u16, body: PayloadBody },
    List(Vec<Value>), Map(Vec<(Value, Value)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PayloadBody { Raw(Vec<u8>), Message(Box<DynamicMessage>) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DynamicMessage {
    pub fields: Vec<Option<Value>>,       // parallel to the descriptor's fields
    pub unknown_fields: UnknownFields,
}

pub struct Numbering<'a> {
    pub set: &'a DescriptorSet,
    pub entity_id_shift: Option<u32>,     // None for base and internal numberings
    pub origin: u16,                      // version tag for raw payloads (007); 0 for base
}

/// What an encoder left out because the receiver could not read it; base crates re-export it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeDrops {
    pub raw_entries: u64,                 // `Raw` payload entries decoded under another version
    pub entity_ids: u64,                  // ids that do not fit this numbering's layout
}

pub fn encode_dynamic(n: &Numbering<'_>, message: u32, m: &DynamicMessage, out: &mut Vec<u8>)
    -> EncodeDrops;
pub fn encoded_len_dynamic(n: &Numbering<'_>, message: u32, m: &DynamicMessage) -> usize;
pub fn merge_dynamic(
    n: &Numbering<'_>,
    message: u32,
    m: &mut DynamicMessage,
    r: &mut Reader<'_>,
) -> Result<(), DecodeError>;
```

- Every version's set is parallel to the base set: message `i` and field `j` mean the same thing
  in both, only `number`, `mask` and presence differ. A `DynamicMessage` built from a base struct
  is therefore valid against any version's set, which is how a remapped message is encoded:
  struct to `DynamicMessage` (generated `to_dynamic`), then `encode_dynamic` under the remapped
  set. A runtime-loaded schema appends messages base lacks after the base indices; those decode
  for the inspector only.
- `encode_dynamic` writes exactly what the compiled codec writes for the same numbering: same
  field order, default omission, packing, mask presence rule, entity id transform and payload
  rules (007). The compiler's fixtures compare the two byte for byte.
- `merge_dynamic` follows the decoding rules above; a field with number 0 is never read.
- `encode_dynamic` returns how many values it left out, split into raw entries and entity ids
  (human), so a remapped message reports drops as the compiled encoders do. `encoded_len_dynamic`
  encodes to measure and discards the count.

Payload fields (007's embedded payloads):

- The selector and the bytes field are written in field order like any other field (human),
  with the proto3 default rule: the selector when the argument is non-zero, the bytes when they
  are non-empty. An empty default payload (argument 0, empty `Raw`) writes nothing (human), and
  `is_default` treats it as a default value, so JSON omits it too.
- In a `DynamicMessage` the payload field's slot holds `Value::Payload`, which carries the
  argument; the selector's own slot stays `None` (agent). `encode_dynamic` writes the selector
  from the payload value, and `merge_dynamic` folds the selector it reads into it, whichever
  arrives first. The inner message decodes at the payload's nested depth. An empty `Raw` decodes
  with origin 0, since it carries no numbering. A later chunk carrying only the selector, with the
  argument the payload already has, leaves the payload as it is (007).
- `PayloadDescriptor::messages` lists only the mappings whose message the set's numbering has.
  Any other argument decodes as `Raw`, and a typed payload for it writes no bytes.
- Under a version numbering (`origin` non-zero), a message value holding a non-empty `Raw` from
  another origin, 0 included, is left out where it sits (a list skips it, a map skips the entry,
  a singular or oneof field is written as absent, a typed payload writes no bytes) and counted in
  `raw_entries`. Under the base numbering
  (`origin` 0) nothing is left out, and a non-empty `Raw`'s non-zero origin is written as varint
  field `MAX_FIELD_NUMBER` of its message and read back; a payload read with an origin stays
  `Raw`, since its bytes are in that version's numbering, and an origin above `u16::MAX` fails
  the decode (`InvalidOrigin`).

```rust
/// One version's live overrides; generated as a `static` in each version crate.
pub struct RemapState {
    gates: &'static [AtomicBool],         // one per message: true = take the reflective path
    current: RwLock<Option<Arc<LoadedSchema>>>,
}

/// A replacement numbering for one version: remapped, or loaded at runtime (007).
pub struct LoadedSchema {
    pub set: DescriptorSet,
    pub cmd_ids: Vec<(u32, u16)>,         // message index to cmd id, overriding the compiled table
}

/// An operator's override of one field's wire number, by base proto names.
pub struct FieldRemap<'a> {
    pub message: &'a str,
    pub field: &'a str,
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RemapError {
    #[error("no message {0}")]
    UnknownMessage(String),
    #[error("no field {0}")]
    UnknownField(String),
    #[error("{0} is not in this version")]
    FieldAbsent(String),
    #[error("{message} would use number {number} twice")]
    DuplicateNumber { message: String, number: u32 },
}

impl RemapState {
    pub const fn new(gates: &'static [AtomicBool]) -> Self;
    /// One relaxed load; what every generated encode and merge checks first.
    pub fn is_remapped(&self, message: u32) -> bool;
    pub fn current(&self) -> Option<Arc<LoadedSchema>>;
    /// Publishes a whole replacement and the messages it changes, as one snapshot.
    pub fn publish(&self, schema: Arc<LoadedSchema>, changed: &[u32]);
    pub fn clear(&self);
}
```

- Copy-on-write, as Starlight's `MessageDescriptor.Remap`: writers build a full replacement set,
  then publish it; readers take the `Arc` and never see a half-built table. Several remaps meant
  to take effect together go in one `publish`.
- With nothing published, the cost on the compiled path is one relaxed atomic load per message
  encode or merge, plus one per decoded packet for the cmd id overrides.

### JSON inspector (`json.rs`)

Every generated message can render itself as JSON for traffic inspection, with unknown fields as
base64, as Starlight's `ProtocolInspector` does (human: "JSON inspector now"). It renders a
`DynamicMessage` against a descriptor set, so generated messages, remapped ones and runtime-loaded
ones share one writer.

```rust
pub fn write_json(set: &DescriptorSet, message: u32, m: &DynamicMessage, out: &mut String);
pub fn base64(bytes: &[u8], out: &mut String);  // standard alphabet, padded
```

Format (agent):

- One object per message, keyed by base proto field name. Implicit-presence fields at their
  default are omitted, as on the wire; `optional` fields are written when set.
- 32-bit integers and floats are JSON numbers; 64-bit integers are strings, so a guid survives a
  JavaScript viewer; non-finite floats are the strings `"NaN"`, `"Infinity"`, `"-Infinity"`.
- Enums are their prefix-stripped name when known, else the number. Bytes are base64. Maps are
  objects with stringified keys. A oneof member appears under its own field name.
- Entity ids are written in the neutral layout, which is what the struct holds.
- A typed payload is `{"argument": "EVT_BEING_HIT", "message": {..}}`; a raw one is
  `{"argument": .., "origin": 72, "raw": "<base64>"}`.
- Unknown fields go under `"_unknown"`, in wire order:
  `[{"field": 986, "wire": "varint", "data": "<base64 of the raw value bytes>"}]`. A varint's
  data is its varint encoding, so every wire type renders the same way.

### Messages and `CmdId` (`message.rs`)

```rust
/// A message with one canonical numbering: internal messages, shared client types, and base
/// client messages under base numbers.
pub trait Message: Default {
    fn encode(&self, out: &mut Vec<u8>);
    fn encoded_len(&self) -> usize;
    fn merge(&mut self, reader: &mut Reader<'_>) -> Result<(), DecodeError>;
    /// The canonical numbering's descriptor set and this message's index in it.
    fn descriptor() -> (&'static DescriptorSet, u32);
    fn to_dynamic(&self) -> DynamicMessage;
    /// Values of the wrong kind for a field are skipped; generated decoders never produce them.
    fn from_dynamic(dynamic: DynamicMessage) -> Self;

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut message = Self::default();
        message.merge(&mut Reader::new(bytes))?;
        Ok(message)
    }

    fn encode_to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.encode(&mut out);
        out
    }

    fn to_json(&self) -> String {
        let (set, index) = Self::descriptor();
        let mut out = String::new();
        json::write_json(set, index, &self.to_dynamic(), &mut out);
        out
    }
}

/// A client packet's command id under one client version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CmdId(pub u16);
```

- `Message` has thousands of generated implementations and is used generically by the broker's
  typed request helpers (011_TRANSPORT_BROKER), so it is not a single-implementation trait.
- Per-version codecs are not behind this trait. They are free functions inside one version crate,
  dispatched by `Version` in 008_PROTO_REPO; Starlight's `ISerializer<T>` per (message, version)
  becomes plain functions, so there is no `dyn` and no generic on the hot path (agent).
- `CmdId` lives here rather than in 008 (agent) so generated code and the compiler's test
  fixture crate share it without depending on the protocol submodule.

### Errors (`error.rs`)

```rust
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("buffer ends inside a value at offset {offset}")]
    Truncated { offset: usize },
    #[error("varint at offset {offset} overflows 64 bits")]
    VarintOverflow { offset: usize },
    #[error("field number outside 1..=2^29-1 at offset {offset}")]
    InvalidFieldNumber { offset: usize },
    #[error("unknown wire type {wire_type} at offset {offset}")]
    InvalidWireType { wire_type: u8, offset: usize },
    #[error("field {field} uses a group, which is not supported")]
    Group { field: u32 },
    #[error("string field {field} is not UTF-8")]
    InvalidUtf8 { field: u32 },
    #[error("messages nest deeper than {limit}")]
    RecursionLimit { limit: u32 },
    #[error("entity id field {field} has a category above 31")]
    InvalidEntityId { field: u32 },
    #[error("payload origin {origin} does not fit 16 bits")]
    InvalidOrigin { origin: u64 },
}
```

There is no `EncodeError`: writing into a `Vec<u8>` cannot fail. "This message does not exist in
that version" is a protocol error owned by 008_PROTO_REPO.

### What generated code looks like against this API

For orientation only; the emitter is specified in 007_PROTOBUF_COMPILER.

```rust
fn merge_ping_req(m: &mut PingReq, r: &mut Reader<'_>) -> Result<(), DecodeError> {
    if REMAP.is_remapped(MSG_PING_REQ) {
        return reflective_merge(MSG_PING_REQ, m, r);
    }
    while !r.is_empty() {
        match r.read_tag()? {
            0x20 => m.seq = r.read_varint()? as u32,
            0x32 => {
                let mut packed = r.packed()?;
                while !packed.is_empty() {
                    m.tags.push(packed.read_varint()? as u32);
                }
            }
            0x30 => m.tags.push(r.read_varint()? as u32),
            0x2a => m.client_id = r.read_string(5)?.to_owned(),
            0x38 => {
                let wire = r.read_varint()? as u32;
                m.entity_id = entity_id::from_wire(wire, 21)
                    .ok_or(DecodeError::InvalidEntityId { field: 7 })?;
            }
            tag => r.read_unknown(tag, &mut m.unknown_fields)?,
        }
    }
    Ok(())
}
```

## Persistence

None. This crate defines no saved state. Which numberings may be persisted is a rule in
010_INTERNAL_MESSAGES.

## Events and intents

None.

## Packets

None. The crate knows wire formats, not packets.

## Data

None.

## Tests

Unit tests in each module's `mod tests`. Golden bytes are hand-built from the protobuf encoding
specification, the way Starlight's `ScalarMatrixTests` compare against the reference library.

- `wire.rs` / `encode.rs`
  - `varint_round_trips_at_every_seven_bit_boundary`
  - `negative_int32_encodes_as_a_ten_byte_varint`
  - `zigzag_maps_small_negatives_to_small_varints`
  - `fixed32_and_fixed64_are_little_endian`
  - `varint_len_matches_the_bytes_put_varint_writes`
  - `scalar_encodings_match_the_reference_golden_bytes` (one table: int32 150 is `08 96 01`,
    sint32 -1 is `08 01`, bool true is `08 01`, fixed32 1 is `0d 01 00 00 00`, and so on)
  - `negative_zero_float_is_not_a_default_value`
- `decode.rs`
  - `varint_with_an_eleventh_byte_is_rejected`
  - `varint_overflowing_64_bits_in_the_tenth_byte_is_rejected`
  - `truncated_length_delimited_value_reports_its_offset`
  - `field_number_zero_is_rejected`
  - `group_wire_types_are_rejected`
  - `nesting_beyond_the_recursion_limit_is_rejected`
  - `packed_reader_does_not_count_towards_the_recursion_limit`
  - `invalid_utf8_string_is_rejected`
  - `skip_consumes_exactly_one_value_of_each_wire_type`
- `unknown.rs`
  - `unknown_fields_capture_every_wire_type_with_its_raw_value`
  - `unknown_fields_allocate_nothing_until_the_first_capture`
  - `unknown_fields_re_encode_to_their_original_bytes`
- `mask.rs`
  - `mask_decode_inverts_encode_for_every_step_order`
  - `mask_with_a_negative_operand_round_trips`
  - `mask_on_i32_matches_32_bit_wrapping_arithmetic`
  - `mask_matches_the_enter_scene_done_rsp_token_formula` (pins `(token ^ 49009) - 34315`, a
    value that must match the client)
- `entity_id.rs`
  - `neutral_id_round_trips_through_every_shift_up_to_the_neutral_one` (21, 24, 27)
  - `shift_27_is_the_identity`
  - `avatar_index_one_is_0x0800_0001_at_shift_27_and_0x0020_0001_at_shift_21` (003's golden
    values; the first must match the 7.2 client)
  - `to_wire_refuses_an_index_the_layout_cannot_hold`
  - `wire_category_above_31_is_rejected`
  - `zero_stays_zero_under_every_shift`
- `reflect.rs` (a hand-written descriptor set of three messages)
  - `dynamic_encode_matches_hand_built_golden_bytes`
  - `dynamic_merge_reads_what_dynamic_encode_wrote`
  - `absent_number_is_neither_written_nor_read`
  - `dynamic_encode_shifts_the_entity_id_before_masking`
  - `publish_switches_only_the_changed_messages_to_the_reflective_path`
  - `clear_returns_every_message_to_the_compiled_path`
  - `dynamic_payload_fields_are_written_in_field_order`
  - `empty_default_payload_writes_nothing`
  - `dynamic_merge_folds_the_selector_into_the_payload_in_either_order`
  - `raw_payload_from_another_origin_is_left_out_and_counted`
  - `entity_id_that_does_not_fit_is_counted_in_the_returned_drops`
  - `base_numbering_keeps_a_raw_payloads_origin`
- `json.rs`
  - `base64_matches_the_rfc_4648_test_vectors`
  - `json_escapes_quotes_control_characters_and_non_ascii`
  - `json_writes_64_bit_integers_as_strings`
  - `json_writes_known_enum_values_by_name_and_unknown_ones_by_number`
  - `json_omits_implicit_defaults_and_writes_set_optionals`
  - `json_lists_unknown_fields_as_base64_in_wire_order`
- `message.rs`
  - `decoding_an_empty_buffer_yields_the_default_message` (with a hand-written test message)

In-game checks: none here. The codec only shows against a real client through generated code;
those checks are in 009_PROTO_V72.

## References

- Starlight: `Libraries/Starlight.Protobuf/Core/IMessage.cs` (message markers, the "base
  numbering is server-to-server" intent).
- Starlight: `Libraries/Starlight.Protobuf/Core/ISerializer.cs` (per-version serializer split).
- Starlight: `Libraries/Starlight.Protobuf/Core/UnknownFieldSet.cs` (lazy capture, never
  re-emitted).
- Starlight: `Libraries/Starlight.Protobuf/Core/FieldTransform.cs` (encode left to right, decode
  inverse right to left).
- Starlight: `Libraries/Starlight.Protobuf/Core/MessageDescriptor.cs` (field table, copy-on-write
  `Remap` and `ClearRemaps`, the branch-once gate).
- Starlight: `Libraries/Starlight.Protobuf/Serialization/ReflectiveEngine.cs` (descriptor-driven
  encode and decode that matches the compiled path byte for byte).
- Starlight: `Libraries/Starlight.Protobuf/Inspection/ProtocolInspector.cs` (JSON rendering,
  `_unknown` with base64 data).
- Starlight: `Libraries/Starlight.Protobuf.Compiler/Emission/CodeEmitter.Wire.cs` (raw tag bytes,
  default omission rules).
- Starlight: `Tests/Starlight.Protobuf.Tests/ScalarMatrixTests.cs`,
  `Tests/Starlight.Protobuf.Tests/TransformTests.cs`, `RemapTests.cs` (golden, oracle and remap
  tests to port).
- Starlight-Protocol: `Starlight.Protocol.V70/mask.json` (masks are add, sub and xor chains).
- AstaPS: `src/main/java/emu/grasscutter/server/packet/send/PacketEnterSceneDoneRsp.java`,
  `PacketPlayerEnterSceneNotify.java` (mask direction and the masked zero retcode on 7.2).
- AstaPS: `src/main/java/emu/grasscutter/GameConstants.java` (`ENTITY_ID_BIT_SHIFT = 27`).
- hk4e-sources: `framework/common/minet/net_tools/src/packet.cpp` (bodies are plain protobuf).
- hk4e-sources: `gameserver/src/entity/entity_mgr.h` (`EntityUtils::getEntityId`, the 3.4 layout).

## Tasks

- [x] Add `thiserror` to `[workspace.dependencies]` if absent (sorted position) and to the crate.
- [x] Write the module skeletons with `todo!()` bodies and the public signatures above.
- [x] Write the `wire.rs`/`encode.rs` tests, watch them fail, implement until green.
- [x] Write the `decode.rs` tests, watch them fail, implement `Reader`.
- [x] Write the `unknown.rs` tests, watch them fail, implement `UnknownFields`.
- [x] Write the `mask.rs` tests, watch them fail, implement `Mask` as `const fn`.
- [x] Write the `entity_id.rs` tests, watch them fail, implement the transform as `const fn`.
- [x] Write the `reflect.rs` tests, watch them fail, implement the descriptor engine and
  `RemapState`, payload fields and the `EncodeDrops` that `encode_dynamic` returns.
- [x] Write the `json.rs` tests, watch them fail, implement the writer and base64.
- [x] Add `Message`, `CmdId` and the `message.rs` test.
- [x] Run the full gate from `rust.md`; record nothing in-game (none apply).

## Open questions

None.

## Progress

- [11-18-2026] (20:00:35) 007's runtime schema task, on `feat/protobuf-compiler-runtime-schema`:
  `reflect.rs`'s `MessageDescriptor` gained `command: Option<u16>` (the base command id, its
  `MessageKind` value) and `FieldDescriptor` gained `alts`, so 007's runtime loader can correlate
  onto a base descriptor set by the build's rules and a version crate can map a loaded cmd id to
  a `MessageKind`. Version sets copy both from base.
- [11-18-2026] (20:21:41) The design's `MessageDescriptor` and `FieldDescriptor` blocks now show
  `command` and `alts`, marked (agent).
- [11-20-2026] (05:40:20) `fix/world-combat-forward-raw-invokes`: unknown fields keep the version that numbered
  them. The 7.2 client's hit effects ride `AttackResult` fields the 7.2 dump does not name, and
  the old rule (base and version codecs never re-emit) dropped them from every forwarded invoke,
  so a hit echoed to its sender lost them. `UnknownFields` holds an origin beside its fields
  (still one pointer wide), with `origin`, `set_origin`, `encode_for`, `encoded_len_for`,
  `encode_carried`, `carried_len` and `merge_carried`; `wire::CARRIER_FIELD` is the base carrier.
  The reflective codec follows the same rule: `merge_dynamic` tags a version's fields and reads the
  carrier under base, `encode_dynamic` writes them for their own version or carries them under
  base. Tests `unknown_fields_are_written_only_for_the_version_that_numbered_them`,
  `an_empty_set_takes_no_origin_and_base_fields_reach_no_version`,
  `carried_unknown_fields_come_back_with_their_origin`,
  `a_carried_origin_past_16_bits_fails_the_decode`, each seen failing on a `todo!()` stub first.
- [11-20-2026] (06:12:00) Review fixes on the same branch: `MessageDescriptor` gained `shared`
  (emitted from the compiler's `Role::Shared`, false for loaded version-only messages), and the
  reflective codec neither tags, carries nor drops a shared message's unknown fields: it writes
  them raw under every numbering, as the generated shared codec does. Before, a runtime-loaded
  command holding a `Vector` sent the client field `CARRIER_FIELD` in place of the fields it
  sent. The design blocks now show `CARRIER_FIELD`, the new `UnknownFields` methods and `shared`.
  Test `shared_message_unknown_fields_cross_the_reflective_base_path_raw`, seen failing first.
