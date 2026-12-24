# Index of `open-shen-feature-tower/`

The Spiral Abyss, player side (plan 070): which schedule is current, floor records and stars,
the monthly rollover, team select, level entry, buffs and settle, floor star chests and the
record handbook.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_tower`.
- `proto/save.proto`: Save messages `TowerCompBin`, `FloorRecordBin`, `MonthlySummaryBin`,
  `FightSummaryBin`, `FightStatisticBin`, `TowerProgressBin`, `TeamBin`, `TowerBuffListBin` (the
  daily offers), `AvatarStateBin`; pinned by `proto/schema.lock`.
- `src/handlers.rs`: `TowerAllDataReq` (refresh, first interact with `record/skip.rs`'s first
  visit, the next enterable floor's record, floor open times, monthly briefs),
  `TowerRecordHandbookReq`, `TowerBriefDataNotify` (the login burst at rank 2600),
  `tower_profile` (the furthest floor, level and stars a profile shows),
  `TowerFloorRecordChangeNotify`, `TowerCurLevelRecordChangeNotify`.
- `src/lib.rs`: `PLUGIN` (`feature-tower`), `OPEN_STATE` (42, no 7.2 row, so always open), the
  ids `TowerScheduleId`, `TowerFloorId`, `TowerBuffId` and `StarMask`; the tower opening and
  `DailyRefresh` run `record::check_and_refresh`.
- `src/persist.rs`: The `feature-tower/tower` save part, the daily offers and `OverworldAvatars`
  included; a run saved inside a level loads with its teams chosen.
- `src/progress/mirror.rs`: Official mirror avatars as state on the real avatars: `AvatarState` (HP
  and energy as fractions, alive at 0.01 HP), `OverworldAvatars` (the real values kept while a level
  holds the avatars), `level_start` (each team avatar full unless carried).
- `src/progress/mod.rs`: `TowerProgress` (official `cur_level_record` with the mirror values, plus
  the saved `reset_pending` and the runtime attempt and level pick) and `RunState` (a finished
  floor's run kept until `leave_finished_floor`, unsaved); the intents `SelectTowerBuff`,
  `SurrenderTowerLevel`; `enter_level`, the `TowerEnterLevelReq` checks the
  seam answers with (one weighted offer per buff list, kept per level id for the day, the
  `EnterTowerLevel` it runs, with the level row's monster level), `TowerBuffSelectReq`,
  `TowerSurrenderReq`, `on_enter_failed` for 050's `TowerEnterFailed` (back to the level still
  live, else to the chosen teams) and `set_up_team`, the half (`tower_team`, official
  `cur_tower_team_id`) 050's half change fields.
- `src/progress/team.rs`: `order_teams`, `check_teams` and `TowerTeamSelectReq` (3 second throttle,
  `IS_IN_DUNGEON` while a level runs, run restarted at level 1).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record/mod.rs`: `TowerRecords` (with `entrance_stars`), `FloorRecord`, `MonthlySummary`,
  `FightSummary`, `FightStatistic` (official `TowerFightStatistic`: reveals, the level sums
  `merge` adds, `summarize` into the summary's pairs), `DailyOffers`
  (official `daily_level_buff_map`) with `daily_offers_due` and `check_and_refresh` (the day's
  offers cleared outside a level, then the schedule), `refresh_schedule` (rollover: schedule
  floors cleared, entrance floors kept, 24 finished summaries past the corridor),
  `full_star_floor_index` (kept on the ended period's summary before the rollover),
  `reset_stale_run` (a run on a schedule floor a rollover marked pending, reset once out of its
  level; runs on entrance floors are kept) and the wall timer at `record::schedule::next_change`.
- `src/record/schedule.rs`: `current` (override window first, then the shared season rule over the excel),
  `next_change`, `entrance`, `lineup`, `check_floor_enterable` (official order and retcodes),
  `is_finished_entrance_floor`.
- `src/record/skip.rs`: Official `trySkipFloorAndGrantReward`, a period's first visit: the last
  summary past the corridor read once (`interacted`, left unread while the tower is closed),
  its schedule row checked first, then on a schedule with `floor_skip` its full star floor's
  `TowerSkipFloorExcelConfigData` row filling the levels not yet passed to three stars with
  their first pass rewards and counting them in the running summary, then the commemorative
  reward; `skip_answer`, each answer's `skip_floor_state` and `skip_to_floor_index`.
- `src/settle/mod.rs`: `TowerSettle`, `LevelOutcome` and `on_dungeon_settled` (official
  `onDungeonSettle`): stars joined per level, the first pass reward granted or mailed, the next
  level with the team's values carried or the next floor's record, the summary's best floor and
  stars, past the entrance the team avatars' reveals, the level's fight merged and the summary's
  combat pairs, the `watchers.rs` reports, the end notify the seam puts in `DungeonSettleNotify`; a stale attempt
  changes nothing.
- `src/settle/reward.rs`: `star_reward`, `chamber_reward` (reward group row first, then the floor or
  level row), `grant_or_mail` (a full bag mails the tower overflow mail; the items given, none
  when the item limit refuses),
  `TowerGetFloorStarRewardReq` claiming every reached chest at once, progress kept as
  the official chest index 1 to 3.
- `src/testing.rs`: Test-only tower tables (levels with dungeons, monster levels and buff
  offers, the three buff lastings) and `Harness` over a hand-built pack, capturing the intents.
- `src/watchers.rs`: A level pass to player-watcher (`TOWER_STARS_NUM` and the assumed
  `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` with the stars it added,
  `DONE_TOWER_STARS` with the entrance stars and its refresh on add, `FINISH_TOWER_LEVEL` by
  floor and level index, `DONE_TOWER_UNHURT` on a pass 050 did not mark hurt,
  `DONE_TOWER_GADGET_UNHURT` by floor, level and a gadget not hurt in the level) and to
  player-quest (`QuestTrigger::FinishTowerLevel`).
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: no 7.2 tower open state
  row, schedule 125 current on 2026-11-19 with its four spire floors and every star chest, the
  two skip rows, the floor skip switch set from schedule 96.
