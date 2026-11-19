# Human - Internal Messages

Protobuf, own schema

Custom library for everything

The message broker abstraction

Tunnel negotiated over broker

Own schema, modelled on official

Multi-region by design

---

# Agent - Internal Messages

## Scope

Sets the rules for every `.proto` file that is not client protocol: where internal schemas live,
how they are compiled (007_PROTOBUF_COMPILER's `InternalBuild`, the version-independent role), how
they are named, how they may change and how the lock files enforce that, how a logic crate declares
its save blob, and the common package `open_shen.common` that holds shapes several crates share.
Maps the official `PacketHead` onto Open Shen's two heads, 011's broker `Envelope` and 013's tunnel
frame header, and defines `GamePayload` (`crates/open-shen-transport/proto/payload.proto`), the one
way a client message rides inside a broker message.

Each service's operations (node, dbgate, sdk, dispatch, gate, game, multi, admin) are written by
that service's plan under these rules. The broker API is 011_TRANSPORT_BROKER, tunnel framing and
negotiation 013_TRANSPORT_TUNNEL, the save envelope and component versioning 015_SAVE_FORMAT, the
persistence registry 021_ECS_PERSIST_MOVE. The admin gRPC API is prost and tonic in
`crates/open-shen-admin-api` (035_ADMIN) and follows none of this; the admin server turns its calls
into broker messages that do.

## Depends on

- 006_PROTOBUF_RUNTIME: `Message` (with `to_json`), `UnknownFields` (re-emitted by internal
  codecs).
- 007_PROTOBUF_COMPILER: `InternalBuild` over a `proto/` directory, `emit_cargo`, one package per
  build, output file `<package>.rs`, the common package import, `SCHEMA_LOCK` and `lock::check`.
- 008_PROTO_REPO: `MessageKind` with stable command ids, `Packet::encode_base`/`decode_base`.
- 011_TRANSPORT_BROKER: `envelope.proto` (`Envelope`, `ReplyStatus`), `ServiceKind`, the module
  `open_shen_transport::proto`, one `.proto` per service.
- 013_TRANSPORT_TUNNEL: the 16-byte frame header (`message_kind`, `session_id`, `client_seq`)
  inside the tunnel's TLS stream, `SessionId(NonZeroU32)`.
- 015_SAVE_FORMAT: `PlayerData`, `PartData { tag, version, bytes }`, tag strings spelled
  `<crate>/<component>`, `OfflineOp` in `proto/offline_op.proto`.
- 021_ECS_PERSIST_MOVE: `PersistEntry` with `tag`, `scope`, `schema: SchemaVersion`, `steps`,
  `changed`, `save`, `load`; `PersistScope`, `MigrationStep`, `changed_on_root`.
- 003_TYPES: `open_shen_types::{Uid, Retcode, Vec3, ItemCount}` (`ServerId` is 011's).

## Design

### Where schemas live

- Broker envelope: `crates/open-shen-transport/proto/envelope.proto` (011). Tunnel negotiation and
  session control: `proto/tunnel.proto` (013). `GamePayload`: `proto/payload.proto` (here).
- Operations of service `<s>`: `crates/open-shen-transport/proto/<s>.proto`, package
  `open_shen.transport`. Both compiled by the transport crate's `build.rs`.
- A logic crate's save blobs: `crates/<crate>/proto/save.proto`, package
  `open_shen.<crate short name>`, compiled by that crate's `build.rs`.
- Protobuf blobs a server stores itself (multi's mail, for example): that server's library crate,
  `proto/`, package `open_shen.<crate short name>`, compiled by that crate's `build.rs`.
- A message that both crosses servers and is persisted (015's `OfflineOp`, stored in
  `offline_op.payload`): `open-shen-transport`, in a file named for it (`proto/offline_op.proto`).
  It follows the persisted rules below as well and carries a golden test there.
- Shapes used by more than one crate: `crates/open-shen-common/proto/common.proto`, package
  `open_shen.common` (below).
- Each `proto/` directory also holds that package's `schema.lock`.

Cross-server messages all live in `open-shen-transport`, because 001 says servers share only that
crate's schemas. Save blobs live with the component they save, because 001 says the crate that
defines a component owns and versions its bytes.

Wiring in a crate with schemas (agent):

```rust
// build.rs
fn main() {
    let result = open_shen_protobuf_compiler::InternalBuild::from_cargo_env("proto")
        .and_then(|build| build.run());
    open_shen_protobuf_compiler::emit_cargo(&result);
}
```

```rust
// src/proto.rs
include!(concat!(env!("OUT_DIR"), "/open_shen.transport.rs"));
```

`lib.rs` declares `pub mod proto;`. All generated items are `pub`; the crate's API decides what to
re-export.

### The common package

One internal package holds the small shapes several crates would otherwise copy, from the start
(human: "Shared internal package now"). It is its own foundation crate, `crates/open-shen-common`,
depending on `open-shen-protobuf` and `open-shen-types`, with the compiler as build dependency:

```
crates/open-shen-common/
  Cargo.toml         links = "open_shen_common"
  build.rs           InternalBuild::from_cargo_env("proto"), then
                     println!("cargo::metadata=proto_dir={}", <absolute proto dir>)
  proto/common.proto
  proto/schema.lock
  src/lib.rs         pub mod proto; From conversions to open-shen-types
```

```proto
syntax = "proto3";
package open_shen.common;

message VecBin {
  float x = 1;
  float y = 2;
  float z = 3;
}

// One counter: an id and how many, for the per-id tallies saves keep.
message CountBin {
  uint32 key = 1;
  uint32 value = 2;
}

// An item id and how many, as 003's ItemCount.
message ItemCount {
  uint32 item = 1;
  uint32 count = 2;
}

message PingReq {}

message PingRsp {
  fixed64 incarnation = 1;
  uint64 uptime = 2;
}
```

- A crate that uses it depends on `open-shen-common` and writes
  `import "open_shen/common.proto";` (that exact name; there is no other common file); cargo hands
  its build script the directory through the `links` metadata, and the compiler resolves the
  import and the Rust paths from it (007). References are written fully qualified,
  `open_shen.common.ItemCount`, since proto scoping from another `open_shen.*` package does not
  reach into `open_shen.common` by the bare name.
- `VecBin` converts to and from `open_shen_types::Vec3`, and `ItemCount` to and from
  `open_shen_types::ItemCount`, with `From` in `open-shen-common`.
- A shape moves here once a second crate's schema needs it; a shape only one crate's schemas use
  stays in that crate. `VecBin` (039's scene location), `CountBin` (063's and 064's tallies) and
  `ItemCount` (015's `GrantItems`, 035's admin ops, 036's `MailAttachment` and multi's
  `store.proto`) start here, with `PingReq` and `PingRsp`, 011's `server.ping` that every
  regional server answers (human). `Endpoint` and `ServerStatus` (028) are only used by
  `open-shen-transport` schemas, so they stay in `node.proto`.
- The package follows the persisted rules: saves embed its shapes and every server answers ping
  with them, so they never change shape.

### Naming

- Package: `open_shen.` plus the crate name without `open-shen-`, dashes as underscores
  (`open_shen.transport`, `open_shen.player_core`, `open_shen.game` for the game server). One
  package per crate. `open_shen` itself is the compiler's options package and `open_shen.proto`
  (with its `open_shen.proto.vNN` children) is the client protocol of `open-shen-proto`.
- Files: snake case, one per area (`payload.proto`, `node.proto`, `save.proto`).
- Messages: upper camel. A request is `<Operation>Req` and its reply `<Operation>Rsp`; a one-way
  message is `<Event>Notify`; a saved component is `<Component>CompBin` and its parts `<Thing>Bin`,
  following the official `PlayerItemCompBin` naming.
- Fields: snake case. Identifier fields are named after the newtype they become in Rust (`uid` is
  `Uid`, `server_id` is `ServerId`, `session_id` is `SessionId`). Instants are `<name>_ms`, unix
  milliseconds in `uint64`; durations are `<name>_ms` too.
- Enums: upper camel type, values prefixed with the shouty enum name, value 0 is `<ENUM>_NONE` and
  means unset. 011's `ReplyStatus` is an exception: its value 0 is `REPLY_STATUS_OK`, the status
  of every message that is not a failed reply (human). 015's `AuditKind` also gives 0 a real value
  (open question 1).
- Every `Rsp` has `int32 retcode = 1;` holding an `open_shen_types::Retcode` value, as the
  official server-only replies do (`SavePlayerDataRsp.retcode = 1`). A business failure is an OK
  reply carrying its retcode; a reply that needs text adds a `string reason` field, never the
  envelope's error text (human). `PingRsp` is the exception: it has only the two fields the human
  gave it, `incarnation` and `uptime` (011).
- One request message per subject; its reply type is fixed by the name.
- No well-known types (`google.protobuf.Timestamp` and friends), and no `import` of another
  crate's schema except `open_shen/common.proto` (agent). Everything shared goes through the
  common package, so the compiler needs one extern path, not a table.

Generated structs carry plain integers. The owning crate converts at its edge (`From` and
`TryFrom` between the generated struct and its typed model), so newtypes from 003_TYPES are what
logic sees; a raw `u32` uid never travels past the handler that decoded it.

### Evolution rules

These hold for every internal message, persisted or not:

1. A field number is never reused or renumbered. A removed field becomes
   `reserved <number>; reserved "<name>";`.
2. A field's type and label never change. A new meaning is a new field.
3. Adding fields is always safe. An older reader keeps them in `unknown_fields` and writes them
   back on re-encode (007's internal codec), so a server that relays a message does not strip what
   it does not know.
4. Enum values are only appended. Enums are open, so an unknown value survives a relay.
5. Fields never move into or out of a `oneof`.
6. Renaming a field or message is allowed (the wire uses numbers); renaming a subject is not.

They are enforced mechanically, by a checked-in lock file and a test (human: "Checked-in lock file
+ test"). Every package's `proto/schema.lock` lists its messages, field numbers, names, types and
labels and its enum values; each crate with schemas has one test,
`schema_matches_the_lock_file`, that calls `lock::check(<proto>/schema.lock, proto::SCHEMA_LOCK)`.
The test fails on any difference. `OPEN_SHEN_BLESS_LOCK=1 cargo test -p <crate>` rewrites the lock
when the change keeps rules 1 to 5, and refuses otherwise, so an additive change carries its lock
update in the same commit and a breaking one cannot land (007 has the comparison rules).

A lock covers every file of its `proto/` directory, so no file can sit outside one:

- `crates/open-shen-transport/proto/schema.lock`: `envelope.proto` (011), `tunnel.proto` (013),
  `payload.proto`, `offline_op.proto` (015) and every service file, among them `node.proto`
  (028, with `Endpoint`, `ServerStatus`, the `CommandTargetRule` enum, `CommandInfo`,
  `RegisterServerReq.commands = 2`, `ListCommandsReq`/`Rsp`, `RegisteredCommand` and
  `CommandServersReq`/`Rsp`), `dbgate.proto` (029, with 015's dead-letter messages, `DeadLetter`,
  `TrimOfflineOpsReq.dead = 3`, `TrimOfflineOpsRsp.parked = 3` and `DeleteBlocksRsp.deleted`),
  `gate.proto` (026, `FieldRemapEntry`, `ProtoRemapReq`/`Rsp`, `ProtoClearRemapsReq`/`Rsp` and
  `ProtoLoadSchemaReq`/`Rsp`), `sdk.proto` (023, with its `ReplacePermissions*`, `Setting*` and
  `Audit*` messages), `admin.proto` (035) and `game.proto` (033). There is no `dispatch.proto`:
  its one message, `GateHeartbeatNotify`, was retired by 025#6 and removed with its lock entry.
- `crates/open-shen-common/proto/schema.lock`: `common.proto`.
- Each logic crate's lock: its `save.proto`.
- `src/open-shen-multi/proto/schema.lock`: `store.proto` (036 and 037), `MailboxBin.applied_op_seq`,
  `GlobalMailBin.created_before_ms`, the `CalendarBin` entries and `RoomBin` included.

Because of these, servers built from different revisions of the internal schemas interoperate, and
a region can upgrade one server at a time.

### Client messages inside internal messages

Base numbering and `MessageKind` values are stable across builds (008: stable command ids and the
base lock), so a client message carried between servers means the same thing to every build that
knows it. Mixed builds interoperate, and a protocol change does not restart gate, game and multi
together.

- Internal schemas never import client schema files.
- A broker message that must carry a client message (multi asking a game server to push a notify
  to a player, for example) uses `GamePayload`: the command's stable kind and its base-numbered
  body.
- A receiver built before the command existed gets `GamePayloadError::UnknownKind`, logs it and
  drops the message; a receiver missing a newer base field decodes the rest and drops that field.
  Nothing is compared or refused when a tunnel opens or a server registers.
- Persisted messages never contain `GamePayload` or anything base-numbered: the client schema
  belongs to the protocol repository, not to the crate that would save it (001).

### The two heads and `GamePayload`

The official servers put one `PacketHead` on every packet, client and internal, with 23 fields.
Open Shen splits it (agent):

- Broker messages carry 011's `Envelope`: sender kind, id, incarnation and region, trace id, the
  uid the message is about, reply status and error text. The body is the subject's message,
  outside the envelope.
- Tunnel frames carry 013's fixed binary header: `message_kind` (`MessageKind::to_u16`),
  `session_id` and `client_seq`, then the base-numbered body, all inside the tunnel's TLS stream.
  The header is not protobuf, so it is not bound by the rules here; 013 pins it with its own golden
  tests.

Where the official fields went:

- `user_session_id`: the tunnel header's `session_id`. `user_id` and `home_user_id`: the game maps
  sessions to uids itself; on the broker, `Envelope.uid`.
- `client_sequence_id`: the tunnel header's `client_seq`; a reply echoes its request's.
- `sender_app_id`, `source_service`: `Envelope.sender_kind`, `sender_id`, `sender_incarnation`.
- `rpc_id`: the broker's own request and reply correlation (011, 012).
- `sender_load`: the registration heartbeat (028_NODE), not every message.
- `target_service`, `service_app_id_map`, the thread index fields: subjects and the tunnel replace
  them; nothing is carried.

```proto
// crates/open-shen-transport/proto/payload.proto
syntax = "proto3";
package open_shen.transport;

// A client command inside a broker message.
message GamePayload {
  uint32 kind = 1;   // MessageKind::to_u16, the stable command id
  bytes body = 2;    // Packet::encode_base
}
```

```rust
// open-shen-transport, the only code that builds or reads one.
impl GamePayload {
    pub fn from_packet(packet: &open_shen_proto::Packet) -> Self;
    pub fn to_packet(&self) -> Result<open_shen_proto::Packet, GamePayloadError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GamePayloadError {
    #[error("kind {0} is not a command in this build")]
    UnknownKind(u32),
    #[error("decoding {kind:?}: {source}")]
    Decode { kind: open_shen_proto::MessageKind, source: open_shen_protobuf::DecodeError },
}
```

This makes `open-shen-transport` depend on `open-shen-proto` with no version features (agent); 013
already needs `MessageKind` from it.

### Declaring a save blob

A logic crate with saved state adds its schema, its lock file and one `PersistEntry` (021), whose
`save` and `load` encode and decode the crate's own message:

```
crates/open-shen-player-core/
  build.rs           InternalBuild::from_cargo_env("proto")
  proto/save.proto
  proto/schema.lock
  src/proto.rs       include!(concat!(env!("OUT_DIR"), "/open_shen.player_core.rs"));
```

```proto
syntax = "proto3";
package open_shen.player_core;

message ItemCompBin {
  map<uint32, StackBin> stacks = 1;   // item id to its stack
}

message StackBin {
  uint64 guid = 1;
  uint32 count = 2;
}
```

```rust
pub const ITEMS: PersistEntry = PersistEntry {
    tag: "player-core/items",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<ItemStacks>(cx),
    save: save_items, // builds an ItemCompBin, then Message::encode
    load: load_items, // ItemCompBin::decode, then inserts ItemStacks on the player
};
```

Stackable materials are one map component on the player entity (human: "Equipment as entities,
materials as a map"), 055's `ItemStacks`; weapons and relics are entities with their own tag.

- The tag string (015's grammar) never changes once released.
- Additive changes need no version bump. A change in meaning (units, a field's interpretation)
  bumps `schema` and adds a `MigrationStep` (015_SAVE_FORMAT, 021_ECS_PERSIST_MOVE).
- The lock test catches a renumbering before it reaches a player's save; every persisted message
  also gets a golden test in its owning crate, which pins the bytes the lock does not.

## Persistence

No saved state of its own. Rules for persisted messages, on top of the evolution rules: they live
in the crate that owns the data (cross-server persisted messages in transport, shared shapes in
`open-shen-common`, above); they never embed client messages, `GamePayload` or `MessageKind`
values; each is covered by its package's lock file and has a golden test; semantic changes bump
the component version in 015_SAVE_FORMAT's envelope.

## Events and intents

None.

## Packets

No client packets. The tunnel carries base-numbered client messages under 013's frame header, and
`GamePayload` carries them over the broker; which commands travel where is decided by the plans
that send them.

## Data

None.

## Tests

In `open-shen-transport`:

- `game_payload_encoding_matches_the_golden_bytes` (pins field numbers 1 and 2)
- `game_payload_round_trips_a_packet_through_base_encoding`
- `game_payload_with_an_unknown_kind_is_rejected`
- `transport_messages_keep_fields_added_by_a_newer_build_on_re_encode` (a hand-built
  `GamePayload` with an extra field 9, decoded and encoded back to the same bytes)
- `schema_matches_the_lock_file`

In `open-shen-common`:

- `schema_matches_the_lock_file`
- `vec_bin_converts_to_and_from_vec3`
- `vec_bin_encoding_matches_the_golden_bytes`
- `item_count_converts_to_and_from_the_types_item_count`
- `item_count_encoding_matches_the_golden_bytes`

The envelope's golden tests are 011's and the frame header's are 013's. Every crate that declares
schemas adds `schema_matches_the_lock_file`, and every persisted message adds
`<message>_encoding_matches_the_golden_bytes`.

In-game checks: none. Internal messages are only observable through the features built on them,
which carry their own checks (013_TRANSPORT_TUNNEL, 029_DBGATE, 031_GAME_LOGIN_SAVE).

## References

- hk4e-sources: `framework/common/minet/net_tools/src/pb/packet_head.pb.cc` (official
  `PacketHead` members: session, user, sender app, rpc id, load, service map).
- hk4e-sources: `framework/common/minet/net_tools/src/packet.cpp` (same frame between servers).
- hk4e-sources: `hk4e_proto/src/define.pb.cc` (official `ServiceType`, replaced by 011's
  `ServiceKind`).
- hk4e-sources: `hk4e_proto/src/server_only/cmd_player.server.pb.cc` (`SavePlayerDataReq`,
  `SavePlayerDataRsp` with `retcode = 1`).
- hk4e-sources: `hk4e_proto/src/server_only/bin.server.pb.cc` (`PlayerDataBin` and the
  `Player*CompBin` naming).
- Starlight: `Libraries/Starlight.Rpc/Protobuf/` (service schemas, one file per area),
  `Libraries/Starlight.Rpc/RpcSubjects.cs` (subject per message).
- Starlight: `Libraries/Starlight.Rpc.Tunnel/TunnelMessage.cs`, `RpcTunnel.cs` (tunnel message
  identity by cmd id).
- Starlight-Protocol: `Starlight.Protocol.Base/extra.proto` (`PlayerPacketNotify`,
  `DisconnectNotify`, Starlight's tunnel messages).

## Tasks

- [x] Create `crates/open-shen-common` with its `Cargo.toml` (`links`), `build.rs`,
  `proto/common.proto`, `src/lib.rs` and agent index in one change; add it to
  `[workspace.dependencies]` in sorted position.
- [x] Write the `open-shen-common` tests with `todo!()` conversions, watch them fail, implement;
  bless its first lock.
- [x] With 011's `build.rs` and `src/proto.rs` in place, add `proto/payload.proto` and the
  `open-shen-proto` dependency (no version features).
- [x] Write the `GamePayload` tests with `todo!()` bodies for `from_packet` and `to_packet`, watch
  them fail, implement; bless the transport lock.
- [x] Report to the lead that service plans (023, 025, 026, 028, 029, 035, 036, 037) and every plan with
  a `save.proto` follow these rules, including the lock test, and that 001's crate table needs the
  `open-shen-common` row.
- [x] Full gate from `rust.md`.

## Open questions

1. 015's `AuditKind` has `AUDIT_KIND_NICKNAME = 0`, a real value, against the `<ENUM>_NONE` rule.
   Renumber it behind an `AUDIT_KIND_NONE = 0`, or record a second exception?

## Progress

- [11-16-2026] (09:17:32) M1 slice. Built `crates/open-shen-common`: `links = "open_shen_common"`,
  `build.rs` printing `proto_dir` metadata, `proto/common.proto` with `VecBin`, `CountBin` and
  `ItemCount`, the blessed `proto/schema.lock`, `From` conversions to `open_shen_types::Vec3` and
  `ItemCount`, and the listed tests, all seen failing on `todo!()` first except the codec-only
  golden test. Added `count_bin_encoding_matches_the_golden_bytes`, which the Tests list omits
  but the persisted-message rule asks for. The conversions and lock test live in `src/lib.rs`.
- Not built: `payload.proto`, `GamePayload`, its error type and its five tests. Their task waits
  on 011's transport `build.rs` and `src/proto.rs`, and `open-shen-transport` is still an empty
  crate on this branch.
- 001's crate table already carries the `open-shen-common` row.
- [11-16-2026] (09:21:20) Review fixes. Added
  `links_metadata_yields_the_env_name_the_compiler_reads`, which pins `links`, the `proto_dir`
  metadata key, `common.proto` and the compiler's `DEP_OPEN_SHEN_COMMON_PROTO_DIR`; seen failing
  with `links` and the key renamed. Saw
  `count_bin_encoding_matches_the_golden_bytes` fail with `CountBin.value` renumbered to 3. The
  gate passed for the M1 slice only, so the gate task stays open until tasks 3 and 4 land.
- [11-16-2026] (10:14:23) Critique fix. Replaced
  `links_metadata_yields_the_env_name_the_compiler_reads`, which string-matched another crate's
  source, with the `open-shen-protobuf-fixtures-linked` fixture: a crate depending on the real
  `open-shen-common` whose build script resolves the common import through
  `InternalBuild::from_cargo_env`. Saw its build fail with the `proto_dir` key renamed and with
  `links` renamed.
- [11-16-2026] (12:29:01) From 011's agent, on the human's answers: `ReplyStatus` value 0 stays
  `REPLY_STATUS_OK` as the one exception to the `<ENUM>_NONE` rule; a reply that needs text gets a
  `string reason` field; `PingReq` and `PingRsp` live in the common package, built in
  `common.proto` with its lock reblessed.
- [11-16-2026] (12:39:58) From 011's agent, on review: `PingRsp`'s second field is `uptime`, as the
  human named it, and the message is recorded as the exception to the `retcode = 1` rule. The
  naming rule no longer calls `ReplyStatus` the one exception; 015's `AuditKind` is open question
  1 again.
- [11-17-2026] (21:33:46) From 025's fix round: `dispatch.proto`'s `GateHeartbeatNotify` is
  retired (human answer 025#6); removing the file and its lock entry is left to the transport
  owner.
- [11-17-2026] (22:21:47) Post-merge cleanup: `dispatch.proto` and its `GateHeartbeatNotify` are
  removed from `open-shen-transport` with their lock entry, so the transport lock's list no longer
  names them. This settles the 21:33:46 note.
- [11-18-2026] (19:51:45) Built `proto/payload.proto`, `GamePayload::from_packet` and `to_packet`
  and `GamePayloadError` in `open-shen-transport`'s `src/payload.rs` (the crate already depended on
  `open-shen-proto`), with the four listed tests and the transport lock reblessed. The round trip
  and unknown kind tests failed on `todo!()`; the golden and newer field tests, which pin the schema
  rather than the code, failed with `kind` renumbered to 3; the lock test failed before the rebless.
  A kind above `u16::MAX` is `UnknownKind` too. Full gate passed on the whole workspace.
