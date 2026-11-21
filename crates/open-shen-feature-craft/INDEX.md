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
- `src/compound.rs`: `CompoundQueues`, `PlayerCompoundMaterialReq`, `TakeCompoundOutputReq`
  (with the 7.2 claim all, `take_all`), `PlayerCompoundMaterialBoostReq`, `GetCompoundDataReq`
  and `CompoundDataNotify`.
  - [x] **In-game:** start processing two meat at the cooking pot, wait for the timer, collect;
    the processed items arrive and the queue empties. While one item waits and one is ready, the
    pot shows one ready and one waiting, not the reverse.
  - [x] **In-game:** at a cooking pot, finish two batches of different processed items (say raw
    meat and flour) and press claim all; both outputs enter the bag in one response.
  - [x] **In-game:** finish a batch of raw meat and one of flour at the cooking pot, give yourself
    raw meat up to its stack limit and press claim all; the flour enters the bag, the raw meat
    stays ready in the pot and the client shows the bag-full notice (the `retcode_list` entry may
    show a second message, 068 Open question 1).
- `src/cook.rs`: `Cooking`, `PlayerCookReq` (open state 9, auto quality, specialty replacement,
  extra dishes, proficiency), `PlayerCookArgsReq`, `CookDataNotify`, and `ability_cook`, which
  answers `FAIL`.
  - [ ] **In-game:** cook a Sweet Madame at a cooking pot and hit the perfect zone; the dish
    arrives, the proficiency bar rises by one, and the ingredients drop by the recipe amounts.
  - [ ] **In-game:** on a recipe at full proficiency, auto-cook five; five dishes arrive with no
    minigame. On a recipe below full, the auto option is refused.
  - [ ] **In-game:** cook a character's specialty recipe with that character selected; at least
    one specialty dish appears over a few perfect cooks.
- `src/forge.rs`: `ForgeQueues`, forge points, `ForgeStartReq`, `ForgeQueueManipulateReq`,
  `ForgeGetQueueDataReq`, `TakeAllForgeOutputReq`, the finish timer and `ForgeDataNotify`.
  - [ ] **In-game:** forge a weapon at the Mondstadt blacksmith, wait past the shown time and
    collect it; the weapon arrives and the queue empties.
  - [ ] **In-game:** start forging enhancement ores at the blacksmith, log out, wait past the
    shown time, log in; the queue shows finished and claiming grants the ores.
  - [ ] **In-game:** cancel a forge before it finishes; materials and mora come back.
  - [ ] **In-game:** start two forges, wait until both have finished items and press claim all;
    every finished item arrives in one reward popup and unfinished items keep forging.
  - [ ] **In-game:** with a fresh account past the forge open state, forge on a row with a
    `forgePoint` cost; the forge point balance drops by the cost and is full again after the
    next daily reset.
- `src/lib.rs`: `PLUGIN` (`feature-craft`), the burst ranks and the forge point refill events.
- `src/life.rs`: `LifeEffect`, parsed from proud skill `lifeEffectParams`, and `effects_of`.
- `src/persist.rs`: The `feature-craft/cook`, `/forge` and `/combine` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/roll.rs`: Binomial draws over `WorldRng` and item map helpers.
- `src/testing.rs`: Test-only `Harness` over a hand-built craft pack.
- `src/unlock.rs`: The recipe, forge and combine unlock item ops, claimed at world init and run on
  `ItemUsed`, with `CookRecipeDataNotify`, `ForgeFormulaDataNotify`, `CombineFormulaDataNotify`
  and `MarkNewNotify`.
  - [ ] **In-game:** use a recipe item from the bag; the recipe appears in the cooking menu at once.
  - [ ] **In-game:** use a forge formula item, then open the blacksmith; the new forge item shows
    with the new mark and can be forged.
  - [ ] **In-game:** use a combine formula item (for example 221001), then open the crafting
    bench; the new combine shows with the new mark and can be crafted.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the cook, combine and
  forge open state ids against the 7.2 `OpenStateConfigData` rows.
