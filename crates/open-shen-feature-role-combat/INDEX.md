# Index of `open-shen-feature-role-combat/`

The Imaginarium Theater ("role combat" in the client), player side (plan 082): the current
season, the cast pick that starts a run, the run's save part and the data notify, the act team,
the act's dungeon, the stage quit, the act settle and coin changes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_role_combat`.
- `proto/save.proto`: Save messages `RoleCombatCompBin`, `RunBin`, `CastBin`; pinned by
  `proto/schema.lock`.
- `src/claim.rs`: the three reward claims (29629, 5824, 26127), each answered: refused while 4700
  is closed or off season, else `ROLE_COMBAT_NOT_RECORD` with nothing granted.
- `src/fight/mod.rs`: `check_fight_team`, a 24372 act team against the run's cast, `act_dungeon`,
  the run's current act's dungeon from `Server/RoleCombatAct.json` for the game's seam, while the
  open state is on, the run's season runs and the run is in a ready state, `season_over` (no
  season current, or not the run's, for the seam's lounge quit), `begin_act`,
  `arrive_in_act` (312 in `READY_ENTER_FIGHT` once the fight starts), `leave_act` (a run
  waiting on all finish then `ALL_FINISH`, with its 312), `act_under_way` (the act's fight for
  the seam) and `has_run` (a run kept, finished or not, for the seam's Continue Combat), `act_team`
  (the kept team as cast slots, none when one has no slot), `roll_levels` (each act's level by
  weight from `Server/RoleCombatActRoll.json`), `act_row` (the rolled level's row, else the
  first; the run's season, else season 0) and `act_coin` (the row's entries), `level_list` and
  `cur_level` (the run's acts and current act for 312), `won_rounds` (312's field 1, its act less
  one), `team_avatar_list` (the act team page's own cast by guid for 312); `arrive_in_act` also
  resets the act's reaction targets.
- `src/fight/settle.rs`: `ActOutcome` and `on_act_settled`, a won act's coin paid once and the run
  moved to the next act (a refused coin keeps it), and the `RoleCombatSettleInfo` the seam puts
  in `DungeonSettleNotify`, with the act's reaction targets at 5.
- `src/fight/target.rs`: `ReactionKind` (the target codes 1 to 11), `reaction_target` over a
  `TRIGGER_ELEMENT_REACTION` row's params, `act_targets` (the act level's reaction targets),
  `count_reaction` for the game's seam, and `settled_targets` (677's target list with each
  target's entry coin).
- `src/fight/wave.rs`: `ActWaves`, an act row's monster waves in order (summons left out), each
  spawned through the caller (a wave spawning nothing counts as cleared, `NextWave`) and cleared
  once its last spawned monster is gone, the monsters still up in a group for its reload, and
  `act_waves` (the fight's row's waves for the game's seam).
- `src/handlers.rs`: `RoleCombatDataNotify` at login and after a run change,
  `RoleCombatScheduleDetailNotify` (163, while 4700 is open: at login, after a cast pick, a won
  act, the lounge's clear and a surrender), the login drop of an
  ended season's run, `RoleCombatOpenPageReq` answered with the run
  (the refusals of a closed open state or no current season), `RoleCombatSelectAvatarReq`
  starting a run (a finished one replaced) with its acts' levels rolled, its `INIT` coin, 312
  (the run in `READY_SELECT_CARD`) and 163,
  `RoleCombatSetFightTeamReq` keeping an accepted team on the run, the fallbacks of `RoleCombatStartFightReq` (refused) and
  `RoleCombatQuitStageReq` (answered, nothing moved) for a build without the game's dungeon seam,
  `change_coin` with `RoleCombatCoinChangeNotify`, `reset_run` (the console's `rolecombat
  reset`), `clear_finished_run` (the seam's lounge entry dropping a finished run, then 163) and
  `surrender` (the seam's End Challenge and check end: `RoleCombatSurrenderRsp` with the run-end
  summary, then the run dropped and 163).
- `src/lib.rs`: `PLUGIN` (`feature-role-combat`), `OPEN_STATE` (4700), the burst rank 7000 and
  the ids `ScheduleId`, `DifficultyId`, `TrialAvatarId`.
- `src/persist.rs`: The `feature-role-combat/run` save part.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/run/between.rs`: the between-acts requests, each answered: the reward avatar pick (666),
  event select (25191), event detail (6253) and card pick (26711) refused with nothing offered,
  the refresh (614) and draw again (3156) with no refresh count, the card skip (22557) taken in
  `READY_SELECT_CARD`; none moves the run.
- `src/run/cast.rs`: `CastSource` (own avatar or trial guest) and `validate_cast` over a 5537 pick
  list, one character at most once across sources.
- `src/run/mod.rs`: `RunState` (the 7.2 run state and its wire values, the two pick states sent as
  `READY_ENTER_FIGHT` until the run offers something to pick), `Fight` (the unsaved act
  fight: entering, under way), `Run` (with its current act, act team, rolled `levels` and the
  unsaved reaction `targets`),
  `Run::start`, `Run::rolled_level`,
  `Run::change_coin`, `Run::end_act` (a loss keeps the fight for a retry), `Run::move_on` (the
  next act in `READY_SELECT_AVATAR`, past the last act row `WAIT_ALL_FINISH`),
  `Run::finish_waiting`, the `RoleCombat` player component.
- `src/schedule.rs`: `current_schedule`, the season whose window holds now.
- `src/testing.rs`: Test-only Theater tables and `Harness`: one player owning two avatars;
  `theater_kinds`, the Theater's own messages among those sent.
