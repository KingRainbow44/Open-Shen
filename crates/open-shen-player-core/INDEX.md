# Index of `open-shen-player-core/`

The player side's core logic crate: the player entity's own components, its props and profile,
the shared `PlayerEvent` and the player-to-world intents.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.player_core`.
- `proto/save.proto`: Save messages `BasicCompBin`, `ProfileBin`, `ContentAuditBin`,
  `ResinRecordBin`; pinned by `proto/schema.lock`.
- `src/basic/`: The `player-core/basic` part, indexed in `src/basic/INDEX.md`.
- `src/event.rs`: `PlayerEvent`, `PlayerEventKind`, `ProfileField`, `emit_player`.
- `src/intent.rs`: Shared intents `TransferPlayer`, `HealAvatar`, `AddAvatarEnergy`,
  `ReviveAvatar`, `AddServerBuff`, `DelServerBuff`, `RequestSave`, `SubmitAudit`, `SendMail`,
  `SendOverflowMail`, `EnterDungeon`, and the `OutgoingMail` shape.
- `src/lib.rs`: `PLUGIN`.
- `src/proto.rs`: Generated `open_shen.player_core` messages and the lock test.
