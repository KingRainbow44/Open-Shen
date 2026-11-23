# Index of `open-shen-feature-craft/`

Crafting (plan 068): cooking with proficiency and specialty dishes, the cooking pot's compound
queues, forging with forge points, and combine and conversion at the alchemy table.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_craft`.
- `proto/save.proto`: Save messages `CookCompBin`, `CompoundQueueBin`, `ForgeCompBin`,
  `ForgeQueueBin`, `CombineCompBin`; pinned by `proto/schema.lock`.
- `src/combine.rs`: `UnlockedCombines`, `CombineReq` (open state 30, the chosen avatar's
  `CombineMultiplyOutput` and `CombineReturnMaterial` talents, `return_share`, the row's drop),
  `CombineDataNotify`.
  - [ ] **In-game:** combine a material and convert one at the crafting bench; both results
    arrive and the costs are taken.
  - [ ] **In-game:** combine row 30002 once at the crafting bench; achievement 81065
    (`COMBINE_ITEM` type 8) shows 1 of 50.
- `src/compound.rs`: `CompoundQueues`, `PlayerCompoundMaterialReq`, `TakeCompoundOutputReq`
  (with the 7.2 claim all, `take_all`), `PlayerCompoundMaterialBoostReq`, `GetCompoundDataReq`
  and `CompoundDataNotify`; `unlock_compound` (official `unlockCompoundId`, a caught fish's
  compound, with `CompoundUnlockNotify`).
  - [x] **In-game:** start processing two meat at the cooking pot, wait for the timer, collect;
    the processed items arrive and the queue empties. While one item waits and one is ready, the
    pot shows one ready and one waiting, not the reverse.
  - [x] **In-game:** at a cooking pot, finish two batches of different processed items (say raw
    meat and flour) and press claim all; both outputs enter the bag in one response.
  - [x] **In-game:** finish a batch of raw meat and one of flour at the cooking pot, give yourself
    raw meat up to its stack limit and press claim all; the flour enters the bag, the raw meat
    stays ready in the pot and the client shows the bag-full notice (the `retcode_list` entry may
    show a second message, 068 Open question 1).
  - [ ] **In-game:** on an account whose Adventurer Handbook lists target 60017, start processing
    at the cooking pot three times; the target completes.
- `src/cook.rs`: `Cooking`, `PlayerCookReq` (open state 9, auto quality, specialty replacement,
  extra dishes, proficiency), `PlayerCookArgsReq`, `CookDataNotify`, and `ability_cook`, which
  answers `FAIL` (`CAN_NOT_FIND_AVATAR` for an avatar the player lacks), reached only by
  `AvatarEscoffierSkillCookReq` (`on_escoffier_cook`).
  - [ ] **In-game:** with Escoffier in the team, hold her elemental skill until its cook progress
    fills, the first hold since the server started; the gate log shows
    `AvatarEscoffierSkillCookReq` (2787) answered by `AvatarEscoffierSkillCookRsp` (2713), no
    dish arrives, and the server log shows the ability cook refusal for avatar 10000112.
  - [ ] **In-game:** run `openstate 9 1`, `give 100064 4`, `give 100012 4` and
    `tp 2683 200 -1642 3` (scene 3, Mondstadt); at the cooking pot by the Good Hunter, cook Sweet
    Madame manually and hit the perfect zone; the dish arrives, proficiency rises by one and 2
    Fowl and 2 Sweet Flower are taken. Cook it again outside the perfect zone; the dish arrives
    and proficiency stays put (official 3.4 raises it only on a perfect, quality 3, cook).
  - [ ] **In-game:** on a recipe at full proficiency, auto-cook five; five dishes arrive with no
    minigame. On a recipe below full, the auto option is refused.
  - [ ] **In-game:** cook a character's specialty recipe with that character selected; at least
    one specialty dish appears over a few perfect cooks.
  - [ ] **In-game:** cook any recipe manually and miss both the good and the perfect zone; a
    suspicious dish arrives and hidden achievement 81017 (`DO_COOK` below quality 2) completes.
  - [ ] **In-game:** cook a recipe until its proficiency is full; the count of achievement 80011
    (`SKILLED_AT_RECIPE`, 10 recipes) rises by one.
- `src/forge.rs`: `ForgeQueues`, forge points, `ForgeStartReq`, `ForgeQueueManipulateReq`,
  `ForgeGetQueueDataReq`, `TakeAllForgeOutputReq`, the finish timer and `ForgeDataNotify`; a
  queue whose next item is over one item time away, left by a clock since set back, keeps its
  finished items and has the next one due one item time from now.
  - [ ] **In-game:** forge a weapon at the Mondstadt blacksmith, wait past the shown time and
    collect it; the weapon arrives and the queue empties.
  - [ ] **In-game:** start forging enhancement ores at the blacksmith, log out, wait past the
    shown time, log in; the queue shows finished and claiming grants the ores.
  - [ ] **In-game:** cancel a forge before it finishes; materials and mora come back.
  - [ ] **In-game:** with `prop player_level 20`, `openstate 37 1`, `prop player_forge_point
    100000`, `give 101001 6`, `give 101003 12` and `give 202 1000`, at the Mondstadt blacksmith
    (`tp 2683 200 -1642 3`, scene 3) forge 3 Enhancement Ore (3 s each) and, in a second queue, 3
    Mystic Enhancement Ore (180 s each). About 4 minutes in, with one Mystic ore done, press claim
    all; 3 Enhancement Ore and 1 Mystic Enhancement Ore arrive in one reward popup and the other 2
    keep forging.
  - [ ] **In-game:** with a fresh account past the forge open state, forge on a row with a
    `forgePoint` cost; the forge point balance drops by the cost and is full again after the
    next daily reset.
  - [ ] **In-game:** forge and collect a 4-star weapon (forge row 13001, weapon 11406);
    achievement 80007 (`FORGE_WEAPON` rank 4) completes.
- `src/lib.rs`: `PLUGIN` (`feature-craft`), the burst ranks and the forge point refill events.
- `src/life.rs`: `LifeEffect`, parsed from proud skill `lifeEffectParams`, and `effects_of`.
- `src/persist.rs`: The `feature-craft/cook`, `/forge` and `/combine` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/roll.rs`: Binomial draws over `WorldRng` and item map helpers.
- `src/testing.rs`: Test-only `Harness` over a hand-built craft pack.
- `src/unlock.rs`: The recipe, forge and combine unlock item ops, claimed at world init and run on
  `ItemUsed`, with `CookRecipeDataNotify`, `ForgeFormulaDataNotify`, `CombineFormulaDataNotify`
  and `MarkNewNotify`; a learned recipe is reported to the watchers and emitted as
  `RecipeUnlocked` for the quests.
  - [ ] **In-game:** with `openstate 9 1`, `give 109303 1` and use Recipe: Mondstadt Hash Brown
    from the bag, then open a cooking pot without relogging; Mondstadt Hash Brown is listed as
    learned.
  - [ ] **In-game:** use a forge formula item, then open the blacksmith; the new forge item shows
    with the new mark and can be forged.
  - [ ] **In-game:** use a combine formula item (for example 221001), then open the crafting
    bench; the new combine shows with the new mark and can be crafted.
  - [x] **In-game:** run `give 109440 1` and use it; recipe 2009 is learned, achievement 81044
    (`UNLOCK_SPECIFIC_RECIPE_OR` 2009) completes and the count of achievement 80008
    (`UNLOCK_RECIPE`) rises by one.
- `src/watchers.rs`: The official 3.4 craft watcher reports (`DO_COOK`, `SKILLED_AT_RECIPE`,
  `DO_COMPOUND`, `DO_FORGE`, `FORGE_WEAPON`, `DO_COMBINE`, `COMBINE_ITEM`, `UNLOCK_RECIPE`,
  `UNLOCK_SPECIFIC_RECIPE_OR`) and the refreshes of the recipe kinds.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the cook, combine and
  forge open state ids against the 7.2 `OpenStateConfigData` rows.
