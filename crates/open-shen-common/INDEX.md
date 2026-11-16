# Index of `open-shen-common/`

The `open_shen.common` internal protobuf package: shapes several crates' schemas share, with
conversions to `open-shen-types`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`; hands the directory to dependents through `links`
  metadata (`DEP_OPEN_SHEN_COMMON_PROTO_DIR`).
- `proto/common.proto`: `VecBin`, `CountBin`, `ItemCount`; saves embed them, so they never change
  shape.
- `proto/schema.lock`: Lock for `common.proto`.
- `src/lib.rs`: `From` between `VecBin` and `Vec3`, and between the proto and types `ItemCount`;
  lock, `links` contract, conversion and golden-byte tests.
- `src/proto.rs`: Includes the generated `open_shen.common.rs`.
