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
  `CombineDataNotify`; a `QUEST` row unlocked between its two steps through `CombineQuestReads`,
  with `on_quest_accepted`, `on_quest_ended` and `on_parent_quest_ended` sending its formula
  notifies.
- `src/cook/compound.rs`: `CompoundQueues`, `PlayerCompoundMaterialReq`, `TakeCompoundOutputReq`
  (with the 7.2 claim all, `take_all`), `PlayerCompoundMaterialBoostReq`, `GetCompoundDataReq`
  and `CompoundDataNotify`; `unlock_compound` (official `unlockCompoundId`, a caught fish's
  compound, with `CompoundUnlockNotify`).
- `src/cook/mod.rs`: `Cooking`, `PlayerCookReq` (open state 9, auto quality, specialty replacement,
  extra dishes, proficiency, a `FoodCooked` per dish cooked at a named pot), `PlayerCookArgsReq`,
  `CookDataNotify`, and `ability_cook` (`AVATAR_NOT_ON_SCENE` unless the player's own avatar is
  in the team, `ESCOFFIER_SKILL_COOK_OVER_LIMIT` once the week's `EscoffierCooks` reach `CookRules`' cap, then
  one of the Escoffier cook drop const row's trees the pack has, picked by weight, rolled and
  granted under reason 1201, `FAIL` on any gap), reached only by `AvatarEscoffierSkillCookReq`
  (`on_escoffier_cook`, which answers the week's count too), and
  `AvatarEscoffierSkillCookDataNotify` at login and as the week turns.
- `src/forge.rs`: `ForgeQueues`, forge points, `ForgeStartReq`, `ForgeQueueManipulateReq`,
  `ForgeGetQueueDataReq`, `TakeAllForgeOutputReq`, the finish timer and `ForgeDataNotify`; a
  queue whose next item is over one item time away, left by a clock since set back, keeps its
  finished items and has the next one due one item time from now; `on_clock_rewound` moves every
  queue back by a live rewind and resends them.
- `src/lib.rs`: `PLUGIN` (`feature-craft`, a default `CookRules` when the game sets none), the
  burst ranks and the forge point refill events.
- `src/life.rs`: `LifeEffect`, parsed from proud skill `lifeEffectParams`, and `effects_of`.
- `src/persist.rs`: The `feature-craft/cook` (with the week's Escoffier cooks), `/forge` and
  `/combine` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/roll.rs`: Binomial draws over `WorldRng` and item map helpers.
- `src/testing.rs`: Test-only `Harness` over a hand-built craft pack.
- `src/unlock.rs`: The recipe, forge and combine unlock item ops, claimed at world init and run on
  `ItemUsed` (a forge or combine row whose seeded unlock method is not `FORMULA` refused), with `CookRecipeDataNotify`, `ForgeFormulaDataNotify`, `CombineFormulaDataNotify`
  and `MarkNewNotify`; a learned recipe is reported to the watchers and emitted as
  `RecipeUnlocked` for the quests, a stored forge to `UNLOCK_SPECIFIC_FORGE_OR`.
- `src/watchers.rs`: The official 3.4 craft watcher reports (`DO_COOK`, `SKILLED_AT_RECIPE`,
  `DO_COMPOUND`, `DO_FORGE`, `FORGE_WEAPON`, `DO_COMBINE`, `COMBINE_ITEM`, `UNLOCK_RECIPE`,
  `UNLOCK_SPECIFIC_RECIPE_OR`, `UNLOCK_SPECIFIC_FORGE_OR`) and the refreshes of the recipe and
  forge kinds.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the cook, combine and
  forge open state ids against the 7.2 `OpenStateConfigData` rows, and the quest combines 16003 and
  16006 opening between their pack steps.
