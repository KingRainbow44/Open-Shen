# Index of `open-shen-feature-reunion/`

Stellar Reunion, player side (plan 084): official 3.4's returnee event over the 3.4 tables the 7.2
client ships: eligibility and activation, the daily sign-in, the mission watchers, score and
breakpoints, and the daily-limited resin privilege. Off by default: out of `all-logic`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_reunion`.
- `proto/save.proto`: Save messages `ReunionCompBin`, `ActiveBin`, `SignInBin`, `MissionBin`,
  `PrivilegeBin`, `GiftClaimsBin`; pinned by `proto/schema.lock`.
- `src/config.rs`: `Rules` (`CONST_VALUE_REUNION_PARAM`'s cooldown, absence and duration days),
  `current_schedule` (the only schedule row), `PrivilegeKind`, `level_in_range`, `watcher_set` (a
  group's live watchers the player's level allows), `v2_watcher_set` (the only V2 schedule's
  watcher group), `GiftRules` (`CONST_VALUE_REUNION_WP_PARAM`), `gift_watcher_set`, `gift_target`,
  `gift_completions`, `gift_reward_group`, `v2_watcher_type_code` and `gift_finish_code` (an area watcher counts only
  in the schedule's locales); pack tests (`OPEN_SHEN_TEST_PACK`) that the schedule's mission and
  the gift tasks reach their last breakpoints, that the V2 schedule picks the 7.2 locales and that
  the V2 page rows name V2 watchers.
- `src/handlers.rs`: The `Login` hook (settle, activate, the gift tasks, the mission's and the V2
  schedule's watchers, sign-in, privilege, settle timer; a relogin skips them), the burst's owed
  `ReunionSettleNotify` and `ReunionActivateNotify`, the daily refresh, the settle timer,
  `WatcherProgressed` for `Reunion` watchers and for `ReunionV2` ones (the gift tasks'
  `REUNION_FINISH_WATCHER`) and for `ReunionV2Gift` ones (`ReunionGiftsNotify` once per completion, from
  the burst on), the brief, sign-in
  and mission requests and claims, the sign-in claim of every day, the Reunion Gifts task and
  breakpoint claims with the gifts info, and `use_privilege`.
- `src/lib.rs`: `PLUGIN` (`feature-reunion`, burst rank 4500), `ReunionReads` (the seam's relogin
  read), and `privilege_valid` and `use_privilege`, which the game seam's privilege read and the
  statue and blossom claims call (DUN-96, WLD-397).
- `src/persist.rs`: The `feature-reunion/reunion` save part.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record.rs`: `Reunion` (the last activation, the last gifts unlock and the `Active` reunion
  with its `SignIn`, `Mission` and `Privilege` records, gifts flag and counted V2 finishes,
  `GiftClaims`), `eligible` (official `isCanActivateReunion`, the previous login standing in for
  the last logout), `gifts_eligible`, `open_day_start`, `Active`'s official steps: `start`,
  `auto_sign_in`, `refresh_privilege`, `remaining_privilege`, `privilege_matches`, the sign-in,
  watcher and breakpoint claim checks and marks, the sign-in claim of every day, the gift task and
  breakpoint claims, `has_sign_in_reward`, `has_mission_reward` and `watcher_finished`, and the
  agent pick `v2_finish_report` (084 "Reunion Gifts").
