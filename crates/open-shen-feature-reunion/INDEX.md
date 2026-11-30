# Index of `open-shen-feature-reunion/`

Stellar Reunion, player side (plan 084): official 3.4's returnee event over the 3.4 tables the 7.2
client ships: eligibility and activation, the daily sign-in, the mission watchers, score and
breakpoints, and the daily-limited resin privilege.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_reunion`.
- `proto/save.proto`: Save messages `ReunionCompBin`, `ActiveBin`, `SignInBin`, `MissionBin`,
  `PrivilegeBin`; pinned by `proto/schema.lock`.
- `src/config.rs`: `Rules` (`CONST_VALUE_REUNION_PARAM`'s cooldown, absence and duration days),
  `current_schedule` (the only schedule row), `PrivilegeKind`, `level_in_range` and
  `watcher_set` (a group's live watchers the player's level allows).
- `src/handlers.rs`: The `Login` hook (a finished reunion settled with `ReunionSettleNotify`, an
  eligible player activated with `ReunionActivateNotify`, the mission watchers re-added, the
  sign-in and privilege refreshed, the settle timer started), the daily refresh
  (`ReunionDailyRefreshNotify`), `WatcherProgressed` for `Reunion` watchers
  (`UpdateReunionWatcherNotify`), the brief, sign-in, mission and privilege requests and their
  claims, and `use_privilege` with `ReunionPrivilegeChangeNotify`.
- `src/lib.rs`: `PLUGIN` (`feature-reunion`), `privilege_valid` and `use_privilege` for the
  statue and blossom claims.
- `src/persist.rs`: The `feature-reunion/reunion` save part.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record.rs`: `Reunion` (the last activation and the `Active` reunion with its `SignIn`,
  `Mission` and `Privilege` records), `eligible` (official `isCanActivateReunion`, the previous
  login standing in for the last logout), `open_day_start`, and `Active`'s official steps:
  `start`, `auto_sign_in`, `refresh_privilege`, `remaining_privilege`, `privilege_matches`, the
  sign-in, watcher and breakpoint claim checks and marks, `has_sign_in_reward`,
  `has_mission_reward` and `watcher_finished`.
