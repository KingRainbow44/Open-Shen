# Index of `src/`

The compiler's modules: the schema front end, one emitter per generated part, and the lock files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `correlate.rs`: `BaseView` (base names, shapes and options, from the IR or a descriptor set);
  pairs a version's messages and fields with it by marker-stripped name and `alts`; shape,
  referent, mask, payload and cmd id checks; produces the version `Numbering` and `Pairing`.
- `diag.rs`: `Diagnostic`, `Severity`, `Scope`, `DiagnosticKind` and the per-build collector.
- `emit/codec.rs`: `len_`, `encode_`, `merge_`, `fresh_` per message for one numbering: packed
  repeats, maps, oneofs, masks, entity id shifts, typed payloads, drop counting, remap gate calls,
  unknown fields (a version's back to that version only, carried through base).
- `emit/dynamic.rs`: `DescriptorSet` statics (base and per version, with command ids, the
  shared flag and `alts`) and `to_dynamic` / `from_dynamic` bodies.
- `emit/facade.rs`: `Version` over the enabled version crates, client version and first packet
  lookups, `load_schema` behind the host's `runtime-schema` feature.
- `emit/mod.rs`: Indenting `Writer`, `Paths` (where generated code finds types and codecs).
- `emit/packet.rs`: `MessageKind`, `Packet`, `Command`, `StandaloneRef`, `ProtoError`, the
  `EncodeDrops` re-export, `ClientCode`, `ENTITY_MAX_INDEX`, `client_entity_mark` per manifest
  version, `SCHEMA_LOCK`.
- `emit/types.rs`: Structs, open enum newtypes (with `all`, `short_name` and `from_name`), oneof
  and payload enums, `Message` impls.
- `emit/version.rs`: One version crate: constants, cmd id tables, `decode`, `encode`,
  `encode_standalone`, `encode_drops`, `remap`, `clear_remaps`, `remap_len`, `remap_encode`,
  `remap_merge`, `install_schema` and the loaded schema's cmd ids ahead of the compiled tables.
- `ir/boxing.rs`: Recursion detection (Tarjan's SCC); which singular message fields become `Box`.
- `ir/mod.rs`: Schema IR from a protox `DescriptorPool`: roles, Rust paths, labels, option
  placement, command id and entity id checks, scope collisions, enum lookup names.
- `ir/payload.rs`: `payload_by` checks and resolution into `PayloadIr` variants.
- `lib.rs`: Public API (`ProtocolBuild`, `Part`, `InternalBuild`, `Report`, `emit_cargo`) and the
  per-part pipelines; base's `SHARED_FILES`.
- `load/mod.rs`: Reads proto directories, the in-memory resolver serving `open_shen/options.proto`
  and `open_shen/common.proto`, every file passed through `spelling::normalize`, version and
  internal import rules.
- `load/options.proto`: The bundled `open_shen.*` custom options.
- `load/spelling.rs`: The reference pipeline syntax, `// CmdId: N` and bare `[mask = "..."]`,
  rewritten to `(open_shen.cmd_id)` and `(open_shen.mask)` before protox resolves options; a
  `CmdId:` line anywhere but directly above a message is an error.
- `lock.rs`: Schema lock rendering, `compare` against the evolution rules, blessing, `check`,
  `unreserve` behind `OPEN_SHEN_UNRESERVE_LOCK`.
- `manifest.rs`: `protocol.toml` and `client_codes.toml` types and validation, entity id limits.
- `mask.rs`: The `(open_shen.mask)` expression parser.
- `names.rs`: Marker stripping, Rust identifiers and keywords, enum prefix stripping, the prefix
  enum values share, codec names.
- `runtime.rs`: Feature `runtime`: `load_version_schema`, `CompiledVersion`, `LoadOutcome`,
  `LoadReport`, `LoadError`; the base view of a descriptor set, unpaired base messages kept as
  compiled, shared ones numbered as base, version-only messages appended after base's.
