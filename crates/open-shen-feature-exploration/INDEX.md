# Index of `open-shen-feature-exploration/`

Open-world exploration, player side (plan 069): Statue of the Seven levels, ley line blossoms,
offerings, area explore points, city reputation and the Adventurer's Handbook (chapters, targets and the enemy
list).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_exploration`.
- `proto/save.proto`: Save messages `BlossomsCompBin`, `CitiesCompBin`, `OfferingsCompBin`, `ExploreCompBin`,
  `ReputationCompBin`, `InvestigationCompBin`, `TribesCompBin`, `HuntingCompBin`, `AranaraCompBin`,
  `FishingCompBin`, `RoutineCompBin`, `GroupLinkCompBin` and `DeathZoneCompBin`; pinned by
  `proto/schema.lock`.
- `src/aranara.rs`: `AranaraCollections` (official `PlayerAranaraCollectionComp`): `set_state`,
  `state` and `is_valid` (the seam's quest reads), the script count and receive-all calls,
  `AranaraCollectionDataNotify` (rank 6700).
  - [x] **In-game:** run `quest accept 7309002 --force`, then `quest finish 7309002`; its
    `MODIFY_ARANARA_COLLECTION_STATE` sets Aranara collection 1 to finished. `give 220055 1` and
    use Aranyaka from the bag without relogging; the Aranara catalog shows entry 1.
  - [x] **In-game:** with Aranara collection 1 finished as above, relog, then use Aranyaka from
    the bag; the login `AranaraCollectionDataNotify` lists collection 1 as finished and the
    Aranara catalog shows entry 1.
- `src/blossom.rs`: `Blossoms` (official `PlayerBlossomComp`), `BlossomReads` (the scene tag
  and activity cond reads included), `BlossomBriefInfoNotify` (rank 2900),
  `GetBlossomBriefInfoListReq`, the script schedule calls, `world_notify` for whoever enters the
  owner's world, `on_scene_tag_changed`, `on_activity_cond_changed` (a refresh's own activity
  cond reruns the refresh), `on_groups_replaced` (a replaced camp group moves its camp),
  `on_chest_opened` (`TRIGGER_OPEN_BLOSSOM_CHEST`) and the `TO_BAG` finish's
  `GrantBlossomBagReward` (`bag_reward`: island blossoms only, as official).
  - [x] **In-game:** at adventure rank 12 or more, open the Mondstadt map; a ley line blossom
    shows at its camp, and after the next 04:00 it may show at another.
  - [x] **In-game:** with a ley line blossom on the host's Mondstadt map, have a second account
    join the world in co-op; the guest's map shows the same blossom at once.
  - [ ] **In-game:** with activity 2005 open and its cond 2005041 met, finish island
    blossom 17 standing at its camp; its drop goes straight into the bag, and a co-op player far
    from the camp gets nothing.
  - [x] **In-game:** open activity 2005 (`open-shen-cli activity calendar set activity
    <schedule> 2005 <start> <end>`) and log in before its cond 2005041 is met; once it is met, island blossom 17 appears on the
    map at its camp without a relog (`BlossomBriefInfoNotify`), and when the cond lapses it goes.
- `src/city.rs`: `Cities` (official `PlayerCityComp`), `LevelupCityReq`, the level actions,
  `city_of_area` and `fill_scene_area_rsp`.
  - [x] **In-game:** offer an oculus at a Statue of the Seven; the statue level rises, max
    stamina rises, and the level reward arrives.
  - [x] **In-game:** raise a statue to level 2, then open the handbook; the statue target of that
    level shows as met.
  - [ ] **In-game:** with the Mondstadt statue already at level 10, relog so the achievement
    watchers load, then open the achievements; 80032 shows as complete.
- `src/conds.rs`: The `CityReputationLevel`, `OfferingLevel` and `TribalReputationFinishNum` open
  state conds, and the quest conds asked of player-quest through player-core.
- `src/daily.rs`: `day_of` (official `getTimeDay`) and `next_week_start`, the next Monday at the
  daily reset hour.
- `src/death_zone.rs`: `DeathZones` (the zone half of official `PlayerRegionalPlayComp`) on the
  world owner: seeded at login from the zone configs (`isDefaultOpen`), `zone_of_group`,
  `is_open`, `set_switch` (a change sends the world `DeathZoneInfoNotify`) and `world_notify` for
  the seam's scene init and world join. The configs are `DeathZoneConfigs` when the game built
  them (`match_zones`: each `DeathZone` polygon a closed level 0 zone over the death field groups
  only it holds), else 017's `death_zones` (`with_configs`); `polygon_at` and `zone_of_polygon`
  (official `getPolygonIdByPos` and `findDeathZoneIdByPolygonId`) for the seam's walk.
  - [ ] **In-game:** on a pack whose `Server/ConfigDeathZone.json` lists zone 330101 closed by
    default, log in with a fresh account; the client gets a `DeathZoneInfoNotify` listing 330101
    closed on scene entry, after each teleport and again after a relog, with no client error.
- `src/events.rs`: `CityLevelChanged`, `OfferingLevelChanged`, `BlossomProgressFinished`,
  `AranaraStateChanged`, `RoutineFinished`, `HuntingSettled`, `GroupBundleFinished`,
  `ReputationRequestFinished`, and the intents `CityActionRequested` (the gadget swap, run by the
  game seam), `NotifyOfferingGroup`, `HuntingAbilityGroup`, `NotifyHuntingFinal`,
  `DropBundleReward` and `GrantBlossomBagReward`.
- `src/explore.rs`: `AreaExplore` on the world owner, `add_points`, `add_points_once` (a
  waypoint or temple pays an area once), the waypoint unlock feed (`CONST_VALUE_EXPLORE` times
  the point's `exploreRatio`), `add_item_points`, `city_explore_percent` (sectional or pooled by
  the first area's ratio) and `GetAreaExplorePointReq`.
  - [ ] **In-game:** unlock a new waypoint in an area whose points carry `exploreRatio` (any
    Sumeru waypoint), then open the map's exploration progress; it rose, and relogging and
    unlocking nothing new leaves it there.
- `src/fishing.rs`: `FishingRecord` (official `PlayerFishingComp`): `set_last_rod`,
  `PlayerFishingDataNotify` (rank 5900) and the catch talent bonus `modify_reward_by_talent`;
  `fishing_team` (official `changeDefaultAvatar`'s pick, `FishingTeam`) and the four watcher
  reports `report_succ` (`Caught`), `report_fail`, `report_shock` and `report_empty_pool`.
  - [ ] **In-game:** blocked on the 7.2 `FishCastRodReq` recovery (069): cast with a second rod,
    relog and enter fishing again; that rod is preselected.
  - [ ] **In-game:** blocked as above: fish in Inazuma with the talent's avatar owned; some
    catches pay one extra fish.
- `src/group_link.rs`: `GroupLinks` (the bundle half of official `PlayerGroupLinkComp`) on the
  world owner: `register`, `unregister`, `activate`, `deactivate`, `finish` (its `FINISH` drop
  under `GROUP_LINK_BUNDLE_FINISH`, a refused one as `DropBundleReward`, then
  `GroupBundleFinished`), `is_finished`, `set_mark_shown`, `on_activity_settled`, `clear`,
  `bundle_of_group`, the login drop of closed activities' bundles (skipped on a relogin, as
  official), `GroupLinkReads` and
  `GroupLinkAllNotify` (rank 5800, `world_notify` for a guest entering the owner's world).
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and relog, then `grouplink register 20160112 2016
    @<uid>` (scene 3) and relog again; the Vintage camp mark near `tp 2031 230 -686 3` still
    shows on the map. The mark shown at register is unverified: it reads the 7.2
    `isDefaultShowMark`, which AstaPS-Resource names `showAreaOnMap` (017).
  - [x] **In-game:** with bundle 20160112 registered as above, run `open-shen-cli activity
    calendar remove activity 2016001`; the camp mark goes (`GroupLinkDeleteNotify`). Teleport
    out of the camp's range (`tp 1291 300 -1049 3`), then back to `tp 2031 230 -686 3`; group
    133001184 no longer loads and challenge 2010070 does not start. Standing at the camp, or
    relogging there, keeps it loaded: official unloads an unregistered group only out of range.
- `src/groups.rs`: `GroupRequest`, the dynamic groups registered or unregistered for the owner.
- `src/hunting.rs`: Bounties, official `PlayerHuntingComp` and `HuntingRecord`: the weekly
  offers, the take, claim and give up requests, the clue chase on `HuntingReads` (refresh conds
  included) and its feeds (clue, kill, final group clear, group replacement onto safe groups,
  guest entry, a scene left and the main scene entered), the ability group and final group
  intents, `HuntingSettled`,
  `HuntingOngoingNotify` (rank 3700), and the `ScriptLib` clue spawning: `clue_spawns` (the clue
  monsters, clue gather, or bounty, with its `routeId` as the level route, and its associated
  monsters a loaded group puts on its points) and `extra_suites`.
  - [ ] **In-game:** once the seam installs `HuntingReads` and calls `on_clue_finished` and
    `on_monster_died`, take a bounty at a city's reputation board and walk into its region; the
    clue marker appears, each clue reveals the next until the bounty target, defeating it
    completes the bounty and its reward can be claimed once.
  - [ ] **In-game:** once the seam installs `HuntingReads`, take a bounty and relog; the bounty
    still shows as taken and its tracker returns.
  - [ ] **In-game:** blocked as above. Defeat three bounties; achievement 81026 shows as
    complete. Take one more and let its time limit run out in the region; achievement 81032
    shows as complete. Giving up a bounty completes neither.
  - [ ] **In-game:** take a bounty and walk into its region so its clue shows,
    then enter a domain; the bounty fails and the board offers it again. Take one, enter a domain
    before reaching its region and come back; walking into the region still starts the chase.
- `src/investigation.rs`: `Investigations` (handbook chapters, targets, watchers),
  `monster_listing`, the tracked enemy and `retrack`, `PlayerInvestigationAllInfoNotify` (rank
  2200), the take reward requests.
  - [x] **In-game:** open the handbook's Experience tab; the chapters and their targets show.
  - [x] **In-game:** in the handbook's Experience tab, a met target can be claimed.
- `src/lib.rs`: `PLUGIN` (`feature-exploration`), `CityId` and the burst ranks.
- `src/offering.rs`: `Offerings` (official `PlayerOfferingComp`), `PlayerOfferingReq`,
  `TakeOfferingLevelRewardReq`, `OfferingInteractReq`, `PlayerOfferingDataNotify` (rank 4400),
  the routine open and close and the `SET_GADGET_CHAIN_LEVEL` actions.
  - [x] **In-game:** run `openstate 1406 1`, `give 107010 10` and `tp 1291 300 -1049 3` (scene 3,
    Dragonspine), then `quest accept 7014118 --force` so group 133008191 spawns the Frostbearing
    Tree (gadget 191001). Offer 10 Crimson Agate; its level rises by one and that level's reward
    can be claimed from the offering menu, one time only.
  - [x] **In-game:** run `openstate 2000 1` and `give 304 75`, then offer at the Sacred Sakura
    at the Grand Narukami Shrine; it climbs to level 3, the client gets
    `GadgetChainLevelChangeNotify` with chain 100002 at 2, and after a relog
    `GadgetChainLevelUpdateNotify` still carries chain 100002 at 2.
- `src/open_state.rs`: The official `OpenStateType` names the rows carry, as 7.2 ids, read
  through player-core's `is_open` (a `defaultState` row is open unstored).
- `src/persist.rs`: Save parts `feature-exploration/blossom`, `/explore`, `/group-link` and
  `/death-zone` (world owner), `/city`,
  `/offering`, `/reputation`, `/investigation`, `/tribal`, `/hunting`, `/aranara`, `/fishing` and
  `/routine`.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/region_search.rs`: `plays_of_region`, official `findPlaySetByRegion`: a region's region
  search plays through their search groups. The plays are not built; none is ever open (079).
- `src/reputation.rs`: `Reputation`, `add_exp` and level ups (also from a granted city exp item,
  official `addExpItem`), entrances, `GetCityReputationInfoReq`, `GetCityReputationMapInfoReq`,
  the level, explore and parent quest claims and `CityReputationDataNotify` (rank 3900).
  - [ ] **In-game:** open a city's reputation page; its level and exp show.
  - [ ] **In-game:** with Mondstadt's reputation open, run `give 315 400`; the console reports
    no refusal and the Mondstadt reputation page shows the higher level and exp.
- `src/request.rs`: The city reputation request board: the weekly draw (`try_refresh`, also
  past `CONST_VALUE_CITY_REPUTATION_PARAM` slot 4's forced time), the accept and cancel
  requests, the parent quest finish feed (`ReputationRequestFinished` after the reward) and
  `is_accepted_by_request`.
  - [ ] **In-game:** once the request quests have accept rows in the pack, in a city whose
    request board is open, open the board; this week's requests show, one can be accepted, and
    finishing its quest pays the request's reward once.
  - [ ] **In-game:** blocked as above. Finish a request quest with achievement 81029's watcher
    open; its progress moves by one.
- `src/reward.rs`: `check`, `pay` and the unchecked `grant`: a reward's city and tribe exp lines
  go to their `add_exp`, the rest through player-core's grant.
- `src/routine.rs`: `Routines` (official `PlayerRoutineComp`): the snow mountain draw on its
  weekly policy, open and close from offerings, the kill, gather and challenge feeds, host and
  guest credit, delayed unloads, `world_notify` and `PlayerRoutineDataNotify` (rank 4600).
  - [ ] **In-game:** once the seam feeds `on_monster_died` and sends `world_notify` on world
    entry, raise the Dragonspine tree to its routine level; the routine markers show, clearing
    one pays its reward and the next 04:00 Monday redraws them.
- `src/testing.rs`: Test-only `Harness` over a hand-built city, statue, blossom, offering,
  handbook, tribe, bounty, Aranara, routine, group link, death zone and enemy pack, recording this crate's events and intents.
- `src/tribal.rs`: `Tribes`, Natlan's recovered tribe reputation: `add_exp` (fed by tribe exp
  items), `finish_num`, the level, explore and parent quest claims and `TribalRules`.
  - [ ] **In-game:** once the tribal messages are recovered, in Natlan, open an unlocked tribe's
    reputation page; its level and exp show. Claim an explore reward once the tribe's area
    percent is met; the reward arrives once and the tribe's exp rises.
  - [ ] **In-game:** once the tribal messages are recovered, with `tribal_open_when_unresolved` at
    its default, open a tribe page the client shows as unlocked and claim a reached level reward;
    it arrives once. With it `false`, the same claim is refused as not open.
- `src/watchers.rs`: Leaf reports of `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_OFFERING_LEVEL`,
  `TRIGGER_OPEN_BLOSSOM_CHEST`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`, `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER`
  (the climate props at the finish), `TRIGGER_FINISH_ROUTINE`,
  `TRIGGER_CITY_REPUTATION_FINISH_REQUEST`, `TRIGGER_CITY_REPUTATION_LEVEL` (each level
  `reputation::add_exp` reaches), `TRIGGER_HUNTING_FINISH_NUM` and
  `TRIGGER_HUNTING_FAIL_NUM`, and the
  city, offering and reputation level refreshes installed at world init,
  which also finish the handbook's statue targets.
  - [x] **In-game:** on an account with Mondstadt reputation below level 8 and achievement 81024
    open, run `give 315` with enough exp to reach level 8; 81024 completes.
  - [ ] **In-game:** with the sacred tree already at a level an achievement asks for, relog and
    open the achievements; that achievement shows as complete.
  - [x] **In-game:** claim a ley line blossom of Wealth or Revelation; achievement 80023's
    progress moves by one.
  - [ ] **In-game:** once an activity lists watcher 1300136 (no 7.2 activity does), finish a
    refresh type 7 blossom in Dragonspine with the cold meter under 20; the watcher moves by one,
    and finishing one with the meter at 20 or more leaves it.
