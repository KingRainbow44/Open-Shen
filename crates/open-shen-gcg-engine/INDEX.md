# Index of `open-shen-gcg-engine/`

The card duel (Genius Invokation, plan 076) as a pure, deterministic state machine: setup, seed
and operations in, ordered message packs and an outcome out. No I/O, clock or ECS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.gcg_engine`.
- `proto/store.proto`: Room snapshot messages `DuelSetupBin`, `SeatSetupBin`, `PveRuleBin`,
  `PhaseTimersBin`, `OperationBin` and one message per operation; pinned by `proto/schema.lock`.
- `src/ai/default.json`: The built-in `default` AI tree: redraw, reroll and onstage choice
  outside Main; attack, card, switch-to-attack and tune plans in Main; else pass.
- `src/ai/mod.rs`: `decide`, the NPC's operation for a duel wait (a PvE monster's from its
  intentions, else the tree's), with the default operation whenever the choice would be refused
  (logged), and `tree_choice`, the tree's own choice before that; the property tests that the tree's own choice is never refused, with and without free
  switches.
- `src/ai/monster.rs`: The PvE monster's choice, as official `GCGMonsterController::onTick`: the
  first intended skill it has energy for, else a switch to a backstage character with one (also
  after a defeat), else the default operation.
- `src/ai/nodes.rs`: `AiAction`, the official `card_ai` action nodes and their parameter blocks
  (`CandidateParams`, `SkillPlanParams`, `CardPlanParams`, `ChangeParams`, `RebootParams`,
  `HandDiceParams`, `HandCardParams`).
- `src/ai/planner.rs`: `plan_skills`, a monster side's intentions as official
  `PVEIntentionMgr::genIntention`: `VirtualDice` spent on the living characters' skills, the
  highest priority first, and the dice of a dropped plan given back.
- `src/ai/plans.rs`: The plan manager: `Plan`, `PlanRevise`, cost pricing (`calculatePriority`,
  `calculatePayPriority`), dice choice (`payPlan`, `calSelectDiceSet`) and the plan generators,
  card plans checked against the `CardAi` row and the per-tag round limit, skill plans against
  the `SkillAi` row's summon and card blocks, switches priced for their target.
- `src/ai/targets.rs`: Official `getPlayCardTarget`: a card's character targets from its
  `GCGChooseExcelConfigData` rows (tag and condition filter, `targetExcludeTags`, sort list) and
  its summon targets (official `getPlayCardSummonTarget`, `CREATE_ORDER` and `TOKEN_TO_SHOW`);
  `choose_accepts`, official `isTargetValid` on character targets, for the hand card preview.
- `src/ai/tree.rs`: `AiNode`, `AiTree` (with the deck's protected priorities), `AiTrees`
  (`DeckAi` rows over the official XML trees, `default` fallback, one error per missing or
  unreadable file), `PhaseKind`; the built-in JSON default's include inlining with the official
  depth limit and a node limit, and the node runtime.
- `src/ai/xml.rs`: The official `Server/Gcg/Ai/*.xml` reader: `Selector`, `Sequence`, the phase
  `Condition`s and the 14 `Action`s with their `param1` to `param6`, as `parseNode` reads them,
  within the official depth limit.
- `src/catalog/mod.rs`: `CardCatalog::load` from `GcgTables`: `CharacterDef`, `CardDef` (with tags),
  `SkillDef` with `SkillRun` (parsed `Script`, generic `Effect_Damage_<Element>_<N>` skills from
  `generic_damage`, else `Unwritten`), `ReactionTable` by unordered pair and rule list,
  `RuleConfig` (hand sizes, init timeout), `DeckLimits`, NPC decks, `CardAi` and `SkillAi`
  rows, the `CardPreview` flags, each card's resolved `chooseTargetList` (`ChooseConfig`);
  `script`, `declared`,
  `is_playable` (created cards included), `unplayable`, `unrunnable_reactions`, and `fingerprint`
  (xxh3 over the defs, the skill scripts, the declared values and `RULES_REVISION`); a script
  reading a declared key its set lacks, or holding a `DamageRevise` outside a reaction skill's
  `on_use`, fails the load.
- `src/catalog/pack_cards.rs`: Under `OPEN_SHEN_TEST_PACK`: one test per random-pool Event,
  Artifact, Weapon, Arcane Legend and Technique script, per talent and per guest or GCG-81 authored
  character's skills, played on a table against the pack's catalog; golden tests of the official
  damage order on pack cards.
- `src/catalog/pack_opponents.rs`: Under `OPEN_SHEN_TEST_PACK`: the monsters and bosses of `PVE`
  decks (Rifthounds, slimes, shrooms, Abyss Mages and Lectors, Meks, Hypostases, La Signora) on a
  monster seat against three characters; skipped on a pack that leaves them unscripted.
- `src/catalog/tag.rs`: `CardTag::wire`, a tag name's client `GCGTagType` value, and the test
  pinning it.
- `src/damage/mod.rs`: `DamageElement` and `Duel::deal` in official `doDamage` order: element
  change, reaction, the flat sum (revisions, being-hit revisions, the reaction skill's
  `DamageRevise` bonus), summed multiply factors, halving, shields (each `AddShield` of the
  target's side on what is left, with official `GCGEffectAddShield`'s fields, given up as
  `EFFECT`), HP and its `TokenChange` (official `subToken`), then `SkillResult` with the skills
  that changed the hit, the reaction (`ReactionBegin`, its skill, `ReactionEnd`) and the damage
  events; the golden tests of that order.
- `src/damage/reaction.rs`: `Aura`, which element stays or reacts, and the attach tokens.
- `src/dice/mod.rs`: `Element`, `DieFace` (`GCGDiceSideType` values), `Dice` with `roll`, the
  display `sort`, `remove`, `set`, `push` and each die's client slot (kept through costs, as
  official); `Cost`, `CostKind` (`GCGCostType` values), `pay` (exact cover only) and `Payment`.
- `src/dice/rng.rs`: `DuelRng`, xoshiro256** seeded through SplitMix64, with `below` and `shuffle`.
- `src/error.rs`: `SetupError`, `OpError`, `CatalogError`, `StoreError`, `AiError`.
- `src/ids.rs`: `Controller` (`GCGControllerValue`), `CardGuid`, `CardId`, `SkillId`, `RuleId`,
  `DeckId`, `TokenKey` (client `GCGTokenType` values), `DuelTime`.
- `src/lib.rs`: Re-exports only.
- `src/ops/gm.rs`: `GmChange`, the console's changes as `Operation::Gm` (logged, so a replay repeats
  them; no client sends one, and none waits for a turn): `SetHp` (official GM `TOKEN`, capped at
  the max HP, 0 only in a Main wait, defeating as a hit does, then the turn reopens as after a
  played card), `SetDice` (official GM `DICE`, at most 16, sorted) and `AddHand` (official GM
  `HAND`, a new hand card, refused for an unknown id or a full hand), each with
  `GCG_REASON_GM` and a fresh `NotifyCost` in a Main wait; `Duel::character_by_guid`,
  `Duel::character_on` (a character of an id on one side, defeated or not) and
  `Duel::character_by_id` (the same on the own side, the other side only when it fields none).
- `src/ops/mod.rs`: `Operation` and `Duel::apply`: redraw, opening choice, reroll, attack (refused
  by `can_attack` while a `GCG_TAG_FORBIDDEN_ATTACK` card is attached, or while the skill's
  `play_when` fails; a Technique of an attached card too), play card, tune (any die, Omni and
  own element included, as official), switch, pass, die select, surrender. A refused operation
  changes nothing; an Untunable hand card is refused for tuning and an Empowered one tunes to Omni.
  A combat action or pass ends the turn (`UpdateController` allowing nobody before its pack) and
  the next turn opens with a change from `Main` to `Main`, as official `toNextPhase`.
  `preview_play` plays a hand card for a preview: no dice, no energy, no `AfterPlayCard`, no turn
  end.
- `src/phase.rs`: `Phase` (`GCGPhaseType` values), `Awaiting`, `Duel::start` (no opening redraw
  for an empty deck or under `isIgnoreRedraw`), `Duel::tick` and
  the phase steps from opening to round end (the round turning in a `PhaseExit` pack after the
  End Phase draws), round start and end phase triggers, Electric Shock after the End Phase
  triggers, the `Reroll`
  and `Redraw` phases an effect grants, a prepared skill spending its side's next turn (a
  script's `prepare` or one its creator named), and `BeforeAction` triggers as a turn opens.
  Each side done with a shared wait (redraw, opening character, reroll, defeat replacement) sends
  who is still allowed, as official `notifyControllerDone`; the change to `Dice` allows both
  sides, or none on a mode that skips the reroll, which goes from the roll to `PreMain`. Each
  Main wait sends both sides' `CostRevise` in a `NotifyCost` pack (official `notifyCost`), which
  the 7.2 client needs before it lets a skill or switch through: costs, the
  usable skill ids, each hand card's cost, the playable card ids and the face each hand card
  tunes to.
- `src/proto.rs`: The generated store messages and the schema lock test.
- `src/pve/artistry.rs`: Automatic Artistry (`PVE_ABC`): the opening, the preparation (op 3
  reorders, `Pass` starts the battle), the battle's automatic turns (left to right, Burst first,
  fallen actives replaced, `AUTO_ACTIONS_MAX`), `attack_of`, a character's ATK from its and its
  attachments' `ABC_ATK_*` tokens (live, else the row's), `mastery_of`, a side's Elemental
  Mastery (sent at the battle start and after each automatic turn when it changed), and the
  `Effect_ABC_Damage*` hits.
- `src/pve/intention.rs`: PvE intentions of a seat with a `PveRule`: each round's plan after both
  rolls (`PveIntentionInfo`), a character living since then planned with the virtual dice left
  as its side's turn opens, and a used intended skill, or the rest of a defeated or
  attack-blocked character, taken off (`PveIntentionChange`); a character about to change its
  card forgets its plan and plans again as those do; `is_monster`, the seat whose
  attacks and switches pay no dice.
- `src/pve/mod.rs`: PvE module list: Automatic Artistry and seat intentions.
- `src/resolve.rs`: The action queue: skills, effects, triggers first, usages, defeats with their
  `CharacterDefeated` triggers, `isRemoveAfterDie` characters leaving the zone, reserve cards
  joining as new characters (after the die select when an active one fell), the win check and
  the die queue.
- `src/script/builtin/`: One script per `skillJson`, in the `Server/Gcg/Skill/` schema, sorted into
  `reactions/`, `effects/` and `rules/`.
- `src/script/builtin/mod.rs`: `with_builtins`, the reaction skill scripts (Melt to Quicken, 101 to
  117), their created cards (Frozen, Crystallize, Burning Flame, Dendro Core, Catalyzing Field),
  rule 3's (121 to 137, with Catalyzing Field, Perpetual Burn, Shields, Frostbite and Dendro Core)
  and the Heated Battle Mode rules (`Effect_Fix_Paimon_8`, Practice's, Reinforcements' and Sprinting
  Stratagems' `Card_Rule_*`, `Effect_Fix_Paimon_4` and `Effect_Fix_Random_4`), loaded for any skill
  row naming one the pack lacks; a test per rule from its text.
- `src/script/effect.rs`: The `Effect` interpreter (`Duel::run_effect`), `Target` resolution, cards
  entering play (`CreateCard`, starting `LIFE` and `SHIELD`) and leaving it, `set_token` and
  `consume`; an `AttachElement` that reacts sends `NoDamageSkillResult` first, and its reaction's
  hits name that result as their origin; `Henshin` turns cards in play into their pair's other id
  in place, one `CardHenshin` each; a Nightsoul point change raises `NightsoulSpent` or
  `NightsoulGained`; a `Revive` puts the mode's character statuses back on the character.
- `src/script/mod.rs`: The `Server/Gcg/Skill/` script schema: `SkillScript` (with the declared keys
  it reads), `Duration`, `Trigger`, `TriggerPoint`, `Effect`, `Modifier`, `ReviseScope`,
  `HitScope`, `CostSlot`, `Condition`, `Value`, and `DeclaredValues`.
- `src/script/modifier.rs`: `Modifier`s in play: damage element and amount revisions with
  `HitRevision` (being-hit ones only on a hit from the other side), element shells, skill, card and
  switch cost revisions with `apply_delta`, quick switches, fixed dice (`DifferentBasic` ones of
  different random elements), extra rerolls and `NoEnergyGain`; `revise_heal` for `NoHealing` and
  `NegateHealing`, `heal_conversion` for `ConvertHealing`, `converted_reaction` for
  `ConvertReaction`.
- `src/script/trigger.rs`: `Event`, `ScriptCtx`, board order, trigger collection and runs,
  `Condition` checks and `Value` reads.
- `src/setup.rs`: `DuelSetup`, `SeatSetup` with `SeatKind` (`Built` or `Fixed`), `DeckList`,
  `FirstHand`, `PhaseTimers` (official turn time and bonus pools), `PveRule` with its
  `DiceCurve`s (what a monster seat plans with), `ReserveCard` (an Endless Swarm reserve entry),
  `DuelMode` (the game row's Heated Battle Mode combat and character statuses, `isIgnoreDicePhase`,
  `isIgnoreRedraw` and `isIgnoreDeckShuffle`) and
  `DuelSetup::last_round`.
- `src/state.rs`: `Duel` and its board: `Zone`, `Field`, `CharacterState`, `CardState`,
  `Outcome`, `DuelStats`; `Duel::new` checks decks and the mode's cards, places characters,
  shuffles (not under `isIgnoreDeckShuffle`), then puts the mode's cards in both sides' combat
  statuses and on every character; draws stop at the rule's hand limit and the rest leave play;
  only a phase draw or a redraw opens its own `Draw` pack, an effect's draws join the open one.
- `src/store.rs`: `DuelSetup` and `Operation` to and from their store messages, and the replay
  tests.
- `src/testing.rs`: `TestCatalog`, the hand-made catalog builder with scripts, card and
  character tags, AI and choose rows (tests and the `test-catalog` feature).
- `src/view/mod.rs`: `Duel::view` and `Duel::render`, redacted per viewer.
- `src/view/output.rs`: `Pack`, `Msg` (the `GCGMessage` oneof, `SkillResult` with its
  `DamageDetail`s, `NoDamageSkillResult` for an attach that reacted, `CardHenshin` with the new
  id's skills, `SelectOnStageByEffect` for an effect's switch, `CharacterOrder` for a place swap,
  `CharDie` with its controller,
  `PveIntentionInfo` and `PveIntentionChange`),
  `CostRevise`, `ActionKind`, `Reason`, `PerformKind`, `CardSnapshot`.
- `src/view/preview.rs`: `Duel::skill_preview` (official `doSpecificControllerSkillPreview`): each
  active skill, each switch and each `CardPreview` (a flagged hand card on each own character
  its choose rules take) run on a clone of the duel, read back as `PreviewResult` (HP,
  reactions from the clone's `Attach` record, tokens, cards added and removed out of hand and
  deck, effect switches).
- `tests/pack_decks.rs`: Under `OPEN_SHEN_TEST_PACK`: the starter deck and the scripted NPC decks
  (220101, tavern games 40001 to 40005, one game per deck of weekly guests 201 to 275 and 277
  to 297, every game of NPC guests 101 to 120, the invitation
  games of Candace, Wriothesley, Chevreuse, Zhongli, Navia, Clorinde, Kachina, Xilonen, Citlali,
  Sethos, Lan Yan, Mizuki, Escoffier, Dahlia, Illuga, Emilie, Chasca, Heizou, Ifa, Ororon,
  Durin, Ineffa, Aino, Flins, Lauma, Nefer, Jahoda, Iansan, Varesa, Gaming, Mika and Varka) set
  up with no unplayable
  card, and the starter deck plays four rounds against each, and against itself, over three
  seeds; each deck's official AI tree plays alone with no refused choice, and each `ai_easy_1`
  deck holding equipment plays some.
- `tests/pack_monsters.rs`: Under `OPEN_SHEN_TEST_PACK`: how many `PVE` games start, their opponents
  attacking in each of eight rounds, and each duel ending when both sides play their own choices.
