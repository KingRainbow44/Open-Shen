# Index of `open-shen-gcg-engine/`

The card duel (Genius Invokation, plan 076) as a pure, deterministic state machine: setup, seed
and operations in, ordered message packs and an outcome out. No I/O, clock or ECS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/catalog.rs`: `CardCatalog::load` from `GcgTables`: `CharacterDef`, `CardDef`, `SkillDef`
  with `SkillRun` (generic `Effect_Damage_<Element>_<N>` skills synthesised by `generic_damage`,
  the rest `Unwritten`), `ReactionTable` by unordered pair and rule list, `RuleConfig`,
  `DeckLimits`, NPC decks; `is_playable` and `unplayable`.
- `src/damage.rs`: `DamageElement`.
- `src/dice.rs`: `Element`, `DieFace` (`GCGDiceSideType` values), `Dice` with `roll`, the display
  `sort` and `remove`; `Cost`, `CostKind`, `pay` (exact cover only) and `Payment`.
- `src/error.rs`: `SetupError`, `OpError`, `CatalogError`, `StoreError`.
- `src/ids.rs`: `Controller` (`GCGControllerValue`), `CardGuid`, `CardId`, `SkillId`, `RuleId`,
  `DeckId`, `TokenKey` (client `GCGTokenType` values), `DuelTime`.
- `src/lib.rs`: Re-exports only.
- `src/phase.rs`: `Phase` (`GCGPhaseType` values) and `Awaiting`.
- `src/rng.rs`: `DuelRng`, xoshiro256** seeded through SplitMix64, with `below` and `shuffle`.
- `src/setup.rs`: `DuelSetup`, `SeatSetup` with `SeatKind`, `DeckList`, `FirstHand`,
  `PhaseTimers`.
- `src/testing.rs`: `TestCatalog`, the hand-made catalog builder (tests and the `test-catalog`
  feature).
