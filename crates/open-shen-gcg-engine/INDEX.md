# Index of `open-shen-gcg-engine/`

The card duel (Genius Invokation, plan 076) as a pure, deterministic state machine: setup, seed
and operations in, ordered message packs and an outcome out. No I/O, clock or ECS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dice.rs`: `Element`, `DieFace` (`GCGDiceSideType` values), `Dice` with `roll`, the display
  `sort` and `remove`; `Cost`, `CostKind`, `pay` (exact cover only) and `Payment`.
- `src/error.rs`: `SetupError`, `OpError`, `CatalogError`, `StoreError`.
- `src/ids.rs`: `Controller` (`GCGControllerValue`), `CardGuid`, `CardId`, `SkillId`, `RuleId`,
  `DeckId`, `TokenKey` (client `GCGTokenType` values), `DuelTime`.
- `src/lib.rs`: Re-exports only.
- `src/phase.rs`: `Phase` (`GCGPhaseType` values) and `Awaiting`.
- `src/rng.rs`: `DuelRng`, xoshiro256** seeded through SplitMix64, with `below` and `shuffle`.
