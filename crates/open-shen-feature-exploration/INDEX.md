# Index of `open-shen-feature-exploration/`

Open-world exploration, player side (plan 069): Statue of the Seven levels, ley line blossoms,
offerings, area explore points, city reputation and the Adventurer's Handbook (chapters, targets and the enemy
list).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_exploration`.
- `proto/save.proto`: Save messages `BlossomsCompBin`, `CitiesCompBin`, `OfferingsCompBin`, `ExploreCompBin`,
  `ReputationCompBin` and `InvestigationCompBin`; pinned by `proto/schema.lock`.
- `src/blossom.rs`: `Blossoms` (official `PlayerBlossomComp`): the day's camps per city from the
  refresh rows, refreshed at login, every 60 s, on level up and at each refresh time; camp groups
  through `GroupRequest`; `BlossomReads` the seam installs; `BlossomBriefInfoNotify` (rank 2900),
  `GetBlossomBriefInfoListReq`, `OpenBlossomCircleCampGuideNotify`; and the script-facing schedule
  calls (`refresh_camp`, `next_round`, `add_progress`, `set_schedule_state`, `chest_plan`).
  - [ ] **In-game:** at adventure rank 12 or more, open the Mondstadt map; a ley line blossom
    shows at its camp, and after the next 04:00 it may show at another.
- `src/city.rs`: `Cities` (level 1 and the oculi carried), `LevelupCityReq` in official order,
  each level's reward, stamina, force and statue swap actions, and `fill_scene_area_rsp`'s city
  list.
  - [ ] **In-game:** offer an oculus at a Statue of the Seven; the statue level rises, max
    stamina rises, and the level reward arrives.
  - [ ] **In-game:** raise a statue to level 2, then open the handbook; the statue target of that
    level shows as met.
- `src/conds.rs`: The `CityReputationLevel` and `OfferingLevel` open state conds, and the quest
  conds asked of player-quest through player-core.
- `src/daily.rs`: `day_of` (official `getTimeDay`) and `next_week_start`, the next Monday at the
  daily reset hour.
- `src/events.rs`: `CityLevelChanged`, `OfferingLevelChanged`, `BlossomProgressFinished`, and the
  intents `CityActionRequested` (statue swap, not executed yet) and `NotifyOfferingGroup`.
- `src/explore.rs`: `AreaExplore` on the world owner, `add_points`, `city_explore_percent`
  (sectional or pooled by the first area's ratio) and `GetAreaExplorePointReq`.
- `src/groups.rs`: `GroupRequest`, the dynamic groups registered or unregistered for the owner.
- `src/investigation.rs`: `Investigations`, chapter and target states, chapter unlocks, target
  watchers (`WatcherKind::Investigation`, `TRIGGER_CITY_LEVEL_UP` ones finished here from
  `CityLevelChanged`), `PlayerInvestigationAllInfoNotify` (rank 2200),
  `TakeInvestigationRewardReq`, `TakeInvestigationTargetRewardReq`, `monster_listing` and the
  tracked enemy from `MarkTargetInvestigationMonsterNotify`.
  - [x] **In-game:** open the handbook's Experience tab; the chapters and their targets show.
  - [ ] **In-game:** in the handbook's Experience tab, a met target can be claimed.
- `src/lib.rs`: `PLUGIN` (`feature-exploration`), `CityId` and the burst ranks.
- `src/offering.rs`: `Offerings`, the version cap, `PlayerOfferingReq` (step, continuous and
  auto reward offerings), `TakeOfferingLevelRewardReq`, `OfferingInteractReq` and
  `PlayerOfferingDataNotify` (rank 4400).
  - [ ] **In-game:** offer to a sacred tree once; its level rises and the level reward can be
    claimed from the offering menu.
- `src/open_state.rs`: The official `OpenStateType` names the rows carry, as 7.2 ids, read
  through player-core's `is_open` (a `defaultState` row is open unstored).
- `src/persist.rs`: Save parts `feature-exploration/blossom` (world owner),
  `feature-exploration/city`, `feature-exploration/offering`, `feature-exploration/explore` (world
  owner), `feature-exploration/reputation` and
  `feature-exploration/investigation`.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/reputation.rs`: `Reputation`, `add_exp` and level ups, entrances, `GetCityReputationInfoReq`,
  `GetCityReputationMapInfoReq`, the level, explore and parent quest claims and
  `CityReputationDataNotify` (rank 3900).
  - [ ] **In-game:** open a city's reputation page; its level and exp show.
- `src/reward.rs`: `check`, `pay` and the unchecked `grant`: a reward's city reputation exp lines
  go to `add_exp`, the rest through player-core's grant.
- `src/testing.rs`: Test-only `Harness` over a hand-built city, statue, blossom, offering,
  handbook and enemy pack, recording this crate's events and intents.
- `src/watchers.rs`: Player-watcher leaf reports of `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_OFFERING_LEVEL`,
  `TRIGGER_FINISH_BLOSSOM_PROGRESS` and `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`.
