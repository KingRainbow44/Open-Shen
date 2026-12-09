# Index of `open-shen-protobuf-fixtures/`

Test-only crates whose build scripts run the protobuf compiler over synthetic schemas, laid out
as the real protocol is: a base crate, one crate per version and this facade.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `base/`: `open-shen-protobuf-fixtures-base`, `Part::Base`; `proto/cmd.proto` (base),
  `proto/define.proto` (shared), `proto/schema.lock` and `tests/lock.rs`.
- `build.rs`: `Part::Facade` over the enabled `v98` and `v99` features.
- `common/`: Stand-in for `open-shen-common`, package `open_shen.common`, with its lock and
  lock test.
- `internal/`: `InternalBuild` over `proto/grant.proto`, importing the common package; its lock
  and re-emission tests.
- `linked/`: `InternalBuild::from_cargo_env` over `proto/drop.proto`, importing the real
  `open-shen-common` through its `links` metadata; a golden-byte test.
- `protocol.toml`: Fixture manifest: `v98` (entity id shift 21) and `v99` (shift 27).
- `tests/golden.rs`: Golden bytes for both numberings, masks, entity ids, tables and errors; enum
  name lookup.
- `tests/payload.rs`: Typed embedded payloads, the raw payload delivery rule and its drop count.
- `tests/reflect.rs`: The reflective encoder against the compiled codecs for every message, and
  a shared message's unknown fields crossing the reflective base path raw.
- `tests/remap.rs`: Live field remaps on `v99`, serialised with a mutex.
- `tests/runtime.rs`: Feature `runtime-schema`: runtime-loaded `v98` and `v99` against zeroed
  compiled sets, refused loads (shape mismatch, empty directory, first packet without a cmd id),
  an installed schema giving a missing command a cmd id, renumbering a field, moving and
  reassigning compiled cmd ids, keeping a stripped one, leaving omitted commands and first packets
  compiled, and first packet candidates following the loaded table.
- `v98/`: `open-shen-protobuf-fixtures-v98`: shuffled numbers, masks, a marker-named message,
  `client_codes.toml`, no `OnlyInV99Req`, no `EntityMoveInfo`, and a `PayloadNode` without its
  payload field; cmd ids and masks in both the option and the reference pipeline spellings.
- `v99/`: `open-shen-protobuf-fixtures-v99`: shuffled numbers and a version-only field.
