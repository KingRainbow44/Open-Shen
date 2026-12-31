# Human - GCG Engine

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"As proposed"

"Own resource pack repo"

"World first"

"Engine + authored card scripts in the pack"

"Add a reminder somewhere regarding the GCG system: since we don't have the cards' behavior, we can technically rewrite it ourselves using the descriptions of the cards' abilities. These descriptions are in the game's textmaps, so we can use those. We just need to find a way to pull the textmap strings for the GCG system exclusively. Then, an agent can pick at each card."

---

# Agent - GCG Engine

## Scope

Builds `crates/open-shen-gcg-engine`: the card duel (Genius Invokation) as a pure, deterministic
state machine, plus its AI. Input is a setup, a seed, operations and elapsed time; output is the
ordered message log the client renders and the final outcome. No I/O, no clock, no ECS, no broker.

Left to other plans: hosting duels, seats, timers in wall time, relaying and settling
(`037_MULTI_MATCH_MP`); mapping engine output to base client messages (`037`, `gcg/wire.rs`);
player decks, progression and starting a duel (`074_FEATURE_GCG`); the GCG tables' row structs in
`open-shen-resources` (this plan adds them, in `excel/gcg.rs`, following `017_RESOURCES_TABLES`);
the authored skill scripts, which are pack content (`018_RESOURCE_PACK` repository).

### Honest size

The official engine (`multiserver/src/card_game`, `card_ai`) is about 7 MB of decompiled code. It
is data driven: each of 3,582 skills in `GCGSkillExcelConfigData` names a `skillJson` (3,168
distinct names), and a server-only config per name lists triggers, conditions (about 60 kinds,
`ConfigGCGCondition*`) and effects (about 43 kinds, `GCGExecEffect*` and `GCGEffect*`). Those
configs are not in any client dump. What the 7.2 client does carry: every card, character, skill,
cost, deck, rule and reaction table, and `BinOutput/GCG/Gcg_DeclaredValueSet` (903 files of the
numbers each skill declares, such as damage and element). So the rules engine and the effect
vocabulary are code here, and per-card behaviour is authored data, blocked until written.

| Stage | Contents | Estimate |
|---|---|---|
| 1 Core rules | state, guids, dice and costs, phases, operations, generic damage skills, energy, auras and the reaction matrix, death and forced switch, round limit, message log, views | 4 to 6 k lines |
| 2 Vocabulary | script schema and interpreter: triggers, conditions, effects, modifiers, statuses, combat statuses, summons, supports, equipment, usage tokens, declared values | 4 to 5 k lines |
| 3 Content | authored scripts for the starter deck (`CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK`) and the 7.2 tavern NPC decks first, then the rest | pack work, per card |
| 4 AI | the official behaviour tree runtime, its node set and plan manager, authored trees | 2 to 3 k lines |
| 5 Extras | skill preview, reconnect history, PvE intentions, vehicles, discover | later |

Card behaviour is authored pack content, as the human ruled ("Engine + authored card scripts in
the pack"): scripts in this crate's schema, using `Gcg_DeclaredValueSet` numbers, written from
the cards' text map descriptions (the reminder under Data), starting with the starter deck and
the tavern NPC decks. A duel starts only when every card in both decks and every reaction the
rule enables is playable (stage 3 content exists), so partial content is safe: decks with
unwritten cards, and rules with unwritten reaction skills, are refused at setup.

## Depends on

- `003_TYPES` (assumed): nothing beyond std types; ids here are the engine's own newtypes.
- `016_RESOURCES_READER` and `017_RESOURCES_TABLES`: `ResourcePack::gcg()`, `Area::Gcg`,
  `Table`, `MultiTable`, row conventions, `PackError`.
- `018_RESOURCE_PACK`: name maps for the obfuscated `GCGRuleExcelConfigData` fields, and a
  `Server/Gcg/Skill/<skillJson>.json` overlay directory (to be added to the pack format).
- `010_INTERNAL_MESSAGES`: a logic crate's own `proto/` package, compiled by its `build.rs`
  through 007's `InternalBuild`, with a `schema.lock` and the persisted-schema rules; encoded with
  `open-shen-protobuf`'s base codec (006).
- Crates: `serde`, `serde_json` (script parsing), `thiserror`, `tracing`, `open-shen-protobuf`;
  build dependency `open-shen-protobuf-compiler`. No `rand`: the engine carries its own generator
  so a seed means the same duel forever (agent).

## Design

### Crate layout

```
crates/open-shen-gcg-engine/src/
  lib.rs        re-exports Duel, DuelSetup, Operation, Pack, Msg, Outcome, CardCatalog, ai
  ids.rs        Controller, CardGuid, CardId, SkillId, RuleId, DeckId, TokenKey
  rng.rs        DuelRng (SplitMix64 seeding xoshiro256**)
  catalog.rs    CardCatalog from GcgTables plus scripts; playability
  script.rs     SkillScript schema: Trigger, TriggerPoint, Condition, Effect, Modifier, Value
  dice.rs       DieFace, Dice, Cost, CostKind, pay, sort order
  state.rs      Duel, Field, CardState, CharacterState, Aura, Zone
  phase.rs      Phase, transitions, awaiting, default operations
  ops.rs        Operation and validation
  resolve.rs    action queue, death checks
  trigger.rs    Event, ScriptCtx, board order, trigger collection, Condition and Value reads
  effect.rs     the Effect interpreter, cards entering and leaving play, tokens and usages
  modifier.rs   the Modifiers in play: damage revisions, cost revisions, quick switch, fixed dice
  damage.rs     Damage and its pipeline
  reaction.rs   aura rules and the reaction matrix
  output.rs     Msg, Pack, ActionKind
  view.rs       DuelView and per-viewer redaction
  ai/           tree.rs (runtime), nodes.rs, plans.rs (plan manager), mod.rs (decide)
  error.rs      SetupError, OpError, CatalogError, StoreError
  proto.rs      the generated `open_shen.gcg_engine` messages (010)
  store.rs      DuelSetup and Operation to and from their store messages
```

`proto/store.proto` (package `open_shen.gcg_engine`) and its `schema.lock` sit beside `src/`,
compiled by the crate's `build.rs` (010).

### Ids and time

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Controller { A, B }                      // GCG_CONTROLLER_A = 1, B = 2
impl Controller {
    pub const fn wire(self) -> u32;               // 1 or 2
    pub const fn index(self) -> usize;            // 0 or 1
    pub const fn other(self) -> Self;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CardGuid(NonZeroU32);                  // per duel, from 1, never reused
pub struct CardId(pub u32);                       // GCGChar or GCGCard excel id
pub struct SkillId(pub u32);                      // GCGSkillExcelConfigData id
pub struct RuleId(pub u32);
pub struct DeckId(pub u32);
pub struct TokenKey(pub u32);                     // GCGToken.key

/// Milliseconds since the duel was created; the host converts its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DuelTime(pub u64);
```

Determinism rules (agent): all randomness from `DuelRng`; all iteration over `BTreeMap` or `Vec`
in a defined order; no floating point in rules. Same catalog, setup, seed and operation list give
byte-identical output, which a golden test pins.

Replay (037 snapshots rooms this way): a duel is a function of `(seed, DuelSetup, ordered
operations)`, where the list holds every operation applied, timeout defaults and AI moves
included. `tick` returns the default operations it applied and the AI's `decide` returns a plain
`Operation`, so the host logs both, and a replay is `Duel::new`, `start`, then `apply` for each
entry in order; it never re-runs a timer choice or the AI. `now` only places timer deadlines and
drains the bonus pools: it changes no rule state, so a replay at the restore time reaches the same
state. The log holds no times, so a restored duel has every pool full again and fresh deadlines;
with a nonzero `turn_ms` the packs match in number and order, while with `turn_ms` 0 a timer
whose pool had run dry runs again, so its `OpTimer` messages can differ. An entry `apply` refuses
during a replay fails the replay.

A replay is only meaningful under the rules that logged it, so the catalog carries a rules
fingerprint that 037 stores with each room; a room whose stored fingerprint differs from the
running catalog's is not replayed but settled (human ruling; 037 settles it as it settles a
replay failure). The fingerprint hashes the catalog's rows, its skill scripts, declared values and
what a monster side plans with (`max_intentions`, each `SkillAi`'s blocking cards and count), in
their `BTreeMap` order, and `RULES_REVISION`, a constant bumped whenever an engine change
alters the outcome of some operation list.

### State

```rust
#[derive(Clone)]
pub struct Duel {
    rule: RuleConfig,
    round: u32,
    phase: Phase,
    first: Controller,                    // acts first this round
    current: Controller,
    fields: [Field; 2],
    cards: BTreeMap<CardGuid, CardState>,
    next_guid: u32,
    rng: DuelRng,
    op_seq: u32,
    pending: Option<Awaiting>,
    outcome: Option<Outcome>,
    log: Vec<Pack>,                       // packs produced by the current call
}

#[derive(Clone)]
pub struct Field {
    pub deck: Vec<CardGuid>,              // top is last
    pub hand: Vec<CardGuid>,
    pub characters: Vec<CardGuid>,             // one to four
    pub active: Option<usize>,            // None while a removed active one awaits its pick
    pub vacated: Option<usize>,           // cur_order_index until that pick
    pub combat_statuses: Vec<CardGuid>,   // GCG_ZONE_TYPE_ONSTAGE
    pub summons: Vec<CardGuid>,           // at most 4
    pub supports: Vec<CardGuid>,          // GCG_ZONE_TYPE_ASSIST, at most 4
    pub dice: Dice,
    pub passed: bool,
    pub round_vars: RoundVars,            // plays, switches, tunes this round
    pub used_legend: bool,
}

#[derive(Clone)]
pub struct CardState {
    pub guid: CardGuid,
    pub id: CardId,
    pub owner: Controller,
    pub zone: Zone,
    pub tokens: BTreeMap<TokenKey, i32>,  // usages, shield points, counters
    pub character: Option<CharacterState>,
    pub attached_to: Option<CardGuid>,    // statuses and equipment on a character
}

#[derive(Clone)]
pub struct CharacterState {
    pub hp: u32, pub max_hp: u32,
    pub energy: u32, pub max_energy: u32,
    pub aura: Aura,
    pub alive: Life,
    pub attachments: Vec<CardGuid>,       // GCG_ZONE_TYPE_MODIFY of this character
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life { Alive, Defeated }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone { Deck, Hand, Character, Modify, Summon, Assist, OnStage, Removed }
```

Zone values map one to one onto `GCGZoneType`. Card guids are allocated A's characters, B's
characters, then each deck after its shuffle, then cards created in play (agent).

### Dice and costs

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Element { Cryo, Hydro, Pyro, Electro, Anemo, Geo, Dendro }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DieFace { Omni, Of(Element) }              // GCGDiceSideType, PAIMON = Omni

pub struct Dice { faces: Vec<DieFace>, slots: Vec<u32> } // display order, each die's client slot

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostKind { Element(Element), Matching, Unaligned, Energy, Legend }
pub struct CostItem { pub kind: CostKind, pub count: u8 }
pub struct Cost(pub Vec<CostItem>);                 // from costList; empty entries skipped

impl Dice {
    /// Omni first, then elements of the owner's living characters (active first), then the
    /// rest by count descending, then by `Element` order.
    pub fn sort(&mut self, priority: &[Element]);
    pub fn roll(count: u8, rng: &mut DuelRng) -> Self;
}
```

The client indexes dice by slot, as official `GCGDiceZone`: a cost empties its slots without
moving the rest (`costDice`), an added die takes the first empty slot (`addDice`), a tune keeps
its slot (`setDice`), a reroll keeps each die's slot (`reroll`), and a roll numbers every die
afresh from 0 (`roll` clears the zone). The reroll message and the `GCGDuel` snapshot list the
dice by slot with `INVALID` in each emptied one (official `getDiceVec`), so a client that
reconnects or asks for the duel mid-round indexes them as before. `Dice` keeps each die's
slot through `remove`, `sort`, `set` and `push`; engine operations still name dice by position,
and multi turns the client's slots into positions (`Operation::map_dice`, `Dice::positions`)
before `apply`. `CostDice` and `DiceReroll` name slots; `AddDice` carries each die's slot and face,
and wire sends only the slots that changed, as official. Found in-game: after a three-die cost the
7.2 client tuned its die at slot 7 while the engine, then compacting, held five.

```rust

/// Checks that `selected` (indices into dice) pays `cost` exactly, after revisions.
pub fn pay(dice: &Dice, selected: &[u32], cost: &Cost, energy: u32) -> Result<Payment, OpError>;
```

`CostKind` comes from `GCGCostExcelConfigData` types: the seven `GCG_COST_DICE_<ELEMENT>`,
`SAME` is `Matching` (all dice one face, Omni wild), `VOID` is `Unaligned` (any), `ENERGY`,
`LEGEND` (once per duel). The client sends die indices; `pay` accepts only an exact cover, no
extra dice. The display order rule is (agent) and has an in-game check: the client addresses dice
by index, so a different order would pay with the wrong dice.

### Phases and turns

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Start, Draw, OnStage, Dice, PreMain, Main, End, Die, Reroll, Redraw, Fin }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaiting {
    Redraw { who: BTreeSet<Controller> },
    SelectOnStage { who: BTreeSet<Controller> },
    Reroll { who: BTreeSet<Controller>, left: [u8; 2] },
    Action { who: Controller },
    DieSelect { who: BTreeSet<Controller> },
    Nothing,
}
```

Order, from the official `GCGPhaseMgr::getNextPhase`: `Start, Draw, OnStage, Dice, PreMain, Main`,
`Main` repeats until both passed, then `End`, then `Dice` again. `Redraw`, `Reroll` and `Die` are
special phases entered from inside another and returned from; `Fin` is terminal.

- Start: shuffle decks (not with the game row's `isIgnoreDeckShuffle`, as official
  `GCGPhaseStart` skips it), decide `first` (`FirstHand::Random` or fixed). Official Start also waits
  for each client's start confirm on the rule's `initTimeOut`; 037 runs that wait before
  `Duel::start` (its Init step), so the engine has none. `Duel::start` announces no change to
  `Start`: its first pack is the `FIRST_HAND` perform and the change from `Start` to `Draw`, as
  official `GCGPhaseStart::onPhaseExit` sends the perform as the phase is left. Official enters
  `Start` (allowing both controllers) when the game is created, before any client asks; a
  `Start` change allowing nobody makes the 7.2 client stop waiting for `Draw` and never send
  `GCGInitFinishReq`. The 7.2 client applies no pushed phase change while it loads, so 037
  starts the duel at the first ask (074, duel start).
- Draw: the first side draws the rule's `firstDrawNum`, the other `secondDrawNum` (5 and 5 in
  7.2), then `Redraw` for each side whose deck held cards before the draw, as official
  `GCGPhaseDraw::onPhaseEnter` marks a side with an empty deck done, and for neither with the
  game row's `isIgnoreRedraw` (official `onInit` allows nobody then). With no side left the duel
  goes straight on to `OnStage`, sending no `Redraw` change: the guide games 30101 and 30102
  have no action cards in 3.4 or 7.2, and 30101 to 30105 set both flags. Their starting field
  cards and preset active characters are server-only (`079#gcg-game-opening-setup`). A redraw returns the chosen cards, shuffles, and draws cards
  whose id was not returned first, as official `GCGActionRedraw` with `is_redraw_same` off. Each
  side done with a shared wait (redraw, opening character, reroll, defeat replacement) sends
  `UpdateController` with the sides still allowed, as official `markControllerDone` calls
  `notifyControllerDone`. The 7.2 client holds the phase change after `Redraw` until its own
  side is no longer allowed (its redraw phase's tick, static), so without it Confirm on Switch
  Hand led nowhere (074).
- OnStage: both choose an active character simultaneously. Once both are in, round 1 is
  announced (`DuelDataChange`) before the dice, as official `GCGPhaseOnStage::onPhaseExit`.
- Dice: roll 8 each (base, modified by effects), then `Reroll` with one reroll each. The change
  to `Dice` allows both sides, as official `GCGPhaseDice::onInit` adds each side's reroll count
  before `notifyPhaseChange`; the 7.2 dice phase sets up the local reroll only while its own
  seat is allowed (static; that it runs at the change is not yet traced). After a change allowing
  nobody, Confirm on the Reroll screen sent nothing. A side's last reroll sends its
  `UpdateController` before the `DiceReroll` pack, as official `GCGPhaseDice::reroll` marks the
  side done before it enqueues the action. Official map values are the rerolls left and a side
  done stays at 0; ours list the allowed sides at 1.
- PreMain: round-start triggers, `first` side then the other.
- Main: `current` acts. Combat actions (attack, switch, pass) hand the turn to the other side
  unless it passed; fast actions (play card, tune, a switch made fast by a modifier) keep it. The
  first side to pass becomes next round's `first`. Each turn is its own `Main`, as official: a
  combat action or pass first sends `UpdateController` allowing nobody (`markControllerDone`),
  and once it resolves `GCGPhaseMgr::toNextPhase` changes `Main` to `Main` allowing the next side
  (`switchHand` keeps a side whose opponent passed). A defeat replacement goes first and its
  change back to `Main` opens the turn. The 7.2 client never moved the turn on a bare
  `UpdateController` after the AI's action ("It is not your turn"). Statically, its queued
  phase change skips the done check when the phase stays the same, and applying it sets the
  allow map and re-enters the current phase object instead of building a new one.
- End: official `switchHand` turns `current` to the other side even after the last pass, so the
  End Phase belongs to the first passer: its end-phase triggers in board order, then the other
  side's, Electric Shocks in the same order, each side draws `drawCardNum` (2 in rules 1 to 3),
  current side first (`GCGPhaseEnd::onPhaseEnter`), then the round increases (`DuelDataChange`)
  and round counts drop on the current side's board, then the other's (`onRoundChange` walks
  `foreachCardOnControllerId` per side). Rounds start at
  1, and as official `GCGPhaseEnd::onPhaseExit` the duel ends with `EndReason::RoundLimit` and no
  winner once the round reaches `CONST_VALUE_GCG_ROUND_LIMIT` (15), so after round 14's End.
- Draws stop at the rule's `handCardLimit` (10 in 7.2): a card drawn into a full hand leaves
  play and is listed in `MoveCard.failed`, as official `fail_guid_list`. As official
  `GCGUtils::moveCard`, every drawn card, a burned one too, is first shown as a hand card
  (`NewCard`, before the `MoveCard`), so its owner sees which card was lost and the opponent a back.
- Die: when active characters are defeated and others live, every such side selects a new one at
  once (`Awaiting::DieSelect` holds the set, as official `GCGPhaseDie`); nothing else runs until
  all have. A defeated character whose row sets `isRemoveAfterDie` leaves the character zone
  first (`REMOVE_AFTER_DIE`), so a removed active one leaves its side with none on stage until
  the pick; reserve entries wait for the picks (074 "Endless Swarm duel rules").

Default operations on timeout (agent, matching the official `defaultOperation` hooks): redraw
nothing, select the first living character, reroll nothing, pass in `Main`, select the first
living character in `Die`.

Timers follow official `GCGOperationTimer`: each side's timer runs for a base (`turnTime`) plus
what is left of a bonus pool, and time an operation takes past the base comes off the pool. The
pools are set on both sides as official `setTime` does: `startBonusTime` for the redraw and the
opening choice, `rollBonusTime` for the reroll, `roundTime` for a round's actions and forced
choices. A side still waiting after its operation (another reroll) restarts its timer; a timer
whose base and pool are both 0 does not run. A running timer that stops (its side operated, a
new wait began, the duel ended) sends `OpTimer` with `begin` and `deadline` 0, as official
`tryStop`. The lengths come from the rule row (`RuleConfig::timers`, official
`GCGGameMode::init` copying the row's four times) unless `DuelSetup.timers` (`PhaseTimers`) is
set: multi fills it from its config as an operator override, which then times every duel in place
of the row's own. Unset, a row without timers times nothing, as official (Data).

### Operations

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Redraw { cards: Vec<CardGuid> },
    SelectOnStage { character: CardGuid, dice: Vec<u32> },
    Reroll { dice: Vec<u32> },
    Attack { skill: SkillId, dice: Vec<u32> },
    PlayCard { card: CardGuid, dice: Vec<u32>, targets: Vec<CardGuid>, replace: Option<CardGuid> },
    Tune { card: CardGuid, die: u32 },               // GCGOperationReboot
    Pass,
    Surrender,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OpError {
    #[error("duel is over")] Finished,
    #[error("not this controller's operation")] NotYourTurn,
    #[error("operation not allowed in {0:?}")] WrongPhase(Phase),
    #[error("card {0:?} is not where the operation needs it")] BadCard(CardGuid),
    #[error("dice selection does not pay the cost")] CannotPay,
    #[error("die index {0} out of range")] BadDie(u32),
    #[error("skill {0:?} cannot be used now")] SkillUnavailable(SkillId),
    #[error("target is not valid for this card")] BadTarget,
    #[error("character is defeated")] Defeated,
}
```

`SelectOnStage` covers both the initial choice and switching in `Main` (cost one unaligned die,
revisable). An `OpError` changes nothing and produces no pack; the host answers the client's
`GCGOperationRsp` with the matching retcode.

`Operation::Gm` (`GmChange`, `gm.rs`) is the console's change (official multi GM `TOKEN`, `KILL`,
`DICE` and `HAND`), never sent by a client: `apply` runs it before any turn check or clock stop,
and the host logs it like any operation, so a replay repeats it. `SetHp` caps at the max HP; 0 is
refused outside a Main wait and otherwise defeats as a hit does (`WouldBeDefeated` guard,
`CharDie`, `CharacterDefeated`, die select or the end), then `hand_turn` reopens the turn as after
a played card. `SetDice` replaces the operator's dice (at most 16, sorted); wire names every slot
up to 16 in `dice_map`, the emptied ones `INVALID`, and every old one in `before_dice_map`, as
official `setDice`; the opponent's copy, its dice hidden, names no slot. `AddHand` (official
`onGMCreateHand`) puts a new card of the id into the operator's hand with `NewCard` and
`AddCards`; an id that is no action card (official takes any known card) or a full hand is
`OpError::CannotAdd`. All send `GCG_REASON_GM` and a fresh `NotifyCost` in a Main wait.
`Duel::character_by_guid` finds a character card by its guid; `Duel::character_on` finds the
character of an id on one side, defeated or not, and `Duel::character_by_id` the same on the
caller's side, looking on the other side only when the caller fields no copy, so a defeated own
copy is refused as `Defeated`. Multi picks one by `GcgGmHp.lookup`: its zero, which a game older
than the field sends, reads a guid and else an id; a value multi does not know is refused.

### Resolution

```rust
pub(crate) enum Action {
    UseSkill { source: CardGuid, skill: SkillId, from_seq: u32, use_kind: SkillUse },
    Damage(Damage),
    SkillEnd { source: CardGuid, skill: SkillId },    // energy gain and UseSkillEnd
    ReactionEnd { skill: SkillId },
    Effect { ctx: ScriptCtx, effect: Effect },
    Trigger { card: CardGuid, skill: SkillId, index: usize, event: Event },
    Fire(Event),                                      // collects the event's triggers as it runs
    Consume { card: CardGuid, count: u8 },            // usages off GCG_TOKEN_LIFE
}
```

`resolve` (the shape of the official `GCGActionMgr::tryLoop`):

1. Start with the operation's actions in a `VecDeque`.
2. Pop the front, execute it, append its messages to the current pack.
3. Each event it raises (damage dealt, character defeated, card played, switch, skill used)
   collects matching triggers in board order, official `GCGActionTrigger::exec`: the trigger
   action's controller first, then the opponent, each through
   `GCGSkillLogic::foreachCardOnControllerId` (`skill/gcg_skill_logic.cpp`): the active character
   when activated, then its modify zone; the on-stage zone (combat statuses); each back-stage
   character in zone order with its modify zone; the summon zone; the assist zone (supports).
   Every zone runs in insertion order (`GCGCardZone::addCard` appends), so a character's statuses
   and equipment interleave as they came. Official `doCurControllerAllCardEffects`, which runs
   revises and `tryDuductionByShield`, walks the same order, so modifiers and shields share it.
   The engine still skips a defeated back-stage character (its in-play rule); official visits it
   and leaves the refusal to the skill's own checks. The first side is the duel's current
   controller, not the event's side (`GCGSkillLogic::trigger` creates the action on
   `getCurControllerId`). Collection checks only the trigger type (`isPreCanTriggerSkill`); each
   trigger's condition is read when it runs. So Gaming's Bringer of Blessing, equipped before
   the Burst's 113162, heals him from 3 to 5 before 113162 reads his HP, and 113162 then
   pierces him for 1 (the pack test now expects 4, the fallback order gave 5).
4. Triggered actions go to the front of the queue in that order, so a reaction to an effect
   resolves before the next effect of the same skill.
5. The win check runs after every action, as official `GCGGameMode::onCardDie` does at each
   skill's end: a side left with no living character has its fresh defeats processed (`CharDie`,
   attachments stripped) and the duel ends at once, the other side winning, both sides beaten a
   draw. The rest of the queue and the defeat's own triggers never run (official `toFinPhase`
   calls `clearAllAction`), so of two lethal End Phase hits the first one's side wins, and a
   `CharacterDefeated` or `TakeDamage` revive cannot save a side's last character (official
   skips a dying character's `ON_BEING_DAMAGE` too). Only a `WouldBeDefeated` trigger, which
   keeps the character alive at 0 HP, lets the duel go on. Otherwise, after the queue empties,
   defeated characters are processed (usage tokens, `CharacterDefeated` triggers), then a `Die`
   phase if an active character fell. The engine checks per action, official per skill, so one
   skill that defeats both sides' last characters (a self-hit after the lethal one) draws
   officially and goes to the first hit here (agent); no pack script does that.
   A skill or reaction the lethal hit cut short still sends its end, before `CharDie`.
6. More than 4,096 actions in one resolve ends the duel with `EndReason::Effect` and an
   `error!` naming the last card (agent): an infinite trigger loop is a content bug.

### Damage and reactions

```rust
#[derive(Clone, Debug)]
pub(crate) struct Damage {
    pub source: CardGuid,
    pub target: CardGuid,
    pub element: DamageElement,
    pub amount: u32,
    pub skill: SkillId,
    pub from_seq: u32,              // the SkillResult that set it off, 0 for none
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageElement { Physical, Piercing, Of(Element) }
```

Pipeline, in order, as official `GCGSkillLogic::doDamage` (`skill/gcg_skill_logic.cpp`):

1. Element change: `AttachPhysicDamageToElement` turns Physical damage only, as official
   `getElementRevise` runs only for `GCG_ELEMENT_PHYSIC`; `SetDamageElement` (a summon's own
   element) turns any non-piercing damage of the card. The first converter in board order wins:
   official `GCGEffectAttachPhysicDamageToElement::doEffect` sets `is_ignore_after_effect`, and
   `GCGCard::doAllSkills` then skips every later card sharing the result.
2. Aura and reaction (`reaction.rs`): the target's aura and the incoming element look up
   `GCGElementReactionExcelConfigData` (`elementType1`, `elementType2` to a reaction id), limited to
   the rule's `elementReactionList`. A reaction adds the `DamageRevise` effects of the reaction
   skill's script (`skillId` of the row) to this hit's flat sum (step 3), as official
   `GCGSkillLogic::doDamage` reads them through `getSkillDamageRevise`
   (`skill/gcg_skill_logic.cpp`); the skill's other effects (side effects, spread damage, the
   statuses it creates) run after this hit's `SkillResult`, as official
   `GCGSkill::onElementReaction` queues the skill and `GCGSkill::doAllEffects` runs
   `doElementReaction` once the effect that reacted is done (`skill/gcg_skill.cpp`). The client
   sees the target's HP `TokenChange` (official `subToken` with `EFFECT_DAMAGE`, sent even when
   the HP did not move), the hit's `SkillResult`, then `ReactionBegin`, the reaction skill's effects and
   `ReactionEnd`: official `doDamage` sends `GCGMsgSkillResult` before `onElementReaction`, and
   `doElementReaction` sends `ReactionBegin` as it runs the queued skill. The engine queues
   `ReactionBegin` just before the reaction skill, after the hit's used-up modifiers (agent); an
   `AttachElement` that reacts queues the same three steps per target. With no
   reaction the element is applied to the aura. Cryo and Dendro may coexist; Anemo and Geo never
   stay on a character.
3. Flat sum: the attacker side's `DamageRevise` (`getDamageRevise`), the target side's
   `BeingHitDamageRevise` (`getBeingHitDamageRevise`) and the reaction skill's bonus
   (`getSkillDamageRevise`) add up to one fix.
4. Multiply: the attacker side's `DamageMultiply` factors add up (official
   `GCGExecEffectDamageMultiple` sums into `damage_multiple_revise_opt`, none counts as 1), and
   the hit is `(amount + fix) * factors`.
5. Halving: `n` `BeingHitDamageReduceToHalf` that hold make it `ceil(hit / 2^n)`
   (`getBeingHitDamageReduceToHalf`, at most 1 past 30); below 0 it is 0. Steps 3's being-hit part
   and 5 act only on a hit from the other side: official asks for them only when the target's
   controller is `getOtherControllerId` of the skill's. Every modifier that holds acts and takes
   its usage, even once the hit is at 0, as no official damage effect reads the amount. A
   condition reading the amount (`DamageAmount`) sees the amount so far: the base and the
   reaction bonus, then each flat revision in board order, attacker's first (agent; no official
   condition reads it). An `ElementShell` of the hit's element takes it to 0 and leaves the
   target's being-hit modifiers and halving unused (agent).
6. Shields (`tryDuductionByShield`): every `AddShield` of the target's side, in board order, on
   what is left; one not on a character's card shields the active character only (official
   `GCGEffectAddShield`, which takes a shield not attached to a character only when the target
   `isOnStage`). A shield gives its points up with reason `EFFECT`, as `GCGEffectAddShield`'s
   `subToken`; its fields are under "Official shields (stage 3)". The target side's shield absorption stat counts the shields' points and what
   halving took off, as official reports both to `SHIELD_REDUCE_SUM`.
7. HP. Piercing damage skips steps 1 to 6. HP at 0 marks `Defeated` (revive effects are
   triggers).

`SkillResult.details` lists the skills that changed the hit in that order (official
`damage_detail_vec` to `skill_detail_vec`): the element change, the flat revisions, the reaction
skill on no card, the multiplies, the halvings, the shields that absorbed, each on the card
holding it; multi sends them as `detail_list`. A card with shield points but no `AddShield`
skill absorbs nothing, so it is never listed.

`reaction.rs` holds only aura bookkeeping and the table lookup; what each reaction does (melt's
bonus, frozen, crystallize's shield, the summons of burning) is the reaction skills' scripts, so
the engine code carries no reaction numbers; the scripts themselves ship as built-ins (below).

### Reaction skills (built in)

The reaction skills rules 1 and 2 enable (`GCGElementReactionExcelConfigData` 101 to 117, each
naming the skill of its own id) and the five cards they create are scripts in this crate's schema,
shipped with the engine as `src/builtin/<skillJson>.json` because every rule 2 PvE duel needs them
before any pack content exists. `CardCatalog::load` adds a built-in for each `skillJson` a skill row
names that the pack's `Server/Gcg/Skill/` lacks, so a pack file of the same name replaces it; a
built-in counts in the fingerprint like a pack script. The official configs are server-only
(`079#gcg-skill-configs`); the scripts are Open Shen's reading of the 7.2 client's own rule text
(client recovery: `GCGKeywordExcelConfigData` 101 to 107 and the descriptions of cards 106, 111,
115, 116 and 117, from the text map), not recovered configs. Rule 3's 121 to 137 follow under
"Rule 3 reactions (7.2)".

| Skill | Reaction | On the hit | Then |
|---|---|---|---|
| 101 `Reaction_101` | Melt (Cryo, Pyro) | +2 | |
| 102 `Reaction_102` | Vaporize (Hydro, Pyro) | +2 | |
| 103 `Reaction_103` | Overloaded (Electro, Pyro) | +2 | the target's side switches to its next character, if the target is its living active one |
| 104 `Reaction_104` | Superconduct (Electro, Cryo) | +1 | 1 Piercing to every other character of the target's side |
| 105 `Reaction_105` | Electro-Charged (Electro, Hydro) | +1 | as 104 |
| 106 `Reaction_106` | Frozen (Cryo, Hydro) | +1 | status Frozen (106) on the target |
| 107 to 110 `Reaction_107` to `Reaction_110` | Swirl of Cryo, Hydro, Pyro, Electro | none | 1 of the swirled element to every other character of the target's side |
| 111 to 114 `Reaction_111` (one script) | Crystallize of Cryo, Hydro, Pyro, Electro | +1 | combat status Crystallize (111) for the attacker's side, 1 shield, stacking to 2 |
| 115 `Reaction_115` | Burning (Pyro, Dendro) | +1 | summon Burning Flame (115) for the attacker's side, stacking to 2 usages |
| 116 `Reaction_116` | Bloom (Hydro, Dendro) | +1 | combat status Dendro Core (116) for the attacker's side |
| 117 `Reaction_117` | Quicken (Electro, Dendro) | +1 | combat status Catalyzing Field (117) for the attacker's side |

The created cards: Frozen `Reaction_1061` (tag `GCG_TAG_FORBIDDEN_ATTACK`; usage 1, +2 taken from
Physical or Pyro damage, which uses it up; leaves in the End phase), Crystallize
`_Global_LifeAsShield` (1 shield), Burning Flame `Reaction_1151` (End phase: 1 Pyro to the opposing
active character; usage 1), Dendro Core `Reaction_1161` (+2 to the owner's side's Pyro or Electro
damage to the opposing active character; usage 1) and Catalyzing Field `Reaction_1171` (+1 to
Electro or Dendro, likewise; usage 2).

Vocabulary they add (agent, unless an official source is named):

- A reaction skill's scripts run with an event about the reacted character (`Action::UseSkill`'s
  `reacted`), so `Target::EventCharacter` is the target.
- `Target::EventCharacterOthers`: the event character's side but it ("all opposing characters
  except the target", read as the target's side).
- `SwitchTo::EventCharacterNext`: the event character's side switches to its next living
  character, only while the event character is that side's living active one.
- `CreateCard.max_stack`: a copy already there adds its starting tokens up to that value instead
  of resetting them (Crystallize's 2 shield points, Burning Flame's 2 usages).
- `Modifier::BeingHitDamageRevise.when`, default `Always`.
- `Modifier::DamageRevise.scope`: `Covered` (default, the coverage rule above) or `OwnSide`, any
  damage the owner's characters and summons deal; Dendro Core and Catalyzing Field read "when you
  deal", where character buffs read "your character deals".
- `Condition::CurDamageElement { of }` (official `GlobalCheckCurSkillDamageElementType`) and
  `Condition::DamageToOpponentActive`, read on the damage being revised; `Event` carries that
  damage's `element` and `target`.
- A character holding a card tagged `GCG_TAG_FORBIDDEN_ATTACK` cannot attack, as official
  `GCGUtils::isCanAttack` (`common/gcg_utils.cpp`) checked by `GCGPhaseMain::attack`; the AI's
  `usable_skills` skips such a character.

Tests: one per reaction from the rule text's numbers (`builtin.rs`), one per vocabulary item in
its module, the pack-wins and only-named loading rules, and an `OPEN_SHEN_TEST_PACK` test that the
7.2 pack's rule 2 runs every reaction. Frozen's stack and usage display, and whether the client
expects Frozen's removal at the End phase or at the round's end, are in-game checks.

### Rule 3 reactions (7.2)

Rule 3 lists reaction skills 121 to 137, and its only game is 26 (`gameType` `PVE_ABC`). Their
rule text is in the 7.2 tables (11-27-2026): `GCGRuleTextExcelConfigData` row 11, "Automatic
Artistry Elemental Reactions: Effects", lists details 11001 to 11017, one per reaction in skill
order (Melt, Vaporize, Overloaded, Superconduct, Electro-Charged, Frozen, Swirl for Cryo, Hydro,
Pyro and Electro, Crystallize four times, Burning, Bloom, Quicken), and rows 9 and 10 describe
the mode. The effects differ from rule 2's: Melt and Vaporize add 100% plus 100% per 8 Elemental
Mastery, Overloaded switches the target to the previous character and swaps their places,
Superconduct and Frozen add Frostbite stacks (ATK down 1, Physical taken up 1, no limit), Burning
adds Perpetual Burn, Bloom deals a third of its Dendro Core stacks as Piercing to a random
opponent, and Crystallize gives 3 Shield.

Built (GCG-65, 11-30-2026) as built-ins like rule 2's, from that text and the created cards'
descriptions (client recovery, the text map). Elemental Mastery (keyword 62: "every 1 Elemental
Mastery increases the effects of Elemental Reactions that the opponent receives by a factor of
1") scales each number the text colours, so a colored `n` is `n × (1 + EM)`, written
`Value::Mastery { mastery: n }`; Melt's is `Mastery { mastery: 1, every: 8 }` extra hits. EM is
the reacting side's sum of `GCG_TOKEN_ABC_ELEMENT_MASTERY_ADD` (1001) less `_DOWN` (1002) over its
cards, the 7.1 client's token numbers, floored at 0 ("Automatic Artistry (7.2)").

| Skill | Reaction | On the hit | Then |
|---|---|---|---|
| 121, 122 | Melt, Vaporize | +100% and another 100% per 8 EM (`DamageBonus`) | |
| 123 | Overloaded | +1 | if the target is its side's living active one: 1 Piercing to it and to its side's previous character, which switches in and takes its place (`CharacterOrder`) |
| 124 | Superconduct | none | 1 Frostbite stack on each character of the target's side |
| 125 | Electro-Charged | none | 1 Piercing to each character of the target's side, it included |
| 126 | Frozen | none | 4 Frostbite stacks on the target |
| 127 to 130 | Swirl | +1 | 1 of the swirled element to the rest of the target's side (not scaled) |
| 131 to 134 (`Reaction_131`) | Crystallize | none | 3 points on the attacker's Shields (135), no limit |
| 135 | Burning | none | 1 Perpetual Burn stack on the target |
| 136 | Bloom | none | 1 stack on the attacker's Dendro Core (151), then Piercing of a third of its stacks, rounded down, to one random living opponent when that is 1 or more |
| 137 | Quicken | none | 2 Catalyzing Field (131) stacks, at most 2 |

Stacks are the created card's `GCG_TOKEN_LIFE`, added with `max_stack`; the cards: Catalyzing
Field `Reaction_1311` (+1 to the owner's side's Electro or Dendro damage to any opposing
character, one stack a hit), Perpetual Burn `Reaction_1331` (after its holder uses a skill,
Pyro equal to its stacks to the holder) and `Reaction_1442` (End phase: the stacks halve, rounded
down, and it leaves at 0), Shields `_Global_LifeAsShield`, Frostbite `Reaction_1501` (leaves after
its holder uses a skill) and `Reaction_1391` (the next Physical hit its holder takes gets +stacks,
then it leaves), Dendro Core `Reaction_1511` (after a character of the owner deals Pyro: Pyro equal
to the stacks to every opposing character, then it leaves) and `Reaction_1512` (after Electro:
Piercing equal to the stacks to the 2 opposing characters with the least HP, then it leaves).

Vocabulary they add: `Value::Mastery`, `Effect::DamageBonus` (reaction `on_use` only, multiplied
in after every `DamageMultiply`), `Value::InPlay.per`, the targets `EventCharacterSide`,
`EventCharacterPrevious`, `OpponentTwoLowestHp` and `OpponentRandom` (one pick of the duel's
random source, `Damage` only), `SwitchTo::EventCharacterPreviousSwapping`, and
`Msg::CharacterOrder`, which multi sends as `change_character_index` (248).

Automatic Artistry's own parts (the automatic turns, the ATK stat Frostbite lowers and the EM
sources) are built under "Automatic Artistry (7.2)" below.

Agent picks: Overloaded's Piercing hits both characters; Frostbite leaves whole on the Physical
hit it raises; a Catalyzing Field stack adds 1, not its stack count, and one goes per hit (rule
2's reading); Bloom's third is the reaction's (rule text), not the Dendro Core's (card text);
Dendro Core hears only damage a character deals; Perpetual Burn hits after a skill, not after
any action. The official configs would settle each (079 "GCG skill configs").

### Automatic Artistry (7.2)

Heated Battle Mode's `ABC` mode (074 "Heated Battle Mode"), game 26 (`gameType` `PVE_ABC`,
rule 3), opened by the `ABC` festival schedules 5230001 to 5230009 of activity 5230
(`NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD`, 7.2 code 5201), not of Heated Battle Mode's 5119. Official 3.4 has none, so
this follows the 7.2 client and tables (static) and the rule text.

What is known (client recovery, static, 12-01-2026):

- The rule text (rows 9 and 10): "a Preparation Phase and a Battle Phase. During the Preparation
  Phase, you can create a lineup by selecting rewards. During the Battle Phase, you and your
  opponent will take turns to perform automatic actions"; "Certain character skills and
  equipment will increase your Elemental Mastery"; "skills unleashed during Extra Actions will not
  accumulate Energy"; "If a character's skill needs to be charged, they must consume actions to
  perform charges". The Fandom wiki adds: characters act left to right, the player's side acts
  first, a character always uses its Burst when it can, and the lineup is reordered before a
  battle.
- Wire phases (7.2 `GCGPhaseType`, the maintainer-supplied 7.2 version dump):
  `AUTO_BATTLE_CARD_START` 13, `AUTO_BATTLE_CARD_MAIN` 14, `AUTO_BATTLE_CARD_PRE_MAIN` 15. Base
  has none of them; `Phase::wire` sends the 7.2 numbers. The 7.1 client's turn tip enum names
  `PREPARATION_PHASE`, `ABC_DISCOVER_PHASE` and `ABC_MAIN_PHASE`.
- Tokens (the 7.1 client's `GCGTokenType`): `ABC_ELEMENT_MASTERY_ADD` 1001, `_DOWN` 1002,
  `ABC_ATK` 1003, `ABC_ATK_BASE` 1004, `ABC_ATK_ADD` 1005, `ABC_ATK_DOWN` 1006, then max HP,
  max energy, the cross-round values, `ABC_CHARGE_UP` 1018 and the break-up tokens to 1025.
  `GCG_COST_ABC_CHARGE_UP` is cost type 18; `GCGReason` `ABC_RECALCULATE` is 23 and
  `ABC_CHARGE_UP` 24 (7.2 dump).
- The 7.2 character rows carry their starting tokens in `persistEffectConstraintSkillIdList`
  (`GCG_TOKEN_ABC_ATK_BASE` on the Automatic Artistry characters), and so do the mode's
  equipment rows (weapons `ABC_ATK_BASE`, artifacts `ABC_ELEMENT_MASTERY_ADD`) and Frostbite (150:
  `ABC_ATK_DOWN` 1 beside `LIFE`, `persistEffectType` `ATTACK_DOWN`).
- `Effect_ABC_Damage_<Element>` and `Effect_ABC_DamageAll_<Element>` name no script; their
  declared values are the element and the token `GCG_TOKEN_ABC_ATK`.
- `GCGMsgElementMasteryChange` (1884, `{controller_id, value}`) carries one value per side.
- Not recovered: what grants a refresh (no 7.2 column of `ActivityGCGPVPABCOverall` is named),
  how a charge is spent, the battle's action cap, and the run (consecutive battles, rewards,
  remaining defeats, the other players' lineups).

Design (agent, from the above; built 12-01-2026):

- `DuelMode.automatic` marks the duel; multi sets it for a `PVE_ABC` game, with
  `DuelMode.discover_refreshes`, each side's refreshes at the start.
- One duel is one battle. `start` sends `AUTO_BATTLE_CARD_START` (no draw, no redraw, no dice),
  round 1 and each side's refresh count, then opens the preparation.
- Preparation (`AUTO_BATTLE_CARD_PRE_MAIN`, both sides allowed, `Awaiting::Prep`, the round's
  timer): op 3 (`ChangeCharacterIndex`) reorders the side's character zone, the list being the
  zone's guids in their new order, and sends `change_character_index` to both; `Pass` is "start
  battle", the default operation. Once both passed the battle starts.
- Battle (`AUTO_BATTLE_CARD_MAIN`, nobody allowed): each side's leftmost living character goes
  on stage, then the sides take turns from the first side, nobody waiting. A side's turn falls
  to its next living character left to right after its last actor, wrapping; that one switches
  in (`SelectOnStage`, no cost) when it is not active, then uses its Burst when it can, else the
  first other skill of its row it can use. Dice costs are not paid (no dice in the mode), energy
  is. A character with nothing usable ends the side's turn. A fallen active character is
  replaced by the side's leftmost living one, with no choice. A Discover an effect opens still
  waits for its picker; the battle goes on after the pick.
- The battle ends with the last character of a side (the duel's `Defeated` end), or after
  `AUTO_ACTIONS_MAX` (500, agent: rule 3's unnamed 500) actions as a draw (`RoundLimit`).
- ATK: a character's is the sum over its card and its attachments of `ABC_ATK_BASE` plus
  `ABC_ATK_ADD` less `ABC_ATK_DOWN`, `ABC_ATK_DOWN` counted once per stack on a card holding
  `LIFE` (Frostbite), floored at 0. A card's value is its live token, else its row's. The battle
  start and every automatic turn after it write each changed one into `ABC_ATK` (reason
  `ABC_RECALCULATE`) for the client.
- `Effect_ABC_Damage_<Element>` deals the user's ATK of the element to the opposing active
  character, `Effect_ABC_DamageAll_<Element>` to every opposing character (`SkillRun::Attack`).
- Elemental Mastery is the side's: the sum over its cards in play of `ABC_ELEMENT_MASTERY_ADD`
  less `_DOWN`, live or row as for ATK, floored at 0; `Value::Mastery` reads the reacting side's.
- Elemental Mastery shown: the battle start and every automatic turn after it, beside the ATK
  writes, send each side whose EM differs from the last value sent its new EM
  (`Msg::ElementMasteryChange`, `GCGMsgElementMasteryChange`, 7.2 `GCGMessage` 1884, one per
  side); a side never sent one counts as 0.
- Discover refresh (037): each side starts with `discover_refreshes`; multi grants
  `ARTISTRY_DISCOVER_REFRESHES` (1, agent) until the overall row's column is recovered.

Agent picks, each kept on its in-game check as client recovery: one battle per duel; the first
usable non-Burst skill in row order; a skill with a charge-up cost (no `Cost`) is never chosen;
the 500 action cap and its draw; Frostbite's ATK down per stack; one refresh per duel; each
automatic switch-in is a real switch (`AfterSwitch` fires and the character counts as switched
in, so "after you switch" effects trigger on most turns); the battle never ends a round, so
round-end effects (Perpetual Burn's halving, `ROUND_COUNT` durations) never run and round uses
clear only at battle entry; EM is sent where ATK is written, so a change inside a turn shows
after it, and a 0 is never sent first; with both a Heated Battle Mode and an Automatic Artistry
schedule open and naming the same match (116), the Heated Battle Mode one plays.

Not built: playing cards in the preparation (the mode's cards have no scripts in the pack, 079
"GCG skill configs"), the reward offers between battles, charging, extra actions, levels and
ranks, the run of consecutive battles and the other players' lineups it is fought against (079
"Automatic Artistry runs"). The 7.2 client data holds no lineup (`ActivityGCGPVPABCOverall` is the
mode's rules, `ActivityGCGPVPABCResult` its medals), so a matched or invited duel seats the
players' own decks and no seated character carries the ABC rows' ATK.

Also not built:

- The Automatic Artistry settle detail, `GCGSettleNotify`'s `auto_battle_card_activity_settle`
  (7.2 1843): the 7.2 client reads it as a class of two uint32 fields, at 1 and 3 as the export
  gives them (not re-checked against its own reader), but what they hold is not read, so it is
  not added and the settle carries none (009 Tasks, client recovery).
- Statuses that keep their bonus in `GCG_TOKEN_ABC_ATK` itself (136 "ATK Increase", 502201,
  503107) add nothing, and 152 "ATK Bonus" (`ABC_ATK_BASE`, no `LIFE`) counts once whatever its
  stacks: `attack_of` reads only `ABC_ATK_BASE`, `_ADD` and `_DOWN`. No script creates them yet;
  how a status's stacks scale its ATK is a guess until its config is known (079 "GCG skill
  configs").
- Many `GCG_TAG_ABC` characters' non-Burst skills have no script (079 "GCG skill configs"), and
  one whose non-Burst skill costs `GCG_COST_ABC_CHARGE_UP` never gains the energy its Burst needs,
  so it never acts.
- `GCGAbcAccelerateExcelConfigData` (ids 1 to 14, one unnamed column) hints that a long battle
  speeds up or escalates; unread, the 500 action cap stays a guess.
- Activity 5230's `TRIGGER_GCG_AUTO_BATTLE_CARD_FINISH_BATTLE_AND_ROUND_WIN_NUM_REACH` watcher
  needs the run and is not built; its round watchers count each settled duel as a round (074
  "Heated Battle Mode", 12-01-2026). An Automatic Artistry duel reports no
  `TRIGGER_GCG_PLAY_FESTIVAL_MODE` (game 26 names no mode), so it does not count for Heated
  Battle Mode's 5119 challenges (agent: the mode is its own activity, counted by its own
  triggers).

Tests: the preparation's reorder and its refusals, both passes starting the battle, the left to
right turns and the Burst choice, the switch-in, the defeat replacement, the action cap, ATK
with equipment and Frostbite, the ABC damage skills, the side's EM and its message, and the setup
bin's new fields. What the client shows of each is an in-game check (GCG-65, GCG-30).

### Script vocabulary (stage 2)

Scripts are JSON under the pack's `Server/Gcg/Skill/`, one file per `skillJson` name, in this
crate's schema (the pack repository authors them). The vocabulary follows the official class
names one to one, so a script reads like the official config would have.

```rust
#[derive(Clone, Debug, Deserialize)]
pub struct SkillScript {
    pub name: String,
    #[serde(default)] pub on_use: Vec<Effect>,      // skills, event cards, entering play
    #[serde(default)] pub triggers: Vec<Trigger>,   // statuses, summons, supports, equipment
    #[serde(default)] pub modifiers: Vec<Modifier>, // passive while the card is in play
    #[serde(default)] pub usage: Option<Usage>,     // token that removes the card at 0
}

#[derive(Clone, Debug, Deserialize)]
pub struct Trigger { pub point: TriggerPoint, #[serde(default)] pub when: Condition,
                     pub then: Vec<Effect>, #[serde(default)] pub consume: u8 }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum TriggerPoint { RoundStart, EndPhase, BeforeSkill, AfterSkill, AfterPlayCard,
                        AfterSwitch, DealDamage, TakeDamage, Reaction, CharacterDefeated,
                        EnterPlay, LeavePlay }

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type")]
pub enum Effect {                              // official GCGExecEffect*
    Damage { element: DamageElement, amount: Value, target: Target },
    Heal { amount: Value, target: Target },
    Revive { hp: Value, target: Target },
    AttachElement { element: Element, target: Target },
    CreateCard { card: CardId, place: Place },          // status, combat status, summon, support
    DestroyCard { target: Target },
    TransferModifyCard { target: Target },
    Draw { count: Value, filter: Option<CardFilter> },
    GenDice { face: DiceGen, count: Value },
    Reroll { times: Value },
    AbsorbUnusedDice { max: Value, token: TokenKey },
    Charge { amount: Value, target: Target },
    TransferEnergy { from: Target, to: Target },
    ChangeOnstage { to: SwitchTo },
    ChangeCardVar { token: TokenKey, op: VarOp, value: Value },
    DamageRevise { delta: Value },                      // a reaction skill's bonus, damage step 2
    FinishDuel { winner: Side },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type")]
pub enum Modifier {                            // official GCGEffect*
    AddShield { points: Value },
    BeingHitDamageRevise { delta: Value },
    BeingHitDamageReduceToHalf,
    DamageRevise { delta: Value, when: Condition },
    AttachPhysicDamageToElement { element: Element },
    SkillUseCostRevise { delta: CostDelta, when: Condition },
    PlayCardCostRevise { delta: CostDelta, when: Condition },
    ChangeCharacterReviseCost { delta: CostDelta },
    ChangeCharacterSetQuick,
    FixRerollDice { face: DieFace },
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(tag = "type")]
pub enum Condition {                           // official ConfigGCGCondition*, added on demand
    #[default] Always,
    All { of: Vec<Condition> }, Any { of: Vec<Condition> }, Not { of: Box<Condition> },
    CurSkillHasTag { tag: SkillTag },
    CurCharacterHp { cmp: Cmp, value: Value },
    CurCharacterEnergy { cmp: Cmp, value: Value },
    CurCardHasTag { tag: CardTag },
    CheckParity { of: Count, parity: Parity },
    CurRoundHasCharacterDie,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Value { Const(i32), Declared { declared: i32 }, Var { token: TokenKey } }
```

`Value::Declared` reads the skill's entry in `Gcg_DeclaredValueSet` by its key hash, so authored
scripts take their numbers from client data wherever it has them. A variant is added only when a
script needs it, each named after its official class, with a unit test.

Generic damage skills need no file: a `skillJson` matching `Effect_Damage_<Element>_<N>`
(`Physic`, `Ice`, `Water`, `Fire`, `Elec`, `Wind`, `Rock`, `Grass`) is synthesised by the catalog
as one `Damage` effect of `N` on the opposing active character (agent).

#### Stage 2 interpreter (agent, unless an official source is named)

The types 076 leaves open, all `Deserialize` from the script JSON:

```rust
pub struct Usage { pub count: Value }                    // starting GCG_TOKEN_LIFE
pub enum Target { This, Character, Active, Standby, AllCharacters, OpponentActive,
                  OpponentStandby, OpponentCharacters, EventCharacter }
#[serde(tag = "type")]
pub enum Place { Status { on: Target }, CombatStatus { side: Side }, Summon { side: Side },
                 Support { side: Side } }
pub enum Side { Own, Opponent }
pub struct CardFilter { pub kind: Option<CardKind>, pub tag: Option<CardTag> }
pub enum DiceGen { Omni, Of(Element), ActiveElement }
pub enum SwitchTo { Next, Previous, OpponentNext, OpponentPrevious }
pub enum VarOp { Set, Add, Sub }
pub struct CostDelta(pub i8);                            // dice, negative is cheaper
pub struct CardTag(pub String);                          // a GCG_TAG_* name
pub enum Cmp { Eq, Ne, Lt, Le, Gt, Ge }
pub enum Count { Round, Dice, Hand }
pub enum Parity { Even, Odd }
pub struct DeclaredValues(BTreeMap<i32, i32>);           // one Gcg_DeclaredValueSet file
```

- Scripts. The catalog parses every `Server/Gcg/Skill/` file at load into `SkillRun::Script`; a file
  that does not parse is `CatalogError::BadScript`, a `CreateCard` of a card the tables lack is
  `CatalogError::UnknownCreatedCard`, a `Value::Declared` key absent from the skill's numeric
  declared set is `CatalogError::UnknownDeclaredValue`, and an `Effect::DamageRevise` in a
  trigger or in the `on_use` of a script no reaction skill names is
  `CatalogError::MisplacedDamageRevise`. A script file wins over a generic name. A
  card is playable when every skill runs and every card its scripts create is playable.
- Which cards run what. A card's behaviour is the scripts of its `skillList`: `on_use` when a
  character uses the skill, an event card is played, or a card enters play (played or created);
  `triggers` and `modifiers` while it is in play; a character's own skill scripts while it lives.
- `usage` sets `GCG_TOKEN_LIFE` as the card enters play; a card leaves play when that token
  reaches 0, as official `GCGCard::onTokenChange` (`card/gcg_card.cpp`). A trigger's `consume`
  and every modifier that changes something take from it; a card with no `LIFE` is never used up.
  `AddShield` with `points` sets its token (`GCG_TOKEN_SHIELD` by default) as the card enters
  play, and such a card leaves when they are spent (official `GCGEffectAddShield` keeps its points
  in a token of the card; "Official shields (stage 3)" has the other fields).
  A created card whose usage starts at 0 or below leaves play at once, as a played one does.
  Creating a card whose id is already in that place refreshes its tokens instead of adding one.
  Summons and supports stop at 4 (official `GCGRule` `summon_zone_max_size`,
  `assit_zone_max_size`); dice stop at 16 (`max_dice_num`).
- Events. `Event { point, side, character, card, skill }`: `side` is whose cards hear it,
  `character` the one it is about. Cards of `side` hear it; a status, an equipment or a character's
  own skill hears only events about its own character (or about none). `EnterPlay` and `LeavePlay`
  are heard by that card alone. Every card leaving play raises `LeavePlay`: a support replaced by a
  played one and the attachments a defeat strips too, as official `GCGCardZone::onDelCard`
  (`zone/gcg_card_zone.cpp`) fires `GCG_TRIGGER_ON_CARD_DIE` on every removal outside the deck and
  hand, reached from `GCGActionPlayCard`'s replaced card (`action/gcg_action.cpp`) and
  `GCGCard::setCharacterDie`'s `popAllCard` (`card/gcg_card.cpp`). Points: `RoundStart` in PreMain,
  `EndPhase` before the round's draws, both first side then the other; `BeforeSkill` and
  `AfterSkill` around a character's skill; `AfterPlayCard` after the card's effects; `AfterSwitch`
  on a switch or `ChangeOnstage`; `DealDamage` (source's side), `TakeDamage` (target's side) and
  `Reaction` (source's side) after the `SkillResult`; `DealDamage` and `Reaction` are about the
  acting character, the source's own character when a status or equipment deals the damage or
  attaches the element (agent); `CharacterDefeated` when the queue empties with a fresh defeat
  that left the side a living character (Resolution, step 5).
- Board order for triggers and modifiers is the fallback above. Attachments run statuses before
  equipment, each in attach order.
- Modifiers. A card covers the character it is attached to, a character itself, a summon its own
  damage, and combat statuses and supports their owner's active character. Damage, in pipeline
  order: `AttachPhysicDamageToElement` and `DamageRevise` of cards covering the source,
  `BeingHitDamageRevise` then `BeingHitDamageReduceToHalf` (rounded up) of cards covering the
  target; never below 0, piercing untouched. `SkillUseCostRevise`, `PlayCardCostRevise` and
  `ChangeCharacterReviseCost` add `CostDelta` dice to the cost, taking a reduction from the
  element, then matching, then unaligned part; `ChangeCharacterSetQuick` makes a switch a fast
  action. `FixRerollDice` turns one die of each Dice phase roll into its face.
- `Condition`'s "cur character" is the card's own character (attached to, or itself), else the
  owner's active; "cur card" and "cur skill" are the event's. `CurRoundHasCharacterDie` counts the
  owner's defeats this round; `CheckParity` reads the round, the owner's dice or hand size.
- `Value::Declared { declared }` is the file's key hash, a signed `i32` as the file writes it.
  A missing file or key reads 0 at run time, as official `GCGConfigMgr::getSkillDeclaredValue`
  (`hk4e_data/src/gcg_config_mgr.cpp`), but a script naming a key its skill's set lacks fails
  the catalog load. The load keeps the numeric kinds (`GCGDeclaredValueDamage`, `EffectAmount`,
  `HealAmount`, `IndirectDamage`, an absent `value` read as 0), including the 7.2 files' scrambled
  names for three of them (018's entries table); elements, tokens and card lists are skipped,
  since `Value` is a number.
- Effects: `Damage`, `Heal`, `Charge`, `AttachElement` and `TransferEnergy` act on living
  characters, `Revive` on defeated ones (`EffectRevive`). `AttachElement` may react, running the
  reaction skill. `Draw` with a filter takes the matching cards nearest the top. `Reroll` gives the
  owner that many rerolls in a `Reroll` special phase once the operation resolves, then Main
  resumes; one granted in the End phase lapses as the next Dice phase starts, which rolls anew.
  `AbsorbUnusedDice { max, token }` removes up to `max` of the owner's dice and adds the count to
  the card's `token` (official `maxAbsorbNumTotal`; the official card keeps its own absorb list).
  `TransferEnergy` moves one point. `ChangeOnstage` skips defeated characters and wraps.
  `FinishDuel` ends with `EndReason::Effect`.
- A character defeated by an End phase effect is replaced at the next Main turn's start, as the
  die queue is only read there.

Tests: one unit test per `Effect`, `Modifier`, `Condition` and `TriggerPoint` rule, the parse and
load errors, the declared value load from inline JSON and the 7.2 pack, and the fingerprint
change. The in-game checks below (created statuses, a granted reroll, triggers on both sides)
wait for authored scripts.

### Wave 1 vocabulary (stage 3)

The pack's first `Server/Gcg/Skill/` scripts cover the starter deck
(`CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK`), The Oceanid (game 220101) and tavern game 40003. The
schema grew what their rule text needs (agent, unless an official source is named):

- `SkillScript.duration { rounds }` sets `GCG_TOKEN_ROUND_COUNT` (6) as the card enters play; the
  End phase takes one after the round advances and the card leaves at 0, as official
  `onRoundChange`. `CreateCard.duration` does the same for a created card with no script.
- `SkillScript.per_round`: uses per round of all the card's triggers and modifiers together,
  cleared in PreMain as official resets skill trigger vars. `play_when` refuses a hand card while
  it fails (`OpError::BadCard`).
- `Usage.token`: the count lives in that token (`SHIELD`, `COUNTER`) and the card stays at 0.
- `TriggerPoint::AddCharacter`: each character as round 1's Main begins, first side then the
  other (official `GCG_TRIGGER_ON_ADD_CHARACTER`); passives that start with a status use it.
- Effects: `CreateCard.counter` (`GCG_TOKEN_COUNTER`, 16) and `one_per_side`; `CreateRandomCard`
  with `prefer_absent`; `TransferModifyCard.from`, `tag` and `reset_round_uses`;
  `TransferEnergy.givers`; `ChangeCardVar.target`; `UseSkill` (the holder uses that skill as its
  own action, talents that "use" a skill); `Conditional { when, then, otherwise }`.
- Modifiers: `BeingHitDamageRevise.scope` (`OwnActive` for combat statuses and summons that
  shield the active character) and `spend` (takes a token instead of a usage);
  `SetDamageElement` (token `SET_DAMAGE_ELEMENT`, 17); `ElementShell` (keeps an element applied,
  takes no damage of it); `on: CostSlot` for cost revisions; `ChangeCharacterReviseCost.when`;
  `ExtraReroll`.
- Conditions: `SkillUsesThisRound`, `CountOf`, `CardVar`, `CurSkillIn`, `CardInPlay`,
  `TargetHolds`, `CurCharacterActive`, `TargetExists`. Targets: `Selected`, `SelectedSecond`,
  `Summons`, `OpponentSummons`, `StandbyMostHurt`. `Count::Summons`.
- An event card takes targets that are in play. Equipping a weapon, artifact or talent replaces
  the one in that slot; a talent's energy comes from the character it equips; a card tagged
  `GCG_TAG_SLOWLY` is a combat action.
- `AfterSkill` is not heard by a card the same skill created (Pyronado's first hit).
- `SET_DAMAGE_ELEMENT` values: Cryo 1, Hydro 2, Pyro 3, Electro 4, Anemo 5, Geo 6, Dendro 7.

Not checked: weapon type and "active character must be X" for talents and weapons (the client
refuses those), and the AI plays no targeted card. Streaming Surge's extra usage adds `LIFE`
even to a summon that counts in `SHIELD`. `RULES_REVISION` is 4.

Tests: one unit test per item in its module, and `tests/pack_decks.rs` under
`OPEN_SHEN_TEST_PACK`: every wave 1 deck sets up with no unplayable card and the starter deck
plays four rounds against each over three seeds, plus a starter mirror.

### Wave 2 vocabulary (stage 3)

Tavern games 40001, 40002, 40004 and 40005 and the decks of weekly guests 201 to 221 need (agent,
unless an official source is named):

- `Trigger.either_side`: the trigger hears every event of both sides, whatever character it is
  about (Parametric Transformer, Chang the Ninth, Gambler's Earrings, Aquila Favonia).
- Effects: `CreateCard.usage` and `CreateCard.shield` (starting `LIFE` or `SHIELD` over its
  scripts', for a talent's stronger copy); `DestroyCard.card` (the target characters'
  attachments of that id); `Charge.element` and `Charge.first` (only characters of that element,
  only the first left); `DiceGen::CharacterElement` (the cur character's element) and
  `DiceGen::DifferentBasic` (`count` dice of different random basic elements);
  `AbsorbUnusedDice.distinct` (one die per basic element, never Omni), with `max` now the most
  the token holds, as official `maxAbsorbNumTotal`; `UseSkill.by` (the owner's living character
  of that id uses it); `SwitchTo::Character(id)`; `Place::Hand` (into the owner's hand, nothing
  past the hand limit); `DiscardCard { card }` (one copy of that id leaves the owner's hand).
- Modifiers: `DamageMultiply { factor, when }` after every `DamageRevise` of the hit;
  `DamageRevise.keep_usage` (acts without taking a usage, a trigger spends it);
  `ChangeCharacterSetQuick.when`; `PlayCardCostFromToken { token, when }` (a cost the token holds
  is paid from it, the card is free); `BeingHitDamageReduceToHalf.when`;
  `AttachPhysicDamageToElement.when`; `FixRerollDice.face` is a `DiceGen`, so a die can follow
  the active character. `AttachPhysicDamageToElement` and `SetDamageElement` no longer take a
  usage: every infusion with usages counts the hits its other modifiers revise.
- Conditions: `TargetHp` and `TargetDefeated` (the damage's target), `DeckTagKinds` and
  `DeckTagCards` (the owner's starting deck), `SkillDealt { of }` and `SkillReacted` (the hits
  and reactions of the last skill a character used), `SkillUsesThisMatch`, `EventCharacterIs`,
  `EventByCharacter` (the event is about a character, not a summon or status), `EventOnSide`,
  `DamageAmount` and `HitReactionIn` (the damage being revised, and the reaction it sets off),
  `CurCharacterHasTag` and `CharactersWithTag` (character rows' `tagList`, now in the catalog and
  its fingerprint), `AttachmentVar` (a token of the cur character's attachment), `CardInHand`.
  Targets `MissingEnergy` (the owner's living characters below their maximum energy, the active
  one first) and `StandbyMissingEnergy` (the same without the active one).
- A switch's cost revisions read the character switched to as the event character.

`RULES_REVISION` is 5. Tests: one unit test per item in its module; `tests/pack_decks.rs` adds
the tavern games and one game per weekly guest deck. Cards that show in the client (a created
hand card, Parametric Transformer's progress, a free equip by Wagner, Lithic Spear's shield,
Cyno's Indwelling level) are in-game checks.

### Wave 3 vocabulary (stage 3)

The weekly guests from 222 on, Klee, Beidou and Eula first, need (agent, unless an official
source is named; the 3.4 server has neither charged attacks nor prepared skills):

- `Condition::ChargedAttack`: the cur skill is a Normal Attack begun while its side held an even
  number of dice, counted before paying (keyword 51). `Duel.attack_dice` keeps that count while
  an attack resolves; a cost priced before it reads the dice held then.
- `SkillUseCostRevise.keep_usage`: the cut takes no usage, so a card can share one usage between
  a cost cut and a damage bonus (Explosive Spark).
- `Modifier::NoEnergyGain { when }`: a skill of the owner's characters gains no energy while
  `when` holds, read on the skill's event, from any card of that side in play (Lightfall Sword).
- `SkillScript.prepare`: a card holding it, on its side's active character, spends that side's
  next turn: the character uses `prepare`'s skill, the card leaves play and the turn passes as
  after a combat action (keyword 53). A character that cannot attack then loses the card and acts
  normally. A shield on such a card leaves it in play when emptied, so the preparation goes on. A prepared skill frames as a used skill and counts as a use, but raises neither
  `BeforeSkill` nor `AfterSkill`, as its row's `isNotTriggerActionPost` says.
- `GcgSkillRow.not_active` (`notActive`): an attack naming the skill is refused and the AI never
  plans it (Wavestrider).
- `Condition::SkillUsesThisRound.skill`: counts that skill instead of the cur one (Lightning
  Storm, after a prepared skill raised no `AfterSkill`).
- `ChangeCardVar.card`: only the targets of that id (Tamakushi Casket's extra Bake-Kurage
  usage); `Target::OwnCharacter(id)`: the owner's character of that id (Ushi's Superlative
  Superstrength for Itto); `DiceGen::NextElement`: the element of the owner's next living
  character after the active one (Rana); `Condition::CurSkillCost`: dice and energy of the cur
  skill's cost as its row writes it (Amos' Bow).

`RULES_REVISION` is 6. Tests first, one per item in its module, each watched failing against a
`todo!()` stub; `tests/pack_decks.rs` adds one game per wave 3 guest deck. A charged attack's cost
and bonus, a prepared skill's skipped turn and Lightfall Sword's Zeal are in-game checks.

### Wave 4 vocabulary (stage 3)

Tartaglia (weekly guest 231), then the weekly guests from 232 on, need (agent, unless an official
source is named):

- `Target::DamageTarget`: the character the event's damage goes to, so `TargetHolds` can ask
  whether the hit's target holds a card (Melee Stance's bonus against Riptide).
- `Target::OpponentNext`: the opponent's next living character after its active one.
- `Target::ActiveOrChosen`: the owner's active character; a status created on it while it is
  defeated waits for the character its side chooses next and goes there (Riptide moving on).
- `Condition::InPlayVar { card, token }`: a token of the owner's first card in play of that id,
  0 when there is none (Flowing Cicin Ward reading Cryo Cicins' usages).
- `Condition::HitReacted`: the event's damage set off a reaction; `DealDamage` and `TakeDamage`
  now carry the reaction (Cryo Cicins losing a usage).
- `Effect::ForEach { target, then }`: `then` once per living character of `target`, that
  character as `Selected` (foods for all your characters, each skipping a Satiated one).
- `Effect::TransferToOpponent`: the support moves to the opponent's support zone, keeping its
  guid and round uses, unless that zone is full (Kid Kujirai).
- `CardDef.targets_defeated`, from `chooseTargetList` 105: the card's target is one of its owner's
  defeated characters, and only such a one (Teyvat Fried Egg).
- `Target::MostHurt`: the owner's living character missing the most HP (Herald of Frost);
  `Condition::Hurt { target }`; `Value::Count { count }`, a `Count` of the owner as a number
  (Sumeru City: no more dice than hand cards).
- `Condition::PlungingAttack` (keyword 52): a Normal Attack by a character switched in this round
  that has finished no skill since; `RoundVars.switched_in` gains a character on every switch,
  forced or chosen, and drops it at its skill's end. `SkillUseCostRevise.scope`, `OwnSide` for
  any own character's skill (Descent of Divinity).
- `Condition::CurCardCost` (the played card's row dice), `Condition::CharactersHolding { tag }`
  (living characters holding a card so tagged), `Condition::CharacterHp { target }` and
  `Condition::Active { target }` (Golden House, Master Zhang, Yayoi Nanatsuki, Fiery Sanctum
  Field); `Count::Plays` (Lyresong).
- `SwitchTo::Selected` and `Effect::UseNormalAttack { by }` (Plunging Strike);
  `Effect::ReturnToHand { target }`, an attached card back to its owner's hand with no tokens
  (Where Is the Unseen Razor?, Lyresong).
- `AbsorbUnusedDice` keeps the faces it takes on the card (`CardState.absorbed`), and
  `Effect::ReclaimDice { token }` gives them back (Vanarana).
- `TriggerPoint::Healed`: a heal that gave HP, about the healed character, with the HP gained as
  the event's `amount`; `Value::Event { event: Amount }` reads it (Crown of Watatsumi).

`RULES_REVISION` is 7. Tests first, one per item in its module, each watched failing against a
`todo!()` stub; `tests/pack_decks.rs` adds one game per wave 4 guest deck. Riptide moving to the
chosen character, Kid Kujirai changing sides, a revive by Teyvat Fried Egg, a plunging attack's
bonus and a returned weapon are in-game checks.

### Wave 5 vocabulary (stage 3)

Yae Miko (weekly guest 234), Kazuha (236), then the weekly guests from 243 on need (agent, unless
an official source is named):

- `TriggerPoint::DeclareEnd`, raised for the side that passed, in the Pass pack, before the round
  ends or the turn moves (official `GCG_TRIGGER_ACTION_PASS_POST`, `GCGPhaseMain::handleOperation`);
  `TriggerPoint::BeforeAction`, raised for `current` as each Main turn opens, after a prepared
  skill would have spent it (official `GCG_TRIGGER_PHASE_ONSTAGE_SELECT_ACTION_BEFORE`,
  `GCGPhaseMain::onBeforeOperation`); a defeat it deals is replaced first and the turn opens anew.
- `TriggerPoint::CardLeavePlay`: every card leaving play, attachments a defeat strips included,
  heard by its owner's cards (official `GCG_TRIGGER_ON_CARD_DIE` from `GCGCardZone::onDelCard`), read
  with `Condition::CurCardKind` and `Condition::CurCardIs` (Hanachirusato, Seamless Shield).
- `Condition::SkillReactionIn`: the reaction skills the last skill set off; a Swirl's skill names
  its element (Kazuha's and Sayu's conversions). `Condition::TargetAura`: the elements on a hit's
  target before it (`Event.aura`); `Condition::HasAura { target, element }`.
- `CreateCard.prepare`: the created card prepares that skill (`CardState.prepares`), for a prepare
  status whose own scripts are shared ones (Heron Shield).
- `Target::CombatStatuses`; `Count::ElementKinds`, `EquippedCost`, `DiceKinds`,
  `SupportsDiscarded` (`Field.supports_discarded`); `Value::Count.of` reads the opponent's count;
  `Condition::CurCardPlayedBefore` (`Field.played`); `Condition::CostDice`, the cost being revised
  as revised so far; `Condition::SwitchedFrom` (`Event.from`).
- Modifiers: `FixRerollDice.when`; `BeingHitDamageRevise.keep_usage`; `spend` on
  `SkillUseCostRevise` and `PlayCardCostRevise`, one of that token per use.

The pack replaces built-in `Reaction_116` so Golden Chalice's Bounty turns a Bloom's Dendro Core
into Bountiful Core. Mamere (322021) creates a random Food, Location, Companion or Item card, so it
stays unplayable until all 104 of them are, which holds back Yelan (246) and Lynette (248); Fortress
of Meropide's Invalidation (keyword 3008, no rule text in 7.2) holds back Kuki Shinobu (254).

`RULES_REVISION` is 8. Tests first, one per item in its module, each watched failing against a
`todo!()` stub; `tests/pack_decks.rs` adds one game per wave 5 guest deck.

### Wave 6 vocabulary (stage 3)

The weekly guests from 255 on need (agent):

- `Place::Deck { side, at }` with `DeckSpot::Random`, `Top` or `Spread { part, parts }` (Taroumaru,
  Underwater Treasure Hunt); `Effect::CopyDeckTop { side }` (Sir Arthur).
- `Effect::DiscardHand { highest }`: the whole hand, or that many of its highest current cost cards,
  ties at random; `Effect::DiscardDeckTop { then }` runs `then` on the discarded card, its current
  cost as the event's amount (Burst Scan); `Effect::CopyEventCard` (The Art of Budgeting).
- `TriggerPoint::Discard`, one per card a discard effect or a tune takes, the discarded card itself
  hearing it too; `Count::Discards` (`RoundVars.discards`) counts both.
- `Count::Supports`; `CountOf.side` reads the opponent's count; `DestroyCard.card` also matches
  targets that are not characters (a combat status of that id).
- Techniques: a skill tagged `Vehicle` of a card attached to the active character is used through
  `Operation::Attack`, its card the skill's source (`SkillUse::Technique`, framed as a prepared
  skill, raising no skill triggers); entering play never runs it (`CardCatalog::entry_skills`);
  `GCG_TAG_VEHICLE` is an equip slot.
- `PlungingAttack` also holds for a holder of a `GCG_TAG_FALL_ATTACK` card (Soaring on the Wind).
- `TriggerPoint::GainDice`, once per die an effect gives; `Condition::Passed { side }`;
  `Condition::CurSkillDice`, energy left out (Stormterror's Lair); `DeckTagCards.distinct`;
  `EventOnSide` reads the event's side when it names no character.

`RULES_REVISION` is 9.

### Wave 7 vocabulary (stage 3)

The NPC guests 101 to 115 and Fortress of Meropide need (agent):

- `Effect::Invalidate { side }`: Invalidation is card 208 (keyword 3008 names it), "This card will
  be rendered ineffective when played". A random hand card of `side` gains it
  (`CardState.invalidated`); played, it is paid and counted but places nothing and runs no skill.
- `TriggerPoint::WouldBeDefeated`: a hit that leaves 0 HP first looks for an attachment's trigger
  of this point that holds and has a round use left; the holder stays alive at 0 HP for its
  effects (Kuki Shinobu's talent, and later Fiery Rebirth and Electro Crystal Core).
- `Effect::ConvertDice { face, count }`: the owner's dice, or that many, the non-Omni ones first.
- `Charge.tag`: only the targets whose character rows carry the tag (the other Fatui characters).

`RULES_REVISION` is 10. Mamere's 104 card pool still holds unscripted cards, so 246, 248, 261 and
296 stay refused until all of them are scripted.

### Wave 9 vocabulary (stage 3)

Weekly guests 263 and 265, the Mek - Pneuma deactivation and the older gaps need (agent):

- `TriggerPoint::Draw`: once per card a side keeps from a `Draw` effect, a hand cycle or the End
  Phase draws, the cur card the drawn one (Pers Timer, Subnautical Hunter Mode).
- `Condition::CurCardNotInStartingDeck { side }`: the cur card's id is not in that side's
  `starting_decks` (End of the Line, the Mega Magic Sword); names are compared by card id.
- `Event.by` and `Condition::DamagedByTag { tag }`: the character that dealt the hit carries the
  tag (Arkhe: Ousia for the Mek - Pneuma, whose Deactivation is Stun's "cannot use Skills until
  this Round ends").
- `Effect::CycleHand { highest }`: that many highest current cost hand cards to the deck's bottom,
  then as many drawn; `DeckSpot::WithinTop(n)` (Called In For Cleanup).
- `GCG_TAG_IMMUNE_CONTROL` on a held card lets its holder attack through `FORBIDDEN_ATTACK`
  (Edict of Absolution); its "not switched out by effects" half is not modelled.
- `Effect::Chance { percent, times, then }` and `VarOp::Halve` (Scope Out Soft Spots).
- `ChangeCharacterReviseCost.side`: an `Opponent` one taxes the other side's switches (Chains of
  Warding Thunder).
- `Field.played` takes a card after its own play triggers, so `CurCardPlayedBefore` reads earlier
  plays only.

`RULES_REVISION` is 11.

### Wave 10 vocabulary (stage 3)

Select, official Discover (agent):

- `Effect::Discover { cards, offer, place }`: `offer` random distinct `cards` (default 3) are made
  in `Zone::Removed` and queued (`Duel.discovers`); the next turn opening changes to
  `Phase::Discover` (wire 12) and waits `Awaiting::Discover { who, offered }`.
- `Operation::Discover { card }` (`GCGOperationDiscover.card_guid`, `DiscoverBin` in the store)
  places the picked card itself at `place` with the effect's context (`AddCards` under its
  offered guid, its starting tokens as `TokenChange`s from 0, and no second `NewCard`: the 7.2
  client's `NewCard` handler resets a card it already holds, the offer's), drops the unpicked
  ones (the 7.2 offer page animates them off itself on `DiscoverEnd`, so no `RemoveCards`),
  frees the picker's seat with an empty `UpdateController` right after `DiscoverEnd` (the 7.2
  client holds the phase change out of Discover while its own seat is still allowed), then opens
  the turn again; the default operation, and so the AI, picks the first offered
  card. A pick with no room (its copy already there and refreshed, a full zone or hand, no living
  status target) burns as a discard: `MoveCard` from `Hand` to `Removed`, `failed` naming it. The
  7.2 table's `MoveCard` view knows only deck to hand and hand to deck, support or no zone; a move
  out of no zone logs an error and leaves the card where it is.
- The phase change into `Phase::Discover` shows each offered card (`Msg::NewCard`) and carries
  them in `Msg::PhaseChange.offered`, which `open-shen-multi` sends as the phase change's
  `GCGPhaseDetail` discover offer; a Discover reached in the End Phase waits for the next turn
  opening.

`RULES_REVISION` is 12.

### Wave 12 vocabulary (stage 3)

Bond of Life (card 122) and weekly guest 270 Arlecchino need (agent):

- `Modifier::NegateHealing`: a heal to the covered character loses one HP per usage of the card,
  which takes that many usages (Bond of Life). Revives are untouched; the heal's amount is cut
  before the maximum HP caps it.
- `Modifier::NoHealing { when }`: a heal to the covered character gives nothing while `when`
  holds on it, the heal's skill as the cur skill (Arlecchino's passive).
- `Value::Attached { attached, token, target }`: a token of the first character `target` names
  (default `Character`), of its first attachment of id `attached`, 0 when there is none.
- `ChangeCardVar.card` also reaches the attachments of that id of the characters among its targets,
  as `DestroyCard.card` does (Invitation to a Beheading taking the target's Bond of Life).
- `Target::OpponentCharacter(id)`: the opponent's character of that id (Blood-Debt Directive).

Weekly guest 266 Sigewinne needs (agent):

- `DeckSpot::FromTop(n)`: the deck's `n`th card from the top, or its bottom when it is shorter
  (the Bolstering Bubblebalms).
- A drawn card hears its own `Draw` from the hand, and `DestroyCard` of `This` takes a hand card
  out of the hand without a discard: a Bubblebalm runs on being drawn and is used up.
- `Effect::IncreaseMaxHp { amount, target }`: living targets gain that much maximum HP and as
  much HP (Glittering Gemstones, Detailed Diagnosis). The HP goes out with reason
  `REFRESH_LIFE_TOKEN` (28): between a skill's `UseSkill` and `UseSkillEnd` the 7.2 client drops
  an HP change on a character no `SkillResult` of that skill hit unless its own reason is
  `EFFECT_HEAL`, `EFFECT_REVIVE`, or `ABC_RECALCULATE` or this one with a change (C-44). Outside
  that frame it applies every HP change, so this reason is harmless on card plays and triggers.
- `Condition::Compare { value, cmp, than }`: two numbers.
- `Event.holder` and `Target::EventHolder`: the character a card leaving play was attached to,
  on `LeavePlay` and `CardLeavePlay` (Bond of Life fully removed).
- A heal's `Healed` event names the healing card as its cur card (Maiden's Fading Beauty skips
  an Artifact's heals).
- `Condition::EventBySummon`: the event's character is a summon, so the damage being revised is
  a summon's (Convalescence).

`RULES_REVISION` is 13. Tests first, one per item in its module, each watched failing against a
`todo!()` stub; `tests/pack_decks.rs` adds one game per deck of guests 266 and 270.

### Wave 13 vocabulary (stage 3)

Weekly guests 267 Mualani and 269 Kinich (Nightsoul) and Mamere's pool need (agent, unless an
official source is named):

- A character's or a Technique's skill script's `play_when` refuses the attack while it fails,
  read on the skill's source (the character or the Technique's card); the AI never plans it
  (Surfshark Wavebreaker once in Nightsoul's Blessing, Spiritway once a round).
- `TriggerPoint::AfterTechnique` (official `GCG_TRIGGER_ACTION_VEHICLE_POST`): a Technique
  resolved, about its holder, the Technique's card the cur card and its skill the cur skill.
- `TriggerPoint::AddSummon` (official `GCG_TRIGGER_ON_ADD_SUMMON`): a summon newly entered its
  side's zone (a refreshed one does not), the cur card that summon; `Target::EventCard`, the
  event's cur card.
- `TokenKey::NYX_VALUE` (27, `GCG_TOKEN_NYX_VALUE` in the 7.2 client's `GCGTokenType`, which
  skips 24 and 25) holds Nightsoul points on a Nightsoul's Blessing; `TriggerPoint::NightsoulSpent`
  (the lowering half of official `GCG_TRIGGER_ON_NYX_VALUE_CHANGE`): the token went down, about the
  card's holder, the card the cur card, the points spent the amount.
- `Effect::TriggerEndPhase { target, random, tag }`: the End Phase triggers of the summons `target`
  names (only those whose rows carry `tag`), or of one of them at random, run now.
- `Condition::DamagedBy { cards }`: the hit was dealt by a character, summon or card of one of
  these ids (`Event.by`, else the source of the damage being revised).
- `Target::OpponentNearest`: the opposing living character nearest the cur character's position,
  the lower on a tie; `Target::Next`: the owner's next living character after its active one.
- `Effect::StealHand { highest }`: that many of the opponent's highest current cost hand cards
  leave their hand and a fresh copy of each joins the owner's; `Draw.side`: whose deck draws.

`RULES_REVISION` is 14. Tests first, one per item in its module, each watched failing against a
`todo!()` stub; `tests/pack_decks.rs` adds one game per deck of guest 267.

### Wave 14 vocabulary (stage 3)

Mamere's pool cards need (agent, unless an official source is named):

- `CardMark` (`CostIncrease`, `CostReduction`, `Empowerment`, `Untunable`: the 7.2 attachment cards
  201, 202, 206 and 207, keywords 3004 to 3007), a count of each in `CardState.marks` on a hand or
  deck card, shown on no card, as Invalidation is. `Effect::MarkCards { marks, pick, side, count }`
  gives `count` cards of `side` one of every mark, picked by `MarkPick`: `Random` hand cards,
  `Highest` current cost hand cards (ties at random), `AtLeast(n)` random hand cards of current
  cost `n` or more, `DeckTop`, `DeckRandom`. Each card and mark raises `TriggerPoint::Marked` on
  the card owner's side, the card the cur card, read with `Condition::MarkIn { marks }`.
- A card's current dice cost (keyword 3002) is its row's cost after its marks: each Cost Increase
  adds a die to its first dice item (unaligned when it has none), each Cost Reduction takes one as
  a `PlayCardCostRevise` does, Empowerment makes its element and matching dice unaligned. Play
  cost revises apply on top when it is played and are no longer part of the current cost that
  `DiscardHand`, `CycleHand`, `StealHand` and `DiscardDeckTop` read.
- Tuning an Untunable card is refused (`OpError::BadCard`) and the AI plans no such tune; tuning
  an Empowered card gives an Omni die. `CardFilter.mark`: `Draw` takes only cards holding it.
- `TriggerPoint::Prepare`: a newly entered card that prepares a skill, about its holder, the card
  the cur card (a refreshed one raises nothing).
- `TriggerPoint::Select`: the side picked a Discover offer, after the pick is created, the picked
  card the cur card. `DiscardHand.random`: that many random hand cards.
- `TriggerPoint::AddHandCard`: a card joined its owner's hand, drawn (beside `Draw`), created or
  returned, the card the cur card.

`RULES_REVISION` is 15. Tests first, one per item in its module, each watched failing against a
`todo!()` stub or the old behaviour. No new deck is playable: Mamere's pool still lacks 6 cards.

### Wave 15 vocabulary (stage 3)

The last six of Mamere's pool cards (Adventure, Serene, Roulette Special) need (agent, unless an
official source is named):

- `Effect::Adventure { spots }` (keyword 66): when the owner holds a support whose id is in `spots`,
  that spot's `COUNTER` (its Adventure Experience, the client's shown token) rises by one;
  otherwise a Discover of `spots` places the picked one as the owner's support. Either way it
  raises `TriggerPoint::Adventure` on the owner's side, about no character, the spot the cur card
  when one rose. A spot starts at 1 from its script's `usage` in `COUNTER`, as its row's persist
  value says; a spot hearing `Adventure` hears only rises, since a picked one enters later.
- `Effect::PickRandom { options, times }`: `times` times, one of `options` at random, repeats
  allowed (Roulette Special's four buffs).
- `Target::FieldHighestHp`: the living character of either side with the most HP, the opponent's
  first on a tie, then by position (Tide-Turning Sacred Lord).
- `DestroyCard.random`: one of the cards it would take, at random; `CopyDeckTop.count`: that many
  cards from the top, the top one first.
- `Effect::RestoreLegend`: both sides may play an Arcane Legend card again (Virda's Support).
- `Condition::CurCharacterElement { element }`: the cur character's element (Reforge the Holy
  Blade's hit of that character's element).

Tests: one per item in its module, each watched failing against a `todo!()` stub. An
adventure spot's offer and rise, Roulette Special's buffs and a Melusine Support in the hand are
in-game checks.

### Random pool vocabulary (stage 3)

The random-pool Events, Artifacts, Weapons and Arcane Legends behind Mamere's pool need (agent,
unless an official source is named):

- A hand card hears its own `Discard`, as it hears its own `Draw` (Flying Squad, Attack!; An
  Adventure Through the Morning Mist).
- `Effect::SetHp { hp, target }`: each living target's HP becomes `hp`, capped at its maximum
  (Plan to Save the World).
- `Effect::HandToDeckBottom { count, pick, side }`: the `count` hand cards of `side` with the
  `Lowest` or `Highest` current dice cost, ties at random, go under the deck with no draw;
  `CycleHand` puts its cards under the deck the same way.
- `Effect::SwapHands`: the two hands change sides as fresh copies, as `StealHand` moves a card.
- `Effect::EqualizeHp`: the owner's living characters share their HP out evenly, the remainder
  one each in slot order from the active character on (Water and Justice).
- `Invalidate.kind`: every open hand card of that kind is invalidated. `MarkCards.filter`: only
  the cards the filter takes are picked.
- `SwitchTo::Holder`: the character the card is attached to (Four-Leaf Sigil).
- `Condition::HandCards { tags, cmp, value }`: the owner's hand cards carrying any of `tags`.
  `Condition::Marked { mark }`: this card holds the mark. `Condition::EventAboutHolder`: the
  event's character is the one this card is attached to.
- `Count::Defeated`: the owner's defeated characters. `Count::HandMarkKinds`: the kinds of mark
  on the owner's hand, Invalidation among them.
- `Value::Card { card, token }`: the token of the first card `card` names. `Value::InPlay {
  in_play, token, side }`: the token of `side`'s first in-play card of that id.

`RULES_REVISION` is 17. Tests: one per item in its module, and `src/pack_cards.rs` plays each
scripted pool card under `OPEN_SHEN_TEST_PACK`, each of those seen failing before its script
existed. A card whose pool or Adventure spots still reach an unscripted card stays unplayable, so
its pack test runs its script as a combat status or status instead.

### Last pool vocabulary (stage 3)

The last eight random-pool cards behind Mamere's pool, and the Technique pool Art of Sleepy
Meditation offers (313001 to 313010), need (agent, unless an official source is named):

- `Effect::Redraw`: once the operation resolves, the owner switches any hand cards in a `Redraw`
  phase of its own, as the opening redraw does and raising no `Draw`, then the turn goes on as
  after a granted reroll (Nature and Wisdom).
- `Condition::Shielded { target }`: the character holds a card with shield points, or while
  active its side has a combat status with them. `Target::ShieldCombatStatus`: the owner's first
  combat status with shield points (Vortex Vanquisher). What counts as shield points is under
  "Shield follow-ups (stage 3)".
- `EventValue::Card`: the id of the event's cur card, which `ChangeCardVar` keeps in a token.
  `Effect::CreateFromToken { token, marks }`: the card whose id this card's token holds joins the
  owner's hand with one of each mark, nothing for 0 (Moon and Homeland; Return of the Three
  Moons, whose The Return keeps the three ids in scratch tokens 120 to 122).
- A `Discard` an effect raises carries the effect's skill; a tune carries none.
- `AfterPlayCard` is not heard by the cards the played card created, as `AfterSkill` already is.
- `Trigger.in_hand`: heard only while the card is in its owner's hand, after the board's
  triggers. `MarkPick::This`, `Condition::EventCharacterHasTag`, and `IncreaseMaxHp.tag` and
  `.random` (Lil' Fungi's Fun-Tastic Fiesta).
- `Effect::ActAgain` and `Condition::Acting`: the owner keeps the turn once its current combat
  action ends; a fast action spends the grant (Fresh Wind of Freedom).
- `DealDamage` and `TakeDamage` carry the damage dealt as their amount, and
  `Condition::DamageToOpponent` (Pilgrimage of the Return of the Sacred Flame).
- Techniques: `SkillScript.prepare_normal_attack` (Tatankasaurus), `Condition::SwitchedFromHolder`
  (Waverider), `Condition::HandOutsideStartingDeck` (Tepetlisaurus), `Draw.extreme_cost`
  (Blubberbeast), and `Condition::PlayedWithTag { tag, cmp, value }` over `Field.played`, now a
  count per card id (Yikes!).

`RULES_REVISION` is 18. Tests: one per item in its module, each seen failing against a stub, and
`src/pack_cards.rs` plays each new script under `OPEN_SHEN_TEST_PACK`, each seen failing before
its script existed.

### Talent vocabulary (stage 3)

Of the 81 unscripted talent cards (79 equipment, the events Bullet Trick and Lunar Cycles
Unending), eight belong to a scripted character: Genesis of Starsigns (Mona), The Overflow
(Candace), Heir to the Ancient Sea's Authority (Neuvillette), Sparkborne Magic (Klee), Phantasmal
Nocturne (Fischl), Surge of Lightning (Razor), Sevenfold Transmutation (Sucrose) and Book of
Blinding Light (Albedo). Cicin's Cold Glare is the ninth, but its "Cryo Cicins' Usages have
exceeded their upper limit" cannot happen while Cryo Cicins' Normal Attack gain stops at 3, so it
waits on open question 1. The other 72 wait on their characters. They need (agent, unless an
official source is named):

- `Condition::TargetHoldsTag { target, tag }`: the first character `target` names holds a card
  whose row carries `tag`; a summon or status dealing its own hit names no character, so it never
  holds (Sevenfold Transmutation's +1 for characters with a Talent attached).

Everything else is existing vocabulary: a talent's created status or summon is a `CreateCard` on
`Character`, a skill it upgrades checks `TargetHolds` (The Overflow's Prayer of the Crimson Crown
112073, as Pounding Surprise does for Explosive Spark), and a status's own hit is revised by its
id through `EventCharacterIs` (The Wolf Within under Surge of Lightning). `RULES_REVISION` stays
18: the new condition changes no existing operation list, and the fingerprint already covers the
new scripts. Tests: the condition in `trigger.rs`, seen failing against a stub, and
`src/pack_cards.rs` plays each talent under `OPEN_SHEN_TEST_PACK`, each seen failing before its
script existed. Candace's character invitation decks hold The Overflow, so `tests/pack_decks.rs`
gains games 120701 to 120704, seen failing against the pack without the talents.

### Guest character vocabulary (stage 3)

Weekly guests 256, 260, 261 and 268 wait on their own characters and talents: Wriothesley (1111,
Terror for the Evildoers), Chevreuse (1313, Vanguard's Coordinated Tactics), Navia (1608,
Undisclosed Distribution Channels), and Clorinde (1412, Dark-Shattering Flame) with Furina (1211).
Of the character invitation games, Ineffa's and Aino's hold up the most but need Lunar reactions
that no 7.2 rule enables; Zhongli's (1603, Dominance of Earth) need no new system, so he follows.
They need (agent, unless an official source is named):

- `Modifier::ConvertHealing { card, when }`: a heal to the covered character, while `when` holds
  on it (its skill the cur one), gives no HP; its amount, before the HP cap, is added to the
  usages of a `card` status on that character, with no cap (Night Vigil turning heals other than
  Hunter's Vigil's into Bond of Life). `created_cards` names the card.
- `CardFilter.card`: a filter that takes only cards of one id (Rosula Dorata Salute and Navia's
  talent drawing Crystal Shrapnel).
- `CreateCard` with a `max_stack` now adds a `usage`, `duration`, `counter` or `shield` override as
  it adds the script's own starting tokens. Before, the override replaced the stack, so a second
  Bond of Life or Sourcewater Droplet reset the first one's usages. This changes existing
  operation lists, so `RULES_REVISION` is 19.

Everything else is existing vocabulary. A count over a round lives in a scratch token 120 on the
character (Wriothesley's hits and heals, Navia's discarded Crystal Shrapnel, Clorinde's Bond of
Life stacks), and a talent's points in its own `COUNTER` (Penalty, Vanguard's next two hits,
Dark-Shattering Flame's stacks), spent by a `DealDamage` trigger with the same condition as the
`DamageRevise` it feeds. "After an opposing character takes X reaction DMG" is a `TakeDamage`
trigger heard on either side, `EventOnSide` opponent and `HitReactionIn`.

Furina needed a character changing its card id mid-duel; that is built under "Character change
vocabulary (stage 3)" below, and with it weekly guest 268 and Clorinde's invitation games.

Cicin's Cold Glare follows the human's answer to open question 1: Cryo Cicins'
Normal Attack gain is no longer capped at 3, and once their usages are above 3 the talent deals 2
Cryo after its holder's skill and leaves the usages as they are.

Tests: the vocabulary in `effect.rs` and `modifier.rs`, each seen failing first; one
`src/pack_cards.rs` test per character skill set and talent under `OPEN_SHEN_TEST_PACK`, each seen
failing before its script existed; `tests/pack_decks.rs` gains the games of guests 256, 260 and
261 and the character invitation games of Wriothesley, Chevreuse, Zhongli and Navia, seen failing
against the pack without the scripts.

### Character change vocabulary (stage 3)

Furina's Seats Sacred and Secular switches her between cards 1211 and 1212, each with its own
Normal Attack and Elemental Skill, and turns Salon Members (112111) and Singer of Many Waters
(112112) into each other. Official 3.4 has no card that changes its id, so no source names the
rule; the card text says "switch Furina's state", so she keeps all she holds.

How the 7.2 client learns it (client recovery, static): the maintainer-supplied 7.2 version dump
holds `GCGMessage` case 1594, `card_henshin`, a message carrying one whole `GCGCard` at 1. The
client's message collector (0x150466520) hands the card of cases 812 (new card), 1295 (card
update) and 1594 alike to its card record writer (0x150466960), which files the card's id under
its guid and registers each id of its skill list for that guid; two smaller readers (0x151313D70,
0x149EF56E0) take the controller and guid of a 1594 card. So a henshin sends the same guid with
the new id and the new card's skills. Base gains `GCGMsgCardHenshin` (field 35 of `GCGMessage`)
and v72 maps it at 1594 (protocol repository); multi's wire sends `Msg::CardHenshin` as it.
The table's own card view draws a card by its token 18, `GCG_TOKEN_HENSHIN_CARD_ID`, when that
is set and not 0, else by its recorded id; the 1594 handler (0x1477AAEA0) reads only token
18, the guid and the two skill lists, never the card's id. So every henshin also sets token 18 to
the new id (12-04 entry); without it a summon keeps its old art and name.

The engine needs (agent, unless an official source is named):

- `Effect::Henshin { pairs }`: each of the owner's cards in play (not in the hand, the deck or
  removed) whose id is one half of a pair takes the other half. Its guid, HP, maximum HP,
  energy, aura, attachments, tokens, round uses and skill counts stay; its skills, triggers and
  modifiers are the new id's from then on. Each changed card sends `Msg::CardHenshin { card,
  skills }`, the snapshot under the new id and the new id's skill list.
- `Target::LeastHurt`: the owner's living character missing the least HP, the first in deck order
  of a tie (Salon Members' and Center of Attention's "character who has taken the least DMG").
- `Condition::CharacterIs { target, card }`: the first character `target` names has id `card` as
  it is now (Center of Attention's state, the talent's skill).
- `Condition::AnyCharacterHp { cmp, value }`: one of the owner's living characters has HP `cmp`
  `value` (Salon Members' "at least 6 HP", Singer of Many Waters' "no more than 5 HP").
- The catalog counts both halves of every pair as cards the script reaches for playability, and a
  pair naming neither a card nor a character fails the load (`UnknownHenshinCard`).

`RULES_REVISION` stays 19: the new vocabulary changes no existing operation list. Tests:
`henshin_turns_the_owners_cards_into_their_pair_keeping_what_they_hold` and
`least_hurt_names_the_owners_living_character_missing_the_least_hp` in `effect.rs`,
`character_is_reads_the_id_the_character_has_now` and
`any_character_hp_holds_when_one_living_character_of_the_owner_matches` in `trigger.rs`, each seen
failing against `todo!()`; `a_card_is_playable_only_when_every_card_it_turns_into_is` and
`a_henshin_naming_neither_a_card_nor_a_character_fails_the_load` in `catalog.rs`; multi's
`a_card_henshin_carries_the_new_id_its_skills_and_the_same_guid`; v72's golden
`v72_gcg_card_henshin_is_message_1594_carrying_the_new_card_at_1`. `src/pack_cards.rs` plays
Furina's kit, Seats, both summons, the Burst's statuses and the talent under
`OPEN_SHEN_TEST_PACK`, each seen failing before the scripts existed; `tests/pack_decks.rs` gains
the games of guest 268 and Clorinde's invitation games 141201 to 141204.

Agent picks:

- 1211 is Ousia and 1212 Pneuma, as their Elemental Skill texts and their Normal Attacks'
  declared values (Heal on 1211's, IndirectDamage on 1212's) say, though the rows' Arkhe tags read
  the other way round.
- The Normal Attack's once-per-round Seats lives in the hidden passive 12114 both cards hold, so a
  switch does not reset it; it is spent only when a card is made, so 1211's Normal Attack with
  Seats in hand leaves it for later that round.
- Seats needs a living Furina and changes the cards whatever character the player chose; the
  client's own choice row (1010) asks for a living card 1211.
- Salon Members' and Singer of Many Waters' second part is checked after the first has resolved.
- Revelry adds 1 to any damage of its side, summons' included, and stacks to 99; Universal
  Revelry adds one stack when the side's living active character takes damage or gains HP.
- The talent uses the Elemental Skill of Furina's current card and applies Center of Attention
  after either Salon Solitaire, its own use included; its row text names skill 12123, which no
  card holds. It is refused unless played on an active Furina.
- Center of Attention changes the Normal Attack's Physical to Hydro, then in Ousia heals the
  standby characters 1 and in Pneuma adds 2 and deals 1 Piercing to the least hurt own character,
  its one usage taken after the Normal Attack.

### Nightsoul character vocabulary (stage 3)

Next by character invitation decks after Ineffa and Aino (both on Lunar reactions and Moonsign,
which no 7.2 rule enables) come Xilonen (1611), Citlali (1114), Iansan (1414) and Lauma (1711),
then Kachina (1610). Xilonen and Citlali open Citlali's invitation games and weekly guest 277,
Kachina opens hers and weekly guest 271, and with Xilonen Xilonen's own and weekly guest 274.
Each character keeps its own Nightsoul's Blessing card (116111, 111141, 116104), all tagged
`GCG_TAG_NYX_STATE`, holding its points in `NYX_VALUE`, at most 2. They need (agent, unless an
official source is named):

- `ChangeCardVar.max`: an `Add` stops at it, and a value already above it stays ("gain 1
  Nightsoul point" at the cap of 2).
- `ChangeCardVar.tag`: only the attachments of the characters `target` names whose rows carry
  `tag` (Xilonen's talent regaining a point on whichever Nightsoul's Blessing its target holds).
- `TriggerPoint::NightsoulGained` (the raising half of official `GCG_TRIGGER_ON_NYX_VALUE_CHANGE`):
  the token went up, about the card's holder, the card the cur card, the points gained the amount
  (Itzpapa's Cryo hit when Citlali reaches 2 points).

Everything else is existing vocabulary. Combat Blading Gear (116112) and Turbo Twirly (116102) are
Technique cards a skill attaches, discarded with their Nightsoul's Blessing at 0 points as Sharky
Surfboard is. Xilonen's Source Samples are statuses on her: the Geo one's `LIFE` is its stacks
and its scratch token 120 the Burst's heal, 1 plus one per other Sample; the Geo one's script
(the only Sample with one) creates every Take Extra DMG card at Round Start. The five Take Extra
DMG cards share one script, each modifier picking its element by `CharacterIs` on `This`.
`RULES_REVISION` stays 19: the new vocabulary changes no existing operation list, and the
fingerprint covers the new scripts. Tests: the vocabulary in `effect.rs`, each seen failing
against a `todo!()` stub or a missing event; one `src/pack_cards.rs` test per card under
`OPEN_SHEN_TEST_PACK`, each seen failing before its script existed; `tests/pack_decks.rs` gains
the games of weekly guests 271, 274 and 277 and the invitation games of Kachina, Xilonen and
Citlali, seen failing against the pack without the scripts.

Iansan waited on open question 2, now answered; she is scripted under "Last weekly guest
vocabulary (stage 3)".

Agent picks:

- Yohual's Scratch deals no damage, as its text says, though its declared values carry 1 Geo.
- Source Sample: Geo's row lists a Technique skill (1161131, named High-Speed Leap) that its
  script refuses with a `play_when` that never holds, so it never shows as usable; its triggers
  are the Samples' Round Start.
- High-Speed Leap draws before it spends its point, and Twirly Twirly Bam Bam hits before it
  spends its point, so the card leaving at 0 cuts no part of its effect short.
- Tour of Tepeilhuitl is refused while Xilonen is already in Nightsoul's Blessing, as Yohual's
  Scratch is; each regain counts against its twice a round whether or not the target is below 2.
- A Take Extra DMG card is a combat status of the opposing side, so it raises the damage its
  side's active character takes.
- Itzpapa trades a point for an Opal Shield after every hit on an own character, and only while
  Citlali has a point; Opal Shield stacks without a limit (`max_stack` 99).
- Songs of Profound Mystery hears any own side's reacting hit, summons' included.
- Mamaloaco's Frigid Rain (In Effect) adds 1 to any own Hydro or Pyro hit, summons' included,
  two times; a second Melt or Frozen refreshes it.
- Turbo Drill Field covers Turbo Twirly's Technique only, using one usage per use, so Let It Rip
  deals its 1 and 1 unchanged.
- Night Realm's Gift draws on Turbo Twirly's Technique, on Let It Rip newly entering play (its
  switch-out trigger) and on its End Phase, once a round in all.

### Mavuika vocabulary (stage 3)

Mavuika (1315) opens her character invitation games 131501 to 131504, whose decks also hold
Xilonen and Citlali. Games 2761 to 2765 hold her deck too, but no `GCGWeekLevelExcelConfigData`
row names them, so she opens no weekly guest. Her Burst costs 3 Fighting Spirit
(`GCG_COST_SPECIAL_ENERGY`), a gauge her row sizes at 6 (`GCG_TOKEN_MAX_SPECIAL_ENERGY`).

How the 7.2 client learns it (client recovery, static): the 7.1 client numbers
`GCG_COST_SPECIAL_ENERGY` 19 in `GCGCostType` and `GCG_TOKEN_SPECIAL_ENERGY` 28 and
`GCG_TOKEN_MAX_SPECIAL_ENERGY` 29 in `GCGTokenType`, as its 6.7 and 7.0 builds do; the live 7.2
client keeps both token values (28, 29; the cost value is not read). Its "Character has insufficient Fighting Spirit" tip says the client reads
the token against the cost itself.
Skirk's Serpent's Subtlety (`GCG_COST_SKIRK_SPECIAL_ENERGY`, a gauge her row sizes at 7) works
the same way: the 7.1 client numbers the cost 20 and `GCG_TOKEN_SKIRK_SPECIAL_ENERGY` and
`GCG_TOKEN_MAX_SKIRK_SPECIAL_ENERGY` 30 and 31, and the live 7.2 client keeps both token values.

The engine needs (agent, unless an official source is named):

- `GcgCostType::SpecialEnergy` (`open-shen-resources`) and `CostKind::SpecialEnergy` (wire 19):
  no die. A skill whose cost holds it is refused, in `Duel::may_use`, so neither the client's
  usable list nor the AI offers it, until its user's `TokenKey::SPECIAL_ENERGY` (28) reaches it;
  the cost takes none, the skill's own script spending it. `TokenKey::MAX_SPECIAL_ENERGY` (29) is
  the gauge.
- `Condition::CurCardIsThis`: the event's cur card is this card itself, not another copy (Soaring
  Ascent's "after you discard this card", which an equipped copy must not hear).

Everything else is existing vocabulary. "This character cannot gain Energy" is her row's maximum
energy of 0. `RULES_REVISION` stays 19: a skill with the new cost was unplayable before, so no
existing operation list changes, and the fingerprint covers the new cost kind and scripts. Tests:
`a_fighting_spirit_cost_reads_as_special_energy` in `open-shen-resources`,
`fighting_spirit_is_cost_type_19_and_takes_no_die` in `dice.rs`,
`a_skill_needs_the_fighting_spirit_it_costs_and_its_cost_spends_none` in `ops.rs` and
`cur_card_is_this_holds_only_for_the_card_running_the_script` in `trigger.rs`, each seen failing
against a `todo!()` stub or a missing name; one `src/pack_cards.rs` test per card under
`OPEN_SHEN_TEST_PACK`, each seen failing before the scripts existed; `tests/pack_decks.rs` gains
Mavuika's invitation games.

Agent picks:

- The Burst's 3 Fighting Spirit is a floor, not a payment: it consumes every point, the cost's 3
  included, and deals that many Pyro, so only a full gauge of 6 attaches Crucible of Death and
  Life.
- Fighting Spirit rises by 1 per Normal Attack of any own character and per drop of any own
  card's Nightsoul points (one per drop, whatever it spent), up to the gauge. Her passive sets the
  gauge to 6 and the points to 0 as round 1's action phase begins.
- Crucible of Death and Life's +1 to own Normal Attacks takes one usage per hit. Its first line
  acts on nothing: keyword 58 says using a Technique is not using a skill, and no character skill
  of the pack spends Nightsoul points, as the human confirmed (open question 3).
- All-Fire Armaments: Ring of Searing Radiance hears another own character's Normal Attack and
  Technique, and hits before it spends Mavuika's point, so the Blessing leaving at 0, and the Ring
  with it, cuts no part of its effect short. Her Nightsoul's Blessing leaves by its own script at
  0 points.
- A Flamestrider Technique is usable while Mavuika holds no point, spending one only when she
  does: its text sets no condition and the client has no tip for it. Each use takes one usage, as
  the Saurian Techniques do, and Soaring Ascent's discard hit also comes when it is tuned, as every
  discard trigger does.
- Blazing Trail's Technique switches first, then turns two non-Omni dice to Omni, then keeps the
  turn.
- Full Throttle (In Effect) 113158 creates its 2 Omni at the next Round Start and leaves; its row
  holds no usage.
- "Humanity's Name" Unfettered regains a point only while Mavuika holds her Blessing below 2
  points, and only then spends its once a round.

### Later weekly guest vocabulary (stage 3)

The weekly guests after 270, and 296, each hold one unscripted character with its talent. Sethos
(1413, weekly guest 273), Lan Yan (1512, 278), Mizuki (1514, 281), Escoffier (1115, 284), Dahlia
(1215, 289) and Illuga (1612, 296) are scripted, and with them their character invitation games.
Guests 280, 282 and 285 hold Iansan and 288 Mika, scripted under "Last weekly guest vocabulary
(stage 3)"; 287, 290 to 293 and 295 hold Ineffa, Aino, Lauma or Nefer, scripted under "Moonsign
vocabulary (stage 3)". They need (agent, unless an official source is named):

- `MarkPick::EventCard`: the firing event's cur card, while it is in its owner's hand (Illuga's
  passive giving Cost Reduction to the card that joined the hand).
- `Target::OpponentLowestHp`: the opponent's living character with the least HP, the first in
  deck order of a tie (Sethos's "enemy with the lowest HP").
- A `WouldBeDefeated` trigger heard away from the falling character: its own attachments are
  asked first, as before, then its owner's other cards in board order, each only through a
  trigger marked `either_side` (Dahlia's talent saving any own character).

Everything else is existing vocabulary. `RULES_REVISION` stays 20: no existing script marks a
`WouldBeDefeated` trigger `either_side` and the two new names were unknown before, so no existing
operation list changes, and the fingerprint covers the new scripts. Tests:
`mark_cards_on_the_event_card_marks_only_the_card_that_joined_the_hand`,
`opponent_lowest_hp_names_the_opposing_living_character_with_the_least_hp` and
`an_either_side_would_be_defeated_trigger_elsewhere_saves_only_its_owners_characters` in
`effect.rs`, each seen failing against a `todo!()` stub or the old behaviour; one
`src/pack_cards.rs` test per skill set, created card family and talent under
`OPEN_SHEN_TEST_PACK`, each seen failing before its scripts existed; `tests/pack_decks.rs` gains
the games of weekly guests 273, 278, 281, 284, 289 and 296 and the six characters' invitation
games, seen failing against the pack without the scripts.

Talents whose text says "when your active character is X" are refused unless played on that
character while it is active, as the client's choice rows ask (`ONSTAGE`); Sethos's row asks only
for a living Sethos.

Agent picks:

- Aedon hits the played card's first target, refused unless that is a living character; the
  client's choice row (158) asks for a living opposing one.
- Nightingale's Song adds 1 to any own Geo hit on an opposing character, summons' included, one
  usage each. The Burst's 3 usages and the talent's 1 add to a Song in play, with no limit.
- Elk With Fanged Antlers counts spent Songs in its `COUNTER` and makes an Aedon at 2, while
  Illuga holds it; its second skill is empty. Illuga's passive reads "not in your initial deck"
  by card id against the starting deck, once a round, drawn cards included.
- Swallow-Wisp Shield and Shield (203) stack as shield points with no limit. The Pinion Dance's
  third point needs the skill's own hit to set off a Swirl; the talent adds a point after any own
  character's Normal Attack, once a round.
- Dreamdrifter acts as its side declares the end of its round, switching to its holder (already
  active or not) and dealing 1 Anemo. Yumemi Style Special Snacks act whenever they join the hand:
  1 Anemo while the active character has more than 5 HP, else 2 HP to it, then a draw, then one
  Snacks copy is discarded. Mizuki's talent adds to own Cryo, Hydro, Pyro and Electro hits,
  summons' and Swirls' included, twice a round, while Mizuki is active.
- Escoffier's "when battle begins" is an `AddCharacter` trigger, as Xilonen's. The multi-use Mek
  hears either side's Cryo-related reactions (101, 104, 106, 107, 111), one food per usage. The
  talent's extra hit lives on Cold Storage Mode's second skill, dealt by the summon with no usage
  taken, once a round, after an own Normal Attack by a character other than Escoffier while she
  holds the talent; the talent's second skill is empty. Gilded Hall (In Effect) lasts the round,
  the other two until used; Autumn Frost heals 1, then raises maximum HP by 1, which as every
  maximum HP raise also gives 1 HP. Wave-Kissed Sands and Verdant Gift feed only characters not
  yet Satiated and may be played when none is hungry.
- Sacramental Shower's one usage goes on either effect; its die is one random basic element.
  Radiant Psalter's Shield gives 2 points and Favonian Favor 2 usages, each adding to a copy in
  play with no limit; Favonian Favor makes a 1-point Shield after each hit on an own character.
  Dahlia's talent saves any own character, Dahlia included, while a Favonian Favor is in play,
  removing them all and healing the character to 2 HP.
- Black Kite's Enigma acts only with at least 1 Energy ("if possible") and deals that much plus 1
  Piercing. Thunder Convergence hears own characters' Electro-related reactions (103, 104, 105,
  110, 114, 117), not summons'. The talent gives 1 back after the passive spent Energy, once a
  round, read from the passive's flag in scratch token 120 on Sethos.

### Weekly guests 272 to 294 vocabulary (stage 3)

Emilie (1710, weekly guest 272), Chasca (1511, 275), Heizou (1513, 279), Ifa (1515, 283), Ororon
(1416, 286), Durin (1317) and Venti (1503, both 294) are scripted with their talents, and with
them the invitation games of the first six. Venti's invitation games hold Embrace of Winds, whose
Stormzone variant is not built. Varka (1517, 297) waited on keyword texts the 7.2 data leaves
empty; he is scripted under "Last weekly guest vocabulary (stage 3)". They need (agent, unless
an official source is named):

- `SwitchTo::OpponentNearest`: the opponent's living character nearest the cur character's
  position, the foremost of a tie, as keyword 7 words it (Stormeye).
- `TriggerEndPhase` gains `card`, only the summons of that id (Lingering Fragrance acting for a
  Burning Flame, Marcotte Sillage for the highest level Lumidouce Case).
- `Effect::HenshinInHand`: this card, while in its owner's hand, takes another id, one
  `CardHenshin` (Shadowhunt Shell turning to the active character's element).
- `Target::OpponentPrevious`: the opponent's living character before its active one, wrapping,
  none when it stands alone, as `OpponentNext` (Cacucu's Supporting Fire); the human confirmed
  none for both (11-26-2026).

Everything else is existing vocabulary. `RULES_REVISION` stays 20: the new names were unknown
before and `card` defaults to none, so no existing script replays differently. Tests:
`switching_the_opponent_to_the_nearest_takes_the_living_foe_closest_to_the_own_active`,
`trigger_end_phase_with_a_card_runs_only_the_summons_of_that_id`,
`henshin_in_hand_turns_only_this_card_and_only_while_it_is_in_the_hand` and
`opponent_previous_names_the_opponents_living_character_before_the_active_one` in `effect.rs`,
each seen failing against a `todo!()` stub; one `src/pack_cards.rs` test per skill set, created
card family and talent, each seen failing before its scripts existed; `tests/pack_decks.rs` gains
the games of weekly guests 272, 275, 279, 283, 286 and 294 and the six invitation games.

Agent picks:

- A status a skill creates does not hear that skill's own `AfterSkill`, as every status so far:
  Essential Transmutation gives its Efficient Switch from the second Elemental Skill on, and
  Confirmation of Purity first deals its Pyro after the next skill.
- Durin's passive swaps him with his other card (6606) after a Normal Attack and back after an
  Elemental Skill, so the Burst shown is the one the text names. Adamah's Redemption uses the
  Burst of the current card. Ode to Ascension counts living characters holding a Hexerei card.
- Stormeye keeps its element in `COUNTER` (0 Anemo, then Cryo, Hydro, Pyro, Electro) from the
  first own Swirl, then switches the opponent in after its End Phase hit. Temporal Wind's Eulogy
  gives two Anemo, two-dice-cheaper Normal Attacks for the round after Stormeye is summoned.
- A Lumidouce Case: Level 1 that sets off Burning becomes Level 2 in place when none is out, else
  it leaves and adds its usages to the Level 2 there, up to 6; Fragrance Extraction stacks Level 1
  to 6. Lingering Fragrance is made when a Burning Flame joins the summons, twice a round, and acts
  for it after the next skill of either side. Marcotte Sillage has the highest level Case act,
  once a round; its second skill is the Dendro infusion.
- Chasca's passive puts 6 plain Shadowhunt Shells into the deck at random as round 1 begins. A
  Shell turns to the element of the active character when it joins the hand, any way it does;
  played or discarded, it deals 1 of its element and puts a plain Shell into the deck at random.
  The two draws on switching live on her Nightsoul's Blessing, counted in scratch token 120.
  Multitarget Fire needs a point; Soulsniper stays at 0 points, as its text does not end it there.
- Sedation Mark and Windmuster Iris belong to the side they sit on and hit their holder as that
  side's turn opens. Ororon's passive is split: entering Nightsoul once a round on the visible
  skill (14164), the Electro-Charged hit on the hidden one (14165), which the first excludes as
  its source. Supersonic Oculus takes a usage for each hit it softens, once a round.
- Heizou's Declension stacks in `COUNTER` on him. With 2 stacks his Elemental Skill spends them,
  keeps the turn (`ActAgain`) and marks Pre-Existing Guilt, whose Charge then deals 5, or 6 with
  Curious Casefiles; unmarked it deals 4 when his next turn opens.

### Moonsign vocabulary (stage 3)

Ineffa (1417, weekly guest 287), Aino (1216), Flins (1418), Lauma (1711), Nefer (1712) and
Jahoda (1516) are scripted with their talents, so weekly guests 287, 290 to 293 and 295 play, and
with them the six characters' invitation games. Their Moonsign passives turn the opponent's
Electro-Charged into Lunar-Charged (reaction 141) and Bloom into Lunar-Bloom (142). No 7.2 rule
lists 141 to 143, so a converted reaction needs no rule entry; its reaction skill is a pack script
(`Reaction_141`, `Reaction_142`), and a card converting to a reaction whose skill cannot run is
not playable. Varesa (1415) and Gaming (1316), whose decks all hold Iansan, are scripted under
"Last weekly guest vocabulary (stage 3)". They need (agent, unless an official source is named):

- `Modifier::ConvertReaction { to }`: while its card is in play, a reaction set off on a character
  of the holder's opponent, on the element pair of reaction row `to`, is reaction `to` instead.
- `CardMark::ElectricShock` (card 204): stacks on a hand card. Once both sides' End Phase triggers
  are done, each hand card holding it, current side (the first passer) first, deals its stacks as
  Piercing to its owner's living character with the most HP, the first in deck order on a tie.
- `Target::OpponentHighestHp`: the opponent's living character with the most HP, the first of a
  tie (Flins's passive).
- `Condition::HandMatching { filter, cmp, value }`: the owner's hand cards a `CardFilter` takes
  (a card with Empowerment, Seeds of Deceit in hand).
- `Effect::Unmark { mark }`: one random hand card of the owner holding `mark` loses it, every
  stack (Lauma's Elemental Skill).
- `MarkPick::All` and `MarkPick::DeckAll`: every hand card, or every deck card, the filter takes
  ("all Seeds of Deceit in your Hand and deck").
- `MarkPick::EventCard` reads the hand of the side being marked, so an opposing card marked by an
  event can be marked again (Ineffa's Untunable).
- `Effect::CopyOpponentHand { count }`: copies of `count` random distinct cards of the opponent's
  hand join the owner's hand (Jahoda's talent).

`RULES_REVISION` stays 20: the new names were unknown before, no existing script marks with
`EventCard` on the opponent's side, and nothing marks Electric Shock but the new scripts. Tests:
`a_converted_reaction_on_the_holders_opponent_runs_the_row_of_its_pair`,
`electric_shock_pierces_its_owners_highest_hp_character_by_its_stacks_after_the_end_phase`,
`opponent_highest_hp_names_the_opposing_living_character_with_the_most_hp`,
`hand_matching_counts_the_hand_cards_its_filter_takes`,
`unmark_takes_every_stack_of_the_mark_off_one_hand_card_holding_it`,
`mark_cards_all_marks_every_hand_or_deck_card_its_filter_takes`,
`mark_cards_on_an_opposing_event_card_marks_that_card_in_its_owners_hand` and
`copy_opponent_hand_copies_distinct_random_cards_of_the_opposing_hand` in `effect.rs`,
`trigger.rs`, `damage.rs` and `phase.rs`, and
`a_card_is_playable_only_when_every_reaction_it_converts_to_can_run` in `catalog.rs`, each seen
failing against
a `todo!()` stub or the old behaviour; one `src/pack_cards.rs` test per skill set, created card
family and talent, each seen failing before its scripts existed; `tests/pack_decks.rs` gains the
games of weekly guests 287, 290 to 293 and 295 and the six invitation games. In-game: one check
per new weekly guest under GCG-80.

Agent picks:

- A Moonsign passive acts only while its character lives, as every passive. The shared conversion
  script (`Char_Skill_14174`, also Flins's hidden passive) and Lauma's and Nefer's are the
  passives with no declared values; the other passive of each holds the rest of its text.
- Lunar-Charged deals no extra damage: it makes Thundercloud (205) on the side that set it off,
  adding a usage to one there with no limit, then marks one random opposing hand card with
  Electric Shock. Lunar-Bloom adds 1 and gives Cost Reduction to one random hand card of the side
  that set it off. Lunar-Crystallize (143), which Columbina converts to, adds 1 and gives the side
  that set it off a Moondrift Harmony (211); see the GCG-81 slice 5 entry under Progress.
- Thundercloud's second skill (1732) is empty; its shock comes from the reaction.
- Ineffa's talent marks Cost Increase twice, each on any random card, so one card can take both.
- Flins's Elemental Skill deals 1 and attaches Manifest Flame on its first use of a round; later
  uses that round spend 2 Energy and prepare Thunderous Symphony on Manifest Flame, which leaves
  once the Burst is used. With less than 2 Energy a later use is refused. His hidden test skill
  (14187) is empty.
- Aino's talent splits its +2 (a modifier on the hit) and its Empowerment (after the reaction)
  over its two skills, each once a round. Her passive raises Cool Your Jets Ducky's usages by 1
  with no limit.
- Lauma's Frostgrove Sanctuary deals its `COUNTER`, 1 or 2; the Burst deals no damage, as its
  text. Pale Hymn adds to any own Lunar-Bloom, summons' included.
- RES (210) takes 1 off one hit per stack, spending that stack.
- Nefer's Elemental Skill sets scratch token 120 on her, read as her side's next turn opens to
  mark up to 3 highest current cost Seeds of Deceit. Her Burst deals 5 with one Seeds in hand.
  Her talent places the 3 Seeds at the starts of the deck's thirds (`DeckSpot::Spread`).
- Jahoda's Flask turns, while in hand, when Jahoda becomes active, to the first of Pyro, Hydro,
  Electro and Cryo on the opposing active character. Its first skill holds both hits, the others
  are empty. Purrsonal Coordinated Assistance Robots deals Anemo for an Anemo, Dendro or Geo
  active character. "Lunar Reaction or Swirl" is reactions 141 to 143 and 107 to 110.

### Last weekly guest vocabulary (stage 3)

Iansan (1414, weekly guest 280), Varesa (1415), Gaming (1316, both with Iansan in 282 and 285),
Mika (1117, 288) and Varka (1517, 297) are scripted with their talents, so every weekly guest
from 201 to 297 plays, as do the five characters' invitation games. The human's answers set
Iansan (open question 2: a prepared skill, her own Nightsoul points, `$[C113151]` read as her
Blessing 114141) and Mika (open question 4: the next Normal Attack of the character that set
Soulwind off, on any later turn). Varka's 7.2 keyword texts 1054, 1055 and 1057 are empty; the
human named the Genius Invokation card pages of the Genshin Impact Fandom wiki, the live game's
text, as their source: Four Winds' Ascension is an Elemental Skill dealing 6 Anemo, Azure Devour
a Normal Attack dealing 2 Physical, Windbound Execution the card Sturm und Drang creates, and
keyword 3005 the Cost Reduction mark. Azure Devour - Preparing names skill 26047, a Geo skill of
another card; it prepares Azure Devour (15175) instead. They need (agent, unless an official
source is named):

- `Condition::PlungingAttack` in a skill's own effects, where no event is firing, reads that
  skill (Varesa's By the Horns).
- `Condition::PlungingAttack` holds for any skill of a holder of a `GCG_TAG_FALL_ATTACK` card,
  as the hidden 113164 and 114155 make Charmed Cloudstrider and Guardian Vent: Volcano Kablam
  "considered a Plunging Attack"; a Normal Attack after switching in counts as before.

Everything else is existing vocabulary. Caloric Balancing Plan's "performs Prepare Skill" is
`TriggerPoint::Prepare`, the wording Workout (321028) uses for "prepares a Skill". `RULES_REVISION`
stays 20: no existing script reads `PlungingAttack` in its own effects and no existing script
creates a `GCG_TAG_FALL_ATTACK` card, so no operation list replays differently. Tests:
`any_skill_of_a_holder_of_a_fall_attack_card_is_plunging` and
`plunging_attack_in_a_skills_own_effects_reads_the_running_skill` in `trigger.rs`, each seen
failing against the old condition; one `src/pack_cards.rs` test per skill set, created card
family and talent under `OPEN_SHEN_TEST_PACK`, each seen failing before its scripts existed;
`tests/pack_decks.rs` gains the games of weekly guests 280, 282, 285, 288 and 297 and the five
invitation games. In-game: one check per new weekly guest under GCG-80.

Talents played as a Combat Action are refused unless played on that character while it is active
(their choice rows ask `ONSTAGE`); A Hero of Justice's Triumph and Dawn's Return ask only for
the living character.

Agent picks:

- Caloric Balancing Plan acts while Iansan holds her Blessing: when any own character starts
  preparing a skill, and on every second own switch, counted in `COUNTER` on her. Its three a
  round are counted in scratch token 121 on her, set back to 0 at Round Start. At 2 points it heals
  the own character missing the most HP, else Iansan gains a point. The three passive rows split
  the prepare half (14144), the switch half (14145) and the reset (14146).
- Kinetic Energy Scale adds 2 to hits of the own active character. While Iansan holds her Blessing
  it keeps its usage and her point drops by one after each such hit, Piercing aside.
- Teachings of the Collective of Plenty (In Effect) (214142) is named by no text and not built.
- Varesa's Sudden Onrush switches back to her as her side's next turn opens and leaves, even
  when she is already active. Apex Drive hears her becoming active by any switch and prepares
  Volcano Kablam, which the talent's +1 to her Bursts covers. Tag-Team Triple Jump! hears her own
  skills only; prepared ones raise no skill trigger. The hidden second Riding the Night-Rainbow
  (14156) is empty.
- Wushou Arts uses Charmed Cloudstrider as its side's turn opens with Gaming active, as an
  effect's skill that keeps the turn; the prepare card 113163 is not created. The hidden second
  Charmed Cloudstrider (13165) is empty, and Bringer of Blessing's +1 is a revision of the plunge.
  Suanni: Man Chai's piercing hit lands after the skill, at 5 HP or more.
- Soulwind attaches Detector (111174) to the attacker and, with Companion's Counsel on a living
  Mika, Explosive Beacon (111175); neither lasts the round its row's text names, per the answer.
  Explosive Beacon adds to a Physical Normal Attack only. Suppressive Barrage (In Effect) stacks
  with no limit and adds to any own Physical hit, summons' included.
- Varka's "Pyro, Hydro, Electro, or Cryo characters on the field" counts defeated characters, as
  `CharactersWithTag` does. Windbound Execution's infusion lives on Sturm und Drang, for its two
  rounds; its Windbound Execution card comes once, on the second Normal Attack. Northwind Avatar's
  extra 2 Anemo is a second hit of the Burst, so Northwind Avatar (In Effect) (115179) is not
  created.
- Windbound Execution's Select offers both event cards; the picked one is placed on Varka, makes
  its In Effect status there and leaves. As the next round starts the status takes one die,
  switches to Varka and attaches the Preparing card. Azure Devour's infusion is the first of
  Pyro, Hydro, Electro and Cryo applied to a living own character then, held in the Preparing
  card's `COUNTER`, for its two 2-damage hits only.
- "For None May Take From Us Our Freedom of Song" readies its two +1s after a Swirl by any own
  character or summon while Varka is active, once a round, in scratch tokens 120 and 121 on the
  talent; each is spent by the next own hit of its element.

### Official shields (stage 3)

Open question 4 on shields, answered (human, 11-26-2026): "Yes, official order". A shield acts
at damage step 6, on what the flat sum, the multiplies and halving left, as official
`GCGEffectAddShield::doEffect`. `Modifier::AddShield` carries that effect's fields:

```rust
AddShield {
    points: Option<Value>,     // starting points in `token`; the card leaves once they are spent
    token: TokenKey,           // official `token_type`, default `SHIELD`
    deduction_per_shield: u32, // damage one point takes, default 1
    limit_one_times: u32,      // points one hit may spend, 0 for no limit
    min_damage_limit: u32,     // a hit left below this passes untouched
    ignore_shield_cost: bool,  // official `is_ignore_shield_cost`: takes its share, spends nothing
}
```

- Step 6 runs every `AddShield` of the target's side in board order (trigger order), as official
  `tryDuductionByShield` runs that side's shield effects. One on a character's own card shields
  that character; one on a combat status, summon or support shields the side's active character
  only (official `isOnStage`).
- Each skips a hit already at 0, a hit left below `min_damage_limit` and a shield whose `token` is
  at 0. Else, with `n` its points capped at `limit_one_times`, it takes
  `min(left, n * deduction_per_shield)` and spends `ceil(taken / deduction_per_shield)` points
  with reason `EFFECT`; `ignore_shield_cost` spends none. A shield counting in `LIFE` leaves at 0
  as every usage does (official `onTokenChange`); one with `points` leaves once they are spent,
  unless it prepares a skill; one counting in `SHIELD` without `points` (a summon whose usages
  are its shield) stays.
- Only an `AddShield` absorbs: a card holding `SHIELD` points with no `AddShield` takes nothing
  from a hit. The target side's absorption stat and the hit's `details` count what each shield
  took, as before.

Pack scripts moved off `BeingHitDamageRevise`, each setting the fields its name spells (`Once`
one point a hit, `LeastN` a minimum of `N`, `Per2` 2 per point, `LifeAsShield` the `LIFE` token,
`ShieldAsShield` `SHIELD`, `InfinityShield` no cost): `_Global_LifeAsShield_Once` (Ice Lotus),
`_Global_LifeAsShield_Once_Least2` (Jade Screen, the talented Rain Sword 112023),
`_Global_LifeAsShield_Once_Least3` (Rain Sword 112021), `_Global_ShieldAsShield_Once`
(Reflection, Ushi, Oceanic Mimic: Frog), `_Global_ShieldAsShield_Once_Per2` (Baron Bunny),
`_Global_InfinityShield_Once_Least3` (Thunderbeast's Targe), `_Attached_LifeAsShield_Once`
(Stonehide) and `_Attached_LifeAsShield_Once_Per2` (Craggy Greatshield, whose modifier sat on
`Char_Skill_36014_Ex_1`). Ushi's own script loses its second copy of the same modifier. Xingqiu
with his talent replaces Rain Sword 112021 with 112023, the 7.2 client's Rain Sword reading "at
least 2" with 3 usages, instead of a counter on 112021. Noelle's skill creates Full Plate with
`shield: 2` and `Char_Skill_16022_Ex_1` holds nothing, so Full Plate starts with 2 points and one
`AddShield`.

`RULES_REVISION` is 21: a stored room replays differently once shields act after the multiply,
on summons and supports, and only through `AddShield`.

Tests (written first, each seen failing against the old step 6): in `damage.rs`,
`a_shield_takes_what_the_multiply_and_halving_left`, `a_hit_already_at_zero_spends_no_shield`,
`a_hit_left_below_the_minimum_passes_the_shield_untouched`,
`stacked_shields_act_in_board_order_each_on_what_the_one_before_left`,
`a_shield_of_two_per_point_spends_a_whole_point_on_one_damage_and_stays_on_its_summon`,
`a_shield_ignoring_its_cost_takes_its_share_and_spends_nothing` and
`a_shield_counting_usages_leaves_with_its_last_one`; in `src/pack_cards.rs` one per moved card.
In-game: under GCG-80.

Agent picks:

- `deduction_per_shield` defaults to 1, not official's 0 (which refuses), so a plain shield
  needs no field.
- The built-in `_Global_LifeAsShield` and the pack's `_Attached_LifeAsShield` kept their points
  in `SHIELD`; they count in `LIFE` since "Shield follow-ups (stage 3)".
- Official `effect_element_type` is not added: no script needs it.
- Thunderbeast's Targe's shield counted its `ROUND_COUNT`; it counts its own `LIFE` point since
  "Shield follow-ups (stage 3)", and spends none.
- Crystal Ward (136042) and Geo Elemental Equipment (136041) share the moved scripts but no
  scripted card creates them, so they have no pack test.

### Shield follow-ups (stage 3)

The follow-ups of "Official shields (stage 3)", each as official 3.4 or the 7.2 client's data does
it (agent where neither says):

- `Condition::DecreasedByThis`: this card's shield took some of the damage taken. `TakeDamage`
  carries the cards whose `AddShield` took some of the hit at step 6 (`Event.decreased_by`).
  Stonehide (126011) and Craggy Greatshield (136011) read it beside `CurDamageElement` Geo, so
  "When Geo DMG is decreased, consume 1 additional Usage" spends nothing on a Geo hit their shield
  left whole (already at 0, or Craggy's own minimum unmet).
- Shield points, for `Condition::Shielded` and `Target::ShieldCombatStatus`: an `AddShield` with no
  per-hit limit (`limit_one_times` 0) whose own `token` holds points, `LIFE` or `SHIELD` alike.
  One with a per-hit limit (Ice Lotus, Rain Sword, Stonehide, Thunderbeast's Targe) is a damage
  reduction, not a Shield: the 7.2 client draws the two with their own token icons
  (`GCG_TOKEN_ICON_NORMAL_SHIELD`, `GCG_TOKEN_ICON_BARRIER_SHIELD`) and Vortex Vanquisher's text
  names Shield (keyword 6) statuses only. `Duel::targets` and `Duel::living` take the catalog to
  read the scripts.
- The basic shield counts in `LIFE`: the built-in `_Global_LifeAsShield` and the pack's
  `_Attached_LifeAsShield` set `token: 8`. It changes what the client is sent (token 8, not 7),
  so it is built. To keep play as it was:
  - `CreateCard.shield` fills the created card's first `AddShield` token, `SHIELD` for a card
    with none.
  - A card preparing a skill stays in play when its `LIFE` reaches 0 (Heron Shield, Tidecaller:
    Surf Embrace), as one counting in `SHIELD` did, and leaves once the skill is used.
  - `BeingHitDamageReduceToHalf.keep_usage`: the halving takes no usage. Full Plate's sets it, so
    the halving lasts while the shield does.
  - Vortex Vanquisher adds its point to token 8 of the `ShieldCombatStatus`, since every shield
    combat status now counts in `LIFE`.
- Thunderbeast's Targe (114053): `_Global_InfinityShield_Once_Least3` counts token 8 and starts
  it at 1 (`points: 1`); its duration stays in `ROUND_COUNT`, and the shield spends nothing.
- Crystal Ward (136042) and Geo Elemental Equipment (136041): only Fatui Skirmisher - Geochanter
  Bracer's (3604) Elemental Burst, `Char_Skill_36043`, could create them, and the pack has no
  script for it, so nothing creates them and they have no pack test.

Client recovery: each 7.2 client `GCGCardExcelConfigData` row lists the tokens its card shows
with their starting values (the pack's `persistEffectConstraintSkillIdList` key). It gives
`GCG_TOKEN_LIFE` for every card holding `_Global_LifeAsShield` or `_Attached_LifeAsShield`
(Crystallize 1, Full Plate 2, Tidecaller: Surf Embrace 2, among them), and `ROUND_COUNT` 2 with
`LIFE` 1 for Thunderbeast's Targe. The engine does not load the list; the scripts carry the same
values.

`RULES_REVISION` is 22: a stored room replays differently once Stonehide and Craggy Greatshield
spend less, the basic shield counts in `LIFE` and Full Plate's halving keeps its usage.

Tests (written first, each seen failing): in `damage.rs`,
`a_take_damage_trigger_hears_whether_this_cards_shield_took_some_of_the_hit` and
`a_halving_keeping_its_usage_spends_none`; in `trigger.rs`,
`shielded_reads_shield_points_in_any_token_but_not_a_reduction_of_one_a_hit`; in `effect.rs`,
`shield_combat_status_names_the_first_combat_status_holding_shield_points_in_any_token` and
`create_card_shield_fills_the_token_its_shield_counts_in`; in `phase.rs`,
`a_preparing_card_outlasts_its_emptied_shield_counted_in_usages`; `builtin.rs`'s Crystallize test
reads `LIFE`; in `src/pack_cards.rs`,
`stonehide_spends_one_more_usage_only_on_a_geo_hit_it_decreased`,
`craggy_greatshield_spends_one_more_usage_only_on_a_geo_hit_it_decreased`,
`tidecaller_keeps_preparing_once_its_shield_counted_in_usages_is_spent`, Thunderbeast's Targe's
test reads its `LIFE` point, and the tests of cards holding a basic shield read `LIFE`. In-game:
under GCG-80.

Agent picks:

- "Decreased" counts shields only, not a `BeingHitDamageRevise` cut: every card reading it
  decreases a hit through its own `AddShield`.
- A Shield is told from a reduction by its per-hit limit, not by `GCG_TAG_SHEILD`: Stormwind
  Barrier (135021) grants Shield points and lacks the tag.
- Vortex Vanquisher names token 8 in its script instead of a new effect adding to a shield's own
  token: no shield combat status counts in `SHIELD`.

### Catalog

```rust
pub struct CardCatalog {
    characters: BTreeMap<CardId, CharacterDef>,
    cards: BTreeMap<CardId, CardDef>,
    skills: BTreeMap<SkillId, SkillDef>,       // cost, tags, energy recharge, script name
    scripts: BTreeMap<String, SkillScript>,
    declared: BTreeMap<String, DeclaredValues>,
    reactions: ReactionTable,
    rules: BTreeMap<RuleId, RuleConfig>,
    decks: BTreeMap<DeckId, DeckList>,         // GCGDeckExcelConfigData, for NPC seats
}

impl CardCatalog {
    pub fn load(tables: &GcgTables) -> Result<Self, Vec<CatalogError>>;
    /// True when every skill of the card resolves to a script or a synthesised generic skill.
    pub fn is_playable(&self, card: CardId) -> bool;
    pub fn unplayable(&self, deck: &DeckList) -> Vec<CardId>;
    /// Skills of the reactions `rule` enables that cannot run; `Duel::new` refuses any.
    pub fn unrunnable_reactions(&self, rule: &RuleConfig) -> Vec<SkillId>;
    /// Stable across processes and builds while the rules are unchanged; never `DefaultHasher`.
    pub fn fingerprint(&self) -> u64;
    #[cfg(any(test, feature = "test-catalog"))]
    pub fn for_tests() -> TestCatalog;          // builder with a handful of cards
}

pub struct RuleConfig {
    pub id: RuleId,
    pub draw_per_round: u32,                   // drawCardNum
    pub reactions: Vec<u32>,                   // elementReactionList
    pub round_limit: u32,                      // CONST_VALUE_GCG_ROUND_LIMIT
    pub init_timeout_ms: Option<u64>,          // initTimeOut, for 037's wait before start
    pub first_hand: u32,                       // firstDrawNum, else official 4
    pub second_hand: u32,                      // secondDrawNum, else official 4
    pub hand_limit: u32,                       // handCardLimit, else official 99
    pub timers: Option<PhaseTimers>,           // turnTime and the pools, None at all 0
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CatalogError {
    #[error("card {0:?} references missing skill {1:?}")]
    MissingSkill(CardId, SkillId),
    #[error("reaction {0} references missing skill {1:?}")]
    MissingReactionSkill(u32, SkillId),
    #[error("skill script {0} does not parse: {1}")]
    BadScript(String, String),
    #[error("skill script {0} creates unknown card {1:?}")]
    UnknownCreatedCard(String, CardId),
    #[error("skill script {0} reads declared value {1}, which its declared value set lacks")]
    UnknownDeclaredValue(String, i32),
    #[error("skill script {0} holds a DamageRevise outside a reaction skill's on_use")]
    MisplacedDamageRevise(String),
}
```

Stage 2 adds a variant for a script that does not parse, one for a script creating an unknown
card, one for a script reading a declared value its set lacks and one for a misplaced
`DamageRevise`, with the interpreter.

A missing script is not an error: the card is simply unplayable. `GcgTables` (in
`open-shen-resources`, `excel/gcg.rs`) holds `GcgCharRow`, `GcgCardRow`, `GcgSkillRow`,
`GcgDeckRow`, `GcgRuleRow`, `GcgReactionRow`, `GcgGameRow`, `GcgCostRow`, plus the tables 074
reads, and `scripts: BTreeMap<String, Box<[u8]>>` with the raw script files, parsed here so the
resources crate never depends on the engine (agent).

### Setup and the public API

```rust
pub struct DuelSetup {
    pub rule: RuleId,
    pub first: FirstHand,
    pub seats: [SeatSetup; 2],                 // index = Controller::index()
    pub timers: Option<PhaseTimers>,           // multi's operator override, default None
    pub mode: DuelMode,                        // the game row's mode cards and no reroll, 074
}
/// Cards both sides hold in their combat statuses and on every character from the start, and
/// the game row's `isIgnoreDicePhase`, after which a round goes from the roll to its actions.
pub struct DuelMode {
    pub combat_statuses: Vec<CardId>,
    pub character_statuses: Vec<CardId>,
    pub skip_reroll: bool,
    pub skip_redraw: bool,                     // the game row's `isIgnoreRedraw`
    pub keep_deck_order: bool,                 // the game row's `isIgnoreDeckShuffle`
}
pub enum FirstHand { Random, Fixed(Controller) }
pub struct SeatSetup {
    pub kind: SeatKind,
    pub deck: DeckList,
    pub card_faces: BTreeMap<CardId, u32>,
    pub card_back: u32,
    pub field_show: u32,
    pub hp_override: Vec<u32>,                 // per slot, 0 keeps the card's HP; host-filled
    pub fixed_rolls: Vec<FixedRoll>,           // this side's scripted dice by round
}
/// `Built`: a player-built deck, limits checked. `Fixed`: a `GCGDeckExcelConfigData` deck,
/// an NPC's or a game row's `cardGroupId` deck for a player, one to four characters only.
pub enum SeatKind { Built, Fixed }
pub struct DeckList { pub characters: Vec<CardId>, pub cards: Vec<CardId> }
/// Official `GCGOperationTimer` lengths, in ms: `turnTime` and the three bonus pools.
pub struct PhaseTimers { pub turn_ms: u64, pub start_bonus_ms: u64, pub roll_bonus_ms: u64,
                         pub round_bonus_ms: u64 }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SetupError {
    #[error("seat {0:?}: deck has {1} cards, needs {2}")] DeckSize(Controller, usize, usize),
    #[error("seat {0:?}: deck has {1} characters, needs {2}")]
    CharacterCount(Controller, usize, usize),
    #[error("seat {0:?}: {1:?} appears {2} times, limit {3}")]
    TooManyCopies(Controller, CardId, usize, usize),
    #[error("seat {0:?}: unknown card {1:?}")] UnknownCard(Controller, CardId),
    #[error("seat {0:?}: cards not playable yet: {1:?}")] Unplayable(Controller, Vec<CardId>),
    #[error("mode cards not playable yet: {0:?}")] UnplayableMode(Vec<CardId>),
    #[error("unknown rule {0:?}")] UnknownRule(RuleId),
    #[error("rule {0:?}: reaction skills not playable yet: {1:?}")]
    UnrunnableReactions(RuleId, Vec<SkillId>),
}

impl Duel {
    pub fn new(catalog: &CardCatalog, setup: DuelSetup, seed: u64) -> Result<Self, SetupError>;
    pub fn start(&mut self, catalog: &CardCatalog, now: DuelTime) -> Vec<Pack>;
    pub fn apply(&mut self, catalog: &CardCatalog, who: Controller, op: Operation,
        now: DuelTime) -> Result<Vec<Pack>, OpError>;
    /// Runs the default operation of each expired timer, as `apply` would, and returns each
    /// one with its packs in order so the host can log it for replay.
    pub fn tick(&mut self, catalog: &CardCatalog, now: DuelTime)
        -> Vec<(Controller, Operation, Vec<Pack>)>;
    /// Ends the duel from outside its rules (give-up, disconnect, init timeout); `GameOver` is
    /// the last message, nothing is logged for replay, and a finished duel stays as it is.
    pub fn end(&mut self, winner: Option<Controller>, reason: EndReason) -> Vec<Pack>;
    /// What official `defaultOperation` plays for `who` in the current wait; 037's AI stand-in.
    pub fn default_operation(&self, who: Controller) -> Operation;
    pub fn awaiting(&self) -> &Awaiting;
    pub fn outcome(&self) -> Option<&Outcome>;
    pub fn view(&self, viewer: Controller) -> DuelView;
    /// The same pack as `viewer` may see it.
    pub fn render(&self, pack: &Pack, viewer: Controller) -> Pack;
}

pub struct Outcome {
    pub winner: Option<Controller>,
    pub reason: EndReason,
    pub rounds: u32,
    pub stats: [DuelStats; 2],                 // per Controller::index()
}

/// Counters a settle needs to judge challenges; names follow GCGStatisticSpecifyItemType.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuelStats {
    pub defeated_characters: u32,              // own characters defeated
    pub alive_hp_sum: u32,
    pub damage_taken: u32,
    pub healing_received: u32,
    pub shield_absorbed: u32,
    pub reactions: u32,
    pub max_single_hit: u32,
    pub cards_played: u32,
    pub summons_created: u32,
    pub bursts_used: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason { Defeated, Surrender, Disconnected, RoundLimit, NoPlayer, GiveUp,
                     InitTimeout, Effect, ExpireTimeout }    // GCGEndReason without DEFAULT, GM
```

The deck limits are `CONST_VALUE_GCG_DECK_LIMIT_SIZE` (30), `CONST_VALUE_GCG_CHAR_LIMIT_SIZE` (3)
and `CONST_VALUE_GCG_CARD_LIMIT` (2), read by the catalog, for `SeatKind::Built` seats. A
`Fixed` seat skips them (agent): 7.2's NPC decks break them, as do seven fixed player decks
(game 5's has one character, the four games from 30101 to 30105 two, and those four, 26 and
61231 hold 0 to 14 cards), and official multiserver checks only `character_zone` 1 to 4 and
`card_group` 0 to 100 at that point.

A `DuelMode` card is placed in each side's combat statuses before the first draw, the deck
shuffle's guids first, then each character status on every character of both sides, side A's
first; one the catalog cannot run refuses the setup (`UnplayableMode`). It is stored with the
setup (`DuelSetupBin` 5 to 7) so a replay places it again. A defeat strips a character status
with the other attachments, and a `Revive` places a fresh one (`NewCard`, `ModifyAdd`; agent,
074 "Heated Battle Mode"). The built-in `Effect_Fix_Paimon_8` (eight `FixRerollDice` Omni) is
Omnipotent Guide's skill 77, read from card 510101's text (074 "Heated Battle Mode");
Practice's `Card_Rule_5102011` and `Card_Rule_5102021` and Reinforcements' `Card_Rule_5103011`
and `Card_Rule_5103012` are built-ins read from cards 510201, 510202 and 510301's text with the
existing cost, quick switch and `ActAgain` vocabulary; the official scripts are server data
(`079#gcg-heated-battle-mode-rules`). Sprinting Stratagems' 510401 runs four built-ins read from
its text the same way: `Effect_Fix_Paimon_4` (four `FixRerollDice` Omni), `Effect_Fix_Random_4`
(four `FixRerollDice` `DifferentBasic`, the roll drawing that many distinct elements from the
seven, agent), Reinforcements' `Card_Rule_5103011` and `Card_Rule_5104011` (a
`PlayCardCostRevise` of 2 with `per_round` 1, as `5102011`). A play cost's event carries the
character a card is equipped to, so a `PlayCardCostRevise` can ask `EventAboutHolder`; the hand's
cost preview uses the active character. A mode card's `FixRerollDice` faces come before every other
card's, so the Guide's eight Omni replace the roll whatever the active character wears. With
`skip_reroll` the change to `Dice` allows no seat and the roll goes straight to `PreMain`.

### Output

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack { pub action: ActionKind, pub controller: Option<Controller>, pub msgs: Vec<Msg> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind { SpecialPhase, NextPhase, Draw, Redraw, SelectOnStage, Roll, Reroll,
                      Attack, PlayCard, Pass, Reboot, GameOver, Trigger, PhaseExit,
                      NotifyCost, AfterOperation, UseSkill, SendMessage }   // GCGActionType

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {                                  // GCGMessage oneof, same names
    PhaseChange { before: Phase, after: Phase, allowed: Vec<Controller> },
    AddCards { controller: Controller, zone: Zone, cards: Vec<CardGuid>, reason: Reason, pos: u32 },
    RemoveCards { controller: Controller, zone: Zone, cards: Vec<CardGuid>, reason: Reason },
    MoveCard { controller: Controller, from: Zone, to: Zone, cards: Vec<CardGuid>,
               failed: Vec<CardGuid>, reason: Reason },
    NewCard { card: CardSnapshot },
    CardUpdate { card: CardSnapshot },
    CardHenshin { card: CardSnapshot, skills: Vec<SkillId> },
    SelectOnStage { controller: Controller, card: CardGuid, reason: Reason },
    SelectOnStageByEffect { controller: Controller, card: CardGuid, skill: SkillId },
    DiceRoll { controller: Controller, faces: Vec<DieFace>, count: u32 },
    DiceReroll { controller: Controller, selected: Vec<u32>, faces: Vec<(u32, DieFace)> },
    CostDice { controller: Controller, selected: Vec<u32>, reason: Reason },
    AddDice { controller: Controller, before: Vec<DieFace>, after: Vec<DieFace>, reason: Reason },
    DiceCount { controller: Controller, before: usize, after: usize, reason: Reason },
    TokenChange { card: CardGuid, token: TokenKey, before: i32, after: i32, reason: Reason },
    UseSkill { card: CardGuid, skill: SkillId },
    UseSkillEnd { card: CardGuid, skill: SkillId },
    SkillResult { seq: u32, from_seq: u32, source: CardGuid, target: CardGuid, skill: SkillId,
                  element: DamageElement, damage: u32, hp_before: u32, hp_after: u32 },
    ReactionBegin { card: CardGuid, skill: SkillId }, ReactionEnd { skill: SkillId },
    ModifyAdd { controller: Controller, owner: CardGuid, cards: Vec<CardGuid>, reason: Reason },
    ModifyRemove { controller: Controller, owner: CardGuid, cards: Vec<CardGuid>, reason: Reason },
    Pass { controller: Controller },
    UpdateController { allowed: Vec<Controller> },
    DuelDataChange { round: u32 },
    ClientPerform { kind: PerformKind, params: Vec<u32> },
    CharDie { controller: Controller, card: CardGuid },
    OpTimer { controller: Controller, phase: Phase, begin: DuelTime, deadline: DuelTime },
    GameOver { winner: Option<Controller>, reason: EndReason },
    CostRevise { controller: Controller, revise: Option<CostRevise> },
}
```

`Reason` mirrors `GCGReason`. Stage 1 emits every variant above; `PVEIntention*`,
`SkillLimitsChange` and `WaitingListChange` come with stage 5.

A pack is one official action (`onActionBegin` to `onActionEnd`): an effect's draws go into the
pack of the action running it with reason `EFFECT`, as `GCGExecEffectDraw` calls
`GCGUtils::moveCard` and starts no action, so a skill that draws keeps its draws and its
`UseSkillEnd` in its `ATTACK` pack; the 7.2 client froze the table when they came in a `DRAW` pack
of their own (L15-3). Only `GCGActionDraw`, the opening and End Phase draws, opens a `DRAW` pack.
The redraw's draw keeps the `DRAW` pack it had, seen working in-game, where official 3.4 sends it
in the `REDRAW` pack. The End Phase turns the round (`DuelDataChange`, round counts dropping) in a
`PHASE_EXIT` pack after both draws, as official `GCGActionPhaseExit` runs `onRoundChange`; it used
to ride in the second `DRAW` pack (L15-6).

Message fields follow each official `toClient`. A switch an effect makes (`ChangeOnstage`, so
Overloaded too) is `SelectOnStageByEffect` naming the skill running the effect, as official
`setOnStageBySkill`; a player's, the opening's and a defeat's choice stay `SelectOnStage`.
`CharDie` names the defeated character's controller (official 3.4 builds no `CharDie` at all; the
engine keeps sending it). Known differences, kept by the human (11-26-2026): the on-stage reasons
(`InitOnStage`, `DieOnStage`, `SelectOnStage`, ticked in-game) where official `setOnStage` passes
`DEFAULT` or `QUICKLY_ONSTAGE`; `SkillResult` sends `before_hp`, which official leaves unset and
the 7.2 codec drops; `GCGCard.skill_limits_list` and `SkillLimitsChange` wait on stage 5 and on
the 7.2 `GCGLimitsInfo` fields, which no server-only data has mapped.

`CostRevise` is official `notifyCost`: each time a Main turn waits (`hand_turn`, after a fast
action too) a `NotifyCost` pack carries one per side, `can_attack` (`GCGUtils::isCanAttack`), the
revised cost of each skill of the active character (and of an attached Technique) and of the
switch to each living standby character, as `GCGField::getCostRevise`; `render` empties the
opponent's, as official `toClient` fills it only for its own controller. Statically, the 7.2
client files these costs by kind (use skill, use card, switch) and looks a skill or switch up
there; with none sent, every skill showed "This character cannot use this Skill now" and the
switch button stayed dim. 7.2 dropped the cost maps official 3.4 filled; wire sends the pair lists,
leaving out zero counts except a switch's unaligned count. It also lists each hand card's revised
cost by guid, the playable card ids (official `can_use_hand_card_id_vec`, lenient: any card the
catalog can play), the usable skill ids (the checks `attack` makes, short of the dice) and the
face each hand card tunes to. 7.2 refuses a skill or card missing from those id lists as
"Prerequisite(s) not met" and shows a no-entry tuning target for a card with no face; official 3.4
had neither the skill list nor the faces. Multi follows the pack with
`GCGSkillPreviewNotify` to the side whose turn opened, filled from `Duel::skill_preview` (Skill
preview, below), as official `notifySkillPreview` does after `notifyCost`. `GCGDuel` carries the
viewer's `CostRevise` too.

Redaction in `render` (agent, checked in-game): a card in the opponent's hand or deck appears in
`NewCard`, `CardUpdate` and `AddCards` with id 0 and `is_show` false; the opponent's rolled and
rerolled faces are replaced by their count, and their reroll indices are emptied, as official
`toClient` fills them only for their own controller. Their `AddDice` becomes a `DiceCount`,
which wire sends as an `AddDice` with both maps empty and the real `change_count`, as official
`GCGMsgAddDice::toClient` does: the 7.2 client sets the faces of its own side's dice from
`dice_map` and moves the other side's dice count by `change_count` alone. Everything on the
table is public. A played card opens its placement with a `CardUpdate` from the hand marked
`revealed` (official `SHOW_STATE_SHOW_BOTH` in `GCGActionPlayCard`), which `render` never hides,
so the opponent learns its id before the `RemoveCards` or `MoveCard` takes it from the hand.
A `Discover` offer's cards, created outside every zone (`Zone::Removed`), show only to their
owner in the same way, so the opponent learns neither the offer nor the pick (official 3.4 has no
`Discover`; its `getCardShowStateByZoneType` hides a card outside the hand and table zones, and a
new card starts `SHOW_STATE_HIDDEN`). Whether the 7.2 client draws the opponent's offer at all is
not recovered. `TokenChange` goes to both sides unredacted, hand cards included, as official
`GCGMsgTokenChange::toClient` fills it the same for every viewer.

`DuelView` carries what `GCGDuel` needs: visible cards, both fields with zones, the viewer's dice
and the opponent's dice count, phase, round, current controller, timers, the controller ids.
Visible cards are every card outside the decks and `Zone::Removed`, plus the pending `Discover`
offer (redacted as above), so a picker back mid-`Discover` gets the offered cards the history's
`PhaseChange` names; official `fillDuelInfo` sends every card through `toClient`.

### AI (stage 4)

Data-driven, as the official `card_ai`: a behaviour tree runtime runs a tree chosen per NPC deck,
and the tree's action nodes feed a plan manager that prices and orders candidate plans.

```rust
// ai/mod.rs
/// Picks `who`'s operation while the duel waits for it; never one `apply` would refuse then.
pub fn decide(duel: &Duel, catalog: &CardCatalog, tree: &AiTree, who: Controller) -> Operation;
/// The tree's own choice, before `decide` tries it on a copy; `None` when no node picks one.
pub fn tree_choice(duel: &Duel, catalog: &CardCatalog, tree: &AiTree, who: Controller)
    -> Option<Operation>;

// ai/tree.rs
pub struct AiTree { root: AiNode, protected: BTreeMap<CardId, u32> }
impl AiTree {
    /// The built-in `ai/default.json`, authored over the official node set.
    pub fn built_in() -> &'static AiTree;
}
pub struct AiTrees { decks: BTreeMap<DeckId, AiTree>, default: AiTree }
impl AiTrees {
    /// See "Official trees and AI rows": one error per tree file that is missing or unreadable.
    pub fn load(tables: &GcgTables, catalog: &CardCatalog) -> (Self, Vec<AiError>);
    pub fn for_deck(&self, deck: DeckId) -> &AiTree;   // `default` for a deck with no row
}
pub enum AiNode {
    Sequence(Vec<AiNode>), Selector(Vec<AiNode>), Switch { on: String, arms: Vec<(i32, AiNode)> },
    ForceSuccess(Box<AiNode>), Subtree(String), PhaseCheck(Vec<PhaseKind>),
    Assign { key: String, value: i32 }, Action(AiAction),
}
pub enum PhaseKind { Reroll, Action, ChangeOnstage, Draw }   // BlackboardInnerPhaseType 1 to 4

// ai/nodes.rs
pub enum AiAction {
    Redraw, RerollDice, SelectOnstage, ReserveDiceByRole, SortAndExecPlan, DoPass,
    GenCandidateOnstageCharacter(CandidateParams), GenCharacterAttackPlan(SkillPlanParams),
    GenPlayCardPlan(CardPlanParams), GenChangeCharacter(ChangeParams),
    GenChangeToCanAttackCharacter(SkillPlanParams), GenRebootPlan(RebootParams),
    ReserveDiceByHand(HandDiceParams), ReserveHandCardByTag(HandCardParams),
}

// ai/plans.rs
pub(crate) enum Plan { Attack { .. }, PlayCard { .. }, Switch { .. }, Tune { .. } }
```

- Runtime (`tree.rs`), as `card_ai/behavior_tree.cpp` and the `controls`, `decorators` and
  `conditions` nodes: sequence and selector, `Switch` running the arm whose value the blackboard
  holds under `on`, force success, the phase check and integer assignment. One tick per decision
  over a fresh blackboard, as official `tickRoot` clears it after every tick. `Subtree` includes
  are inlined at load; a tree nested past official `MAX_INCLUDE_RECURSIVE_DEPTH` (node level 99)
  fails to load, which also catches an include cycle.
- Nodes (`nodes.rs`), one per official `card_ai/actions/action_*` class, each reading the fields
  its official `tick` reads from `BTAction*Config`. The reserve nodes fill pools only `Redraw`
  (cards) and `RerollDice` (dice) read; an empty card pool redraws the whole hand, an empty dice
  pool rerolls every die, as official.
- Plan manager (`plans.rs`), as `ActionPlanMgr`: generators price each plan with
  `calculatePriority` (and `calculatePayPriority` for cards) and pay it with `payPlan`: element
  costs from own-element dice then Omni, `SAME` and `VOID` from `tryPayDiceWithFilter` (elements no
  living character uses first), dice indices by `calSelectDiceSet`. A plan whose dice cannot be
  paid is never generated. `SortAndExecPlan` orders by priority, then generation order, and
  executes only the first plan; no plan plays the default operation.
- The first operation a node chooses is the decision. If none is chosen, or `apply` on a copy of
  the duel refuses it, `decide` returns `Duel::default_operation`, as official `doDefaultOp` when
  a tree or a plan fails; a refused choice is logged at `warn!` behind the power-of-two gate. The
  property tests play duels out and assert the tree's own choice, before that fallback, is never
  refused, once with a free switch in play for both sides.
- A switch-to-attack plan skips a skill whose energy its character lacks, and a free switch sends
  no dice, as official `genChangeToCanAttackCharacterPlan` (`choose_dice_map_` left empty).
  Tuning takes any die, Omni and the active element's included: official `GCGPhaseMain::reboot`
  and `GCGActionReboot::exec` check only the index, so the engine no longer refuses those dice.
- Tree loading refuses a tree that inlines to more than 65 536 nodes (agent): includes are copied,
  so a diamond of includes inside the depth limit would grow exponentially. `AiError` keeps the
  `serde_json` error as its source.
- Trees are pack data: the official XML files and `DeckAi` rows (see "Official trees and AI rows"
  below). A deck with no row uses the built-in `ai/default.json`, authored over the official
  node set.

Unit tests cover the runtime, every pricing and payment rule and the never-illegal property;
the tree's play against a real client is an in-game check (037's NPC duel).

Stage 4 agent picks:

- `decide` takes no `DuelRng`: no official node draws a random number (think time is the host's).
- Ties in official `std::sort` (plans, candidates, dice and hand cards) keep generation order.
- Superseded by "Official trees and AI rows": `PROTECTED_PRIOR` and the card-row fields
  `block_ai_card_id`, `pay_card_ai_min_dice_num`, `pay_card_ai_max_dice_num` and
  `revise_priority` read as 0 until the pack carried them. The skill AI columns of 3.4's
  `GCGSkillData` (`block_ai_card_id`, `block_ai_card_list`, `block_ai_card_sum_num`,
  `block_ai_summon_num`, `is_not_add_ai_direct_use_skill_num`, read by official
  `checkAICanUseSkill` and `getAIDirectUseSkillTotalNum`) are not in the pack
  (`079#gcg-ai-trees-and-timing`): no skill is held back, and every skill counts toward the
  per-round skill limit.
- `RoundVars.skills` counts skills used this round, for the official
  `getAIDirectUseSkillTotalNum` limit.
- Superseded by "Target choice" below: `GenPlayCardPlan` planned no card that needs a target.

### Official trees and AI rows (GCG-67)

The live pack carries official 3.4's AI config: `Server/Gcg/Ai/*.xml` (the `card_ai` tree
files `ai_easy_1` to `ai_easy_3`, `ai_easy_noob`, `ai_hard`, `ai_hard_nocard`, `default_ai`),
`Server/Gcg/DeckAi.json` (per deck `behaviorTree` and `protectPriority`, 284 rows),
`Server/Gcg/CardAi.json` (per card `aiPriorityFix`, `minDice`, `maxDice`, `blockingCardIds`,
`targetExcludeTags`, 145 rows) and `Server/Gcg/RuleAi.json` (per rule think time ranges).

```rust
// resources (017): optional tables and the raw tree files
pub struct GcgDeckAiRow { pub deck_id: u32, pub behavior_tree: String, pub protect_priority: Vec<u32> }
pub struct GcgCardAiRow { pub card_id: u32, pub ai_priority_fix: i32, pub min_dice: u32,
    pub max_dice: u32, pub blocking_card_ids: Vec<u32>, pub target_exclude_tags: Vec<u32> }
pub struct GcgRuleAiRow { pub rule_id: u32, pub reroll_think_secs: [u32; 2],
    pub onstage_think_secs: [u32; 2], pub swap_think_secs: [u32; 2],
    pub first_action_think_secs: [u32; 2], pub later_action_think_secs: [u32; 2] }
// GcgTables: deck_ais, card_ais, rule_ais, ai_trees (raw `Server/Gcg/Ai/*.xml` by stem)

// ai/xml.rs
pub(super) fn parse(tree: &str, bytes: &[u8]) -> Result<AiNode, AiError>;
// ai/tree.rs
pub struct AiTree { root: AiNode, protected: BTreeMap<CardId, u32> }
impl AiTrees {
    pub fn load(tables: &GcgTables, catalog: &CardCatalog) -> (Self, Vec<AiError>);
}
// catalog.rs
pub struct CardAi { pub priority_fix: i32, pub min_dice: usize, pub max_dice: usize,
    pub blocking: Vec<CardId>, pub target_exclude: Vec<u32> }
impl CardCatalog { pub fn card_ai(&self, id: CardId) -> Option<&CardAi>; }
// state.rs, RoundVars
pub played: BTreeMap<CardId, u32>,   // official `round_play_card_count_map_`
```

- Reader (agent pick: the engine reads the XML, since every node the files use maps onto an
  existing node type; whether the pack tool should convert it to the JSON node schema instead is
  open question 6).
  `<root entry_id>` holds `<BehaviorTree ID>` elements, and the entry tree's one child is the
  root. `Selector`, `Sequence`, `Condition name=` (the four phase checks) and `Action name=` (the
  14 official action classes, `DoPassNode` included) with `param1` to `param6`; a missing param
  reads as empty, as official `parseNode`. Param kinds follow each official
  `BTAction*Config::parseFrom`: an empty number reads 0 (`strToNum` with `allow_empty`), lists
  split on `;` and revise pairs on `:`, and a tag, skill tag, sort or revise name the official
  enum lacks fails the load. `Switch`, `Subtree`, `ForceSuccess` and `AssignInt32` elements are
  not read: no official file uses them and their XML attributes are not known; a file holding one
  fails to load, as does one nested past official `MAX_INCLUDE_RECURSIVE_DEPTH` (99 elements).
- Deck lookup: official `GCGAIController::init` takes the deck row's `behavior_tree_file_name`.
  Each `DeckAi` row loads its named file. A file that is missing or does not read is one error
  and leaves only the decks naming it on the default, as official fails only that AI's init;
  multi logs each error at `error!`. A malformed `DeckAi`, `CardAi` or `RuleAi` file, an unknown
  key included, still fails the whole `Gcg` area, as every overlay does. A deck without a row
  keeps the built-in `default` (agent pick: official refuses the AI's init there, and
  `default_ai.xml` passes in every phase, so it would leave post-3.4 decks idle). No row names
  `default_ai`. The pack's `default.json` and `AiDecks.json` are no longer read.
- Protected priority: official `rewriteDeckConfig` pairs `protectPriority[i]` with the deck's
  `characterList[i]` by card id, as far as both lists go; `getDeckCardProtectedPriority` reads 0
  for any other card. `GenCandidateOnstageCharacter`'s `PROTECTED_PRIOR` revise multiplies it,
  so the most protected character goes on stage first; `GenChangeCharacterPlan`'s
  `PROTECTED_PRIOR` sort orders ascending, so a plain switch goes to the least protected one.
- Card plans (`createPlayCardPlan`): `param2` is `max_times_per_round`: a card is skipped when any
  of its tags already counts that many plays this round (`getRoundPlayCardTimesWithCardTag`:
  plays this round by card id, summed over the ids carrying the tag); 0 is no limit. A card is
  skipped while its owner has a card in play whose id `blockingCardIds` lists (official
  `checkPlayCardIntentionNeedBlock` on 3.4's single `block_ai_card_id`), or while the dice count
  is below `minDice` or above `maxDice` (0 is no bound). `aiPriorityFix` adds to the priority.
- Target choice (official `getPlayCardTarget`, `getPlayCardCharacterTarget`, `checkMeetFilter`,
  `checkTargetCharacterModifyValid`, `CharacterCardInfoComparer`): each `chooseTargetList` entry
  of the card names a `GCGChooseExcelConfigData` row (client data, loaded into
  `GcgTables::chooses`; a pack without it plans no targeted card). Per row, in list order: the
  camp's living characters not yet chosen, in zone order, whose card carries every `tagList` tag
  and meets every `condList` condition (official `isTargetCardCondValid`; the NPC passes no
  earlier targets, so `SAME_WEAPON_TYPE_WITH` never holds, and an unknown type fails), and which
  hold no attached card with one of the card's `targetExcludeTags`. The `sortList` orders them,
  the first condition that tells two apart deciding: `CHARACTER_ORDER` by official `stage_order`
  (it counts down in zone order, so `larger` puts the first character first), `HP` by HP,
  `HAS_TAG` characters without the tag first; `larger` reverses each. The first is the target; a
  row that finds none, an unknown camp or a row the table lacks makes no plan. A card with
  targets is planned like any other (`may_play` reads the targets); its energy cost is checked
  against the first target's energy, and a card that costs energy with no target is skipped, as
  official.
- Summon targets (official `getPlayCardSummonTarget`, `SummonCardInfoComparer`): a row of card
  type summon takes the camp's summons not yet chosen, in zone order, whose card carries every
  `tagList` tag and meets every `condList` condition (no `targetExcludeTags` check, as official),
  and whose card row exists. `CREATE_ORDER` reads the same countdown as `CHARACTER_ORDER`, so
  plain picks the newest summon and `larger` the oldest; `TOKEN_TO_SHOW` reads the token its
  card row's `tokenToShow` names (official `GCGCardExcelConfig::token_to_show`, 0 when unset),
  plain the fewest and `larger` the most; `HAS_TAG` reads the summon card's tags; any other sort kind is
  skipped, as official. A row that finds none makes no plan. The 7.2 rows choosing a summon:
  Quick Knit (332012, row 501: own summons, fewest shown, then oldest), Send Off (332013, row
  503: opposing summons, most shown, then newest) and 332054 (row 507: own summons, most shown,
  then newest). Official 3.4 supports no other card type (a support target fails there too).
- `tokenToShow` is a column of the 7.2 client's `GCGCardExcelConfigData` (a `GCG_TOKEN_*` name),
  read into `GcgCardRow` and kept as `CardDef::token_to_show`; the summons name `LIFE`, `SHIELD`
  or `COUNTER`, and only those map (`TokenKey::shown_named`). A summon without one reads 0, as
  official does for an unset column, so the `TOKEN_TO_SHOW` sort ties and the next sort decides.
  Official also skips a summon that is not activated; the engine keeps no activation flag.
- A switch's dice are priced for its own target (official `getReviseOnStageChangeCostPreview`
  with the target card), for plain and switch-to-attack plans alike; a cost revision whose
  condition reads the switched-to character was priced wrong before, and the pack test caught
  the refused switch.
- Think time (multi, 037): official `GCGAIController::getThinkTime`, a uniform whole-second
  draw from the rule's `[min, max]`, inclusive, once per wait: redraw `swapThinkSecs`, reroll
  `rerollThinkSecs`, an opening or replacement character `onstageThinkSecs`, the first Action
  wait of each round `firstActionThinkSecs`, later ones `laterActionThinkSecs`. A wait no tree
  phase covers acts at once, as official `doDefaultOp`, under either arm. A rule without a
  `RuleAi` row keeps `gcg.ai_think_ms` (agent pick). The think time is only the AI's delay; the
  player's operation timer is untouched, so rule 2 NPC duels stay untimed.
- A PvE intention seat (official `GCGMonsterController::onTick`) waits the rule's flat
  `monster_think_time_ms` for every wait; `RuleAi.json` carries it as the optional
  `monsterThinkMs` (0 or missing is unset), which the live pack lacks
  (`079#gcg-ai-trees-and-timing`), so until then a monster seat thinks by the AI ranges.
- Skill AI columns (official 3.4 `GCGSkillExcelConfig`, read by `GCGSkill::setConfig`) come
  from the optional `Server/Gcg/SkillAi.json`: `GcgSkillAiRow { skill_id, blocking_card_ids,
  blocking_card_count, blocking_summon_count, not_in_skill_limit }`, kept as the catalog's
  `SkillAi` (`CardCatalog::skill_ai`; only the blocking cards and count enter `fingerprint`). The
  attack and switch-to-attack plans skip a skill official `checkAICanUseSkill` refuses (its side
  holds `blocking_summon_count` activated summons or more; 0 is no limit) or official
  `checkSkillIntentionNeedBlock` blocks (its side's own cards on the table with an id in
  `blocking_card_ids` number `blocking_card_count` or more; an empty list blocks nothing). A
  used skill counts toward the trees' per-round skill limit (`round_vars.skills`, official
  `addAIDirectUseSkillTotalNum`) only when its row does not set `not_in_skill_limit` and it is a
  character's own skill, not a Technique. 3.4's single `block_ai_card_id` is not read, as
  `setConfig` keeps only the list. The pack needs the file (rows from 3.4's table, 4.0's for
  skills 3.4 lacks); a skill newer than 4.0 has no row and is never held back.
- Not built (judged against official): an AI wait the engine's timer answered for the AI keeps
  the drawn due for the next wait, as official clears `ai_finish_think_time_ms_` only when the AI
  acts; no timed rule seats an AI today. `last_main_phase_round_num_` is not in the snapshot, so a
  duel restored mid-round draws its next Action think from the first-action range once.

Tests: the XML reader on `ai_hard`'s shape, refused elements, action names, tags, revise pairs
and the depth limit; the deck lookup, the default, the protected pairing and the per-file
failure; the onstage choice and the plain switch by protected priority; the card plan's tag
limit, blocking card, dice bounds and priority fix; target choice (tag filter, conditions,
exclude tags, `HP` sort, a talent's energy on its target, a summon choice), an `ai_easy_1`
action branch equipping a weapon before attacking, a switch priced for its target; multi's
think range per wait, the first action across rounds, the monster's flat time, the room playing
its deck's tree and `room_times` picking the `RuleAi` row. The pack test (`OPEN_SHEN_TEST_PACK`)
plays each scripted deck's official tree alone for four rounds over three seeds and fails on any
tree choice `apply` refuses, and checks that each scripted `ai_easy_1` deck holding equipment
plays some. In-game (CATALOGUE GCG-67): a deck with a `DeckAi` row plays by its tree and equips,
and the NPC waits within its rule's think time.

### Skill preview (stage 5)

Official `GCGPhaseMain::onBeforeOperation` runs `notifyCost`, then `notifySkillPreview`, whose
action runs `GCGSkillLogic::doSkillPreview`: in `Main`, for each allowed controller that is a
player, `doSpecificControllerSkillPreview`. That sends nothing when the active character fails
`isCanAttack`; with the preview switch off (the `FeatureSwitchMgr` GCG preview switch or the
game mode's `is_preview_open_`, on by default) it sends the side and its active only. Otherwise,
each under a `GCGSkillPrevewGuard` that snapshots the game mode and restores it after:

- every skill of the active character that `isActivelyUse` (an `ON_USE` trigger, an active
  effect, not hidden): `GCGActionPreviewAttack` takes the skill's energy cost (at most what the
  character has), uses it and adds its energy recharge, with no dice paid and no check of dice,
  energy or `play_when`; then the `ACTION_POST` trigger and `execPreviewActions`, which runs
  only effect, trigger and use-skill actions and stops at one that asks a player;
- every other living character: `setOnStage` then the `ACTION_CHANGE_CHARACTER_POST` trigger,
  with `is_quick` from `canChangeCharacterBeQuickAction`;
- every hand card whose `GCGCardExcelConfig.is_need_preview` is set, against each own character
  its choose rules accept.

While the snapshot is open, the effects record into `GCGSkillPreviewContext`, and
`GCGSkillPreviewInfo::toClient` fills one `GCGSkillPreviewInfo` per option:

- `hp_info_map`, per character: each hit's final damage (`doDamage`, after shields) subtracts,
  each heal's HP (`onAfterBeingHeal`) adds; `change_type` is damage when hit and the sum is 0 or
  less, heal otherwise; `hp_change_value` is the sum's size; `is_revive` is never set.
- `reaction_info_map`, per character an element reached: each reaction as a pair of the applied
  element it consumed and the incoming element (`source_element`, `target_element`), then
  `source_list` the elements still applied that were before, `fresh_list` the new ones. An
  element applied again, or Anemo and Geo with nothing to react with, records nothing.
- `card_token_change_map`, per card: each token's first before and last after, never `HP` or an
  `ATTACH_*` token, and never for a card the option added or removed.
- `add_card_list` and `rm_card_list`: cards entering or leaving a zone (controller, zone, id,
  guid, owner card).
- `change_onstage_character_list`: active characters an effect switched (`changeOnStageCharater`),
  as the one before and the one after; the previewed switch itself is not listed.

The engine has no snapshot to restore, so a preview runs each option on a clone of the duel and
reads what it emitted; the live duel is borrowed immutably, and the clone, with its dice, deck,
generator, history and counters, is dropped. No AI decides inside it.

```rust
// preview.rs
pub struct SkillPreview {
    pub controller: Controller,
    pub active: CardGuid,
    pub skills: Vec<(SkillId, PreviewResult)>,
    pub switches: Vec<SwitchPreview>,
    pub cards: Vec<CardPreview>,
}
pub struct SwitchPreview { pub to: CardGuid, pub quick: bool, pub result: PreviewResult }
pub struct CardPreview { pub card: CardGuid, pub target: CardGuid, pub result: PreviewResult }
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewResult {
    pub hp: BTreeMap<CardGuid, HpChange>,
    pub reactions: BTreeMap<CardGuid, ReactionPreview>,
    pub tokens: BTreeMap<CardGuid, Vec<TokenPreview>>,
    pub added: Vec<PreviewCard>,
    pub removed: Vec<PreviewCard>,
    pub switched: Vec<(CardGuid, CardGuid)>,       // (before, after)
}
pub struct HpChange { pub sum: i32, pub damaged: bool, pub healed: bool }
pub enum HpChangeKind { Damage, Heal }            // HpChange::kind, HpChange::value
pub struct ReactionPreview { pub reactions: Vec<(TokenKey, TokenKey)>, pub kept: Vec<TokenKey>,
                             pub fresh: Vec<TokenKey> }
pub struct TokenPreview { pub token: TokenKey, pub before: i32, pub after: i32 }
pub struct PreviewCard { pub controller: Controller, pub zone: Zone, pub id: CardId,
                         pub guid: CardGuid, pub owner: Option<CardGuid> }

impl Duel {
    /// `None` unless `who` acts in `Main` with an active character that can attack.
    pub fn skill_preview(&self, catalog: &CardCatalog, who: Controller) -> Option<SkillPreview>;
}
```

- A skill option opens an `Attack` pack on the clone, takes the energy as official, and resolves
  the skill as `SkillUse::Active` (its `BeforeSkill` and `AfterSkill` triggers, its end and
  energy recharge). The turn neither ends nor passes, so no phase or turn-start trigger runs.
- A switch option sets the active slot and fires `AfterSwitch` (the engine's
  `ACTION_CHANGE_CHARACTER_POST`), with no dice and no `SelectOnStage` message; `quick` is
  `switch_cost`'s. Only the `SelectOnStageByEffect` messages an effect emitted fill `switched`.
- Damage comes from `SkillResult` (its final damage), heals from `TokenChange` `HP` with reason
  `EffectHeal`. Reactions need the element each one consumed, which no message names, so the
  clone carries a recorder that `react` appends to (target, applied before, incoming, the
  element it reacted with, applied after); the live duel's recorder is always empty.
- `added` and `removed` come from `AddCards`, `RemoveCards`, `ModifyAdd` and `ModifyRemove`,
  leaving out the hand and the deck (agent): the clone draws from the real deck order, and a
  preview must not show the acting side the card it would draw. `MoveCard` is left out for the
  same reason.
- Hand card previews (official `doSpecificControllerSkillPreview`'s hand loop): the flag comes
  from the optional `Server/Gcg/CardPreview.json` (`GcgCardPreviewRow { card_id }`, one row per
  card official 3.4's `is_need_preview` sets, 4.0's for cards 3.4 lacks; `CardCatalog::
  needs_preview`, left out of `fingerprint`). Each flagged hand card, in hand order, is tried on
  each own character in zone order, defeated ones included: a card with no `chooseTargetList`
  plays with no target, yet official still lists it once per character, naming that character;
  one with a list plays on `[character]` when official `isTargetValid` takes it (as many targets
  as configs, the config's card type when set, any one of its tags, its camp, every condition;
  `ai::choose_accepts`). The option runs on a clone as official `GCGActionPlayCard` with no dice
  and no energy: the engine's own play checks (`placement`, `may_play`), the card into play, its
  entry skills and `EnterPlay` triggers, no turn end. No `AfterPlayCard`: official raises
  `GCG_TRIGGER_ACTION_PAY_CARD_POST` only from `GCGPhaseMain::handleOperation`. A play the engine
  refuses lists nothing (agent pick; official `GCGActionPlayCard::exec` checks none of these and
  always lists). The copy raises the per-duel played count after the play resolves, as
  official `recordPlayCard` does inside `exec` and as a real play does.
  `SkillPreview::cards` holds `CardPreview { card, target, result }`, which multi sends as
  `play_card_list`.
- The pack needs `Server/Gcg/CardPreview.json`: official 3.4 flags exactly its talent cards
  (`GCG_TAG_TALENT`, the event 114031 included), and 4.0 its new ones. A card newer than 4.0 has
  no official row, so the file flags every talent card by the same rule (equal fallback, 079).
- `extra_info` (a summon refreshed instead of added, a card not added to a full zone) is left
  empty: the engine sends no message for either.
- Unit tests: a skill's preview on a fixed board predicts the HP change, reaction and status the
  real attack then produces, and a switch's predicts the damage its trigger deals; previewing
  leaves the live duel's view, log, generator and next packs as they were; a card's preview fires
  no `AfterPlayCard` its real play does, and a card the engine refuses is not listed. What the
  client shows is an in-game check (GCG-68).

The 7.2 numbering of `GCGSkillPreviewNotify` and every message it nests is recovered from the
7.2 parsers of command 20893 (client recovery), so the 7.2 codec carries all five lists. The 7.2
parsers also read fields official 3.4 lacks (notify lists 1 and 11, a preview info map at 5 and a
`uint32` at 9); they stay unmapped and the server sends none of them. Which of the two element
lists of a reaction is the source and which of the two guids of a switch preview is the target is
read from how the client draws them, not from a name; the hover check (GCG-68) confirms it.

### PvE intentions (stage 5)

Official 3.4's `GCGMonsterController` (`PVEIntentionMgr`) runs a PvE game's NPC side: in each
round's `Dice` phase it generates one intention per living character (`genOperation(true)`), the
skills that character will use, and sends `GCGMsgPVEIntentionInfo` (every current intention, card
guid to skill list); in `Main` it gives a character that has none yet (revived, newly in play) its
own and sends the whole map again. When the monster attacks it sends `GCGMsgPVEIntentionChange`
`RM` with that character and the one skill used; a character that dies, or whose attack an
attack-blocking modify stops, has its remaining skills removed the same way. A snapshot carries
them in `GCGDuel.intention_list`. The 7.2 client draws them (`PveIntentionUpdate`,
`RefreshDetailPVEIntention`). Every game whose `gameType` is `PVE` has such a side, an `AI` game
never does. The generator reads the deck's rule and the rule table, neither of which the client
carries; the plan is worked out anew each round, not a fixed cycle.

- Generator, as official `genIntention` (`ai/planner.rs`): the side has virtual dice apart from
  its real ones, element dice that pay any cost and "any" dice that pay unaligned and matching
  costs first. Each kind starts at the rule's `first` and gains `growth` a round, up to
  `growth_max` in all. Over and over, the affordable skill of the highest priority is planned and
  paid, until none is affordable. Candidates are the direct skills of each living character that
  can attack, has the energy left for it, plans fewer than its `max_intentions` skills, and has
  too few of the skill's `SkillAi` blocking cards in play. A priority sums 3 per element die, 2 per
  matching die, the rule's `unaligned_priority` and `energy_priority` per unaligned die and
  energy, -1000 per skill the character already plans, -100 per living character ahead of it in
  switch order from the active one, and -20 per planned skill of the same tag. A Burst is exempt
  from that last one, so two characters with full energy both plan theirs.
- Data: `Server/Gcg/PveRule.json` (`GcgTables::pve_rules`) by enemy deck and
  `Server/Gcg/CharacterAi.json` (`GcgTables::character_ais`) by character, both optional. A deck
  without a row takes `PveRule::default()`, the commonest rule of the official decks (4 element
  dice, +1 a round up to 7, and 2 any dice), a character without one plans up to 2 skills and one
  with 0 has no limit. A pack without `PveRule.json` is named once in a warning at the load, as any
  absent optional table. Server data: `079#gcg-pve-intentions`.
- Setup: `SeatSetup.pve_rule: Option<PveRule>`, filled by multi for the AI seat of a `PVE` game
  (037) and stored in `SeatSetupBin` field 12. Every other seat has none.
- State: `Field.intentions: BTreeMap<CardGuid, Vec<SkillId>>` and `Field.virtual_dice`, set at the
  end of `enter_dice`, replacing the last round's. `Msg::PveIntentionInfo { intentions }` goes out
  with every current intention of that side, after both rolls.
- Use: an `Attack` by a character whose intention list holds the skill removes its first copy and
  emits `Msg::PveIntentionChange { removed: [(card, [skill])] }` (`RM`, the only 7.2 change type)
  before the skill's `UseSkill` (an `Active` use; prepared skills and Techniques do not count). A `CharDie` removes the character's remaining skills with one such change.
- Public to both sides; the view does not redact them. Multi's snapshot reads `Field::intentions`.
- Newcomers, as official `genOperation(false)`: `Field.round_planned` holds the characters that
  had their turn at an intention this round, the living ones at the roll. Each time the planned
  side's `Main` turn opens (`hand_turn`, after the cost notify), every living character outside
  it (revived, or a reserve card) joins it and plans with the virtual dice left; when one joined, a
  `SendMessage` pack carries `PveIntentionInfo` with every current intention of that side, as
  official sends the whole map again even when the newcomer got nothing.
- Blocking, as official `onCardModifiedBlockAttackCard` (`GCGModifyZone::onAddCard`): a card
  tagged `GCG_TAG_FORBIDDEN_ATTACK` (`isCardBlockAttack`, Frozen among them) attached to a
  character, created as its status, moved onto it or equipped, drops that character's remaining
  intention as a defeat does. Official checks the tag alone, so `IMMUNE_CONTROL` does not stop
  it. The character stays in `round_planned`, so it gets no new one until the next roll.
- A changed card (`Henshin`: La Signora turning into the Crimson Witch): its plan names skills the
  new card lacks, so it is removed just before the `CardHenshin`, the virtual dice of the skills it
  had left come back, and the character leaves `round_planned`. The new card plans as a newcomer
  does, when its side's turn opens, so on the other side's turn it shows no intention yet. One that
  can't attack then plans nothing until the next roll (agent: 3.4 has no such card). The skills the
  character used this round under its old card count towards its `max_intentions`, so a change adds
  no third skill. A block that dropped the plan before the change gives no dice back: a boss Frozen
  first plans only with the dice the round had left, which in the early rounds is nothing.
- Monster seat, as official `GCGMonsterController`: a seat with a rule. Its attacks and switches
  ignore the operation's dice and pay none (official `setNoNeedCost`, read only by
  `GCGPhaseMain::attack` and `selectOnstage`); energy is still paid and cards still cost dice.
  `ai::decide` runs no tree for it (official `onTick`): in `Main`, its active character, when it
  can attack, uses the first intended skill whose unrevised energy cost it holds
  (`isAttackOpValid`), as an `Attack` with no dice; failing that, the first backstage character in
  switch order from the active one that can attack and holds such a skill is switched in
  (`findValidCardGuid`); failing
  that, the default operation (pass). A forced choice after a defeat takes the same backstage
  pick, else the default; every other wait plays the default operation (`doDefaultOp`).
- Agent picks: a skill that costs no dice is never planned.
- Not built: official empties the monster's deck when the game starts (`GCGCardZone::reset` in
  `onGameStart`); one 7.2 `PVE` deck holds cards, and the monster never plays its hand anyway.
  Official also sends an empty removal when a character whose skills were all used is defeated
  or blocked; the engine sends none. Official skips a monster's switch cost revision
  (`getReviseOnStageChangeCost`), so its cost modifiers keep their usages; the engine still
  spends them.
- Unit tests: the plan of a round by dice, order, energy, tags, limits and blocking cards; a
  monster seat sends the info after both rolls and plans every round anew; a character that changes
  its card as a round starts, on either side's turn, by its own skill, in the End Phase, while it
  can't attack, with skills used before it, and in a duel resumed right after it; using an intended
  skill emits the removal of that skill before `UseSkill` and leaves the rest; a defeated
  character's remaining skills are removed; the setup bin round-trips the rule. A character
  revived after the roll plans with the dice left when its side's turn opens, and one living at
  the roll does not plan again; a forbidden-attack
  status drops the holder's rest, even through `IMMUNE_CONTROL`, and no new one comes that round;
  a monster attacks and switches without dice and still pays energy; `decide` for a monster
  uses the first intended skill it has energy for, else switches to a backstage character that
  can use one, else passes, and picks that character after a defeat. The client drawing them is
  an in-game check (GCG-68).

## Persistence

No store of its own. Duels live in multi's memory, and 037 snapshots each running room as its
seed, setup and ordered operation list (Replay, above); results are settled by 037 into 074's
offline op. This crate owns the bytes of the two messages in that snapshot, in
`proto/store.proto`, package `open_shen.gcg_engine`, under 010's persisted-schema rules
(additive only, `schema.lock`, golden tests):

```proto
message DuelSetupBin {
  uint32 rule = 1;
  uint32 first = 2;                   // 0 random, else Controller::wire()
  repeated SeatSetupBin seats = 3;    // two, Controller::index() order
  PhaseTimersBin timers = 4;          // absent when DuelSetup.timers is None
}
message SeatSetupBin {
  repeated uint32 characters = 1; repeated uint32 cards = 2;
  map<uint32, uint32> card_faces = 3; uint32 card_back = 4; uint32 field_show = 5;
  repeated uint32 hp_override = 6;
  bool fixed_deck = 7;                // SeatKind::Fixed
}
message PhaseTimersBin {
  uint64 turn_ms = 1; uint64 start_bonus_ms = 2; uint64 roll_bonus_ms = 3;
  uint64 round_bonus_ms = 4;
}
message OperationBin {
  oneof op {
    RedrawBin redraw = 1; SelectOnStageBin select_on_stage = 2; RerollBin reroll = 3;
    AttackBin attack = 4; PlayCardBin play_card = 5; TuneBin tune = 6;
    PassBin pass = 7; SurrenderBin surrender = 8;
  }
}
```

One message per `Operation` variant carries its fields with the same names (`CardGuid` as
`uint32`, `replace` absent for `None`); `PhaseTimersBin` carries `PhaseTimers` field for field.

```rust
// store.rs (StoreError in error.rs)
impl DuelSetup {
    pub fn to_bin(&self) -> proto::DuelSetupBin;
    pub fn from_bin(bin: proto::DuelSetupBin) -> Result<Self, StoreError>;
}
impl Operation {
    pub fn to_bin(&self) -> proto::OperationBin;
    pub fn from_bin(bin: proto::OperationBin) -> Result<Self, StoreError>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreError {
    #[error("missing field {0}")] Missing(&'static str),
    #[error("{field} has invalid value {value}")] Invalid { field: &'static str, value: u64 },
}
```

## Events and intents

None. Pure crate with no ECS.

## Packets

None directly. Output maps onto `GCGMessagePack`, `GCGDuel` and `GCGOperation` (037's
`wire.rs`). Ordering the client depends on: packs in emission order; within a pack, messages in
resolution order; `GameOver` is the last message of the last pack.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `GCGCharExcelConfigData` | hp, maxEnergy, skillList, tagList | exists, names clean |
| `GCGCardExcelConfigData` | cardType, costList, skillList, tagList, chooseTargetList | exists; a few obfuscated fields unused |
| `GCGSkillExcelConfigData` | costList, energyRecharge, skillTagList, skillJson | exists |
| `GCGCostExcelConfigData`, `GCGTagExcelConfigData`, `GCGTokenDescConfigData` | enums | exist |
| `GCGDeckExcelConfigData` | NPC decks, initHpList | exists |
| `GCGRuleExcelConfigData` | drawCardNum, elementReactionList, initTimeOut; hand sizes; timers | hand sizes read through their scrambled keys (below); the four timer keys read into `RuleConfig::timers` (below), which multi's `operation_timers` overrides when set |
| `GCGElementReactionExcelConfigData` | reaction matrix | exists |
| `GCGGameExcelConfigData` | rule and decks per game id | exists |
| `ConstValueExcelConfigData` | `CONST_VALUE_GCG_*` limits | exists, names clean |
| `BinOutput/GCG/Gcg_DeclaredValueSet` | declared numbers per skill script | exists (903 files) |
| `Server/Gcg/Skill/*.json` | skill scripts | **blocked**: does not exist, must be authored; the reaction skills ship as built-ins |
| `GCGChooseExcelConfigData` | target choice per `chooseTargetList` entry | exists; read by the NPC's target choice |
| `Server/Gcg/Ai/*.xml`, `Server/Gcg/DeckAi.json`, `CardAi.json`, `RuleAi.json` | official 3.4 AI trees, deck, card and rule AI rows | exists for 3.4's rows (post-3.4 rows: `079#gcg-ai-trees-and-timing`); the built-in `default` authored over the official node set |

Stage 1 can be built and tested with the test catalog; a real duel needs stage 3 content.

7.2's rule keys matched by value against AstaPS-Resource's rules 1 to 3 (which carry the names):
`GGMHGAOOLCH` is `handCardLimit` (10 on all three rows, the only key at 10 on rules 2 and 3);
`AGHKEPGNNDE` and `NMIOMMNKBEF` are `firstDrawNum` and `secondDrawNum` (5 and 5 everywhere, so
which is which cannot be told by value and does not matter yet). 017 reads the three through
serde aliases; 018's entries table lists them. On rule 1 only, `FENBFAOFJHF` 45 is
`startBonusTime`, `EEHLFDDJNBH` 40 `rollBonusTime`, `CNPONNEIBDM` 60 `roundTime`,
`AAEMFBDJBCA` 15 `clientProgressBarBufferTime`, `ONENAILEIMH` 21 `clientShowCountDownTimes`, and
`PNKOHBGIJPM` and `PPHOAOPGFGF` are both 25, `turnTime` and `clientProgressBarTailScaleTime`.
Client recovery (static, 11-27-2026): the 7.2 rule's native config class has nine getters, among
them 0x1478C5950 reading `PNKOHBGIJPM` (row offset 0x4C) under the property token `IKIBBJFEHHE`.
Identifier tokens are shared across one build, and `IKIBBJFEHHE` is also the `float` parameter
of the turn event's `Init` (7.2 0x1497E4E70), whose 2.8 original reads
`Init(uint targetID, Vector3 anchorPos, Vector3 targetPos, float turnTime, uint curveIndex)`, so
`PNKOHBGIJPM` is `turnTime` and `PPHOAOPGFGF` (getter 0x1478C58D0) the tail scale time. The
rule row's four times go into `RuleConfig::timers` (seconds to ms; `None` when all four are 0,
as official starts no timer at a total of 0), and `Duel::new` takes them unless
`DuelSetup.timers` is set, so with multi's override unset (the default) rule 1 (the PvP games)
runs official timers and rules 2 and 3, which carry none, run no timer; the override, when set,
times every duel instead. The draw counts stay unordered: the
client's rule config reads neither (no getter), so they are server-only and equal on every row.

### Reminder: authoring card behaviour from the text maps

The missing skill scripts can be written from the cards' own ability descriptions. Every card,
skill, status and summon row in the `GCG*ExcelConfigData` tables carries text map hashes for its
name and description, and the description states what the ability does in the game's own words.
The work has two parts:

1. **Extract.** Built: `tools/gcg-text/`, a Bun script in Open Shen designed in
   `018_RESOURCE_PACK` (Design, "Card game text"; PLT-179). From a raw 7.2 dump it reads the
   card, character card and skill tables and writes one entry per row that carries text, with its
   name, description, table tooltip and skill ids. Placeholders are resolved, the description's
   values included (from the skill's `Gcg_DeclaredValueSet`), and any it cannot resolve are listed
   under `unresolved`. An English run adds the wiki's raw effect text under `wiki` where the 7.2
   description is empty or still holds a placeholder. Its output stays local, never committed.
2. **Author.** One agent per card reads that card's entry and writes its skill script in the
   effect language of this plan, with a unit test built from the description's numbers. A
   description the effect language cannot express is a request to extend the language, not a
   reason to approximate the card.

A script written this way is Open Shen's reading of the description, not recovered official
logic. Mark it as such in the overlay so it can be corrected against the real client later.

## Tests

Unit tests:

- `the_same_seed_setup_and_operations_produce_identical_packs`
- `controller_wire_values_match_gcg_controller_value`
- `zone_values_match_gcg_zone_type`
- `dice_sort_puts_omni_first_then_living_character_elements`
- `matching_cost_accepts_one_face_with_omni_wild_and_rejects_mixed`
- `pay_rejects_a_selection_with_an_extra_die`
- `energy_cost_requires_full_energy_and_empties_it`
- `phases_run_start_draw_onstage_dice_premain_main_end_then_dice`
- `main_ends_only_after_both_controllers_pass`
- `the_first_controller_to_pass_acts_first_next_round`
- `a_fast_action_keeps_the_turn_and_a_combat_action_passes_it`
- `the_duel_ends_without_a_winner_when_the_round_reaches_the_limit`
- `redraw_never_brings_back_a_returned_card_id_while_others_remain`
- `a_draw_past_the_hand_limit_removes_the_overflow`
- `an_overrun_drains_the_round_pool_for_the_next_wait`
- `both_sides_choose_at_once_when_both_active_characters_fall`
- `a_rule_enabling_an_unwritten_reaction_is_refused_at_setup`
- `a_fixed_player_deck_of_two_characters_and_no_cards_starts`
- `a_defeated_active_character_forces_a_die_select_before_anything_else`
- `defeating_all_three_characters_ends_the_duel_with_a_winner`
- `outcome_stats_count_defeats_damage_reactions_and_cards_per_controller`
- `cryo_and_dendro_coexist_and_anemo_never_stays`
- `a_reaction_runs_the_reaction_skill_named_by_the_matrix`
- `piercing_damage_skips_shields_and_reactions`
- `stacked_shields_act_in_board_order_each_on_what_the_one_before_left`
- `the_target_sides_being_hit_revise_joins_the_flat_sum_before_the_multiply`
- `halving_follows_the_multiply_and_counts_with_the_shields_points_as_absorbed`
- `a_hits_result_lists_the_skills_that_changed_it_in_the_order_they_applied`
- `triggered_effects_resolve_before_the_rest_of_the_skill`
- `an_effect_loop_past_the_action_cap_ends_the_duel_with_effect`
- `generic_damage_skill_names_synthesise_one_damage_effect`
- `a_deck_with_an_unplayable_card_is_refused_at_setup`
- `opponent_hand_cards_render_with_id_zero`
- `an_op_error_changes_nothing_and_emits_no_pack`
- `timeouts_play_the_default_operation_of_each_phase`
- `tick_returns_each_default_operation_it_applied`
- `replaying_the_logged_operations_reaches_the_same_state_and_pack_count`, with the log holding
  timeout defaults and AI moves, and the replay run at a later `now`
- `a_replay_entry_apply_refuses_fails_the_replay`
- `the_fingerprint_is_stable_across_two_loads_of_the_same_tables`, against a golden value
- `changing_a_row_a_script_or_the_rules_revision_changes_the_fingerprint`
- `changing_what_a_monster_plans_with_changes_the_fingerprint`
- `duel_setup_and_operation_store_bins_match_their_golden_bytes_and_round_trip`
- `schema_matches_the_lock_file`
- `ai_never_returns_an_operation_apply_rejects` (property test over seeded random duels)
- `a_refused_choice_falls_back_to_the_default_operation`
- `a_selector_stops_at_the_first_succeeding_child`, `a_sequence_fails_at_the_first_failing_child`,
  `a_switch_runs_the_arm_the_blackboard_names`, `a_subtree_include_is_inlined_at_load`,
  `a_subtree_include_past_the_depth_limit_fails`
- `the_highest_priority_plan_whose_dice_can_be_paid_is_executed`,
  `equal_priorities_keep_generation_order`
- `an_element_cost_takes_own_element_dice_before_omni`,
  `a_matching_cost_prefers_an_unused_element_with_the_fewest_dice`,
  `a_matching_cost_without_a_full_face_tops_up_with_omni`,
  `an_unaligned_cost_spends_the_smallest_unused_element_first`,
  `priority_sums_each_revise_times_its_cost_count`,
  `pay_priority_counts_omni_and_living_element_dice`,
  `selected_dice_are_the_first_indices_of_each_chosen_face`
- `an_empty_card_pool_redraws_the_whole_hand`, `reserved_cards_stay_in_hand_on_redraw`,
  `dice_reserved_by_role_keep_omni_and_living_elements`,
  `dice_reserved_by_hand_follow_the_cheapest_payable_card`,
  `the_candidate_with_the_highest_priority_goes_on_stage`
- `a_deck_with_a_row_plays_its_tree_and_any_other_deck_the_default`
- `a_skill_preview_predicts_the_damage_and_aura_the_attack_then_deals`,
  `a_skill_preview_predicts_the_reaction_the_attack_then_sets_off`,
  `a_skill_preview_predicts_the_status_the_skill_creates`,
  `a_switch_preview_predicts_the_damage_its_trigger_deals`,
  `previewing_leaves_the_live_duel_as_it_was`,
  `only_the_acting_side_with_an_able_active_character_gets_a_preview`,
  `the_burst_and_every_active_skill_are_previewed_but_no_passive`
- one test per `Effect`, `Modifier` and `Condition` variant, named for its rule

In-game checks live in `docs/CATALOGUE.md` (12, Genius Invokation TCG) under the feature each
proves; 037 (duel play) and 074 (player side) have their own:

- Phases, dice and operations: GCG-48, GCG-49, GCG-50.
- Hand and round limits: GCG-51, GCG-52.
- Operation timers: GCG-53.
- Statuses, prepared skills and rerolls: GCG-55, GCG-56.
- The redacted board and trigger order: GCG-57, GCG-58.
- The NPC behaviour tree: GCG-66.

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/multiserver/src/`):
  `card_game/phase/gcg_phase_mgr.cpp` (`getNextPhase`), `card_game/phase/gcg_phase_main.cpp`
  (`attack`, `playCard`, `reboot`, `pass`, `selectOnstage`, `defaultOperation`),
  `card_game/phase/gcg_phase_start.cpp`, `gcg_phase_dice.cpp`, `gcg_phase_die.cpp`,
  `gcg_phase_end.cpp`.
- hk4e-sources: `card_game/action/gcg_action_mgr.cpp` (`tryLoop`), `card_game/action/gcg_action.cpp`
  (action kinds), `card_game/skill/gcg_effect.cpp` and `gcg_config_effect.cpp` (effect classes),
  `card_game/skill/gcg_condition.cpp` (condition classes), `card_game/skill/gcg_skill_logic.cpp`.
- hk4e-sources: `card_game/zone/gcg_dice_zone.cpp`, `card_game/zone/gcg_card_zone.cpp`,
  `card_game/duel/gcg_duel.cpp`, `card_game/duel/gcg_field.cpp`, `card_game/msg/gcg_message.cpp`,
  `card_game/game_mode/gcg_game_mode.cpp` (`process`, snapshot during preview),
  `card_game/common/gcg_operation_timer.cpp`.
- hk4e-sources: `card_ai/logic/action_plan_mgr.cpp` (`sortPlan`, `calculatePriority`,
  `calculatePayPriority`, `calSelectDiceSet`, `tryPayDiceWithFilter`),
  `card_ai/logic/action_plan.cpp`, `card_ai/actions/action_*` (every node), `card_ai/controls/`,
  `card_ai/decorators/`, `card_ai/conditions/condition_phase_check.cpp`,
  `card_ai/behavior_tree.cpp`, `card_ai/parser/node_config_parser.cpp` (tree config shape),
  `handler/gcg_handler.cpp` (the card group's `behavior_tree_file_name`).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gcg.proto` (`GCGMessage`, `GCGOperation`,
  `GCGDuel`, `GCGCard`, `GCGPlayerField`), `cmd_gcg_common.proto` (`GCGPhaseType`, `GCGZoneType`,
  `GCGDiceSideType`, `GCGReason`, `GCGEndReason`, `GCGActionType`).
- animegamedata2: `ExcelBinOutput/GCG*ExcelConfigData.json`,
  `ExcelBinOutput/ConstValueExcelConfigData.json`,
  `BinOutput/GCG/Gcg_DeclaredValueSet/`.

## Tasks

- [x] Stage 1: `open-shen-resources` `excel/gcg.rs` rows and `GcgTables`, with parsing tests on
  inline JSON.
- [x] Stage 1: crate skeleton, `ids.rs`, `rng.rs` with a fixed-seed golden test.
- [x] Stage 1: `dice.rs` tests (sort, pay, roll), then implement.
- [x] Stage 1: `state.rs`, `phase.rs` with phase and turn tests against `todo!()`, implement.
- [x] Stage 1: `ops.rs` validation tests, implement.
- [x] Stage 1: `damage.rs`, `reaction.rs` and `resolve.rs` with generic damage skills only.
- [x] Stage 1: `output.rs`, `view.rs` and redaction tests.
- [x] Stage 1: `catalog.rs` with generic-skill synthesis and playability; the determinism golden.
- [x] Stage 1: `CardCatalog::fingerprint` and `RULES_REVISION`, golden and change tests first.
- [x] Stage 2: fold the declared values into `CardCatalog::fingerprint` once they load.
- [x] Stage 1: `proto/store.proto`, `build.rs` and `store.rs`: golden and round trip tests, bless
  the first `schema.lock`, then implement; the replay tests with `tick` logging its defaults.
- [x] Stage 4: add AI moves to the replay test's log once `ai/` exists.
- [x] Stage 2: `script.rs` schema and the interpreter for statuses, summons, supports, equipment,
  one variant per test.
- [x] Stage 2: declared values from `Gcg_DeclaredValueSet` into `Value::Declared`.
- [x] Stage 3 (pack repository): request the `Server/Gcg/Skill/` overlay in 018's format; author
  the starter deck's scripts; report which decks become playable.
- [x] Stage 3 wave 2 (pack repository): tavern games 40001, 40002, 40004 and 40005, then the
  weekly guests' decks.
- [x] Stage 3 wave 3 (pack repository): weekly guests from 222 on, then the NPC guests; 222 to
  297 and NPC guests 101 to 120 done.
- [x] Reaction skills 101 to 117 and the cards they create as engine built-ins (`builtin.rs`),
  with the vocabulary under "Reaction skills (built in)"; tests per reaction first.
- [x] Rule 3's reaction skills 121 to 137: built-ins (Rule 3 reactions (7.2)); multi starts
  rule 3's only game as an Automatic Artistry duel (GCG-65).
- [x] Stage 3: build the text map extraction for the card game tables (see the reminder under
  Data). Built in Open Shen as `tools/gcg-text/` (018, Design, "Card game text"; PLT-179).
- [x] Stage 3 (pack repository): author the remaining cards (GCG-81) from their `gcg-text`
  entries, one card per agent sitting. Built in slices 1 to 5 (Progress, 11-30 to 12-01); every
  deck-buildable card names only written skills.
- [x] Recover the trigger collection order; record how it was obtained and replace the fallback
  order where it differs. Taken from official 3.4 `foreachCardOnControllerId` (Resolution, step
  3), which official-first ranks above a 7.2 client reading.
- [x] Stage 4: `ai/` runtime, nodes and plan manager with tests, then the `default` tree, with
  the never-illegal property test.
- [x] Stage 4: official 3.4's trees and AI rows from the pack (`Server/Gcg/Ai/*.xml`,
  `DeckAi.json`, `CardAi.json`, `RuleAi.json`) loaded into `AiTrees`, the catalog and multi's
  think times (see "Official trees and AI rows"), tests first.
- [x] Stage 4: the skill AI columns (`Server/Gcg/SkillAi.json`, official `checkAICanUseSkill`,
  `checkSkillIntentionNeedBlock` and the per-round skill limit's uncounted skills), tests first.
- [ ] Stage 4: the AI rows of post-3.4 decks, cards and rules (`079#gcg-ai-trees-and-timing`).
  Blocked: server data (GCG-67); such decks play the `default` tree.
- [x] Stage 4: target choice for cards that need one (`getPlayCardTarget`, reading
  `GCGChooseExcelConfigData` and `targetExcludeTags`), so `GenPlayCardPlan` plans equipment,
  talents and targeted events (see "Official trees and AI rows").
- [x] Stage 4: summon targets (official `getPlayCardSummonTarget`, `CREATE_ORDER` and
  `TOKEN_TO_SHOW` sorts), so the three events choosing a summon are planned (see "Official trees
  and AI rows").
- [x] Confirm on the 7.2 client which of `PNKOHBGIJPM` and `PPHOAOPGFGF` is `turnTime`, then
  read the rule's timer keys into `RuleConfig` through 017 aliases. `DuelSetup.timers` (multi's
  `operation_timers`) overrides them when set (orchestrator decision: official is the default,
  operator settings override). The order of `AGHKEPGNNDE` and `NMIOMMNKBEF` stays
  unconfirmed: the client never reads them, and both are 5 on every row.
- [x] Stage 5: `preview.rs`, the skill and switch previews on a clone, tests first; multi sends
  them after `NotifyCost`.
- [x] Stage 5: PvE intentions replayed from `Server/Gcg/PveIntention.json` (see "PvE
  intentions"), tests first; multi fills the AI seat and maps the messages and the snapshot.
- [x] Stage 5: PvE intentions for a character that gains life mid-round, clearing on an
  attack-blocking status, and the monster seat following its intentions (see "PvE intentions"),
  tests first.
- [x] Stage 5: hand card previews from `Server/Gcg/CardPreview.json` (official 3.4's
  `is_need_preview`, `079#gcg-card-preview-flags`) and the choose rules, tests first; multi
  fills `play_card_list`.
- [x] Map the 7.2 numbering of `GCGSkillPreviewNotify`'s lists and the preview info messages
  (protocol repository, client recovery from the 7.2 parsers of command 20893).
- [x] Send `GCGMsgNoDamageSkillResult` for an `AttachElement` (official
  `GCGSkillLogic::doAttachElementAndAllEffect` sends it before queueing the reaction); the engine
  sends no message for an attach yet.

## Open questions

1. Answered (human, 11-26-2026): "gain passes 3, usages stay", as built. Cicin's Cold Glare deals
   2 Cryo after its holder's skill while Cryo Cicins' usages are above their limit (3), and the
   talent leaves the usages where they are.
1. Cicin's Cold Glare deals 2 Cryo after its holder's skill "if Cryo Cicins' Usages have exceeded
   their upper limit" (3). Does official let Cryo Cicins' Normal Attack gain pass 3, and does the
   talent then take the usages back down? Answered (human, 11-26-2026): the gain passes 3, the
   talent deals 2 Cryo while the usages are above 3, and the usages stay, as built.
2. Iansan's Caloric Balancing Plan (14144 to 14146): 7.2's text reads "after your character
   performs $[K53] or switches 2 times, if their Nightsoul points are 2, heal the most damaged
   character on your side for 1 HP, otherwise gain 1 Nightsoul point", and keyword 53 is Prepare
   Skill. Is the action a prepared skill or a Plunging Attack, whose Nightsoul points are read
   and gained (Iansan's or the acting character's), and does her Kinetic Energy Scale's
   `$[C113151]` mean her own Nightsoul's Blessing (114141)? Iansan waits on the answer.
3. Answered (human, 11-26-2026): "nothing, per keyword 58", as built. Mavuika's Crucible of Death
   and Life (113152) "Skills no longer consume Nightsoul points" covers neither her Flamestrider
   Techniques nor her Ring's spend, since keyword 58 says a Technique is no skill.
   `$[C113151]` mean her own Nightsoul's Blessing (114141)? Answered (human, 11-26-2026): a
   prepared skill, Iansan's own Nightsoul points, and 113151 is her Blessing 114141.
3. Mavuika's Crucible of Death and Life (113152) reads "All your characters' Skills no longer
   consume Nightsoul points", and keyword 58 says using a Technique is not using a skill. No
   character skill of the pack spends points, only Techniques (her Flamestriders among them) and
   statuses (her Ring). Built on keyword 58, so the line acts on nothing: does it cover the
   Flamestrider Techniques, or the Ring's spend? Answered (human, 11-26-2026): neither, per
   keyword 58, as built.
4. Under the official `doDamage` order, the pack scripts that read as official shields (the
   `GCG_TAG_SUB_HURT` cards on `_Global_LifeAsShield_Once`, `_Global_LifeAsShield_Once_Least2`,
   `_Global_LifeAsShield_Once_Least3`, `_Global_ShieldAsShield_Once`,
   `_Global_ShieldAsShield_Once_Per2`, `_Global_InfinityShield_Once_Least3` and
   `_Attached_LifeAsShield_Once`) are written as `BeingHitDamageRevise`, so they now act before
   a multiply or halving and take a usage on a hit already at 0, where an official
   `GCGEffectAddShield` (`min_damage_limit`, `limit_one_times`, `deduction_per_shield`, a token
   as shield) would act after both and only on damage left. Should the vocabulary gain those
   `AddShield` fields and the scripts move to them? Full Plate (116021) also starts with 1 shield
   point, not its script's 2, as the built-in `_Global_LifeAsShield` on the same card sets
   `SHIELD` after it.
4. Answered (human, 11-26-2026): "Yes, official order", built under "Official shields (stage
   3)". The pack scripts that read as official shields (`_Global_LifeAsShield_Once`,
   `_Global_LifeAsShield_Once_Least2`, `_Global_LifeAsShield_Once_Least3`,
   `_Global_ShieldAsShield_Once`, `_Global_ShieldAsShield_Once_Per2`,
   `_Global_InfinityShield_Once_Least3`, `_Attached_LifeAsShield_Once`) were written as
   `BeingHitDamageRevise`, acting before a multiply or halving and taking a usage on a hit already
   at 0. `AddShield` now carries official `GCGEffectAddShield`'s fields and acts after both, only
   on damage left, and the scripts moved to it; Full Plate (116021) starts with 2 shield points.
4. Mika's Soulwind (111171) reads "After an allied character uses Normal Attack: the next time
   this character uses Normal Attack this turn costs 2 fewer Unaligned Element", and his talent
   "triggering Soulwind will cause the next Normal Attack by that character this turn to deal
   Physical +2 DMG". A Normal Attack ends the turn, so "this turn" never comes. Which Normal Attack
   does Soulwind cut, whose is "this character", and when does the talent's +2 land? Answered
   (human, 11-26-2026): the next Normal Attack of the character that set Soulwind off, on any
   later turn, and the +2 lands on that attack.
5. A PvE monster follows only its server-only intentions (official `GCGMonsterController`), and a
   round past its last server-only row gives it none, so it passes every turn of that round, as
   official would with an empty intention. Should a monster with no row for the round play the AI
   tree instead (dice still free), or keep passing until it has one? Moot since
   12-29-2026: the engine plans every round itself.
6. The engine reads official 3.4's `card_ai` XML with `quick-xml`, a dependency new to the
   workspace, next to the JSON node schema the built-in `default.json` keeps, so two readers
   exist. Should the local pack tool convert the XML to that JSON schema instead and the engine
   drop `quick-xml`? Built as XML until answered.

## Progress

- [11-17-2026] (19:35:45) Human answer applied: `CardCatalog::fingerprint` and `RULES_REVISION` let
  037 settle, rather than replay, a room stored under other rules.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#gcg-skill-configs`, `079#gcg-ai-trees-and-timing`.
- [11-21-2026] (05:15:12) Stage 1 landed: rows, the engine with generic damage skills, the
  fingerprint and the store. Agent picks:
  - The opening hand is 5 cards dealt in `Draw`, first side first, as official 3.4 does; Start's
    confirm operation is skipped.
  - `DeckList.characters` is a `Vec` and `SeatSetup` gained `kind: SeatKind`; NPC seats hold one
    to four characters and skip the size and copy limits. `SeatSetupBin` carries it as `npc = 7`
    (renamed `Built`/`Fixed` and `fixed_deck = 7` by the review fixes below).
  - `DiceRoll` gained `count`, `SkillResult.element` is a `DamageElement`, and `Zone::Removed`
    goes out as 0.
  - Draw emits `MoveCard` then `NewCard`; tuning emits `RemoveCards` then `AddDice`; both
    opening choices are revealed together.
  - Dice are re-sorted after rolls, rerolls and tuning, not after paying.
  - Reaction skills run with the attacker as source; after defeats the side not acting picks
    first; deadlines are armed from the `now` of the operation that opened the wait.
  - `PhaseTimers` holds `init_ms`, `reroll_ms`, `action_ms`, `die_select_ms`;
    `RuleConfig.timers` stays `None` (replaced by the official timer model below).
  - A shield at 0 points stays in play; the damage `kind` field was dropped as unused.
  - No hand limit, read as unnamed; wrong, the key is located by value (review fixes below).
  - `initHpList` in 7.2 holds `{id, condCount}`, so `hp_override` is filled by the host.
  - The fingerprint hashes the catalog's converted rows, not the raw table rows; declared values
    are not loaded yet.
  - `GCGTokenType` values (HP 1, MAX_HP 2, ENERGY 4, MAX_ENERGY 5, SHIELD 7, LIFE 8, attach 9 to
    15) were recovered from the 7.2 client enum and agree with an older client.
- [11-21-2026] (06:51:43) Review fixes (`feat/gcg-engine`). Agent picks:
  - Rounds start at 1 and the round limit ends the duel as the End phase reaches it, as official
    3.4 `GCGPhaseEnd::onPhaseExit` (`round_limit > round` to go on), so a 15-round limit ends
    after round 14's End; `RULES_REVISION` is 2.
  - Redraw draws cards whose id was not returned first (official `is_redraw_same` off).
  - A played card ends with a `CardUpdate`; the opponent's tuning `AddDice` faces and reroll
    indices are emptied.
  - `Awaiting::DieSelect` holds every side whose active character fell, choosing at once.
  - `SeatKind` is `Built` or `Fixed`; a game row's `cardGroupId` deck goes in as `Fixed`.
  - A rule enabling a reaction whose skill cannot run is refused at setup; the test catalog's
    reaction skills deal Physical 1.
  - Opening hands and the hand limit come from the rule (`firstDrawNum`, `secondDrawNum`,
    `handCardLimit`, located by value), falling back to official `GCGRule`'s 4, 4 and 99 for a
    row without them; overdrawn cards leave play and fill `MoveCard.failed`.
  - `PhaseTimers` is the official base and pools (`turn_ms`, `start_bonus_ms`, `roll_bonus_ms`,
    `round_bonus_ms`) with the official drain; `initTimeOut` is `RuleConfig.init_timeout_ms` for
    037's pre-start wait, not an engine wait, since official arms it only for Start's own
    confirm and re-arms `turnTime` plus `startBonusTime` before the redraw.
  - `GcgTables` loads under `Area::Gcg` in `ResourcePack`.
- [11-21-2026] (07:19:35) Second review fixes (`feat/gcg-engine`): round 1 is announced when the
  opening choice completes; every drawn card, burned ones too, is shown as a hand card before the
  `MoveCard`; a played card's `CardUpdate` comes first and is revealed to both; a stopping timer
  sends `OpTimer` with deadline 0; restored pools are full; the rule timer keys task is open.
- [11-21-2026] (09:19:05) On `feat/feature-gcg`, for 037's rooms: `Duel::end` ends a duel from
  outside its rules (give-up, disconnect, init timeout) with `GameOver` last and nothing logged
  for replay, and `Duel::default_operation` is public, which 037's AI seat plays after its think
  time until stage 4's AI exists. The stage 2 tasks above (`script.rs` and the interpreter, the
  declared values from `Gcg_DeclaredValueSet` and their fingerprint fold) and the stage 3 text
  map extraction are open and scheduled on a branch of their own; nothing blocks them.
- [11-21-2026] (11:00:12) Stage 2 landed on `feat/gcg-engine-stage2`: `script.rs` and the
  interpreter (`effect.rs`, `trigger.rs`, `modifier.rs`), `Gcg_DeclaredValueSet` loaded by
  `GcgTables` into `Value::Declared`, and the declared values folded into the fingerprint with
  `RULES_REVISION` 3. The 7.2 pack has no `Server/Gcg/Skill/`, so every script test runs on
  hand-written fixtures; no card is playable from the pack until stage 3. The agent picks are
  the "Stage 2 interpreter" list under Script vocabulary. Also (agent): card tags are folded into
  the fingerprint. (A replaced support and a defeat's attachments leaving without `LeavePlay`
  was an agent pick here; the review fixes below follow official `onDelCard` instead.)
- [11-21-2026] (12:12:44) Review fixes (`feat/gcg-engine-stage2`): a reaction skill's
  `DamageRevise` joins the hit that reacted (official `getSkillDamageRevise`); combat status
  shields cover the active character only; an `AttachElement` reaction is about the acting
  character; replaced supports and a defeat's attachments run `LeavePlay` (official
  `onDelCard`); a created card at 0 usage leaves at once; an End phase reroll lapses at the next
  Dice phase (agent); the scrambled 7.2 numeric declared kinds load by alias, and a script
  reading an undeclared key fails the load; the in-game checks for stage 2 are recorded.
- [11-21-2026] (12:44:40) Second review fixes (`feat/gcg-engine-stage2`): `ReactionBegin` follows
  the hit's `SkillResult` and opens just before the reaction skill on both paths (official
  `doDamage`, `doElementReaction`); `DealDamage` and `Reaction` from a status's damage are about
  its character (agent); a misplaced `DamageRevise` fails the load. The missing attach
  `NoDamageSkillResult` is an open task.
- [11-23-2026] (04:08:59) `feat/feature-gcg-npc-duel-start`: an `AttachElement` that reacts emits
  `Msg::NoDamageSkillResult` (the next result seq, the script's skill and source, the target, the
  attached element) before its reaction is queued, and the reaction's skill takes that seq as its
  `from_seq`, as official `doAttachElementAndAllEffect`; multi's wire maps it with one detail
  naming the reaction skill on card 0 (official keeps reaction skills in `GCGSkillLogic`'s
  reaction table, so the owner card is unset; agent reading). On 7.2 only `detail_list` and
  `skill_id` have numbers.
- [11-23-2026] (05:46:52) Stage 4 (`feat/gcg-engine-ai`): `ai/` runtime, nodes and plan manager
  from the official `card_ai`, the built-in `default` tree, `decide` with the never-illegal
  property test, two AI moves in the replay log, and the multi AI seat on `decide`. Tavern deck
  trees and pack loading of `AiTrees` stay open until server-only data exists.
- [11-23-2026] (06:51:10) Review fixes of integration K, on `fix/game-integration-k-review`: a
  free switch-to-attack plan sent the skill's dice, so the engine refused it and the AI passed; it
  now sends none, and the plan checks the target's energy, both as official. The engine's tune no
  longer refuses Omni or own-element dice, which official accepts. The never-illegal property test
  now checks the tree's own choice, also with free switches in play, and `decide` logs a refused
  choice. `AiError` carries typed sources; inlining has a node limit.
- [11-24-2026] (02:41:51) `feat/gcg-engine-reaction-skills`: every rule 1 and 2 duel was refused
  (12114) because skills 101 to 117 had no script. They and the five cards they create (Frozen,
  Crystallize, Burning Flame, Dendro Core, Catalyzing Field) now ship as built-in scripts, written
  from the client's rule text; the pack can replace any by name. Rule 3 (121 to 137) stays
  refused. Agent picks: built-ins load only for names a skill row uses; "except the target" is
  the target's side; Overloaded switches only a living active target; Dendro Core and Catalyzing
  Field cover the owner's summons too (`ReviseScope::OwnSide`); Frozen holds usage 1 so the +2
  hit uses it up, and leaves by an End phase trigger. `RULES_REVISION` stays 3: the built-ins
  enter the fingerprint as scripts. A rule 2 duel now passes the reaction gate and stops at the
  next one, decks with unwritten card skills (`SetupError::Unplayable`).
- [11-24-2026] (03:39:27) Stage 3 wave 1 (`feat/gcg-engine-wave1-vocabulary`, pack format 2.9):
  67 scripts in the pack's `Server/Gcg/Skill/` make the starter deck, The Oceanid (220101) and
  tavern game 40003 playable; the vocabulary they need is under "Wave 1 vocabulary (stage 3)".
  `RULES_REVISION` 4. Tavern games 40001, 40002, 40004, 40005 and the weekly guests stay refused
  (`SetupError::Unplayable`) until wave 2.
- [11-24-2026] (04:57:21) Stage 3 wave 2 (`feat/gcg-engine-wave2-vocabulary`): 253 scripts in
  the pack's `Server/Gcg/Skill/` make tavern games 40001 to 40005 and the 38 decks of weekly
  guests 201 to 221 playable as well; the vocabulary is under "Wave 2 vocabulary (stage 3)".
  Agent picks: Liben takes no Omni dice; Timmie starts at 1 pigeon; Cyno's Indwelling rises
  before the skill's damage; Lithic Spear counts defeated Liyue members. Guests from 222 on
  (Klee's charged attack, Beidou's prepared skill, Eula's Zeal) and the NPC guests stay refused
  (`SetupError::Unplayable`).
- [11-24-2026] (05:57:08) Stage 3 wave 3 (`feat/gcg-engine-wave3-vocabulary`): 329 scripts in
  the pack's `Server/Gcg/Skill/` make the decks of weekly guests 222 to 230 playable as well; the
  vocabulary is under "Wave 3 vocabulary (stage 3)", `RULES_REVISION` 6. Agent picks: a frozen
  preparing character drops the preparation and acts; Tidecaller deals no damage (its text names
  none); Lightfall Sword's Zeal lives in `COUNTER`; once-per-round parts of cards with other
  effects (Favonius Sword, Amos' Bow, Icy Quill's talent) count in `COUNTER`, reset at round
  start. Tartaglia (231) needs Riptide's vocabulary next; the guests after it and the NPC guests
  stay refused (`SetupError::Unplayable`).
- [11-24-2026] (07:59:50) Stage 3 wave 4 (`feat/gcg-engine-wave4-vocabulary`): 452 scripts in
  the pack's `Server/Gcg/Skill/` make the decks of weekly guests 231 to 233, 235 and 237 to 242
  playable as well; the vocabulary is under
  "Wave 4 vocabulary (stage 3)", `RULES_REVISION` 7. Agent picks: Riptide has no duration (its
  7.2 row shows no round count) and moves on whenever it leaves play; Ranged Stance's charged
  attack Riptide lives in Tartaglia's passive 12045, as the stance card has no skill; Melee
  Stance's piercing hit counts in `COUNTER`, twice a round; Dehya's passive 13096 is empty and
  Fiery Sanctum Field's once-a-round guard and piercing hit run as two scripts; Crown of
  Watatsumi keeps the healing itself in `COUNTER` (3 per Sea-Dyed Foam, at most 6), so the
  client shows healing points rather than foam; Yuegui and Jinni remember a talent at creation
  in `COUNTER`. Yae Miko (234) and Kazuha (236), Nilou (243) and the guests after her, and the
  NPC guests stay refused (`SetupError::Unplayable`); 234 needs triggers on declaring the round's
  end, before choosing an action and on any summon leaving play, 236 a swirl-converted element.
- [11-24-2026] (09:00:29) Stage 3 wave 5 (`feat/gcg-engine-wave5-vocabulary`): 591 scripts in the
  pack's `Server/Gcg/Skill/` make the decks of weekly guests 234, 236, 243 to 245, 247 and 249 to
  253 playable as well; the vocabulary is under "Wave 5 vocabulary (stage 3)", `RULES_REVISION` 8.
  Agent picks: Hanachirusato counts summons of both sides; Midare Ranzan's Normal Attack is its
  prepared skill, so it raises no skill triggers; Sesshou Sakura's +1 lives in `COUNTER`; Seamless
  Shield's heal on leaving rides on Baizhu's Burst script, so it needs Baizhu alive; Shooting Star
  keeps Night Stars in `COUNTER` and starts at 1 for the skill that made it; Lynette's Overawing
  Assault comes only with the heal; Urgent Neko Parcel fires on switching away from Kirara; Jeht's
  row lists one script twice, so its counting trigger lives in its second script. Yelan (246) and
  Lynette (248) wait on Mamere's pool, Kuki Shinobu (254) on Invalidation, and 255 on, then the NPC
  guests, stay refused (`SetupError::Unplayable`).
- [11-24-2026] (09:55:53) Stage 3 wave 6 (`feat/gcg-engine-wave5-vocabulary`): 663 scripts make
  the decks of weekly guests 255, 257 to 259 and 262 playable; the vocabulary is under "Wave 6
  vocabulary (stage 3)", `RULES_REVISION` 9. Agent picks: Dazzling Polyhedron's +1 Anemo is a
  revise of its owner's Anemo damage, so its opposing combat status is never created; Impetuous
  Winds' Swirl bonus revises the Swirl skills' spread hits and leaves after the skill that swirled;
  Taroumaru spreads its Savings over fifths of the deck; Undersea Treasure and Taroumaru's Savings
  are played from the hand; a tune is heard as a discard; Kusava counts the cards in hand before it
  discards; Yun Jin's shield leaves with Spear Flourish; Flower of Paradise Lost hears its holder's
  reactions only. Fortress of Meropide's Invalidation blocks 246, 248 (Mamere's pool), 254, 256,
  260, 261, 268 and 296; 263 Freminet is next, needing draw, deck-bottom, starting deck name and
  control immunity vocabulary, then the NPC guests.
- [11-24-2026] (10:25:18) Stage 3 wave 7 (`feat/gcg-engine-wave5-vocabulary`): 755 scripts make
  every game of NPC guests 101 to 115 and the decks of weekly guest 254 playable; the vocabulary is
  under "Wave 7 vocabulary (stage 3)", `RULES_REVISION` 10. Agent picks: Invalidation shows on no
  card (the engine keeps it as a flag); the Wards keep their element and block its damage as Hydro
  Ward already did, so they never break and Broken Ward's Stun never comes; an Iai: Sheathed status
  prepares the Iai strike itself, Iai: Breathing doing nothing; Kamuna Talismans and Flowfire
  Edges spend a usage per skill that dealt their element; Craggy Greatshield takes 2 off a hit and
  one more usage for Geo; Xiao's talent discount acts twice per round; Final Frenzy hears the other
  Kairagi characters by id. NPC guests 116 to 120 and weekly guests 256, 260 and 263 on are next.
- [11-24-2026] (10:47:08) Stage 3 wave 8 (`feat/gcg-engine-wave5-vocabulary`): 832 scripts make
  every game of NPC guests 116 to 120 playable, with no new vocabulary (`RULES_REVISION` stays 10).
  Wave 7 picks undone: a Ward now loses a usage to each hit its shell element reacts with and
  blocks all damage while held, so it breaks after two and Broken Ward's Stun follows; Xiao's talent
  discount spends one Yaksha's Mask point per use. Kept: Iai: Sheathed still prepares the strike
  itself, since each Iai character has one prepare status card and Breathing re-creating it would
  refresh the card the strike then removes. Agent picks: Eremite "once per match" is a `COUNTER` on
  the character; Pyro Scorpion's negation and its Blessing count as two acts of a four-per-round
  limit; Stone Drake's Guardian Stance takes 2 off once per round, refreshed each Round Start, and
  costs the summon one usage, never the extra one for Geo; Beacon of the Reed Sea's two bonuses share
  one twice-per-round limit; Arkhe Deactivation is unscripted (no condition reads the attacker's
  tags); Aegis of Abyssal Flame has no piercing on depletion and Chains of Warding Thunder no switch
  tax. Mamere's pool (54 cards left) still blocks 246, 248, 256, 260, 261 and 296; 263 Freminet is
  next, needing draw, starting deck name, control immunity and select-from-N vocabulary.
- [11-24-2026] (11:12:26) Sweep E: the stage 3 wave 2 box is ticked; the 04:57:21 entry and
  `tests/pack_decks.rs` (`PLAYABLE_GAMES`, `GUEST_GAMES`) cover tavern games 40001 to 40005 and
  weekly guests 201 to 221.
- [11-24-2026] (11:16:32) Stage 3 wave 9 (`feat/gcg-engine-wave5-vocabulary`): 869 scripts make
  the decks of weekly guests 263 and 265 playable; the vocabulary is under "Wave 9 vocabulary
  (stage 3)", `RULES_REVISION` 11. Undone: the Mek - Pneuma are Stunned for the round after an
  Arkhe: Ousia character hits them; Aegis of Abyssal Flame deals 1 Piercing to every opposing
  character as it leaves; Chains of Warding Thunder makes the opponent's first switch each round
  cost one die more. Agent picks: Silver and Melus counts elements from entering play, each seen
  element a flag token 101 to 107; Silver and Melus and the Mega Magic Sword list one script
  twice, so their effects live in the other one; every Countdown also lists The Show Begins'
  script, so it carries the shared play effect and the discard chain; The White Glove draws on
  the End Phase that finds it at 1 usage; Rosaria's talent gives Changing Shifts for Ravaging
  Confession only, not for a created Strike Where It Hurts. Still refused: Mamere's pool (38 of
  its 104 obtainable cards unscripted: Adventure, cost and Empowerment attachments, Select,
  Simulanka, Lunar reactions, Battle Plan), so 246, 248, 256, 260, 261 and 296; 264 (Select, a
  player choice from N), 270 (Bond of Life, a rule 3 reaction), 266, 267, 268 and 269.
- [11-24-2026] (12:30:30) Stage 3 wave 10 (`feat/gcg-engine-wave5-vocabulary`): 881 scripts; Select
  is in the engine under "Wave 10 vocabulary (stage 3)", `RULES_REVISION` 12, and `open-shen-multi`
  maps `GCGOperationDiscover` onto it. Weekly guest 264 Chiori is scripted (her five dolls, the
  talent's Tamoto and second Select, Conductor's Top Hat, Eremite Teatime) but stays refused:
  Teatime's Location, Item and Food pools share Mamere's unscripted cards. Agent picks: Fighting
  With Her Eyes Shut adds 1 to any of its side's Geo DMG twice a round; Grouchy's conversion is a
  Geo Infusion on Chiori that leaves with it; Conductor's Top Hat keeps its once a round in a flag
  token. Bond of Life (rule 3 reaction), guests 266 to 270 and Mamere's pool systems are next.
- [11-24-2026] (13:20:48) Stage 3 wave 11 (`feat/gcg-engine-wave5-vocabulary`): the 7.2 client's
  discover offer is recovered statically and mapped in the protocol submodule (`GCGMsgPhaseChange`:
  the new phase at 8, the old at 11, the allowed sides at 9 and a `GCGPhaseDetail` at 14 whose
  `Discover` at 6 lists the offered guids at 4); the engine shows the offered cards and
  `open-shen-multi` sends the offer and the allowed side list. No new scripts (881); Bond of Life
  and guest 270, guests 266 to 269 and Mamere's pool systems are next.
- [11-24-2026] (13:36:25) Stage 3 hand-off after wave 11 (`feat/gcg-engine-wave5-vocabulary`), for
  the next agent, in order:
  1. Bond of Life (card 122, `Reaction_1221` to `Reaction_1223`): read rule 3's reaction rule
     text (121 to 137) from the 7.2 client and add them as built-ins in `builtin.rs`, tests first;
     then guest 270 Arlecchino (skills 13141 to 13147, Blood-Debt Directive 113141, her talent
     213141, Heart of Khvarena's Brilliance 312021).
  2. Weekly guests 266 to 269, not yet surveyed (268 also holds Mamere).
  3. Mamere's pool: 38 of the 104 obtainable Food, Location, Companion and Item cards lack
     scripts; it blocks 246, 248, 256, 260, 261, 264 (Eremite Teatime's pools) and 296. Systems
     it needs, roughly by cards: Adventure (keyword 66, `Reaction_1711`), Cost Increase and Cost
     Reduction on cards (3004, 3005), Empowerment and Untunable (3006, 3007), Simulanka, Lunar
     reactions, Battle Plan, Forbidden Knowledge, Distant Storm, Workout, Investment Plan.
  Known gaps left: Discover refresh (`GCGOperationDiscoverRefresh`) is refused, the offer's other
  five fields are unset, and a Discover reached in the End Phase waits for the next turn; the 7.2
  phase change mapping in the protocol submodule was written by hand to match its overrides and
  wants a regeneration once the 7.2 dump is at hand.
- [11-24-2026] (14:02:41) Stage 3 wave 12 (`feat/gcg-engine-wave5-vocabulary`): 916 scripts make
  the decks of weekly guests 266 Sigewinne and 270 Arlecchino playable; Bond of Life (card 122) is
  pack content, the vocabulary is under "Wave 12 vocabulary (stage 3)", `RULES_REVISION` 13. Agent
  picks: Bond of Life's whole card lives in `Reaction_1221`, the other two scripts empty; it cuts a
  heal's amount before the HP cap, so a full-HP character still spends stacks; Arlecchino's Normal
  Attack reads the target's stacks into a scratch token 120 on her and branches on 3, 2, 1 or none;
  her talent's negation is a being-hit revise kept while she holds Bond of Life, then a non-piercing
  `TakeDamage` takes one stack; Neuvillette's Sourcewater Droplet has no script, so his hidden skill
  `Char_Skill_12101_Ex_1` runs it; a Bolstering Bubblebalm runs on being drawn and is then used up
  (no discard counted); Detailed Diagnosis gives the character whose Bond of Life fully left 1
  maximum HP (and 1 HP), counted to 3 in a Detailed Diagnosis status on that character; Flowing
  Purity's +1 waits in `COUNTER` until its holder next deals damage; maximum HP gained comes with as
  much HP. Rule 3's reaction skills 121 to 137 are not built in: their 7.2 rule text (keywords 150
  to 157, game 26 only, a `PVE_ABC` mode) scales with Elemental Mastery and adds Frostbite (an ATK
  stat the engine lacks), Perpetual Burn, stacking Dendro Cores and Overloaded swapping positions,
  so game 26 stays refused.
- [11-24-2026] (14:02:41) Stage 3 hand-off after wave 12 (`feat/gcg-engine-wave5-vocabulary`), for
  the next agent, in order:
  1. Weekly guest 267 Mualani: Nightsoul points (a token of Nightsoul's Blessing, spent by Bitey
     Shark), a skill refused while its script's `play_when` fails (Surfshark Wavebreaker once in
     Nightsoul's Blessing), damage scaling with a token (Bite Target, 2 per stack), triggering a
     summon's End Phase effect (the talent, Koholasaurus, Ultimate Surfing Buddy), triggers on
     using a Technique (Demon-Warrior's Feather Mask; Techniques raise no skill triggers), a summon
     entering play (People of the Springs) and on spending Nightsoul points (Abundant Phlogiston).
  2. Weekly guest 269 Kinich: the same Nightsoul system, a skill choosing one of the user's
     characters to swap positions with, stealing the opponent's highest-cost hand card, Burning
     DMG taken by the opponent as a trigger, the nearest opposing character.
  3. Weekly guest 268 Clorinde (still blocked by Mamere): Night Vigil turning heals into Bond of
     Life, Hunter's Vigil's damage and heal capped at 4, Furina's Arkhe state switching her
     summons, the character with the least damage taken, Revelry stacks.
  4. Mamere's pool: 37 of the 104 obtainable Food, Location, Companion and Item cards lack scripts;
     it blocks 246, 248, 256, 260, 261, 264 (Eremite Teatime's pools), 268 and 296. Systems, roughly
     by cards: Cost Increase and Cost Reduction on hand cards (3004, 3005), Empowerment and
     Untunable (3006, 3007), Adventure (keyword 66), Simulanka summons and cards, Battle Plan,
     Forbidden Knowledge, Distant Storm, Workout, Nightsoul (Natlan Locations and foods).
  5. Rule 3's reaction skills 121 to 137 (game 26), as above.
  Known gaps left: Discover refresh is refused and the offer's other fields are unset (wave 11).
- [11-24-2026] (14:43:38) Stage 3 wave 13 (`feat/gcg-engine-wave5-vocabulary`): 988 scripts make
  the decks of weekly guest 267 Mualani playable; Kinich (269) is scripted in full but waits on
  Iktomisaurus' Location, Item and Food pool; 16 more of Mamere's pool cards are scripted (85 of
  104, 19 left). The vocabulary is under "Wave 13 vocabulary (stage 3)", `RULES_REVISION` 14.
  Agent picks: Bite Target keeps its stacks in `LIFE` and adds them twice, through two identical
  being-hit revises, then leaves on the hit by Mualani or Shark Missile; Sharky Surfboard spends a
  Nightsoul point only when no standby character lives to switch to; Bitey Shark leaves when the
  point count reaches 0 and takes Nightsoul's Blessing with it, so Abundant Phlogiston cannot
  restore a last point; Koholasaurus' Spiritway and Mualani's talent pick a random summon for the
  player's choice; Kinich's swap of positions with a chosen character is not modelled (no 7.2
  message for it) and his Nightsoul's Blessing stays; Grapple Link counts Burning Flame's hits as
  Burning DMG; stolen hand cards arrive as fresh copies; Calligraphy Tavern spends a usage even
  with no Simulanka summon; a Simulanka summon's `COUNTER` is its effect's size, which "+1 to its
  number of effects" raises; Forbidden Knowledge's once a round and untunable halves are not
  modelled; Stadium of the Sacred Flame's In Effect lasts 2 rounds as a duration.
- [11-24-2026] (14:43:38) Stage 3 hand-off after wave 13 (`feat/gcg-engine-wave5-vocabulary`), for
  the next agent, in order:
  1. Mamere's pool: 19 of the 104 obtainable Food, Location, Companion and Item cards lack scripts
     (`isCanObtain` cards tagged `GCG_TAG_FOOD`, `PLACE`, `ALLY` or `ITEM`, Mamere excluded). It
     blocks 246, 248, 256, 260, 261, 264 (Eremite Teatime), 268, 269 (Iktomisaurus) and 296.
     Systems, by cards: Cost Increase and Cost Reduction on hand cards (`GCG_TOKEN_COST_INCREASE`
     30, `COST_DECREASE` 31; Tideseal Stone, Frostmoon Enclave, Nightmare Omen, Silvermoon Hall),
     Adventure (keyword 66, `Reaction_1711`; Adventurers' Guild, Seymour, Bona and Cocouik, Chenyu
     Brew), Empowerment and Untunable (3006, 3007; Nasha Town, Kuuvahki Experimental Design
     Bureau), Select follow-ups (Masters of the Night-Wind, Mystique Soup, Lepine-Pauline's
     Investment Plan), preparing a skill as a trigger (Collective of Plenty's Workout, Harvest's
     Boon), a card added to the hand as a trigger (Puff Pops), Melusine Support (Serene), Lunar
     reactions and Battle Plan (Netochka), Roulette Special's four random buffs.
  2. Weekly guest 268 Clorinde (also Mamere): Night Vigil turning heals into Bond of Life, Hunter's
     Vigil's damage and heal capped at 4, Furina's Arkhe state switching her summons, the character
     with the least damage taken, Revelry stacks.
  3. Guests after 270, then rule 3's reaction skills 121 to 137 (game 26), as above.
  Known gaps left: Discover refresh is refused and the offer's other fields are unset (wave 11).
- [11-24-2026] (16:57:55) Stage 3 wave 14 (`feat/gcg-engine-wave5-vocabulary`): 1036 scripts; 13
  more of Mamere's pool cards are scripted (98 of 104, 6 left), with the vocabulary under "Wave 14
  vocabulary (stage 3)", `RULES_REVISION` 15. No new deck is playable. Agent picks: Battle Plan
  (card 172, `Reaction_1721`) is a status cutting the next skill by one die per usage; a Workout's
  heal at 3 stacks rides on Collective of Plenty's gain that reaches 3, as no trigger hears a token
  rising; a Select's offered event card (Mystique Soup's options, Lepine-Pauline's investments)
  is created as a status on the target or a combat status, runs and leaves; each investment makes
  one of its three plans at random, and Lepine-Pauline stays in play doing nothing more; the
  Energy investment removes a die by absorbing it into a scratch token; Nasha Town's 2 Physical
  DMG comes on leaving play at 0 usages, to the opposing active character; Netochka hears Lunar
  reactions 141 to 143, which no 7.2 rule enables, so it never acts.
- [11-24-2026] (16:57:55) Stage 3 hand-off after wave 14 (`feat/gcg-engine-wave5-vocabulary`), for
  the next agent, in order:
  1. Mamere's pool: 6 cards left (321031 Adventurers' Guild, 322031 Seymour, 322032 Bona and
     Cocouik and 333029 Chenyu Brew need Adventure: `Reaction_1711` and the five adventure spots
     321032, 321033, 321034, 321040 and 321042 with what they create; 322027 Serene needs the ten
     Melusine Supports 302206 to 302215 and their pools; 333030 Roulette Special needs a pick of
     random effects and has no status card of its own for its next-skill and next-damage buffs).
     Finishing it unblocks 246, 248, 256, 260, 261, 264, 268, 269 and 296.
  2. Weekly guest 268 Clorinde, as in the wave 12 hand-off.
  3. Guests after 270, then rule 3's reaction skills 121 to 137 (game 26).
  Known gaps left: Discover refresh is refused and the offer's other fields are unset (wave 11).
- [11-24-2026] (18:32:39) Stage 3 wave 15 (`feat/gcg-engine-wave5-vocabulary`): 1077 scripts; the
  last six of Mamere's pool cards and Mamere herself are scripted (all 104 pool cards), with the
  vocabulary under "Wave 15 vocabulary (stage 3)", `RULES_REVISION` 16. No new deck is playable:
  Serene's Melusine Supports (Food, Artifact, Weapon, Event and Arcane Legend pools), The Chasm and
  the Floating Dendro Fungus of Hall of a Thousand Pillars create random cards from every
  obtainable Event, Artifact, Weapon or Arcane Legend card, and 37 Events, 19 Artifacts, 19 Weapons
  and 13 Arcane Legends are unscripted. Agent picks: a spot enters at 1 Adventure Experience, its
  row's persist value; a spot that discards itself on completing leaves "Adventure Completed!"
  (card 171) as a combat status, and no Adventure acts while it is in play; `Reaction_1711` is
  empty, as the shared script of adventuring cards; Serene adds its Melusine Support at Round
  Start; the Melusine Supports draw from the whole obtainable kind (Food, Artifact, Weapon, Event,
  Arcane Legend, Companion), the official curated pools being server-only (079 GCG skill
  configs); Thirona's "super awesome" card is any obtainable Event; The Chasm completes at 10
  experience or more once two cards not in the starting deck were played that round, counted in a
  scratch token 121; Hall of a Thousand Pillars keeps its collected dice in scratch token 122;
  Reforge the Holy Blade and Roulette Special's next-hit +1 live in a copy of their own card made
  as a status on the target, its `COUNTER` at 1 so the copy's own play effect does nothing;
  Tide-Turning Sacred Lord deals its End Phase Piercing DMG to the opposing active character and
  its 3 Piercing on any leaving; Wooden Toy Sword's dice are of different elements; Topyas's
  Goodwill also hears the play of Topyas's Support that made it.
- [11-24-2026] (18:32:39) Stage 3 hand-off after wave 15 (`feat/gcg-engine-wave5-vocabulary`), for
  the next agent, in order:
  1. The random card pools behind Mamere's pool: script the 37 obtainable Event cards (331721,
     331801, 331804 to 331807, 332020, 332023, 332025 to 332027, 332029, 332043 to 332046, 332048
     to 332066), the 19 Artifacts (312017, 312024, 312026, 312027, 312029, 312033 to 312041, 312043
     to 312047), the 19 Weapons (311104, 311106 to 311109, 311111, 311112, 311205, 311208, 311209,
     311309, 311310, 311404, 311405, 311407, 311409, 311506, 311508, 311509) and the 13 Arcane
     Legends (330001 to 330004, 330006 to 330008, 330010 to 330015). Then Mamere and the adventure
     cards are playable and with them 246, 248, 264 and 269; 256, 260, 261, 268 and 296 also hold
     unscripted characters or cards of their own (Wriothesley 1111, Chevreuse 1313, Navia 1608,
     Clorinde 1211 and 1412, Illuga 1612 and their talents).
  2. Weekly guest 268 Clorinde, as in the wave 12 hand-off.
  3. Guests after 270, then rule 3's reaction skills 121 to 137 (game 26).
  Known gaps left: Discover refresh is refused and the offer's other fields are unset (wave 11);
  an Adventure that finds no spot while one is still being offered offers another.
- [11-24-2026] (21:34:31) On `fix/gcg-redraw-advance`: after the asked start reached Switch
  Hand, Confirm sent the redraw and the pack to `OnStage` came, but the client stayed on Switch
  Hand. Its redraw phase marks itself done only once the allowed map no longer lists its own
  side, and only `UpdateController` changes that map inside a phase. Every side done with a
  shared wait now sends it (Draw step). Test
  `each_kept_opening_hand_updates_the_allowed_controllers_before_on_stage`, seen failing first;
  the golden pack count and multi's sequence tests moved with it. In-game check on the engine
  `INDEX.md`, not run.
- [11-24-2026] (22:50:47) On `fix/proto-v72-gcg-update-controller` (in-game L6-7): after Switch
  Hand the AI's pick sent `UpdateController` {1:1}, but the 7.2 field was unmapped, so the client
  got an empty update, cleared its allow map and never offered the active character choice. 7.2
  reads the update's allowed sides as a pair list at 15 (009); multi's wire now fills
  `allow_controller_list` beside the map, as for the phase change. The redraw's `MoveCard` zones
  (10 from, 4 to) and the card face (6) are mapped too. Test
  `an_update_controller_reaches_the_7_2_client_as_its_allowed_list`, seen failing first. In-game
  check on multi's `INDEX.md`, not run.
- [11-25-2026] (15:23:12) Stage 5 on `feat/gcg-engine-client-operations` (GCG-30, GCG-68):
  - Techniques from the client: multi's wire maps `GCGOperationVehicle` onto `Operation::Attack`
    (037), so the engine path above runs them. Test
    `operations_map_onto_the_engines_and_a_technique_is_an_attack`, seen failing first.
  - Reconnect history lives in multi's room, not the engine, so the AI's duel clones stay cheap;
    037 step 4 has the design.
  - Not built: Discover refresh and change-character-index (official 3.4 has neither operation
    and nothing here defines them; a human decision); skill preview results (official
    `GCGSkillLogic::doSpecificControllerSkillPreview` runs each skill, switch and hand card in
    preview mode and reports HP, reactions, tokens, card adds and removes and onstage changes;
    the engine has no preview mode yet); PvE intentions (official 3.4's controller factory makes
    only player and AI controllers, so `PVEIntentionMgr` never runs, and its adventure rule
    table and the deck's rule column are not in the 7.2 client).
- [11-25-2026] (16:30:53) Stage 5 skill preview on `feat/gcg-engine-skill-preview` (GCG-68):
  `Duel::skill_preview` runs each active skill and each switch on a clone, as official
  `doSpecificControllerSkillPreview` does under its snapshot guard, and multi sends it after the
  `NotifyCost` pack instead of the bare notify (design under Skill preview). Official's switch is
  on by default, so the bare notify is gone; an active character that cannot attack now gets no
  notify, as official. Agent picks: cards entering or leaving the hand or deck are left out of
  the added and removed lists so a preview never shows the card a draw would give; a revive is
  not counted as a heal (official's `toClient` never sets `is_revive`). Not built: hand card
  previews (`079#gcg-card-preview-flags`), `extra_info`, and the client's preview ask
  (`gcg.duel.preview`). The 7.2 client still gets only the side and the active: the preview
  lists have no recovered 7.2 numbering. Tests seen failing against `todo!()` first.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries` (GCG-68): the 7.2 client draws skill previews only from the notify's
  per-target list (PRO-298), keyed by skill and target card, so each skill preview also goes out
  there with target 0, the key a skill with no target choice is looked up by. Official 3.4 has
  no such list; the old list stays for base. `079#gcg-card-preview-flags` stays server-only:
  the 7.2 card table's flag columns match no talent card. Test seen failing first; GCG-68's
  hover check stays unticked, not run.
- [11-25-2026] (21:31:13) Stage 3 random pool on `feat/gcg-engine-random-pool-cards` (GCG-80): 80
  of the 88 random-pool Events, Artifacts, Weapons and Arcane Legends behind Mamere's pool are
  scripted, with the In Effect statuses they create (vocabulary under "Random pool vocabulary
  (stage 3)", `RULES_REVISION` 17). No weekly guest becomes playable: 246, 248, 264 and 269 wait
  on the last 8 alone, 261, 273, 281, 283, 285 and 296 on them and characters. Left, with what
  each needs: Vortex Vanquisher (a shield status check and a shield point on a combat status),
  Nature and Wisdom (a mid-turn redraw), Moon and Homeland (a remembered played card), Return of
  the Three Moons (remembered discarded cards), Art of Sleepy Meditation (its Technique pool,
  313001 and 313004 to 313010, is unscripted), Lil' Fungi's Fun-Tastic Fiesta (a hand card
  hearing monster skills, a random monster target), Fresh Wind of Freedom (an extra action after
  a defeat) and Pilgrimage of the Return of the Sacred Flame (damage events carry no amount).
  Agent picks: Cleaning Time's random basic dice are of different elements; Plan to Save the
  World arms at the next round start and fires at that round's End Phase; Fell Dragon's
  Awakening hits the opposing active character and grows LIFE and COUNTER up to 4 each; Fruits of
  Training hears a teammate's prepare on its own side only; Passing of Judgment invalidates once
  and puts two cards under the deck after each discard that round; Water and Justice's remainder
  rule as above.
- [11-25-2026] (22:27:25) Stage 3 last pool on `feat/gcg-engine-last-pool-cards` (GCG-80): the
  last 8 random-pool cards behind Mamere's pool and the Technique pool of Art of Sleepy
  Meditation are scripted (vocabulary under "Last pool vocabulary (stage 3)", `RULES_REVISION`
  18), so weekly guests 246, 248, 264 and 269 play; `tests/pack_decks.rs` runs each of their
  decks. 261, 273, 281, 283, 285 and 296 now wait on characters alone. Agent picks: Vortex
  Vanquisher's shielded bonus is its holder's damage; Nature and Wisdom's switched cards raise no
  `Draw`; Moon and Homeland keeps the played id in scratch token 120 of its second status; The
  Return counts its 2 rounds down in `COUNTER`; Lil' Fungi's Fun-Tastic Fiesta hears a tune as a
  discard, as every discard trigger does; a defeat during a fast action spends Fresh Wind of
  Freedom's usage with no extra action; the Flames of War ahead flags its round in scratch token
  120 (cleared at the End Phase) so the other side's Flames, read after it, does not also win,
  and a tie or 0 wins nothing; Flames of War (In Effect) stacks to 99; Yikes! counts the match's
  Technique plays from the start and shows no `COUNTER`; Tatankasaurus's second preparation
  follows when the first leaves with its holder still active.
- [11-25-2026] (23:24:12) Stage 3 talents on `feat/gcg-engine-talent-cards` (GCG-80): the eight
  talents of scripted characters are scripted (vocabulary under "Talent vocabulary (stage 3)",
  `RULES_REVISION` still 18); Cicin's Cold Glare waits on open question 1, the other 72 talents
  and the talent events Bullet Trick and Lunar Cycles Unending on their characters. The
  Elemental Transfiguration supports 331004 to 331013 are not scripted: they need a card heard
  from the deck as the Action Phase starts, a fixed roll of two dice of each of two elements, and
  their 20 created Blessing supports. Agent picks: Genesis of Starsigns (In Effect) does not
  stack, a second grant refreshes it; The Overflow's Burst replaces a Prayer of the Crimson Crown
  already in play with its own; Heir to the Ancient Sea's Authority hears reactions its side's
  characters set off, not its summons'; Sparkborne Magic's 2 Pyro is a hit of its own after the
  Charged Attack; Phantasmal Nocturne's Electro-related reactions are 103, 104, 105, 110, 114 and
  117, as the Hydro-related list of Prophecy of Submersion; Surge of Lightning lends The Wolf
  Within with 1 round and its +1 counts only while Razor holds one; Silver Isotoma starts at 2
  usages, a second summon refreshes it to 2, and only a newly entering Solar Isotoma creates it.
- [11-26-2026] (00:19:10) Stage 3 guest characters on `feat/gcg-engine-guest-characters` (GCG-80):
  Wriothesley, Chevreuse, Navia, Clorinde, Zhongli and their talents are scripted, and Cicin's
  Cold Glare on the assumption under open question 1, so weekly guests 256, 260 and 261 play, as
  do the character invitation games of Wriothesley, Chevreuse, Zhongli and Navia (vocabulary under
  "Guest character vocabulary (stage 3)", `RULES_REVISION` 19 for the `max_stack` fix). Furina
  waits on a character changing its card id, so 268 and Clorinde's invitation games stay refused.
  Next by invitation decks: Ineffa and Aino (five rows each, both on Lunar reactions and Moonsign,
  which no 7.2 rule enables), then Xilonen, Citlali, Iansan and Lauma (three each). Agent picks:
  Wriothesley's hidden passives 11114 and 11115 are empty and 11116 carries the cheaper Burst, two
  hits or heals (a heal counting only when it gives HP) taking 1 die each, counted from Round
  Start; Chilling Penalty takes a usage after each Normal Attack, its +1 and cost cut keeping it;
  the Penalty points count every hit and heal on Wriothesley, and a skill's first hit spends 3 for
  the +1; Overcharged Ball's 1 Pyro also comes when it is tuned, as every discard trigger does;
  Chevreuse's hidden skill 13135 is empty; Secondary Explosive Shells belong to the opposing side
  and hit its own switched-in character, so that side's damage bonuses could add to it;
  Vanguard's Coordinated Tactics keeps its two hits in its `COUNTER`, refreshed to 2 by each
  opposing Overloaded, and counts any own Pyro or Electro hit, summons' included; Navia discards
  at most 5 Crystal Shrapnel, one copy at a time; Crystal Shrapnel stays Physical under Geo
  Infusion, as the card is not the character; Rosula Dorata Salute and the talent draw nothing when
  the deck holds no Crystal Shrapnel; Hunter's Vigil with no Bond of Life deals no hit and heals
  nothing, and removes only Clorinde's own Bond of Life; Night Vigil converts heals of its holder
  only, before the HP cap; Dark-Shattering Flame's stacks are spent by Clorinde's next non-piercing
  hit and reset at Round Start; Petrification lasts 1 round as a duration; Dominance of Earth's +1
  counts Zhongli's every hit and own summons' Geo hits, 3 a round; Cicin's Cold Glare checks
  Cryo Cicins before their own gain in board order, so the Normal Attack that takes them to 4 deals
  no talent hit and the next skill does.
- [11-26-2026] (02:54:17) Stage 3 Nightsoul characters on `feat/gcg-engine-nightsoul-characters`
  (GCG-80): Xilonen, Citlali, Kachina and their talents are scripted (vocabulary under "Nightsoul
  character vocabulary (stage 3)", `RULES_REVISION` still 19), so weekly guests 271, 274 and 277
  play, as do the character invitation games of Kachina, Xilonen and Citlali. Iansan waits on open
  question 2, Lauma, Ineffa and Aino on Lunar reactions or Moonsign. Agent picks as listed under
  the vocabulary.
- [11-26-2026] (03:55:28) Stage 3 Mavuika on `feat/gcg-engine-mavuika` (GCG-80): Mavuika, her
  Flamestriders and her talent are scripted (vocabulary under "Mavuika vocabulary (stage 3)",
  `RULES_REVISION` still 19), so her character invitation games play; she opens no weekly guest.
  Crucible of Death and Life's Nightsoul line waits on open question 3. Agent picks as listed
  under the vocabulary.
- [11-26-2026] (04:27:42) `TokenKey::NYX_VALUE` was 25, an ordinal count past 17; the 7.2 client's
  `GCGTokenType` gives `GCG_TOKEN_NYX_VALUE` 27 (24 and 25 unused, as in the 5.8 to 7.1 dumps), so
  Nightsoul points went out under a key the client does not know. It is 27 now, and a table test
  pins every `TokenKey` to its 7.2 number. The other wire enums the engine sends agree with the 7.2
  client: `GCGCostType` (Energy 1, Same 3, Legend 6, Void 10, elements 11 to 17),
  `GCGDiceSideType`, `GCGElement` (through `die_side`), and the proto enums `GCGPhaseType`,
  `GCGReason`, `GCGActionType`, `GCGClientPerformType`, `GCGZoneType`, `GCGEndReason` and
  `GCGControllerValue`. Scripts name tokens by number, so authored scripts holding `"token": 25`
  now write a key no trigger reads; they move to 27 with it. A stored room replays differently
  under the new key, so `RULES_REVISION` is 20.
- [11-26-2026] (04:53:00) L15-3 fix on `fix/gcg-engine-draw-action-packs` (GCG-95): an effect's
  draws stay in the pack of the action running it, with reason `EFFECT`, as official
  `GCGExecEffectDraw`; only the opening, End Phase and redraw draws open a `DRAW` pack (Output,
  above). `RULES_REVISION` stays: the board is unchanged, only the packs. In-game checks under
  GCG-95 unticked.
- [11-26-2026] (06:13:21) Fix on `fix/multi-gcg-card-tags-and-skill-limits` (GCG-96 to GCG-99,
  L15-6, 037). Design: every message kind the engine emits and every `GCGCard` field checked
  against its official `toClient`; tests per finding (tag values pinned, one wire test per field
  family, a golden End Phase pack shape), the rest in-game. Built: shown cards list their tags
  (`CardTag::wire`, the 7.1 client's `GCGTagType` values, which 4.0 to 7.1 only appended to);
  `CharDie` names its controller; an effect's switch is `SelectOnStageByEffect` with its skill;
  the End Phase round change gets its own `PHASE_EXIT` pack. Left, with reasons under Output:
  `skill_limits_list`, `SkillResult.detail_list` and `before_hp`, the on-stage reasons, and the
  redraw's `DRAW` pack (CHECKLIST section 1). `RULES_REVISION` stays: only packs and fields
  change. In-game checks under GCG-96 to GCG-99 unticked.
- [11-26-2026] (06:51:03) Fix on `fix/gcg-engine-damage-revise-order` (GCG-100, GCG-101): a hit
  resolves in official `doDamage` order (Damage and reactions, steps 1 to 7): one flat sum of the
  attacker's revisions, the target's being-hit revisions and the reaction's bonus, then the summed
  multiply factors, halving, shields. Being-hit revisions and halving act only on a hit from the
  other side and take their usage even at 0; a shield gives its points up as `EFFECT`, and the
  part halving takes off counts as shield absorption. `SkillResult.details` (multi's
  `detail_list`) names the skills that changed the hit. Golden tests on hand-computed official
  results, unit and on pack cards (Illusory Bubble, Day of Resistance, Full Plate, Melt).
  `RULES_REVISION` is 20. Agent picks: `DamageAmount` reads the amount so far (base, reaction
  bonus, then each flat revision in board order); an `ElementShell` hit leaves the being-hit
  modifiers unused, as before. Pack scripts whose results change are under Open question 4.
  In-game checks under GCG-100 and GCG-101 unticked.
- [11-26-2026] (11:12:11) Stage 3 later weekly guests on `feat/gcg-engine-weekly-guests-after-270`
  (GCG-80): Sethos, Lan Yan, Mizuki, Escoffier, Dahlia, Illuga and their talents are scripted
  (vocabulary under "Later weekly guest vocabulary (stage 3)", `RULES_REVISION` still 20), so
  weekly guests 273, 278, 281, 284, 289 and 296 play, as do the six characters' invitation games.
  256, 260, 261 and 268 already played. Mika waits on open question 4; Emilie, Chasca, Heizou,
  Ifa, Ororon, Durin, Venti and Varka are not built yet. Agent picks as listed under the
  vocabulary.
- [11-26-2026] (12:00:15) Stage 3 weekly guests 272 to 294 on the same branch (GCG-80): Emilie,
  Chasca, Heizou, Ifa, Ororon, Durin and Venti are scripted with their talents (vocabulary under
  "Weekly guests 272 to 294 vocabulary (stage 3)", `RULES_REVISION` still 20), so weekly guests
  272, 275, 279, 283, 286 and 294 play, as do six invitation games. Varka (297) and Venti's
  Embrace of Winds are not built, with reasons under the vocabulary. Agent picks as listed there.
- [11-26-2026] (16:56:45) Stage 3 Moonsign weekly guests on `feat/gcg-weekly-guests-rest`
  (GCG-80): Ineffa, Aino, Flins, Lauma, Nefer and Jahoda are scripted with their talents, with
  Lunar-Charged and Lunar-Bloom as pack reaction scripts (vocabulary under "Moonsign vocabulary
  (stage 3)", `RULES_REVISION` still 20), so weekly guests 287, 290 to 293 and 295 play, as do
  the six characters' invitation games. Left: 280, 282 and 285 (Iansan, open question 2; Varesa
  and Gaming not built since every deck holding them holds Iansan), 288 (Mika, open question 4)
  and 297 (Varka). Agent picks as listed under the vocabulary.
- [11-26-2026] (18:40:45) Stage 5 PvE intentions on `feat/feature-gcg-arena-pve-pick-design`
  (GCG-68, human answer of 11-26-2026): `intention.rs`, `SeatSetup.intentions` (store field 8),
  `Field::intentions`, `Msg::PveIntentionInfo` and `Msg::PveIntentionChange`; tests watched
  failing against `todo!()` first. Agent picks: rows keyed by the starting character slot, not
  the card id (two copies of a monster); a planned side sends an info every round, empty when the
  round has no rows, as official sends one at every `Dice` phase; only an `Active` use removes an
  intended skill. Not built: mid-round regeneration, attack-block clearing, the AI following them.
- [11-26-2026] (18:36:42) Human answers applied (11-26-2026): open questions 1 and 3 confirmed as
  built, open question 2 (Iansan) and open question 4 (Mika's Soulwind) answered; on-stage
  reasons, `CharDie` and `OpponentPrevious` alone kept as built.
- [11-26-2026] (18:36:42) Stage 3 last weekly guests on `feat/gcg-weekly-guests-iansan-mika-varka`
  (GCG-80): Iansan, Varesa, Gaming, Mika and Varka are scripted with their talents, Varka from the
  live game's card text (vocabulary under "Last weekly guest vocabulary (stage 3)",
  `RULES_REVISION` still 20), so weekly guests 280, 282, 285, 288 and 297 play, as do the five
  characters' invitation games, and every weekly guest from 201 to 297 plays. Agent picks as
  listed under the vocabulary.
- [11-26-2026] (19:30:03) Official shields on `feat/gcg-engine-official-add-shield` (GCG-80, open
  question 4 on shields, answered): `AddShield` gains official `GCGEffectAddShield`'s fields and
  acts on what the multiplies and halving left, every one of the target's side in board order;
  the pack's shield scripts move to it (design under "Official shields (stage 3)"), Xingqiu's
  talent makes Rain Sword 112023, and Full Plate starts with 2 points. `RULES_REVISION` is 21.
  Agent picks as listed there. In-game checks under GCG-80 unticked.
- [11-26-2026] (20:45:53) Shield follow-ups on `fix/gcg-engine-shield-follow-ups` (GCG-80):
  Stonehide and Craggy Greatshield spend their extra usage only on a Geo hit their shield
  decreased (`Condition::DecreasedByThis`), `Shielded` and `ShieldCombatStatus` read every
  shield's own token, the basic shield counts in `LIFE` as the 7.2 client lists it, and
  Thunderbeast's Targe shields from its own `LIFE` point (design under "Shield follow-ups (stage
  3)"). Crystal Ward and Geo Elemental Equipment have no pack test: nothing creates them.
  `RULES_REVISION` is 22. Agent picks as listed there. In-game checks under GCG-80 unticked.
- [11-27-2026] (13:37:52) `feat/feature-gcg-client-recovery`: the rule row's `turnTime` located
  on the 7.2 client and read with the three pools into `RuleConfig::timers`, which `Duel::new`
  takes before `DuelSetup.timers` (Data); triggers, modifiers and shields walk official
  `foreachCardOnControllerId` from the current controller (Resolution, step 3), one pack test
  moving from 5 HP to 4; rule 3's text recovered, still refused (Rule 3 reactions (7.2)).
  `RULES_REVISION` is 23. Tests seen failing first. In-game checks under GCG-54 and GCG-58, not
  run.
- [11-27-2026] (14:51:21) `feat/feature-gcg-client-recovery` (review fixes): the End Phase now
  belongs to the first passer, as official `switchHand` turns `current` after the last pass: its
  triggers, Electric Shocks and draws go first, and round counts drop on the current side's board
  first (Phases and turns, End). `[multi.gcg.operation_timers]` is an operator override of the
  rule row's timers instead of a fallback (Phases and turns), and the rule timers are in the
  fingerprint. The element change keeps the first converter, confirmed against official (Damage
  and reactions, step 1); two lethal End Phase hits still draw (Resolution, step 5).
  `RULES_REVISION` is 24. Tests seen failing first. In-game check under GCG-48, not run.
- [11-27-2026] (19:36:42) Stage 5 PvE intentions completed on
  `feat/gcg-engine-preview-history-intentions` (GCG-68), from official `GCGMonsterController`:
  newcomers' intentions when the planned side's turn opens, the forbidden-attack drop and the
  monster seat (no dice on attacks and switches, `decide` following its intentions); design under
  "PvE intentions (stage 5)". Tests seen failing against `todo!()` first. Hand card previews
  still wait on `079#gcg-card-preview-flags`. In-game checks under GCG-68, not run.
- [11-27-2026] (20:08:18) `fix/gcg-engine-win-check-on-defeat` (GCG-105): the win check runs
  after every action, as official `onCardDie` ends the duel at once (Resolution, step 5): of two
  lethal End Phase hits the first one's side wins, the rest of the queue is dropped, and a
  `CharacterDefeated` revive no longer saves a side's last character (its test now expects the
  loss; no pack script holds one). `RULES_REVISION` is 25. Tests seen failing first. In-game
  check under GCG-105, not run.
- [11-28-2026] (08:31:42) Coverage sweep of the 17 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`). No item is a small GAP, so no code changed.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under GCG-48 to GCG-66, where their state lives (several are ticked there). The list
    now names the catalogue features.
  - STALE, removed: "Full gate from `rust.md` after each stage": every branch runs the gate
    before it merges.
  - BLOCKED, kept open: rule 3's reaction skills (the rule text is read; Automatic Artistry is
    unbuilt, GCG-65), the tavern NPC deck trees (`079#gcg-ai-trees-and-timing`, GCG-67) and the
    hand card previews (`079#gcg-card-preview-flags`, GCG-68).
  - GAP, not built: the stage 3 text map extraction and the remaining cards (GCG-81), large:
    pack repository work whose extraction is still undesigned in 018, then one card per sitting.
- [11-28-2026] (18:03:00) From 018 (human answer 2026-11-28): the stage 3 text map extraction is
  built in Open Shen as `tools/gcg-text/`, a Bun script (018, Design, "Card game text";
  PLT-179). It writes each card, character card and skill with its name and description,
  placeholders resolved (declared values from `Gcg_DeclaredValueSet` included), and the wiki's
  effect text where the 7.2 text leaves a gap. The remaining cards (GCG-81) can be authored from
  it.
- [11-29-2026] (12:59:44) H29-1 on `fix/gcg-engine-redact-hidden-henshin` (GCG-57): a Chasca
  guest's drawn Shadowhunt Shell showed a blank card face in her hand. `render_msg` redacted the
  opponent's hidden cards in `NewCard` and `CardUpdate` only, so the shell's `CardHenshin` to
  its element card went out with its id, skills and `is_show`. A henshin of a hidden hand or deck
  card now renders as a card back with no skills. Test
  `a_henshin_in_the_opponents_hand_renders_as_a_card_back`, seen failing first. In-game check
  under GCG-57, not run.
- [11-29-2026] (13:45:57) Review follow-up on `fix/gcg-engine-hidden-offer-redaction` (GCG-57): a
  `Discover` offer's cards, created in `Zone::Removed` and sent as `NewCard`, reached the
  opponent with their ids, so the opponent saw what the picker chose from. `redact` now hides
  the opponent's unrevealed cards outside every zone as it hides hand and deck cards (official
  3.4 has no `Discover`; a card outside the hand and table zones, and a new card, is
  `SHOW_STATE_HIDDEN`). `TokenChange` on a hand card stays public, as official 3.4 sends it to
  every viewer unchanged. Sweep of the other messages: `MoveCard`, `RemoveCards`, `AddCards`,
  `SelectOnStage` and the PvE intentions carry guids only, a burned overflow draw shows only to
  its owner, `CostRevise` is empty for the opponent, history renders through `render` and the
  rejoin view leaves removed cards out. Test
  `a_discover_offer_and_its_pick_show_only_to_the_picker`, seen failing first. In-game check
  under GCG-57, not run.
- [11-29-2026] (14:08:29) Review follow-up on `fix/gcg-engine-hidden-offer-redaction` (GCG-57):
  `Duel::view` left out `Zone::Removed`, so a seat back mid-`Discover` got the offer's guids in
  the history's `PhaseChange` but no card for them in `GCGDuel.card_list`. The view now keeps the
  pending `Discover` offer and no other removed card, real ids for the picker and card backs for
  the opponent; the rejoin path (`Room::ask`, `duel_snapshot`) builds `card_list` from the view
  unchanged, and the pick goes through as a plain `OpDiscover`. Tests
  `a_pending_discover_offer_is_in_the_view_and_hidden_from_the_opponent` (gcg-engine) and
  `a_picker_back_mid_discover_is_shown_the_offer_and_can_finish_the_pick` (multi), seen failing
  first. GCG-57's two-client check now names the condition card 332040's `Discover` needs. New
  in-game check under GCG-57, not run.
- [11-29-2026] (15:48:04) GCG-30 client recovery on `feat/gcg-engine-discover-refresh`: Discover
  refresh and change-character-index are Automatic Artistry's (037 "Discover refresh and
  character order (7.2)"), so the engine gains neither operation until that mode is built
  (GCG-65's prerequisite). A normal `Discover` offer keeps `is_can_refresh` and 6 unset, which
  hides the refresh button and keeps the phase-entry turn tips.
- [11-29-2026] (16:59:41) `feat/gcg-engine-heated-battle-cost-fast` (GCG-108, GCG-109):
  `DuelMode.character_statuses` (`DuelSetupBin` 7) puts a mode card on every character of both
  sides at setup, checked by `UnplayableMode` like the combat ones; Practice's and
  Reinforcements' rule scripts are built-ins from their cards' text (074 "Heated Battle Mode").
  Tests first, seen failing. In-game checks under GCG-108 and GCG-109, not run.
- [11-29-2026] (19:20:09) `feat/gcg-engine-heated-battle-cost-fast`, review fixes: `card_cost`
  takes the equip target into its event's character (Practice's Talent cut reads it through
  `EventAboutHolder`), and a revived character gets the mode's character statuses again.
  Tests first, seen failing. In-game check under GCG-108, not run.
- [11-29-2026] (22:52:21) GCG-67 on `feat/gcg-engine-official-ai`: the engine reads official
  3.4's `card_ai` XML trees per `DeckAi` row (agent pick: read in the engine, not converted in the
  pack tool), with each deck's protected priorities, the `CardAi` card plan fields and
  `GenPlayCardPlan`'s per-tag round limit; multi draws each rule's `RuleAi` think time per wait.
  Agent picks: a deck without a row keeps the built-in `default`, not the all-pass
  `default_ai.xml`; a rule without a row keeps `gcg.ai_think_ms`; `Switch`, `Subtree`,
  `ForceSuccess` and `AssignInt32` XML elements fail the load (no official file uses them);
  `targetExcludeTags` loads unread until targeted cards are planned. The pack test plays every
  scripted deck's official tree for four rounds over three seeds with every move accepted (a
  refused tree choice only warned then; see the next entry). Two in-game checks under GCG-67,
  unrun.
- [11-29-2026] (19:30:44) GCG-67 review fixes on `feat/gcg-engine-official-ai`: official target
  choice (`getPlayCardTarget` over `GCGChooseExcelConfigData` character rows, with
  `targetExcludeTags`), so the trees' artifact, weapon and talent plans fire; a switch priced for
  its own target; a missing or unreadable tree file leaves only its decks on the default; the XML
  depth limit; the monster seat's flat `monsterThinkMs`; an uncovered wait answered at once
  under `gcg.ai_think_ms` too. The pack test now runs the enemy tree alone and fails on any
  refused tree choice (it found the switch pricing), and checks that each scripted `ai_easy_1`
  deck holding equipment plays some. GCG-66's check unticked (the code behind it changed); GCG-67
  gains an equipment check and its protected-priority check names a reachable `ai_hard` duel.
  Open question 6 records the XML reader against a pack tool conversion. Tests seen failing first.
- [11-29-2026] L33-2 on `fix/multi-gcg-ai-think-time`: the rule 2 think times were not doubled;
  an elemental tuning is a move of its own with its own think, so a tuning then an attack takes
  a first-action and a later-action think. Multi now starts each think when the wait opens
  rather than at its next room pass (037 step 5), so a wait no longer runs 0.2 s past its range.
- [11-29-2026] (22:13:28) GCG-110 on `feat/gcg-engine-sprinting-stratagems`: Sprinting Stratagems'
  510401 built from its card text and the human ruling (four rolled dice and four Omni, no reroll;
  switching fast; once per round a card 2 Elemental dice less): built-ins `Card_Rule_5104011`,
  `Effect_Fix_Paimon_4` and `Effect_Fix_Random_4`, the reused `Card_Rule_5103011`, and
  `DifferentBasic` fixed faces in the Roll Phase (`fixed_faces`, one shuffle of the seven elements
  per roll). A cut that changes no cost takes no round use, as Practice's. Tests seen failing first.
  In-game: GCG-110, not run.
- [11-29-2026] (23:43:08) rv857 review of GCG-110 on `feat/gcg-engine-sprinting-stratagems`: the
  card cut tests of Sprinting Stratagems and Practice assert `OpError::CannotPay`, the roll test
  checks round 2 also skips the reroll, and
  `a_combat_defeat_under_sprinting_stratagems_passes_the_turn` pins that 510401 lacks
  Reinforcements' `Card_Rule_5103012`. Behaviour unchanged; the new test was seen failing with
  5103012 added to the test card. In-game: GCG-110, not run.
- [11-30-2026] GCG-67 on `feat/gcg-engine-gaps`: the skill AI columns, from the new optional
  `Server/Gcg/SkillAi.json` (official 3.4's `GCGSkillExcelConfig` block list, block count, block
  summon count and the per-round limit flag): the attack and switch-to-attack plans hold a blocked
  skill back, and only a character's own skill outside the flag counts toward the trees' skill
  limit (a Technique no longer does). The monster think time is 3.4's 3 s adventure delay, which
  only the pack's `RuleAi.json` lacks. GCG-67 counts as built: post-3.4 decks keep the `default`
  tree as the equal fallback (079). Tests seen failing first. In-game: one GCG-67 check, not run.
- [11-30-2026] GCG-68 on `feat/gcg-engine-gaps`: hand card previews (see "Skill preview (stage
  5)"): the flag from the new optional `Server/Gcg/CardPreview.json`, official 3.4's
  `is_need_preview` (every talent card), each flagged card played on a clone per own character
  official `isTargetValid` takes, no dice, no energy, no turn end; multi sends them as
  `play_card_list`. `play_card` now shares `checked_play` and `put_into_play` with the preview.
  GCG-68 counts as built: the PvE intention rows stay server-only data (079), now blocking only its
  checks. Tests seen failing first. In-game: one new GCG-68 check, not run.
- [11-30-2026] Build-first sprint pass on `feat/gcg-engine-gaps`: GCG-65 and GCG-81 not built.
  GCG-65's reaction skills need Automatic Artistry's Elemental Mastery, ATK and automatic turns,
  and that mode has no design (rule 3 stays refused at setup). GCG-81 is pack content: 82
  deck-buildable cards (35 characters, 36 talents, 10 supports, 1 event) still name 215
  unwritten skills, and the pack repository is outside this branch (079 "GCG skill configs").
- [11-30-2026] GCG-68 review on `feat/gcg-engine-gaps`: a hand card preview no longer fires
  `AfterPlayCard` (`put_into_play` returns its actions and only `play_card` adds the trigger);
  the refused play and the skipped per-duel played count are recorded as agent picks. Tests seen
  failing first except the refused-play pin, which holds existing behaviour. In-game: none new.
- [11-30-2026] GCG-68 on `feat/gcg-modes-tavern`: a hand card preview raises the copy's per-duel
  played count after the play resolves, as a real play does (test seen failing first). In-game:
  none new.
- [11-30-2026] GCG-65 on `feat/gcg-engine-reactions-pve`: rule 3's reaction skills 121 to 137 and
  their created cards run as built-ins ("Rule 3 reactions (7.2)"), with Elemental Mastery read
  from the character's tokens; multi refuses `PVE_ABC` games at create, as Automatic Artistry's
  turns, ATK and EM sources stay unbuilt. Tests seen failing first. In-game checks under GCG-65,
  not run.
- [11-30-2026] Review fixes on `feat/gcg-engine-reactions-pve`: a PvE intention row follows the
  character of its starting slot after a swap moves it ("PvE intentions (stage 5)"), and a
  discover refresh drops the old offer's cards. Tests seen failing first.
- [11-30-2026] GCG-81 slice 1 on `feat/gcg-engine-card-authoring`: 82 of the 637 deck-buildable
  cards named unwritten skills. Authored from their 7.2 text with the existing vocabulary (no new
  effect kind): Cryo Hypostasis, Abyss Herald: Wicked Torrents, Hydro Hypostasis, Fatui Electro
  Cicin Mage, Dvalin and Golden Wolflord, the talents Sternfrost Prism, Surging Undercurrent,
  Electro Cicin's Gleam, Rending Vortex and Beastly Corrosion, and the 17 cards they create (51
  scripts, pack content listed for the next pack; one test per kit in `pack_cards.rs`, seen failing
  first). 71 deck-buildable cards remain. Agent picks: Overwhelming Ice's pierce rides on Icespike
  Shot (its declared values hold it); Sheer Cold and Blazing Heat each remove the other as they
  enter; Golden Corrosion takes no usage when it pierces; Electro Cicin's Gleam runs the Cicin's
  own End Phase hit. Left for a later slice: Treacherous Torrent (healing the lowest HP Monster
  has no target) and Abyss Lector: Violet Lightning (its Burst reads the target's energy, which no
  condition does). In-game checks under GCG-81, not run.
- [11-30-2026] GCG-81 slice 2 on `feat/gcg-engine-card-authoring-2`: 25 more deck-buildable cards
  authored from their 7.2 text: Consecrated Scorpion, Flying Serpent, Fanged Beast and Horned
  Crocodile with Bonecruncher's Energy Block, Thunder Manifestation, Black Serpent Knight:
  Rockbreaker Ax, Black Serpent Knight: Windcutter, La Signora (and her Crimson Witch of Embers
  form), Raiden Shogun, Wanderer, Abyss Lector: Violet Lightning and Millennial Pearl Seahorse,
  their talents, and Treacherous Torrent (96 scripts, pack content listed for the next pack; one
  test per kit in `pack_cards.rs`, seen failing first). Two engine additions: the `CharacterEnergy`
  condition (Wild Thunderburst reads its target's energy) and `Heal`'s `tag` and `lowest` (the
  tagged living character with the least HP). 46 deck-buildable cards remain. Agent picks:
  - The Energy Block's one-a-round limit is its official cooldown combat status (124053), which
    counts the round's plays; with a living Consecrated Fanged Beast a second play is allowed.
  - Of a kit's two same-named passives, the hidden one holds the rule and the other is written
    empty (`Char_Skill_26044`, `Char_Skill_27056`, `Char_Skill_24037`); Pain for Pain's third
    and fourth scripts are empty, and Chain Lightning Cascade drains its point as it leaves play,
    so its third script (card 124065) is not needed.
  - Rockbreaker Ax's "shield or damage reduction" is a `GCG_TAG_SHEILD` or `GCG_TAG_SUB_HURT`
    status on an opposing character or a shield combat status; a damage-reduction combat status
    without shield points is missed, as no condition reads combat statuses by tag. "After your
    character uses a Skill" is any of the owner's characters.
  - Lightning Rod keeps its usage on the hit it raises and leaves on that hit's `TakeDamage`;
    Grieving Echo checks the rod on the same hit's `DealDamage`, which runs first.
  - Windcutter's Vanguard Momentum draws when any opposing combat status, or an opposing status
    tagged as a shield or damage reduction, leaves play.
- [11-30-2026] GCG-81 slices 1 and 2 review fixes on `feat/gcg-engine-card-authoring-2`: Surging
  Undercurrent curses on the Herald's defeat as its talent leaves play (the `CharacterDefeated`
  trigger was never heard once the talent was stripped); Grieving Echo draws on a hit's
  `DealDamage`, so the rod leaving on `TakeDamage` no longer depends on which side is current; Gales
  of Reverie marks a Windfavored Charged Attack in `BeforeSkill`, so the last usage still gives
  Descent; Swirling School of Fish's Pearl usage is a `per_round` trigger, so a round's first use
  without a Pearl no longer spends it; Vanguard Momentum also names rule 3's Swirl reactions (127 to
  130). Treacherous Torrent keeps the literal "lowest HP", an unhurt monster included. Pain for Pain
  is unchanged: every dealt hit fires `TakeDamage`, a fully shielded one included, so its token
  never stays half-armed. Defeat-path, shield, Crimson Witch, round-limit and tie tests added; the
  ones pinning a fix seen failing first. Left open: a replaced Surging Undercurrent or Chain
  Lightning Cascade still fires its leaving-play effect, as no condition tells a defeat from a
  replacement. In-game: five new GCG-81 checks, not run.
- [11-30-2026] GCG-81 slice 3 on `feat/gcg-engine-card-authoring-3`: 21 more deck-buildable cards
  authored from their 7.2 text: nine Elemental Transfiguration supports with their eighteen
  blessings, Goldflame Qucusaur Tyrant, Gluttonous Yumkasaur Mountain King, Guardian of Apep's
  Oasis, Hydro Tulpa and Hydro Hilichurl Rogue with their talents, Trails Amidst the Forest Fog
  (Ororon) and Embrace of Winds (Venti) (106 scripts, pack content listed for the next pack,
  `Char_Skill_15032` among them as a replacement; tests in `pack_cards.rs`, seen failing first).
  Engine additions: the `RemoveAura` effect (Thorn Frost and Cold Vine), the `LowestHp` target,
  and a fix: a Discover offered by a `BeforeAction` trigger now waits before that turn's action
  instead of after it. 25 deck-buildable cards remain. Agent picks:
  - A Transfiguration's first script, shared with its two blessings, fixes two dice of each of
    its elements; its second trades it for the Discover on the reactions of both reaction rows
    (101 to 117 and 121 to 137, Bloom also on Lunar-Bloom); its third is empty.
  - Overloaded: Thunderstrike's increase stops at 2, so it pierces for 1, 2, then 3 a round.
  - Wild Waves puts its In Effect status on the lowest HP character, then heals it.
  - Maximal Ferocity, Supreme Symphony and Flamelord's Blessing read the card's row cost, as no
    condition reads a card's current cost.
  - Embrace of Winds: Skyward Sonnet with the talent swaps Stormzone for 115032, as official 4.0's
    `Char_Skill_15032` does; it leaves Winds of Harmony after a switch whose cost it cut and as its
    last usage goes. Trails Amidst the Forest Fog deals its own 1 Piercing to the opposing standby
    characters (see the review fixes below).
  - Goldflame State burns and spends a usage only while its holder is active; Gluttonous Rex's
    "cannot be satiated" removes Satiated after each Food; Well Fed and Strong spends up to two
    stacks a hit.
  - An "independent" Proliferated Organism or Half-Tulpa is one of the card's four ids, an absent
    one first. Heart of Oasis (127029), created at battle start, counts the Organisms and gives the
    heart and a 1-point Shield status (301026) at four, then leaves.
  - Hydro Tulpa's hidden skills 22065 to 22068 and the slime's 1220513 are written empty; Slash of
    Surging Tides' once-a-round energy lives in the hidden 22054.
  - Not built: Overload Blessing (Pursuing Fire automatically plays the costliest hand card, which
    no effect does; Columbina's talent needs the same), Skirk (a second special energy kind),
    Columbina, Nahida, Alhaitham, Frost Operative, Wayward Hermetic Spiritspeaker, All-Devouring
    Narwhal, Emperor of Fire and Iron, Lord of Eroded Primal Fire, Azhdaha, Experimental Field
    Generator and Eremite Floral Ring-Dancer with their talents, left for a later slice.
  In-game checks under GCG-81, not run.
- [11-30-2026] GCG-81 slice 3 review fixes on `feat/gcg-engine-card-authoring-3`: `BeforeAction`
  fires once per turn opening, so a Discover or defeat it caused no longer fires it again once
  settled (Burst Scan discarded twice before). Winds of Harmony comes only from a switch whose cost
  Stormzone cut: `DecreasedByThis` also reads the modifiers a player's switch used, which an effect
  switch has none of. Turnfire counts a shield status on any own character, through the new
  `Previous` target beside `Active` and `Next`. The Half-Tulpa heal and Heart of Oasis find their
  character with the new `OwnCharacterWithSkill` target (Branching Flow 22064, Invokation of
  Propagation 27024), so the NPC Hydro Tulpa (4210) and Guardians (4705, 4706) work too. Tests
  added, each seen failing first. Left open: Trails Amidst the Forest Fog should raise the
  Electro-Charged reaction's own Piercing by 1, but Piercing takes no revise, so it stays a separate
  1 Piercing to the opposing standby characters: one more hit per character, and the wrong ones
  when the reaction lands on a standby character. In-game: three new GCG-81 checks, not run.
- [11-30-2026] GCG-81 slice 4 on `feat/gcg-engine-card-authoring-4`: 17 more deck-buildable cards
  authored from their 7.2 text: Wayward Hermetic Spiritspeaker, Eremite Floral Ring-Dancer,
  Experimental Field Generator, Frost Operative, Lord of Eroded Primal Fire, Alhaitham, Nahida and
  Emperor of Fire and Iron with their talents, and Elemental Transfiguration: Overload Blessing (63
  scripts, pack content listed for the next pack; tests in `pack_cards.rs`, seen failing first).
  Engine additions, each tested first: the `SkillDamage` count (Blood-Bonded Shadow), `side` on
  `DiscardDeckTop` (Severing Primal Fire discards from both decks), the `Tuned` condition (a tune is
  no discard for Resentment), `tag` and `except` on `DestroyCard` (Imperial Panoply) and the
  `PlayHighest` effect (Overloaded: Pursuing Fire). 8 deck-buildable cards remain. Agent picks:
  - A picked Radiant Hues enhancement becomes its owner's combat status and counts its own picks
    in its counter; each Radiant Hues played then does each enhancement once per pick. How the
    7.2 client shows these event cards once picked is unchecked (client recovery).
  - Onslaught Stance, Evasion, Spirit-Serpent's Blessing and Resentment have no script: the
    Frost Operative's passive pierces in the End Phase while the stance is held, Shock Blast skips
    an Evasion holder, the Technique spends a Blessing stack instead of a usage, and the Lord's
    passive adds the Resentment stacks.
  - Blood-Bonded Shadow reads the skill's damage before shields, Piercing and reaction hits
    included, its user's side's hits only; its "Max 5" caps each attach at 5 usages.
  - Lord of Eroded Primal Fire deals the 2, 3 and 1 its text names (its declared values are 1
    lower); its discard count is the character's counter; past ten Resentment stacks the Burst's
    Piercing stops growing.
  - Particular Field adds 1 per mirror round consumed, 0 to 3.
  - A reaction on a seeded character pierces every seeded character of that side for 1, the
    reacted one included, and spends one usage of the reacted one's Seed. The talent's Hydro part
    creates the 3-round Shrine (117033); its Pyro part sets the Shrine's counter, which the
    opposing Seeds read. Shrine of Maya adds to characters' reactions only, not summons'.
  - Imperial Panoply's "any action" is a skill, a played card, a switch, a declared end or a tune
    of its side, an effect's switch or free play left out; a shield status is one tagged `GCG_TAG_SHEILD`. Molten Mail also counts a shield
    the passive cancels. Past twenty stacks Searing Blast stops growing. Battle-Line Detonation
    heals nobody, as its text names no heal.
  - Low Gravity Background switches the side of the skill's user. Gravity Field's switch and its
    Plunging Attack bonus sit on its two scripts, so the twice-a-round limit counts plunges only.
  - Pursuing Fire counts every opposing switch, an effect's included, and counts afresh after it
    fires. `PlayHighest` plays the costliest hand card that can be played, by current cost, on
    the targets the NPC would pick, else on the first character its choice takes.
  - Hidden or effect-less scripts are written empty: `Char_Skill_23047`, `Char_Skill_23056`,
    `Char_Skill_17032_Ex_3`, `Char_Skill_17032_Ex_5`, `Char_Skill_17062_Ex_3`,
    `Char_Skill_21042_Talent_2` (Rimeflow Rapier's doubling sits on the passive) and
    `Card_Event_3310123`.
  - Not built: Skirk (the resources parser has no `GCG_COST_SKIRK_SPECIAL_ENERGY` cost kind and its
    client wire value is not recovered: client recovery), Columbina (Lunar reactions, Moondrift
    Harmony and her talent's free play of a Moondrift Harmony card), All-Devouring Narwhal (the
    devouring holds three card costs and the highest one at once, more than a card's tokens hold)
    and Azhdaha (a character gaining the skills of an absorbed element), with their talents.
  In-game checks under GCG-81, not run.
- [11-30-2026] GCG-81 slice 4 review fixes on `feat/gcg-engine-card-authoring-4`: `PlayHighest`
  plays the card on the targets the NPC picks (official `getPlayCardTarget`), else on the first
  character its choice takes (a revive's defeated one), and skips a card with none for the next
  costliest: a talent goes to its own character only, a weapon to a character wielding its type, a
  Food to the character its choice sorts first and a foe-aimed card to a foe. A free play counts as
  played once its effects resolved, as a play does, spends the match's Arcane Legend and is skipped
  once that is spent. `SkillDamage` counts only the skill user's side's hits. The new
  `PlayerAction` condition leaves out an effect's switch or free play, so Imperial Panoply hears
  only its side's own actions. A redraw or reroll granted as a turn opens is taken before that
  turn's action, as a Discover is. Tests added, each seen failing first. Agent pick: the Seed of
  Skandha belongs to the seeded side, as Beastly Corrosion does, so its Piercing and a reaction it
  sets off count for that side and its Reaction listeners hear them; server-only data would settle
  it (079). In-game: two GCG-81 checks reworded, not run.
- [12-01-2026] GCG-81 slice 5 on `feat/gcg-engine-card-authoring-5`: the last 8 deck-buildable
  cards authored from their 7.2 text: Skirk, Columbina, All-Devouring Narwhal and Azhdaha with their
  talents, with Lunar-Crystallize (`Reaction_143`), Moondrift Harmony (211) and Moondrift (212)
  (47 scripts, pack content listed for the next pack; tests in `pack_cards.rs`, seen failing
  first). Every deck-buildable card now names only written skills. Engine additions, each tested
  first:
  - `CostKind::SkirkSpecialEnergy` (`GcgCostType::SkirkSpecialEnergy` in `open-shen-resources`,
    wire 20) with `TokenKey::SKIRK_SPECIAL_ENERGY` (30) and `MAX_SKIRK_SPECIAL_ENERGY` (31):
    Serpent's Subtlety is held and spent as Fighting Spirit is, so a skill costing it is refused
    until its user holds that much (see "Mavuika vocabulary" for the client numbers).
  - `cost` on `DiscardHand`: only hand cards of that current dice cost (Void Rift, Havoc:
    Extinction).
  - `EventValue::CardCost`: the current dice cost of the event's cur card, marks counted (the
    devouring, Lightless Feeding).
  - `usages` on `BeingHitDamageRevise`: the usages one use takes (Dark Shadow's 2).
  - `filter` on `PlayHighest` and the `HandToDeckTop` effect: one random hand card a filter takes
    goes to the deck's top (Columbina's talent and Moondew Cascade).
  `RULES_REVISION` stays: each new field defaults to the old behaviour, and a skill with the new
  cost was unplayable before. Agent picks:
  - Seven-Phase Flash is Skirk's card 6605, whose kit holds Havoc: Extinction for Havoc: Ruin:
    Mutual Weapons Mentorship turns her into it (`Henshin`) and the status turns her back as it
    leaves. Its choose row names card 1116, so a second Mentorship waits until the flash ends.
    The flash spends up to 2 Subtlety as the Normal Attack it cut begins; its Cryo is official
    `Char_Skill_11054_Ex_1`, which the card row names.
  - Void Rift gives its 2 Subtlety only with its discard, and Havoc: Extinction 1 per discard:
    the hidden passive 11167 hears those discards. Reason Beyond Reason counts Superconduct,
    Frozen, Cryo Swirl and Cryo Crystallize of rules 2 and 3 (104, 106, 107, 111, 124, 126, 127,
    131). No 7.2 text creates Death's Crossing (111164), so it is not written.
  - Azhdaha's Elemental Absorption turns him into that element's form (6601 to 6604, whose kits
    add the absorbed skill) and gives a die of it whenever the form changes, the first absorption
    included; Elemental Absorption counts each element once for Decimating Rockfall's +1. Aura of
    Majesty attaches Elemental Crystallization when it set off no Crystallize (Lunar-Crystallize
    counts as Hydro). Lunar Cycles Unending's choose row names card 2602, so once Azhdaha has
    absorbed an element it cannot be played on him, as Pain for Pain cannot on the Crimson Witch;
    it gives a die of each element tag among the owner's characters, defeated ones included.
  - Deep Devourer's Domain reads a devoured card's current cost, marks counted (its description;
    its table text says original). The Max HP to come sits in its `SHIELD` token, which its table
    text shows, and goes to the Narwhal and its Anomalous Anatomy stacks in the End Phase. The
    highest devoured cost and its count sit on the Narwhal's `COUNTER_4` and `COUNTER_5`, the
    tokens its row names; Dark Shadow takes them as it enters or is summoned again and nothing
    resets them, and with nothing devoured it enters with no usage and leaves.
  - Lightless Feeding hears a discard by Starfall Shower's own script.
  - Columbina's three conversions and the match's Lunar reaction count sit on her passive 12174;
    12175 deals its 1 Electro, Dendro or Geo once a round in all; Moondew Cascade's part (12176)
    answers the Lunar reaction that brings the count to 3 or more, once a round, not her Normal
    Attack. Lunar Domain adds its 2 to the hit that sets off Lunar-Charged and sets that side's
    Thundercloud to deal 3, and each Lunar reaction takes one usage. The talent's twice a round is
    its Lunar-Crystallize part's alone. Moondrift's third effect deals its 3 Geo from the Harmony
    played.
  - Hidden or effect-less scripts are written empty: `Char_Skill_11166`, `Char_Skill_12177`,
    `Char_Skill_22044_Ex_2` and `Char_Skill_22045`. Not written: the cards nothing deck-buildable
    creates (Devourer's Instinct 122044, Devourer's Impulse 122045, Stone Facets: Elemental
    Summoning 126023, card 126024).
  In-game: seven new GCG-81 checks, not run.
- [12-01-2026] GCG-81 slice 5 review fixes on `feat/gcg-engine-card-authoring-5`, each pinned by a
  test seen failing first:
  - A second Moondrift Harmony summons Moondrift again, so its usages go back to 2, then adds its
    effect.
  - The new `FromHand` condition holds for a `Discard` whose card left the hand, by an effect or a
    tune (the event carries the zone the card left). Deep Devourer's Domain uses it, so a deck-top
    discard is not devoured.
  - `keep_omni` on `ConvertDice` leaves Omni dice alone: Havoc: Extinction converts only non-Omni
    dice.
  - Lunar Domain's Lunar-Charged sets its side's Thundercloud to deal 3: the cloud's `COUNTER`,
    which `Reaction_1731` (replaced in the next pack's scripts) deals when set, else its 2. The
    cloud keeps it once the Domain leaves, and a cloud made without the Domain deals 2.
    Lunar-Bloom's three Cost Reductions are three separate random picks, so one card can take
    more than one.
  Agent picks:
  - Ravaging Devourer with a Dark Shadow already out sets that one's power and usages from the
    devoured cards, as a first summon does ("When played" read as each summon); with nothing
    devoured it leaves.
  - "Set the DMG dealt by your Thundercloud to 3" sets the cloud's own damage; other cards' DMG
    bonuses still add to it.
  - Aura of Majesty crystallizing the element Azhdaha already holds performs an absorption that
    changes nothing, so it attaches no Elemental Crystallization (079).
  - `HandToDeckTop` goes out as the same hand-to-deck `GCGMsgMoveCard` as `HandToDeckBottom`: the
    7.2 message has no top or bottom field, so the client is not told which end.
  - Deploy order: the pack holding the slice 5 scripts needs this binary first; an older binary
    fails their new fields at script load, and no duel can start.
  `RULES_REVISION` stays: each new field and condition defaults to the old behaviour. In-game:
  four GCG-81 checks reworded, not run.
- [12-01-2026] GCG-65 and GCG-30 on `feat/gcg-engine-automatic-artistry`: Automatic Artistry
  (q372, built on the assumed answer: recovered statically and built), under "Automatic Artistry
  (7.2)". Character and card rows' starting tokens load (`ABC_*` only); a character's ATK sums
  its card and attachments, Frostbite lowering it per stack, and `Effect_ABC_Damage*` deals it;
  Elemental Mastery is the reacting side's sum; `DuelMode.automatic` runs a preparation (op 3,
  ready) and a battle of automatic turns; the setup bin carries the two new mode fields. Agent
  picks listed there; the run around the battles is server data (079 "Automatic Artistry runs").
  Tests seen failing first. In-game checks under GCG-65 and GCG-30, not run.
- [12-01-2026] GCG-65 and GCG-30 review fixes on `feat/gcg-engine-automatic-artistry`: `Elc`
  reads as Electro (skills 74051, 84051); the mode opens from activity 5230
  (`NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD`, 5201) as well as 5119; ATK is written again after each
  automatic turn; a side that cannot be replaced still hands the turn on; `RULES_REVISION` is 26.
  The client data holds no lineup, so the ATK and Frostbite checks wait on 079 "Automatic
  Artistry runs"; the EM message, the ATK statuses and 5230's watchers are listed as not built.
  Tests seen failing first. In-game checks under GCG-65 and GCG-30, not run.
- [12-01-2026] GCG-65 on `feat/gcg-engine-artistry-mastery-settle`: the battle start and each
  automatic turn send every side whose Elemental Mastery moved its new value
  (`Msg::ElementMasteryChange`, multi's `element_mastery_change`, 7.2 1884). The Automatic
  Artistry settle detail (7.2 1843) is not added: only the single-file export gives it, so it is
  a client recovery item (009 Tasks). Tests seen failing first. In-game checks under GCG-65, not
  run.
- [12-02-2026] GCG-103 on `feat/gcg-engine-pve-infinite-puzzle-rules`: Endless Swarm rules (074
  "Endless Swarm and puzzle stages"). `SeatSetup::reserve` (`ReserveCard`: id and `cond_count`,
  official `GCGWaitingCharacterInfo`): each entry enters once, in order, when its side has
  `cond_count` or fewer living characters (official `processWaitingCharacter`), turning the
  just-defeated character into it in place once its `CharacterDefeated` triggers are collected
  (full HP, no energy, aura, attachments, round or match skill uses; agent pick, official adds a
  new card). The entry sends `CardHenshin`, an HP change from 0 (`EffectRevive`, as a revive) and
  `WaitingListChange` with the entered count; it places the mode's character statuses as a
  revive does and the `ActiveOrChosen` statuses held for a fallen active one, and fires the
  card's `AddCharacter` triggers (official `triggerAllNewAddCharacters`). An active one stays
  active, and a side loses only once every character is defeated and its reserve spent.
  `FieldView::reserve` feeds the duel's `waiting_list`. `DuelSetup::last_round` ends the duel
  with `RoundLimit` after that round's End Phase (the rule limit lowered to `last_round + 1`
  when that is lower). `DuelStats::defeated_cards` lists each side's defeated cards in order.
  Both setup fields ride in `DuelSetupBin` (10) and `SeatSetupBin` (9, `ReserveCardBin`). Tests
  written with the code. In-game checks under GCG-103, not run.
- [12-03-2026] GCG-67 on `feat/gcg-engine-ai-summon-targets`: summon targets (official
  `getPlayCardSummonTarget` and `SummonCardInfoComparer`), so Quick Knit (332012), Send Off
  (332013) and 332054 are planned (see "Official trees and AI rows"). `GcgCardRow` reads the
  client card table's `tokenToShow`, kept as `CardDef::token_to_show`. Tests first: each sort,
  the fallback, a summon already chosen, a side with no summon and the live pack's summon tokens.
  In-game check under GCG-67, not run.
- [12-03-2026] GCG-103 and GCG-16 on `feat/gcg-engine-ai-deck-reserves`: the reserve entry now
  follows official `processWaitingCharacter` and `addNewCharacter` (074 "Endless Swarm duel
  rules"), replacing the in-place turn above. Once a side's fresh defeats are processed, its
  front entries enter while the side has `cond_count` or fewer living characters, each new card
  counting, so climbing counts bring several in one pass. Each is a new character card at full
  HP (`Duel::add_character`, shared with the setup), inserted just before the active character
  (last when that holds the first slot, the active index moving with it), sent as `NewCard` and
  `AddCards` (character zone, `pos` its slot, reason `Default`); one `WaitingListChange` closes
  the pass. Mode statuses and `AddCharacter` triggers stay; a fallen active one now goes through
  the die select like any defeat. `Msg::AddCards` gains `pos` (0 for every other add). Then
  official `onCardDie`'s removal: `CharacterDef::remove_after_die` (the char row's
  `isRemoveAfterDie`) takes a defeated character out of the zone in one `RemoveCards`
  (`RemoveAfterDie`) per side; a removed active one leaves `Field::active` empty and
  `Field::vacated` holding official `cur_order_index` until the pick. Reserves join at once only
  when no active character fell; otherwise a side with no living character takes its entries
  before the pick and both sides' wait for every pick (`Duel::reserve_after_pick`, run by
  `hand_turn`), the first fallen side's first. Each pass handles both sides. The zone holds at
  most four cards (`CHARACTER_ZONE_LIMIT`): an entry that finds it full is popped and dropped,
  and a side left with no living character loses. Mode statuses go on once every card of the
  pass has joined. A monster seat whose active character is a joined reserve card plays the
  tree (`Duel::plays_intentions`). `RULES_REVISION` is 27. Tests seen failing first. In-game
  checks under GCG-16 and GCG-103, not run.
- [12-03-2026] (12:20:00) On `fix/proto-v72-cmd-id-recovery`, static reading of the 7.2 client's
  enums and the card info proxy:
  - GCG-81: the 7.2 client's numbers are `GCG_COST_SKIRK_SPECIAL_ENERGY` 20,
    `GCG_TOKEN_SKIRK_SPECIAL_ENERGY` 30 and `GCG_TOKEN_MAX_SKIRK_SPECIAL_ENERGY` 31, the values
    already sent; no change.
  - GCG-65: the card's Automatic Artistry attack (`RefreshAbcCharacterAttack` and
    `RefreshDetailAbcCharacterAttack`) is looked up in the card's token map under 1003,
    `GCG_TOKEN_ABC_ATK`, where the engine writes it; no change. The proxy reads neither 1004 nor
    1006 (`GCG_TOKEN_ABC_ATK_DOWN`), and no named card game class loads 1006, so what Frostbite's
    shown token should hold stays a runtime read. The op 3 phase and its list's contents were not
    reached.
- [12-04-2026] (05:00:00) GCG-65 and GCG-30, static read of the 7.2 client (009 12-04):
  - The client applies `element_mastery_change` whenever it arrives, so the battle start and
    per-turn sends fit. At duel load it takes each side's Elemental Mastery from the 7.2
    `GCGPlayerField` uint32 at 62, which base lacks; mapping it would let a duel open with it.
  - Op 3's list is the character zone's card guids after the swap, gated client-side only by the
    phase's `allow_controller_map`; the preparation-only, guid build fits. The refresh count is
    read only from the player field's 623, and no client code reads the overall table's columns,
    so which column holds it stays with 079 "Automatic Artistry runs".
- [12-04-2026] (03:10:00) C-9 (GCG-80): after Seats Sacred and Secular the 7.2 table kept drawing
  the summon as Salon Members. Static reading of the 7.2 client: the `card_henshin` handler takes
  the new id from the card's token 18 (`GCG_TOKEN_HENSHIN_CARD_ID`) and the card view draws by
  that token, falling back to its recorded id. `henshin_card` now sets token 18 to the new id
  (`TokenKey::HENSHIN_CARD_ID`), back to the old id on the switch back; unit-tested in
  `henshin_turns_the_owners_cards_into_their_pair_keeping_what_they_hold`. GCG-80's check is
  fixed for rerun, not run.
- [12-04-2026] (03:20:00) C-12 (GCG-71): Lepine-Pauline's Select offer never closed on the 7.2
  table; C-12 saw `phase_change` out of Discover leave it open. Static reading of the 7.2 client:
  the offer page is finished by its `GCGMessage` case 230 handler (0x149F3C670), `discover_end`,
  three uint32s: 11 (not read by the handler, the controller in other dumps), 3 (kept, never
  read) and 6, the card guid it hands to the discover page. Base and v72 lacked
  `GCGMsgDiscoverEnd` then.
- [12-04-2026] (04:20:00) C-12 built: base gains `GCGMsgDiscoverEnd` (`discover_end` 40, the
  controller and the card guid), v72 maps it at 230 with 11 and 6 (protocol repository); 3 stays
  unmapped. `Msg::DiscoverEnd` goes out as it, and `discover` emits it with the picker and the
  picked guid. Agent pick (assumption): it opens the pick's pack, before the created card and the
  Select trigger, since the client finishes the offer page on it; its place is not recovered.
  Both sides get it as is. Unit-tested in
  `a_pick_opens_its_pack_with_the_discover_end_naming_the_picked_card` and multi's
  `a_discover_end_names_the_picker_and_the_picked_card`. GCG-71's check is fixed for rerun, not
  run.
- [12-04-2026] (10:30:00) R-3 rerun: guide game 30101 stalled on an empty Switch Hand. Its decks
  (30001, 30101) hold no action cards in 3.4 or 7.2, so the data is not stripped; official
  `GCGPhaseDraw` marks a side with an empty deck done and allows nobody under the game row's
  `isIgnoreRedraw`, and `GCGPhaseStart` skips the shuffle under `isIgnoreDeckShuffle`. Built:
  `DuelMode::skip_redraw` and `keep_deck_order` (setup bin fields 11 and 12), a side with an
  empty deck never redraws, and with no side redrawing the start goes from `Draw` to `OnStage`.
  `RULES_REVISION` is 28. Agent pick: the 7.2 game row's two scrambled flags `CMPDMHLLKPF` and
  `PPJGIDMKFIE` are read as `isIgnoreDeckShuffle` and `isIgnoreRedraw` in that order; which is
  which is not recovered, and every 3.4 and 7.2 row sets both or neither. The guide games'
  starting field cards and preset active characters are server-only
  (`079#gcg-game-opening-setup`). Tests seen failing first except multi's
  `a_guide_game_keeps_its_deck_order_and_dealt_hands`. In-game checks under GCG-113, not run.
- [12-04-2026] (14:30:00) C-21 (GCG-71): after the C-12 fix the 7.2 table closed the offer but
  kept the picked card big in the middle and hung the turn; the server had placed the pick as a
  new guid. Static reading of the 7.2 client: the `discover_end` message object (0x149F3C470)
  hands its picked guid list to the discover page, which then holds that card on the table; the
  7.2 discover effect kinds (`GCG_DISCOVER_EFFECT_ADD_TO_HAND`, `ADD_TO_ONSTAGE`, `ADD_TO_DECK`)
  name moving the offered card. Built: `discover` places the picked guid itself through
  `create_card` (`Created::picked`, `NewCard` and `AddCards` as official `moveCard` shows a known
  card) and drops the unpicked ones from the duel without a message, as a refresh does.
  `RULES_REVISION` is 29. Agent picks: no `RemoveCards` for the unpicked cards (they are in no
  zone); a pick that refreshes a copy already there, or meets a full zone or hand, stays outside
  every zone, which official does not show. Tests seen failing first:
  `a_pick_places_the_offered_card_itself_and_drops_the_unpicked_ones`,
  `a_pick_into_the_hand_moves_the_offered_card_there`. In-game check under GCG-71, not run.
- [12-04-2026] (14:30:00) C-17 (ACC-313): `gcg dice` left the old dice on the 7.2 table, since its
  `AddDice` named only the changed slots and the client empties a slot only when told. Official
  GM `setDice` names every slot up to the dice limit, `INVALID` past the new dice, and the whole
  old vector as `before_dice_map`; wire now does so for a `GCG_REASON_GM` change. Seen failing
  first: multi's `a_gm_dice_change_names_every_slot_with_the_emptied_ones_invalid`. In-game check
  under ACC-313, not run.
- [12-04-2026] (14:30:00) C-20 (ACC-313): `GmChange::AddHand` (official GM `HAND`,
  `onGMCreateHand`) adds a hand card (store bin field 14, transport `GcgGmHand`); 034's
  `gcg hand <card_id>` sends it. Unit-tested in gcg-engine's
  `a_gm_hand_card_joins_the_operators_hand_as_a_new_card` and
  `a_gm_hand_card_is_refused_when_unknown_or_the_hand_is_full` (written with the code, not seen
  failing first) and game's `gcg_hand_takes_one_card_id` (seen failing first). In-game check under
  ACC-313, not run.
- [12-04-2026] (16:00:00) C-21 review (GCG-71): a pick that `create_card` could not place
  (copy refreshed, summon, support or hand full, no living status target) still sat on the 7.2
  table with no message after `DiscoverEnd`. `burn_pick` now sends it as a burned overdraw
  (`MoveCard` from `Removed`, `failed` naming it); the card stays in `Zone::Removed`, so no
  operation list changes outcome and `RULES_REVISION` stays 29. Agent pick: the overdraw shape,
  the one the engine already sends for a card with no room. Tests seen failing first:
  `a_pick_whose_summon_is_already_out_burns_the_picked_card`,
  `a_pick_into_a_full_hand_burns_the_picked_card`. In-game check under GCG-71, not run.
- [12-04-2026] (16:00:00) C-17 review (ACC-313): the opponent's copy of a GM `AddDice` comes
  with `before` and `after` emptied, so wire's every-slot map sent it 16 `INVALID` slots, which
  may show the operator with no dice. A GM change with both sides empty now sends an empty
  `dice_map`. Seen failing first: multi's `the_opponents_copy_of_a_gm_dice_change_names_no_slot`.
  In-game check under ACC-313, not run.
- [12-04-2026] (16:00:00) C-20 review (ACC-313): `gcg hand` took any catalog id, though its usage
  names an action card. `GmChange::AddHand` now refuses anything but an Event, Modify or Assist
  card; official `onGMCreateHand` checks only the hand size, so this is stricter than official on
  a tester command. No `AddHandCard` trigger fires, as official `onGMCreateHand` fires none (its
  `addNewCard`, cost revise and message pack only). Unmerged before this, so no logged room holds
  a refused change and `RULES_REVISION` stays 29. Seen failing first: gcg-engine's
  `a_gm_hand_card_is_refused_unless_it_is_an_action_card`. In-game check under ACC-313, not run.
- [12-04-2026] (18:45:00) C-29 (GCG-71): after C-25 every Select pick still hung the 7.2 table
  (Lepine-Pauline and Chiori's Fluttering Hasode alike). Static reading of the 7.2 client: the
  `discover_end` message hands the picked guid to the offer page, which shows the picked card
  and animates each unpicked offer off by itself; the phase change message waits, before it
  leaves a phase, until that phase's page reports ready, and the Discover page reports not ready
  for as long as the local seat is still allowed in the phase's allow map, which only
  `update_controller` rewrites. The pick pack left Discover with the picker still allowed, so
  the queue stopped there. Built: `discover` frees the picker's seat (`done_waiting`, an empty
  `UpdateController`, official `notifyControllerDone`) right after `DiscoverEnd`; no
  `RemoveCards` for the unpicked offers, which are in no zone. No operation list changes outcome,
  so `RULES_REVISION` stays 29. Agent pick: the seat is freed after `DiscoverEnd`, not before it;
  either reaches the client before the phase change. Seen failing first:
  `a_pick_frees_the_pickers_seat_before_the_phase_leaves_discover`. In-game check under GCG-71,
  not run.
- [12-05-2026] (07:40:00) In-game C-37 and C-38 (`fix/gcg-support-zone-and-lithic-shield`).
  C-37: supports the player played from the hand never showed in their own support zone; the 7.2
  client keeps the card's proxy inactive after a `MoveCard` from `Hand` to `Assist`, while the
  supports it learns of through `AddCards` show (the Lepine-Pauline plans under GCG-72). Official
  `GCGActionPlayCard::exec` takes the card out of the hand with `delCard` (`RemoveCards`, reason
  `PLAY_CARD`), deletes a replaced support, then `addCard`s it to the assist zone, whose notify is
  `AddCards` with `pos` the card's index in the zone. Built: `Placement::Support` emits exactly
  that, after the revealing `CardUpdate`; equipment follows in the entry below. Seen failing first:
  `a_played_support_leaves_the_hand_and_is_added_at_its_support_slot`. C-38: Lithic Spear's
  Shield absorbed nothing because the pack's `Card_Weapon_3114021` sets `SHIELD` 2 on the weapon
  itself, which carries no `AddShield` (Official shields, above: only an `AddShield` absorbs).
  Official Lithic Spear runs three `CreateModifyCard` effects of status 301101 on the holder,
  gated on 1, 2 and 3 Liyue characters, each adding one point of the status's `GCG_TOKEN_LIFE`
  up to 3; 301101's own `_Attached_LifeAsShield` absorbs with `LIFE`, so the engine needs no
  change. The script lives in the pack, outside this change: its fix is three `Conditional`s on
  `CharactersWithTag` `GCG_TAG_NATION_LIYUE` `Ge` 1, 2 and 3, each a `CreateCard` of 301101 with
  `place` `Status` on `Character`, `usage` 1 and `max_stack` 3. The pack test
  `lithic_spear_puts_a_shield_status_on_its_holder_per_liyue_member` fails on the live pack and
  passes on one carrying that script. In-game checks under GCG-73, GCG-74 and GCG-76, not run.
- [12-05-2026] (13:45:00) Zone `pos` and equipment play, as official 3.4
  (`fix/gcg-support-zone-and-lithic-shield`). Official `GCGCardZone::addCard` sends the zone's
  size before the push as `pos`, and `addNewCard` its size after less one, the same index; the
  modify zone's `GCGMsgModifyAdd` carries it too. Created supports, summons and combat statuses,
  a support moved to the other side, a status created or moved onto a character and a played
  equipment now send that index (`ModifyAdd` gained `pos`); hand and deck adds still send 0.
  Official plays equipment as `delCard` from the hand (`RemoveCards`, `PLAY_CARD`), the slot's
  old equipment leaving in `preAddCard`, then `addCard` to the holder's modify zone (`ModifyAdd`),
  with no `MoveCard`; `place` now emits the hand `RemoveCards` once for every placement. Preview:
  official `onAddCard` records every add outside the modify zone during a snapshot, and the
  modify zone records its own, so an `AddCards` to the assist zone counting as added is kept.
  Seen failing first: `a_created_support_is_added_after_the_supports_already_out`,
  `transfer_to_opponent_adds_the_support_after_the_opponents_supports`,
  `a_created_status_is_added_after_its_holders_attached_cards`,
  `a_played_equipment_leaves_the_hand_and_is_added_after_its_holders_cards`. The equipment checks ticked before (GCG-67, GCG-71, GCG-80, GCG-101) and the Lepine-Pauline
  plan check are unticked for a rerun. The Lithic Spear pack test stays without `#[ignore]`: the
  fixed pack script lands as wave108 in the same gate as this branch.
- [12-05-2026] (15:42:00) Hand and deck `pos` (`fix/gcg-engine-add-cards-pos`). Official 3.4 has
  no hand override of `GCGCardZone::addCard`, so a hand `AddCards` carries the same index as every
  other zone: the hand's size before the push. A card created in the hand, returned to it or added
  by the GM `HAND` command now sends that. A card created in the deck keeps `pos` 0: official 3.4
  adds deck cards with no notify at all, so no deck `AddCards` exists to copy, and the slot of a
  randomly inserted card must not reach either seat. Draws and hand-to-deck moves are `MoveCard`,
  which has no `pos`. Seen failing first: `a_card_created_in_hand_is_added_after_the_cards_held`,
  `a_card_returned_to_hand_is_added_after_the_cards_held` and the GM hand test. The ticked checks
  that create or add a hand card (ACC-313's `gcg hand`, GCG-71's Lepine-Pauline pick, GCG-73's
  Lightning Stiletto, GCG-80's Furina, Clorinde invitation and Mavuika talent) are unticked for a
  rerun; the deck-only ones (GCG-57's Chasca shells, GCG-73's Bubblebalm, GCG-77's Freminet) keep
  their ticks.
- [12-06-2026] On `fix/feature-vintage-hunt-start`, C-44 (after Reptilian Rage with two Energy
  Blocks the 7.2 client showed the Horned Crocodile at 12, the server at 13/13). Not changed: our
  Max HP raise sends the MAX_HP token change and then the HP one, and the client seems to clamp
  the HP change to the old Max HP. No reference holds official's card game server, so neither the
  order nor whether official sends both in one message is known; a packet set of the card settles
  it (`079#gcg-skill-configs`). GCG-81's Horned Crocodile check stays unticked.
- [12-06-2026] Max HP raise HP reason (`fix/feature-gcg-max-hp-order`, C-44). Client recovery
  (static). The 7.2 client's pack reader (0x14C2BC550) sends every perform straight to the board
  until a `UseSkill` opens a skill frame (0x14C2BB680); from there to the `UseSkillEnd`
  (0x14C2BA960) token changes are held in the skill's record (0x14C2B8D30), and a `SkillResult`
  adds a hit on its target (0x14C2BAFF0). When the skill plays (0x147826C00, and 0x147828200 per
  hit), each held HP change of a character goes through 0x14A99CA10 and is applied only when:
  - its reason is `REFRESH_LIFE_TOKEN` (28) and it changes the HP; or
  - a `SkillResult` of that skill hit the character; or
  - its reason is `EFFECT_HEAL` (11) or `EFFECT_REVIVE` (12), or `ABC_RECALCULATE` (23) with a
    change.

  Anything else is dropped (0x14A99C610 skips it), and the card keeps the `after` of the last HP
  change it applied. A heal passes on its own reason and lets no other change through: a heal
  sends no `SkillResult`. Outside a skill frame every HP change is applied whatever its reason
  (0x15278FA00), and the token store writes `after` as sent with no clamp (0x15278F3D0), so the
  order of the `MAX_HP` and `HP` changes never mattered. In C-44 each Energy Block's two heals
  (`EFFECT_HEAL`) were applied with their absolute `after`, and the HP +1 after each Max HP raise
  (`EFFECT`, no hit on the Crocodile) was dropped: the second block's heals already carried the
  first +1, so only the last +1 went missing and the card read 12 against the server's 13.
  `IncreaseMaxHp` now sends the HP with `REFRESH_LIFE_TOKEN` (`Reason::RefreshLifeToken`), after
  the `MAX_HP` change as before. Seen failing first:
  `increase_max_hp_sends_the_max_then_the_hp_as_a_life_token_refresh`. `SetHp` (Plan to Save the
  World, an End Phase trigger) and `EqualizeHp` (Water and Justice, a card play) never run inside
  a skill frame, so their `EFFECT` HP changes are applied and stay as they are; GCG-72 gains an
  unticked check for each. In-game: the GCG-81 Horned Crocodile check is reworded for a rerun,
  not run.
- [12-26-2026] `fix/gcg-engine-preset-opening`: guide level 30102 could not be finished when the
  player opened with Diluc. Its 7.3 client script (`GcgGuide_Tutorial_1_2`) has no opening choice
  step, starts on Kaeya's skill 11032 and then asks for a switch to Diluc. `SeatSetup::opening`
  (seat bin field 10) now presets a side's opening character: `OnStage` allows only the sides
  without one, and both characters go on stage together as before. Multi fills it for the player
  from the game row's `initOnstageCharacterIndex`, a server-only column the pack infers for 30102
  and 30104 (`079#gcg-game-opening-setup`). `RULES_REVISION` stays as it is, since a stored setup
  without the field plays as before. Tests seen failing first. In-game on 7.3 (GCG-113): 30102 passed
  when started from Prince; continuing into 30102 and 30104 passed on 12-31-2026 on 0.1.23 with
  `fix/gcg-tutorial-guide` and `fix/game-gcg-fresh-table` included.
- [12-29-2026] PvE intentions are planned, not replayed (`fix/s18-cards`, GCG-68). An opponent with
  rows idled in every round without one, and the other `PVE` games showed no intention.
  `ai/planner.rs` is official `PVEIntentionMgr::genIntention`; a `PVE` game's AI seat always is a
  monster (`SeatSetup.pve_rule`), reserve cards included, and `PlannedIntention` with its rows is
  gone. `RULES_REVISION` is 30, and the fingerprint covers what the planner reads of the
  `CharacterAi` and `SkillAi` rows. Tests seen failing first; in-game checks not run.
- [12-29-2026] A monster that changes its card plans again in the same round (GCG-68). La Signora
  (4103, 4104, 4105, 2102) idled for the rest of the round she turned into the Crimson Witch in, or
  for all of it when her seal broke as it started: her plan named skills the new card lacks. See
  "PvE intentions (stage 5)". `RULES_REVISION` is 31. `src/catalog/pack_opponents.rs` plays the
  monsters and bosses of the `PVE` decks, and skips a pack without the boss scripts.
  `tests/pack_monsters.rs` expects 411 games to start and fails on such a pack; the other 11 field
  card 3309. Tests seen failing first; in-game checks not run.
- [12-27-2026] `fix/gcg-engine-phase-continue`: guide level 30104 softlocked once its weapon card was
  equipped. Its next step waits for a main phase, and a fast action sent no phase message at all.
  A fast action that keeps the turn now sends `Msg::PhaseContinue` (base `GCGMsgPhaseContinue`)
  before its `UpdateController`; one interrupted by a defeat, Discover, redraw or reroll does not,
  since that phase changes back to `Main`. Agent: when the official server sends it, and in which
  pack, is not recovered. The view also shows round 0 until the first active characters are on
  stage, so the tutorials see the change to round 1; a round challenge still counts from round 1.
  Tests seen failing first. A whole duel against 30111 passed in-game before 0.1.21, and one
  against 11003 on 12-31-2026 on 0.1.23, both on 7.3 (GCG-113).
- [12-27-2026] `fix/gcg-tutorial-guide`: the guide levels' client tutorials
  (`BinOutput/GCG/Gcg_Guide`) run their steps in order, and each waits for its own trigger and
  often for one exact operation, dice included. Built from them: `SeatSetup::fixed_rolls` (seat bin
  field 11) gives a side a round's roll and reroll, filled by multi for the player in 30101, 30102
  and 30104 (`079#gcg-tutorial-dice`); and a game that keeps its deck order deals from the start of
  the list, which puts the four cards 30104 names in the opening hand. 30105 waits for a Switch
  Hand, so the pack clears its row's `PPJGIDMKFIE`; which scrambled key is the redraw stays the
  same guess. `RULES_REVISION` is 32 for the deal order. Tests seen failing first, except the setup
  bin round trip and multi's dice test. 30101, 30102, 30104 and 30105 passed in-game on 7.3, before
  0.1.21 and on 12-31-2026 on 0.1.23, both with `fix/game-gcg-fresh-table` included (GCG-113).
- [12-27-2026] `fix/gcg-lethal-hit-animation`: a hit that defeated a side's last character faded
  the card with no attack. The win check runs per action, so it dropped the queued `SkillEnd`, and
  the client holds a skill's hits until its `UseSkillEnd` (the C-44 entry above).
  `end_open_skills` now ends the running skills and reactions before `CharDie`, energy gain
  included, as official checks for the win only at a skill's end. A reaction that had not begun
  gets no end. Test seen failing first. In-game checks under GCG-115 passed
  in the duel against Sucrose (30111).
- [12-28-2026] `fix/gcg-lethal-hit-animation`: summons and statuses dealt damage with no animation,
  since only a character's skill sent `UseSkill`. `run_trigger` now opens a frame for the card's own
  skill when none is open, and `CardSkillEnd` closes it. Frames never nest: a trigger that makes a
  character use a skill (Gaming's Wushou Arts) opens none. `SetHp` now runs inside such a frame,
  where the client drops an `EFFECT` HP change, so `set_hp` (`EqualizeHp` too) sends
  `REFRESH_LIFE_TOKEN`. This replaces the C-44 entry's note that both stay as they are. Tests seen
  failing first. In-game checks under GCG-117 passed on a 7.3 client; the `SetHp` card was not
  run.
- [12-28-2026] `fix/gcg-starting-field`: every duel opened on an empty field, so a level's special
  rule never showed. `SeatSetup::starting_cards` (seat bin field 13) puts Support Cards in a side's
  zone and Talents on its characters before the first draw, with their starting tokens and without
  entry skills or `EnterPlay`. A count the card's row names wins over the script's, which includes
  the one gained by playing it: Timmie starts at 0, the only starting card where the two differ.
  Agent: the official opening's exact order is not recovered. The placement and count tests were
  seen failing first. In-game: levels 17110 and 220101 passed on a 7.3 client, and so did Timmie's
  level 11003 once the row's count was used, before which he was one too high; La Signora's hard
  level 210202 not run.
