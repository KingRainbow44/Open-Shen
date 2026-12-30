# Index of `open-shen-feature-exploration/`

Open-world exploration, player side (plan 069): Statue of the Seven levels, ley line blossoms,
offerings, area explore points, city reputation and the Adventurer's Handbook (chapters, targets and the enemy
list).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_exploration`.
- `proto/save.proto`: Save messages `BlossomsCompBin`, `CitiesCompBin`, `OfferingsCompBin`, `ExploreCompBin`,
  `ReputationCompBin`, `InvestigationCompBin`, `TribesCompBin`, `HuntingCompBin`,
  `NatlanBountyCompBin`, `NatlanDonationCompBin`, `AranaraCompBin`,
  `FishingCompBin`, `RoutineCompBin`, `GroupLinkCompBin`, `DeathZoneCompBin`,
  `RegionalPlayCompBin` and `IntelligenceCompBin`; pinned by `proto/schema.lock`.
- `src/aranara.rs`: `AranaraCollections` (official `PlayerAranaraCollectionComp`): `set_state`,
  `state` and `is_valid` (the seam's quest reads), the script count and receive-all calls,
  `AranaraCollectionDataNotify` (rank 6700).
- `src/city/explore.rs`: `AreaExplore` on the world owner, `add_points`, `add_points_once` (a
  waypoint or temple pays an area once), the waypoint unlock feed (`CONST_VALUE_EXPLORE` times
  the point's `exploreRatio`), the unlock reward (`unlock_reward`: the point's
  `TransPointRewardConfigData` row, else its domain entrance's `rewardDataId`; the row also
  tells its groups and unlocks its areas),
  `add_item_points`, `city_explore_percent` (sectional or pooled by the first area's ratio),
  `pooled_areas_percent`, `GetAreaExplorePointReq` and 7.2's `GetMultiAreaExplorePercentReq`
  (the asked areas pooled); every points add re-reads the explore percent watchers.
  `set_points_by_gm` is official GM `AREA_EXPLORE` (a level 1 area of the
  current scene; a percent of its total), with no watcher.
- `src/city/mod.rs`: `Cities` (official `PlayerCityComp`), `LevelupCityReq`, the level actions,
  `city_of_area` and `fill_scene_area_rsp`.
- `src/city/reputation/mod.rs`: `Reputation`, `add_exp` and level ups (also from a granted city exp
  item, official `addExpItem`), entrances, `GetCityReputationInfoReq`,
  `GetCityReputationMapInfoReq`, the level, explore and parent quest claims and
  `CityReputationDataNotify` (rank 3900).
- `src/city/reputation/request.rs`: The city reputation request board: the weekly draw
  (`try_refresh`, also past `CONST_VALUE_CITY_REPUTATION_PARAM` slot 4's forced time), the accept
  and cancel requests, the parent quest finish feed (`ReputationRequestFinished` after the reward)
  and `is_accepted_by_request`.
- `src/commands.rs`: The plugin's commands: `grouplink register|unregister|activate|finish|clear
  <player> ...` (official GM `GROUP_LINK`, only in the target's own world) and `areaexplore <player>
  <area> <points>|<percent>%` (official GM `AREA_EXPLORE` through `set_points_by_gm`).
- `src/conds/mod.rs`: The `CityReputationLevel`, `OfferingLevel` and `TribalReputationFinishNum`
  open state conds, and the quest conds asked of player-quest through player-core.
- `src/conds/open_state.rs`: The official `OpenStateType` names the rows carry, as 7.2 ids, read
  through player-core's `is_open` (a `defaultState` row is open unstored).
- `src/daily.rs`: `day_of` (official `getTimeDay`) and `next_week_start`, the next Monday at the
  daily reset hour.
- `src/events/groups.rs`: `GroupRequest`, the dynamic groups registered, unregistered or refreshed
  for the owner.
- `src/events/mod.rs`: `CityLevelChanged`, `OfferingLevelChanged`, `BlossomProgressFinished`,
  `AranaraStateChanged`, `RoutineFinished`, `HuntingSettled`, `GroupBundleFinished`,
  `RegionSearchFinished`, `ReputationRequestFinished`, `IntelligenceChanged`, and the intents `CityActionRequested` (the gadget swap, run by the
  game seam), `NotifyOfferingGroup`, `NotifyTransPointGroup`, `HuntingAbilityGroup`,
  `RegionSearchAbilityGroup`,
  `NotifyHuntingFinal`, `NatlanBountyMonster`, `DropBundleReward` and `GrantBlossomBagReward`.
- `src/ice_creature/build.rs`: `IceCreatures`, what a player built and the look they picked of each
  creature, saved with them; `check_build` answers a build's cost or its refusal. A look is known by
  default, by its quest step (`Server/IceCreatureUnlock`), by a used item or by a held `Blueprint`.
- `src/ice_creature/mod.rs`: `IceMaterial`, what Snezhnaya's ice creatures are built from, saved with
  the player: `add_material` up to `CONST_VALUE_SNEZHNAYA_ICE_CREATURE_MATERIAL_LIMIT` (400) emits
  `IceMaterialChanged`, and an item with `ITEM_USE_ADD_SNEZHNAYA_ICE_CREATURE_MATERIAL` adds its param.
- `src/intelligence.rs`: `Intelligence`, Nefer's intelligence shop: `IntelligenceScanReq` (an NPC
  scanned once for good by a listed avatar on the team, so many a week, pays its reward),
  `IntelligenceBuyGoodsReq` (cost, conds, once), `IntelligenceScanInfoNotify` (rank 6960, after
  each change and as the week turns), `scanned_by` and `has_bought` (the seam's quest reads).
- `src/investigation.rs`: `Investigations` (handbook chapters, targets, watchers),
  `monster_listing`, the tracked enemy and `retrack`, `PlayerInvestigationAllInfoNotify` (rank
  2200), the take reward requests.
- `src/lib.rs`: `PLUGIN` (`feature-exploration`), `CityId` and the burst ranks.
- `src/material_hint.rs`: `TrackedSpecialty`, the item a player's map tracks, and its up to three
  `Area`s over the item's `Spot`s, nearest first; `pick` and `refill` as points are taken.
- `src/natlan/bounty.rs`: `NatlanBounties`, Natlan's recovered bounty board: one offer per
  `HuntingV2Region` row, `GetHuntingV2OfferReq`, `TakeHuntingV2OfferReq` (the tribe's hunter page)
  and `HuntingV2GiveUpReq`; a new week drops the taken bounty. The fight (`NatlanFight`): the
  difficulty pick `HuntingV2SelectDifficultyReq`, the start, success, fail and offer update
  notifies, the fail timer, `on_monster_killed` and `on_left_scene` for the seam, the tribe's
  reward and the weekly cap.
- `src/natlan/donation.rs`: `NatlanDonations`, the tribe donation page: the week's drawn rows
  (`GetCityReputationDonationInfoReq`) and `CityReputationDonateReq` (cost, tribe reward, once
  per row, the week's limit).
- `src/natlan/mod.rs`: Natlan module list: tribe reputation, bounties and donations.
- `src/natlan/tribal.rs`: `Tribes`, Natlan's recovered tribe reputation: `add_exp` (fed by tribe exp
  items), `finish_num`, the level, explore and parent quest claims (an unknown open state name
  counts as open), the tribe pages' entrance conds, the info request and the three claim
  requests, the login `TribalReputationDataNotify` and the `TribalReputationExpNotify` on each exp
  change; the Natlan city total reward (`TakenTotalRewards`, `take_total_reward`, the city info
  `GetCityTribalReputationInfoReq` and the claim `TakeCityReputationTotalRewardReq`).
- `src/offering/mod.rs`: `Offerings` (official `PlayerOfferingComp`), `PlayerOfferingReq`,
  `TakeOfferingLevelRewardReq`, `OfferingInteractReq`, `GetOfferingDataReq` (a map tip's),
  `PlayerOfferingDataNotify` (rank 4400),
  the routine open and close, `SET_GADGET_CHAIN_LEVEL`, `SET_QUEST_GLOBAL_VAR` and
  `GRANT_UNIQUE_ITEM` actions, and the open state rows' `actionVec`, run when the row's open
  state opens; a pari row's offering carries `OfferingPariDetailData`.
- `src/offering/pari.rs`: Pari search (069 `pari`): `PariPoint`s the seam reads from a pari row's
  groups, `search` (`OfferingPariSearchResultNotify` near the nearest hint gadget not got, held in
  `PariHints` until `point_got` sends `OfferingPariSearchFinishNotify`; `point_got` also keeps
  the point got in `OfferingRecord::pari_got`), `take_finish_reward` (a point in every hint
  group, all got) and `got_count`, the points got the search opens on and the offering data
  carries, over the seam's `PariPointsRead`.
- `src/open_world/blossom.rs`: `Blossoms` (official `PlayerBlossomComp`), `BlossomReads` (the scene
  tag and activity cond reads included), `BlossomBriefInfoNotify` (rank 2900),
  `GetBlossomBriefInfoListReq`, the script schedule calls, `world_notify` for whoever enters the
  owner's world, `on_scene_tag_changed`, `on_activity_cond_changed` (a refresh's own activity cond
  reruns the refresh), `on_groups_replaced` (a replaced camp group moves its camp),
  `on_chest_opened` (`TRIGGER_OPEN_BLOSSOM_CHEST`) and the `TO_BAG` finish's `GrantBlossomBagReward`
  (`bag_reward`: island blossoms only, as official); 7.2's `UNLOCK_ANY_AREA_IN_CITY` cond holds once
  any level 1 area of the city is unlocked, and the unlock of an area in a city some row's cond
  names reruns the refresh.
- `src/open_world/fishing.rs`: `FishingRecord` (official `PlayerFishingComp`): `set_last_rod`,
  `PlayerFishingDataNotify` (rank 5900) and the catch talent bonus `modify_reward_by_talent`;
  `fishing_team` (official `changeDefaultAvatar`'s pick, `FishingTeam`) and the four watcher
  reports `report_succ` (`Caught`), `report_fail`, `report_shock` and `report_empty_pool`.
- `src/open_world/group_link.rs`: `GroupLinks` (the bundle half of official `PlayerGroupLinkComp`)
  on the world owner: `register`, `unregister`, `activate`, `deactivate`, `finish` (its `FINISH`
  drop under its activity's bundle reason, a Lantern Rite's `LANTERN_RITE_GROUP_REWARD`, else
  `GROUP_LINK_BUNDLE_FINISH`, a refused one as `DropBundleReward`, then `GroupBundleFinished`),
  `is_finished`, `is_registered_current` and `is_finished_current` (a replaced schedule's bundles
  read as gone), `set_mark_shown`, `unregister_by_activity`, `on_activity_settled`, `clear`,
  `bundle_of_group`, the login drop of closed activities' bundles (skipped on a relogin, as
  official), `GroupLinkReads` and `GroupLinkAllNotify` (rank 5800, `world_notify` for a guest
  entering the owner's world).
- `src/open_world/hunting.rs`: Bounties, official `PlayerHuntingComp` and `HuntingRecord`: the
  weekly offers, the take, claim and give up requests, the clue chase on `HuntingReads` (refresh
  conds included) and its feeds (clue, kill, final group clear, group replacement onto safe groups,
  guest entry, a scene left and the main scene entered), the ability group and final group intents,
  `HuntingSettled`, `HuntingOngoingNotify` (rank 3700), and the `ScriptLib` clue spawning:
  `clue_spawns` (the clue monsters, clue gather, or bounty, with its `routeId` as the level route,
  and its associated monsters a loaded group puts on its points) and `extra_suites`;
  `on_clock_rewound` moves a begun chase's `fail_at` back by a live rewind, re-arms it and resends
  `HuntingOngoingNotify`.
- `src/open_world/mod.rs`: Open-world module list: blossoms, fishing, group links, hunting, region
  searches, regional plays and routines.
- `src/open_world/region_search.rs`: `RegionSearches` (official `PlayerRegionSearchComp`, on the
  world owner) and `RegionSearchReads`: `change` (`open_play`, `close_play`) for 062's region search
  execs, a guest's held in `PendingChanges` until its own world's login, `play_finished` and
  `search_finished` for 062's conds, `RegionSearchFinished`, searches started on their conds with
  their oneoff groups and a recycle draw, `add_search_progress` and `add_recycle_progress` for 053's
  calls, the region change notify, `TakeRegionSearchRewardReq`, `GetRegionSearchReq`, login, daily
  refresh and `RegionSearchNotify`; `plays_of_region`, official `findPlaySetByRegion`; the play's
  ability group on each player of the world near a started search's region with the water sprite
  (`RegionSearchAbilityGroup`), checked every 3 s while a play is ongoing, on a region change and
  taken off at the close.
- `src/open_world/regional_play/death_zone.rs`: `DeathZones` (the zone half of official
  `PlayerRegionalPlayComp`) on the world owner: seeded at login from the zone configs
  (`isDefaultOpen`), `zone_of_group`, `is_open`, `set_switch` (a change sends the world
  `DeathZoneInfoNotify`) and `world_notify` for the seam's scene init and world join. The configs
  are `DeathZoneConfigs` when the game built them (`match_zones`: each `DeathZone` polygon a closed
  level 0 zone over the death field groups only it holds), else 017's `death_zones`
  (`with_configs`); `polygon_at` and `zone_of_polygon` (official `getPolygonIdByPos` and
  `findDeathZoneIdByPolygonId`) for the seam's walk.
- `src/open_world/regional_play/death_zone_play.rs`: The death zone regional play (official
  `DeathZoneRegionalPlay`): `on_check` starts, ticks and ends it from the seam's polygon check,
  `on_change_polygon` and `resume` on scene entry, `on_reborn_team` on a team revive;
  `EROSION_LEVEL_SGV`.
- `src/open_world/regional_play/michiae.rs`: Michiae Matsuri's play (official
  `MichiaeMatsuriRegionalPlay`): the 1 s dark pressure and crystal steps over the erosion area and
  anti erosion rows, its three team SGVs, its offering's levelup (SGVs and a full crystal) and
  `post_enter_scene`.
- `src/open_world/regional_play/mod.rs`: `RegionalPlays` (the play half of official
  `PlayerRegionalPlayComp`; the own vars and last play saved) over 017's `regional_plays`:
  `enter_scene` (the scene's bound play starts unless held, with its vars, its `PlayGroups` through
  the seam's `attach` before a guest's reset and `RegionalPlayInfoNotify`), `leave_scene` (held
  plays end, their groups through `detach` before the notify), `var_value`, `set_var` and `add_var`
  (clamped into the play's range; a guest's own map; the light stone energy locked and capped by the
  seam's `LightStoneLimit` read), `set_dark_pressure_level`, and the claimed item use
  `ITEM_USE_ADD_REGIONAL_PLAY_VAR` on `ItemUsed` (`add_var` of the amount times the count); the
  status and team SGVs through the seam's `RegionalPlayHooks`, `last_play_type`, `on_timer` (each
  held play's 1 s step and notify), the offering levelup observers, the light stone's SGVs
  (`LightStoneLevel` read) and `light_stone_slot_changed`.
- `src/open_world/routine.rs`: `Routines` (official `PlayerRoutineComp`): the snow mountain draw on
  its weekly policy, open and close from offerings, the kill, gather and challenge feeds, host and
  guest credit, delayed unloads, `world_notify` and `PlayerRoutineDataNotify` (rank 4600).
- `src/persist.rs`: Save parts `feature-exploration/blossom`, `/explore`, `/group-link`,
  `/region-search` and `/death-zone` (world owner), `/city`,
  `/offering`, `/reputation`, `/investigation`, `/tribal`, `/hunting`, `/natlan-bounty`,
  `/natlan-donation`, `/aranara`, `/fishing`, `/routine`, `/regional-play`, `/intelligence` and
  `/region-search-pending`.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/reward.rs`: `check`, `pay` and the unchecked `grant`: a reward's city and tribe exp lines
  go to their `add_exp`, the rest through player-core's grant.
- `src/testing.rs`: Test-only `Harness` over a hand-built city, statue, blossom, offering,
  handbook, tribe, bounty, Natlan bounty and donation, Aranara, routine, group link, death zone, regional play and enemy pack, recording this crate's events and intents.
- `src/watchers.rs`: Leaf reports of `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_OFFERING_LEVEL`,
  `TRIGGER_OPEN_BLOSSOM_CHEST`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`, `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER`
  (the climate props at the finish), `TRIGGER_FINISH_BLOSSOM_GROUP_VARIABLE_GT` (the camp group's
  variables when the script set the reward state), `TRIGGER_FINISH_ROUTINE`,
  `TRIGGER_CITY_REPUTATION_FINISH_REQUEST`, `TRIGGER_CITY_REPUTATION_LEVEL` (each level
  `city::reputation::add_exp` reaches), `TRIGGER_HUNTING_FINISH_NUM` and
  `TRIGGER_HUNTING_FAIL_NUM`, the three post-3.4 `*_AREA_EXPLORE_PERCENT` kinds on assumed
  readings (re-read on each explore points add), and the explore percent,
  city, offering and reputation level refreshes installed at world init,
  which also finish the handbook's statue targets.
