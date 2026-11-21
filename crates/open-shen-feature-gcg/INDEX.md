# Index of `open-shen-feature-gcg/`

The card game, player side (plan 074): owned cards, decks and their packets, cards from items,
Invokation level and exp, level challenges and the settle, the duel link to multi.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_gcg`.
- `proto/save.proto`: Save messages `GcgDeckSystemCompBin`, `GcgProgressCompBin`,
  `GcgChallengeCompBin`, `GcgTavernCompBin`, `GcgActiveDuelCompBin` and their parts; pinned by
  `proto/schema.lock`.
- `src/challenge.rs`: `Settle` and `DuelStats` (multi's settle as plain values), challenge
  judgement against the settle's counters, `settle` (a win finishes each challenge once and
  returns its reward), `is_unlocked` over a level's `condList` (`GCG_LEVEL` only).
  - [ ] **In-game:** after a win, open the challenge list; the level's challenges show as done and
    stay done after a relog.
- `src/deck.rs`: `DeckLimits`, `is_valid`, `check_save`, the initial deck, `duel_deck` (a game's
  fixed deck or the valid current deck), `GCGDSDeckSaveReq` and `GCGDSChangeDeckNameReq`; delete,
  current, back, field and face handlers built but not registered (no base command id).
  - [ ] **In-game:** finish the card game's opening quest; the deck builder opens with the initial
    deck of three characters and 30 cards, marked valid.
  - [ ] **In-game:** edit a deck, save it, relog; the deck and its name are as saved.
- `src/duel.rs`: `StartError`, `DuelPlan`, `plan_start`, `on_created`, `GCGOperationReq`
  forwarding, `on_push`, `apply_settle`, `GCGSettleOptionReq` (exit only); start, init finish,
  ask and back handlers built but not registered (no base command id), with their reply calls.
  - [ ] **In-game:** once the game executors and the start request's command id exist, start a
    world NPC duel; the start screen shows both players, the duel table loads, and a win shows the
    settle screen with the challenge rewards in the bag afterwards.
  - [ ] **In-game:** start one duel of each kind (world, character, boss); each loads dungeon 2162
    at point 0 with the right table art.
  - [ ] **In-game:** after a win, pick exit on the settle screen; the player leaves the duel table.
- `src/intent.rs`: `CreateDuel`, `ForwardDuelInit`, `AskDuel`, `ForwardDuelOperation`,
  `GiveUpDuel`, `BackToDuel` (executed by the game against multi) and `LeaveDungeon`.
- `src/items.rs`: The four `ITEM_USE_GAIN_GCG_*` ops on `ItemUsed`: card counts, faces, backs and
  fields; `GCGDSCardNumChangeNotify`.
  - [ ] **In-game:** buy a card in the card shop; its count in the collection rises at once.
- `src/lib.rs`: `PLUGIN`, the deck system's open state (3300) and the initial deck it grants.
- `src/login.rs`: The login burst at rank 6800: basic, level challenge, deck system, tavern, and
  the brief of an active duel; face type to face row id.
  - [ ] **In-game:** log in fresh and watch the data burst; the collection, level and challenge
    screens show correct data without any client error.
  - [ ] **In-game:** unlock a golden card face, relog; the collection shows the face as unlocked.
- `src/model.rs`: Ids, `GcgDeckSystem`, `GcgProgress`, `GcgChallenges`, `GcgTavern`,
  `GcgActiveDuel`, the runtime `GcgDuelLink`, `BusinessType` and its proto number.
- `src/persist.rs`: The five `feature-gcg/*` save parts with a golden test.
- `src/progress.rs`: `add_exp` through the level table, exp from item 146, `GCGGrowthLevelNotify`,
  the `CondKind::GcgLevel` evaluator, `GcgExpOverflowed`.
  - [ ] **In-game:** win a duel whose challenge reward carries Invokation exp; the level screen's
    exp bar rises by the reward's amount.
- `src/proto.rs`: The generated save messages and the schema lock test.
