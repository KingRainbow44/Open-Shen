# Index of `open-shen-feature-reunion/`

Stellar Reunion, player side (plan 084): official 3.4's returnee event over the 3.4 tables the 7.2
client ships: eligibility and activation, the daily sign-in, the mission watchers, score and
breakpoints, and the daily-limited resin privilege. Off by default: out of `all-logic`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_reunion`.
- `proto/save.proto`: Save messages `ReunionCompBin`, `ActiveBin`, `SignInBin`, `MissionBin`,
  `PrivilegeBin`; pinned by `proto/schema.lock`.
- `src/config.rs`: `Rules` (`CONST_VALUE_REUNION_PARAM`'s cooldown, absence and duration days),
  `current_schedule` (the only schedule row), `PrivilegeKind`, `level_in_range`, `watcher_set`
  (a group's live watchers the player's level allows) and `v2_watcher_set` (the only V2
  schedule's watcher group); pack tests (`OPEN_SHEN_TEST_PACK`) that the schedule's mission
  reaches its last breakpoint and that the V2 schedule picks the 7.2 locales.
- `src/handlers.rs`: The `Login` hook (settle, activate, the mission's and the V2 schedule's
  watchers, sign-in, privilege, settle timer; a relogin skips them), the burst's owed
  `ReunionSettleNotify` and `ReunionActivateNotify`, the daily refresh, the settle timer,
  `WatcherProgressed` for `Reunion` watchers, the brief, sign-in and mission requests and claims,
  and `use_privilege`.
- `src/lib.rs`: `PLUGIN` (`feature-reunion`, burst rank 4500), `ReunionReads` (the seam's relogin
  read), and `privilege_valid` and `use_privilege`, which the game seam's privilege read and the
  statue and blossom claims call (DUN-96, WLD-397).
- `src/persist.rs`: The `feature-reunion/reunion` save part.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record.rs`: `Reunion` (the last activation and the `Active` reunion with its `SignIn`,
  `Mission` and `Privilege` records), `eligible` (official `isCanActivateReunion`, the previous
  login standing in for the last logout), `open_day_start`, and `Active`'s official steps:
  `start`, `auto_sign_in`, `refresh_privilege`, `remaining_privilege`, `privilege_matches`, the
  sign-in, watcher and breakpoint claim checks and marks, `has_sign_in_reward`,
  `has_mission_reward` and `watcher_finished`.
