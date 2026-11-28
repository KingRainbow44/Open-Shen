# Index of `open-shen-feature-role-combat/`

The Imaginarium Theater ("role combat" in the client), player side (plan 082): the current
season, the cast pick that starts a run, the run's save part and the data notify.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_role_combat`.
- `proto/save.proto`: Save messages `RoleCombatCompBin`, `RunBin`, `CastBin`; pinned by
  `proto/schema.lock`.
- `src/cast.rs`: `CastSource` (own avatar or trial guest) and `validate_cast` over a 5537 pick list.
- `src/handlers.rs`: `RoleCombatDataNotify` at login and after a run change, the login drop of an
  ended season's run and the `RoleCombatCoin` prop, `RoleCombatSelectAvatarReq` starting a run.
- `src/lib.rs`: `PLUGIN` (`feature-role-combat`), `OPEN_STATE` (4700), the burst rank 7000 and
  the ids `ScheduleId`, `DifficultyId`, `TrialAvatarId`.
- `src/persist.rs`: The `feature-role-combat/run` save part.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/run.rs`: `RunState` (the 7.2 run state and its wire values), `Run` and `Run::start`, the
  `RoleCombat` player component.
- `src/schedule.rs`: `current_schedule`, the season whose window holds now.
- `src/testing.rs`: Test-only Theater tables and `Harness`: one player owning two avatars.
