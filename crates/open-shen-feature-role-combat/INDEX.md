# Index of `open-shen-feature-role-combat/`

The Imaginarium Theater ("role combat" in the client), player side (plan 082): the current
season, the cast pick that starts a run, the acts it rolls, the events between them, the act
settle, the season's record with its round rewards, and the save parts.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_role_combat`.
- `proto/save.proto`: Save messages of the run (`RoleCombatCompBin`) and the season's record
  (`SeasonRecordBin`); pinned by `proto/schema.lock`.
- `src/echo/mod.rs`: Envisaged Echoes: `Echoes` (keys held, the season's best act and claimed keys, each
  stage's progress) and its rules: opening, claiming and paying keys, `next_phase`, `phases_behind`.
- `src/echo/handlers.rs`: `CharMasterDataNotify` in the login burst and on each change, the key, unlock,
  viewed, mark and preview requests, and `on_run_ended`, which `close_run` calls.
- `src/echo/persist.rs`: The `feature-role-combat/echo` save part.
- `src/echo/trial.rs`: `EchoRun`, a stage under way: `check_echo`, `begin_echo`, `echo_team`,
  `echo_waves`, the phase and restart steps, and `on_echo_won`, which pays the first clear.
- `src/event/blessing.rs`: The Brilliant Blessings: `next_steps`, the Blessing Level, and
  `ActBlessings`, the ability groups and server global values the owned ones put on an act's team.
- `src/event/chance.rs`: The Mystery Caches: `Run::offered_chances` (the plain or rare ones whose
  every effect we apply and which would do something now) and `open_chance`, which applies one and
  returns its results.
- `src/event/handlers.rs`: The requests between acts, each answered after the 312 it causes: the
  reward avatar pick (666) and refresh (614), event select (25191), event detail (6253), the card
  pick (26711), draw again (3156) and skip (22557).
- `src/event/mod.rs`: `Event`, `CardKind` and `Card`; the queue a run draws, opening an event for
  its cost and taking one of its cards; `sample`, a few different items at random.
- `src/event/popup.rs`: `CacheResult`, what an effect of a cache did, and the notifies behind the
  client's popups: the effect list, a cache's results and an event's refund.
- `src/fight/level.rs`: `Act`, the levels a round offers from its fight rule (`roll_fights`), the
  arcana rules and an act's opponent level.
- `src/fight/mod.rs`: For the game's seam: `act_dungeon`, `begin_act`, `arrive_in_act`,
  `leave_act`, `act_under_way`, `has_run`, `season_over`, `act_blessings` and `act_team`; `check_fight_team`, a
  24372 team against the Principal Cast and its vigor.
- `src/fight/settle.rs`: `ActOutcome`, `ActReport` and `on_act_settled`: a won act's coin paid once,
  the run moved on, and the `RoleCombatSettleInfo` of `DungeonSettleNotify`.
- `src/fight/target.rs`: An act's star targets (time, kills, monolith HP, reactions), counted by
  `count_reaction` and `count_kill` and judged at the settle.
- `src/fight/wave.rs`: `act_fight` for the game's seam: the act's group, `ActRule`, countdown and
  `ActWaves`, its opponents in waves or as a stream.
- `src/handlers.rs`: 312 and 163 at login and after a run change, the enter page and its two
  lists, the cast pick, the act team, the fallbacks of a build without the game's dungeon seam,
  `change_coin`, `reset_run`, `clear_finished_run` and `surrender`.
- `src/lib.rs`: `PLUGIN` (`feature-role-combat`), `OPEN_STATE` (4700), the burst rank 7000 and
  the ids `ScheduleId`, `DifficultyId`, `TrialAvatarId`.
- `src/persist.rs`: The `feature-role-combat/run` and `feature-role-combat/record` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record/claim.rs`: The reward claims, each paid once: a round of the season's best run (5824),
  its starred acts (29629), and the first time a round was reached in any season (26127).
- `src/record/mod.rs`: `SeasonRecord`, the season's best run and taken rewards, and `close_run`,
  which counts an ended run.
- `src/run/cast.rs`: `CastSource`, `Cast` (Principal and Alternate halves), `Member` with its
  vigor, and `validate_cast` over a 5537 pick list.
- `src/run/guest.rs`: `lend_guests`, the run's trial guests lent so the team page can list them.
- `src/run/mod.rs`: `RunState`, `Fight`, `TarotAct`, `Effects` and `Run`: its start, its next act,
  a won act moving it on, the alternates offered after it; the `RoleCombat` player component.
- `src/schedule.rs`: `season_at` and `CurrentSeason`, the shared season rule over the client table.
- `src/testing.rs`: Test-only Theater tables and `Harness`: one player owning two avatars.
- `src/watchers.rs`: `ROLE_COMBAT_FINISH_ROUND` for player-watcher, at each won round and as a run ends.
- `src/wire.rs`: The run (312) and the season (163) as the client reads them.
