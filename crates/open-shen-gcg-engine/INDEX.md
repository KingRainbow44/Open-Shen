# Index of `open-shen-gcg-engine/`

The card duel (Genius Invokation, plan 076) as a pure, deterministic state machine: setup, seed
and operations in, ordered message packs and an outcome out. No I/O, clock or ECS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.gcg_engine`.
- `proto/store.proto`: Room snapshot messages `DuelSetupBin`, `SeatSetupBin`, `PhaseTimersBin`,
  `OperationBin` and one message per operation; pinned by `proto/schema.lock`.
- `src/ai/default.json`: The reconstructed `default` AI tree: redraw, reroll and onstage choice
  outside Main; attack, card, switch-to-attack and tune plans in Main; else pass.
- `src/ai/mod.rs`: `decide`, the NPC's operation for a duel wait, with the default operation
  whenever the tree's choice would be refused (logged); the property tests that the tree's own
  choice is never refused, with and without free switches.
  - [ ] **In-game:** challenge a tavern NPC to a card duel and play it to the end; the NPC
    redraws, rerolls, picks its characters, plays cards, switches and attacks with moves the
    client accepts, and the duel ends with a result screen.
- `src/ai/nodes.rs`: `AiAction`, the official `card_ai` action nodes and their parameter blocks
  (`CandidateParams`, `SkillPlanParams`, `CardPlanParams`, `ChangeParams`, `RebootParams`,
  `HandDiceParams`, `HandCardParams`).
- `src/ai/plans.rs`: The plan manager: `Plan`, `PlanRevise`, cost pricing (`calculatePriority`,
  `calculatePayPriority`), dice choice (`payPlan`, `calSelectDiceSet`) and the plan generators.
- `src/ai/tree.rs`: `AiNode`, `AiTree`, `AiTrees` (per-deck trees, `default` fallback),
  `PhaseKind`; include inlining with the official depth limit and a node limit, and the node
  runtime.
- `src/builtin.rs`: `with_builtins`, the reaction skill scripts (Melt to Quicken, 101 to 117) and
  their created cards (Frozen, Crystallize, Burning Flame, Dendro Core, Catalyzing Field) that
  load for any skill row naming one the pack lacks; a test per reaction from the rule text.
  - [ ] **In-game:** start a tavern card duel on a rule 2 level; the table loads and round 1
    starts instead of the challenge panel staying up with 12114.
  - [ ] **In-game:** in a duel, hit a Cryo-affected character with Pyro (or Hydro with Pyro); the
    client shows Melt (Vaporize) and the hit deals 2 more.
  - [x] **In-game:** freeze the opposing active character (Cryo onto Hydro or back); the client
    shows the Frozen status, the frozen character cannot use a skill that round, and the status
    is gone in the next round.
  - [ ] **In-game:** trigger Bloom, Quicken and Burning; Dendro Core and Catalyzing Field appear
    as your combat statuses and Burning Flame as your summon, each with the usage count the
    client expects, and the next matching hit or the End phase uses them up.
  - [ ] **In-game:** trigger Overloaded on the opposing active character; their next character
    is switched in. Trigger Crystallize twice; your shield shows 1, then 2.
- `src/builtin/`: One script per `skillJson`, in the `Server/Gcg/Skill/` schema.
- `src/catalog.rs`: `CardCatalog::load` from `GcgTables`: `CharacterDef`, `CardDef` (with tags),
  `SkillDef` with `SkillRun` (parsed `Script`, generic `Effect_Damage_<Element>_<N>` skills from
  `generic_damage`, else `Unwritten`), `ReactionTable` by unordered pair and rule list,
  `RuleConfig` (hand sizes, init timeout), `DeckLimits`, NPC decks; `script`, `declared`,
  `is_playable` (created cards included), `unplayable`, `unrunnable_reactions`, and `fingerprint`
  (xxh3 over the defs, the skill scripts, the declared values and `RULES_REVISION`); a script
  reading a declared key its set lacks, or holding a `DamageRevise` outside a reaction skill's
  `on_use`, fails the load.
- `src/damage.rs`: `DamageElement` and `Duel::deal`: element modifiers, reaction with its
  skill's `DamageRevise` bonus, damage modifiers, shields (combat statuses for the active
  character only), HP and its `TokenChange` (official `subToken`), then `SkillResult`, the
  reaction (`ReactionBegin`, its skill, `ReactionEnd`) and the damage events.
  - [ ] **In-game:** in a tavern card duel, hit the opposing active character, and let the NPC
    hit yours; the HP on the table drops on both sides by the damage shown.
- `src/dice.rs`: `Element`, `DieFace` (`GCGDiceSideType` values), `Dice` with `roll`, the display
  `sort`, `remove`, `set`, `push` and each die's client slot (kept through costs, as official);
  `Cost`, `CostKind` (`GCGCostType` values), `pay` (exact cover only) and `Payment`.
  - [ ] **In-game:** in a tavern card duel, pay a skill with dice picked from the middle of the
    column, then tune a die further down; the tune goes through and that die turns to your element.
- `src/effect.rs`: The `Effect` interpreter (`Duel::run_effect`), `Target` resolution, cards
  entering play (`CreateCard`, starting `LIFE` and `SHIELD`) and leaving it, `set_token` and
  `consume`; an `AttachElement` that reacts sends `NoDamageSkillResult` first, and its reaction's
  hits name that result as their origin.
  - [ ] **In-game:** challenge weekly guest Sigewinne (game 2661) until she uses Rebound
    Hydrotherapy and you draw the Medium Bolstering Bubblebalm; it deals 2 Hydro to your active
    character and leaves your hand at once, and her side's next draw of the Small one heals.
  - [ ] **In-game:** play Glittering Gemstones on a character; its maximum HP and its HP both rise
    by 1 on both clients.
  - [ ] **In-game:** challenge weekly guest Mualani (game 2671) until she uses Surfshark
    Wavebreaker, then switch characters; your new active character gains Bite Target, her
    Nightsoul points drop by one, and her next hit on it deals 2 more per stack.
  - [ ] **In-game:** steal a card with Kinich's talent or Yumkasaurus; the opponent's costliest
    hand card leaves their hand, a copy joins yours and the opponent draws 1.
  - [ ] **In-game:** with an opponent's active character under Cryo, use a skill that attaches
    Pyro without damage; the client shows Melt on that character and the reaction's damage.
  - [ ] **In-game:** use a skill that creates a status on your active character, then let its
    usages run out; the status appears on that character and disappears when its count reaches 0.
  - [ ] **In-game:** play Lepine-Pauline or Mystique Soup; the Select offer opens, and the
    picked card's effect runs at once and leaves no card behind.
  - [ ] **In-game:** with Collective of Plenty in play, switch characters twice; the new active
    character's Workout shows 2, then 4, with 1 HP healed as it reaches 3.
  - [ ] **In-game:** with Keqing, use Stellar Restoration with no Lightning Stiletto in hand; the card
    appears in your hand, and playing it switches to Keqing and she uses the skill.
  - [ ] **In-game:** play Lithic Spear on a Polearm character with two Liyue party members; the weapon
    shows 2 Shield points and absorbs the next hit without leaving.
  - [ ] **In-game:** challenge weekly guest Tartaglia (game 2311) and defeat the active character
    he put Riptide on; once you pick your next character, Riptide shows on it.
  - [ ] **In-game:** play Kid Kujirai; at the next round's start you gain an Omni die and the card
    moves to the opponent's support zone on both clients.
  - [ ] **In-game:** with a character defeated, play Teyvat Fried Egg on it; it comes back with
    1 HP and Satiated, and a second Fried Egg is refused that round.
  - [ ] **In-game:** play Where Is the Unseen Razor? on an equipped weapon; the weapon card is
    back in your hand and the next weapon you play costs 2 dice less.
  - [ ] **In-game:** play Bona and Cocouik with no adventure spot; the Select offer shows adventure
    spots, the picked one appears in your support zone at 1 Adventure Experience, and a Technique
    used later that round raises it to 2.
  - [ ] **In-game:** play Roulette Special on a character; it gains four buffs (heals, maximum HP,
    Battle Plan or the next hit's +1 DMG), shown on that character and the HP bar.
  - [ ] **In-game:** play Topyas's Support; you draw 2 cards, both combat status zones show
    Topyas's Goodwill, and each side's next card played draws or discards one card.
- `src/error.rs`: `SetupError`, `OpError`, `CatalogError`, `StoreError`, `AiError`.
- `src/ids.rs`: `Controller` (`GCGControllerValue`), `CardGuid`, `CardId`, `SkillId`, `RuleId`,
  `DeckId`, `TokenKey` (client `GCGTokenType` values), `DuelTime`.
- `src/lib.rs`: Re-exports only.
- `src/modifier.rs`: `Modifier`s in play: damage element and amount revisions, being-hit
  modifiers, element shells, skill, card and switch cost revisions with `apply_delta`, quick
  switches, fixed dice, extra rerolls and `NoEnergyGain`; `revise_heal` for `NoHealing` and
  `NegateHealing`.
  - [ ] **In-game:** challenge weekly guest Arlecchino (game 2701) and let All Is Ash hit you;
    your hit character and Arlecchino both show Bond of Life, and a heal on yours restores 1 HP
    less per stack while the stacks shown drop by as much.
  - [ ] **In-game:** with Arlecchino on your side holding Bond of Life, heal her with a card;
    nothing is healed, and her Balemoon Rising removes the stacks and heals 1 HP per stack.
  - [ ] **In-game:** with Klee holding Explosive Spark and an even number of dice, use her Normal
    Attack; it costs one Pyro die less, deals 1 more and Explosive Spark leaves.
  - [ ] **In-game:** summon Eula's Lightfall Sword, then use her Normal Attack and Elemental
    Skill; her energy stays put, the sword's Zeal rises by 2 each time, and at the End phase it
    deals 4 plus its Zeal and leaves.
  - [ ] **In-game:** with Wagner holding a material, equip a weapon; it costs no dice and Wagner shows one
    material less.
  - [ ] **In-game:** with Albedo's Descent of Divinity and Solar Isotoma out, switch characters
    and use a Normal Attack; it costs one unaligned die less and deals 1 more.
- `src/ops.rs`: `Operation` and `Duel::apply`: redraw, opening choice, reroll, attack (refused
  by `can_attack` while a `GCG_TAG_FORBIDDEN_ATTACK` card is attached, or while the skill's
  `play_when` fails; a Technique of an attached card too), play card, tune (any die, Omni and
  own element included, as official), switch, pass, die select, surrender. A refused operation
  changes nothing; an Untunable hand card is refused for tuning and an Empowered one tunes to Omni.
  A combat action or pass ends the turn (`UpdateController` allowing nobody before its pack) and
  the next turn opens with a change from `Main` to `Main`, as official `toNextPhase`.
  - [ ] **In-game:** challenge a tavern NPC that acts first; after its first action the client
    shows your turn, a skill and End Round both work, and after yours the NPC acts again.
  - [ ] **In-game:** with Tideseal Stone on the opponent's side, start an Action Phase; one of
    your hand cards costs one die more when played and the client cannot tune it.
  - [ ] **In-game:** with Nasha Town in play, end a round; a hand card costing 2 or more can then
    be paid with dice of any element, and tuning it gives an Omni die.
  - [ ] **In-game:** with Xianyun, use her Burst and equip the Starwicker it creates, then use
    Adeptal Assistance from the client; it heals 2, Soaring on the Wind appears, Starwicker shows
    one usage left, and the next Normal Attack deals 1 more and 1 Anemo after it.
  - [x] **In-game:** in a duel, pay a skill by selecting specific dice in the client; exactly the
    selected dice disappear and the rest keep their order.
  - [x] **In-game:** both sides choose their opening characters; the client shows round 1 before
    the dice roll.
  - [ ] **In-game:** play an event card while the opponent watches; its face shows on their
    client before it leaves the hand.
  - [ ] **In-game:** equip a second weapon on a character holding one; the old weapon leaves
    and the new one shows. Equip a talent card; its energy comes off that character and the
    character uses the talent's skill.
  - [ ] **In-game:** with Mualani in Nightsoul's Blessing, the client greys out Surfshark
    Wavebreaker and a Sharky Surfboard from Bitey Shark switches to your previous character.
- `src/output.rs`: `Pack`, `Msg` (the `GCGMessage` oneof, `NoDamageSkillResult` for an attach
  that reacted), `CostRevise`, `ActionKind`, `Reason`, `PerformKind`, `CardSnapshot`.
- `src/phase.rs`: `Phase` (`GCGPhaseType` values), `Awaiting`, `Duel::start`, `Duel::tick` and
  the phase steps from opening to round end, round start and end phase triggers, the `Reroll`
  phase an effect grants, a prepared skill spending its side's next turn (a script's `prepare` or
  one its creator named), and `BeforeAction` triggers as a turn opens. Each side done with a
  shared wait (redraw, opening character, reroll, defeat replacement) sends who is still allowed,
  as official `notifyControllerDone`; the change to `Dice` allows both sides. Each Main wait
  sends both sides' `CostRevise` in a `NotifyCost` pack (official `notifyCost`), which the 7.2
  client needs before it lets a skill or switch through: costs, the usable skill ids, each hand
  card's cost, the playable card ids and the face each hand card tunes to.
  - [ ] **In-game:** challenge a tavern NPC and, on your turn with the dice for it, use a Normal
    Attack, then an Elemental Skill, then switch characters; each is sent and resolves instead of
    "This character cannot use this Skill now", "Prerequisite(s) not met" or a dim switch button.
  - [ ] **In-game:** in a tavern card duel, on your turn with the dice for it, play an event card
    from your hand; it is sent and resolves instead of being refused.
  - [ ] **In-game:** in a tavern card duel, tune a hand card onto a die; the tuning target shows
    your active character's element instead of a no-entry sign, and the dice column changes.
  - [ ] **In-game:** start a world NPC duel fresh and press Confirm on Switch Hand without
    picking a card; the client leaves Switch Hand and asks for the active character.
  - [x] **In-game:** in a duel, reroll dice and Confirm; the reroll goes through and the action
    phase starts.
  - [ ] **In-game:** in a tavern card duel, reach round 2, Confirm the reroll without picking a
    die, then pay a skill; it resolves instead of "Elemental Dice to be spent do not exist".
  - [ ] **In-game:** with Candace, use Sacred Rite: Heron's Sanctum; Heron Shield shows 2 Shield,
    and on your next turn she uses Heron Strike by herself.
  - [ ] **In-game:** with Beidou, use Tidecaller; she shows Surf Embrace with 2 Shield, and on
    your next turn she uses Wavestrider by herself and the turn passes to the opponent.
  - [ ] **In-game:** play a card that grants a reroll in the Main phase; the reroll screen opens
    for the same side, and the duel returns to Main with that side still to act.
  - [ ] **In-game:** with operation timers configured, let a turn run past the turn time; the
    client's countdown ends where the duel times out, and the next turn's countdown is shorter by
    the overrun.
  - [ ] **In-game:** with operation timers configured, keep the opening hand while the opponent
    still chooses; your countdown disappears and theirs keeps running.
  - [ ] **In-game:** pass every round of a duel until the round limit; the duel ends with no
    winner right after round 14's End phase, the client shows the round limit result, and no
    15th round starts.
  - [ ] **In-game:** use a skill or card that adds a status lasting rounds; the status shows
    its round count, which drops each End phase, and it leaves after its last round.
- `src/proto.rs`: The generated store messages and the schema lock test.
- `src/reaction.rs`: `Aura`, which element stays or reacts, and the attach tokens.
- `src/resolve.rs`: The action queue: skills, effects, triggers first, usages, defeats with their
  `CharacterDefeated` triggers, the win check and the die queue.
- `src/rng.rs`: `DuelRng`, xoshiro256** seeded through SplitMix64, with `below` and `shuffle`.
- `src/script.rs`: The `Server/Gcg/Skill/` script schema: `SkillScript` (with the declared keys
  it reads), `Duration`, `Trigger`, `TriggerPoint`, `Effect`, `Modifier`, `ReviseScope`,
  `HitScope`, `CostSlot`, `Condition`, `Value`, and `DeclaredValues`.
- `src/setup.rs`: `DuelSetup`, `SeatSetup` with `SeatKind` (`Built` or `Fixed`), `DeckList`,
  `FirstHand`, `PhaseTimers` (official turn time and bonus pools).
- `src/state.rs`: `Duel` and its board: `Zone`, `Field`, `CharacterState`, `CardState`,
  `Outcome`, `DuelStats`; `Duel::new` checks decks, places characters and shuffles; draws stop at
  the rule's hand limit and the rest leave play.
  - [ ] **In-game:** hold 10 cards and end a round; each card drawn past 10 is shown to its
    owner, then discarded, and the opponent sees only a card back; the hand stays at 10 and the
    deck count drops by every card drawn.
- `src/store.rs`: `DuelSetup` and `Operation` to and from their store messages, and the replay
  tests.
- `src/testing.rs`: `TestCatalog`, the hand-made catalog builder with scripts and card tags
  (tests and the `test-catalog` feature).
- `src/trigger.rs`: `Event`, `ScriptCtx`, board order, trigger collection and runs, `Condition`
  checks and `Value` reads.
  - [ ] **In-game:** with Crown of Watatsumi equipped, heal your characters for 3 HP, then deal
    damage with its holder; the hit deals 1 more and the card's counter drops back.
  - [ ] **In-game:** play a card whose effect triggers a status on each side at once; the client
    shows the reactions in the order the engine resolved them, with no desync.
  - [ ] **In-game:** with Parametric Transformer in play, let either side use skills that deal
    elemental damage; its progress counts up on the card and at 3 it leaves and grants 3 dice.
  - [ ] **In-game:** with Cyno, use Secret Rite and end the round; the Pactsworn Pathclearer
    level on him rises and his Normal Attacks turn Electro from level 2.
  - [ ] **In-game:** with "People of the Springs" in play, create a summon; it enters with one
    usage more and the support shows one usage fewer.
  - [ ] **In-game:** with Koholasaurus equipped and a summon out, use Spiritway; the summon's End
    Phase effect runs at once and its usage drops.
- `src/view.rs`: `Duel::view` and `Duel::render`, redacted per viewer.
  - [ ] **In-game:** with the opponent holding cards, watch their hand area; card backs show and
    no card face is revealed until played.
- `tests/pack_decks.rs`: Under `OPEN_SHEN_TEST_PACK`: the starter deck and the scripted NPC decks
  (220101, tavern games 40001 to 40005, one game per deck of weekly guests 201 to 245, 247,
  249 to 255, 257 to 259, 262, 263, 265, 266 and 270, every game of NPC guests 101 to 120) set up
  with no unplayable card, and the starter deck plays four rounds against each, and against
  itself, over three seeds.
  - [ ] **In-game:** challenge weekly guest Kuki Shinobu (game 2541) with Fortress of Meropide in
    her support zone; after her active character takes damage or heals six times, one card in your
    hand is invalidated, and playing it takes its dice but does nothing.
  - [ ] **In-game:** against Kuki Shinobu with To Ward Weakness equipped, bring her to 0 HP; she
    stays in play at 1 HP once that round.
  - [ ] **In-game:** challenge NPC guest Patton (game 1013); the Cryo Abyss Mage starts with Cryo
    Ward and Cryo applied, and the Anemoboxer's Stormwind Barrier shields 2 while it prepares
    Avenging Squall.
  - [ ] **In-game:** against Patton (game 1013), hit the Cryo Abyss Mage twice with reactions on
    its Cryo; Cryo Ward takes all damage until then, breaks on the second, and the Mage is Stunned.
  - [ ] **In-game:** with Xiao and his talent, use the Burst, then the Elemental Skill twice; each
    costs one Anemo die less and Yaksha's Mask loses a point each time.
  - [ ] **In-game:** challenge NPC guest Maruf (game 1165); bring the Abyss Lector to 0 HP, it heals
    to 4 and Aegis of Abyssal Flame appears, and Electro Crystal Core saves the Electro Hypostasis.
  - [ ] **In-game:** challenge NPC guest Eugene (game 1175); the Eremite Sunfrost's Burst prepares
    for two actions, the second dealing 6; below 8 HP it gains Spirit of Omen's Awakening once.
  - [ ] **In-game:** challenge NPC guest Lectoure (game 1195); after Pyro Scorpion is equipped,
    Burning Assault deals 2 plus 1 per Scorpion Blessing stack, and the stacks leave.
  - [ ] **In-game:** challenge NPC guest Vienne (game 1205); Ruin Drake absorbs the first element
    that hits it, halves that element, and its Burst deals 6 of it once.
  - [ ] **In-game:** challenge NPC guest Paban (game 1185) with an Arkhe: Ousia character; after
    it hits a Mek - Pneuma, that Mek is Stunned and uses no skill until the round ends.
  - [ ] **In-game:** against Maruf (game 1165), break Aegis of Abyssal Flame; every one of your
    characters takes 1 Piercing DMG.
  - [ ] **In-game:** against Maruf with Chains of Warding Thunder summoned, switch twice in a
    round; the first switch costs 2 dice, the second 1.
  - [ ] **In-game:** challenge weekly guest Freminet (game 2631); his Pressurized Floe gives Pers
    Timer, which counts his side's draws, and Shadowhunter's Ambush cycles two hand cards after
    his next skills.
  - [ ] **In-game:** with Countdown to the Show: 3 discarded by a tune, the top deck card becomes
    Countdown to the Show: 2.
  - [ ] **In-game:** play Edict of Absolution on your active character, then get it Frozen; it can
    still use skills.
  - [ ] **In-game:** challenge weekly guest Rosaria (game 2651); Scope Out Soft Spots stacks, and
    a created Strike Where It Hurts doubles the next skill hit then leaves.
  - [ ] **In-game:** with Faruzan, use her Elemental Skill, then a Charged Attack; it costs one die
    less, deals Anemo, and the target shows Pressurized Collapse, which switches it back to active
    at the End Phase.
  - [ ] **In-game:** play Taroumaru; four Taroumaru's Savings go into your deck, and after you
    play two of them Taroumaru leaves and Taroumaru Enraged appears as your summon.
  - [ ] **In-game:** with Xinyan, use Sweeping Fervor; the highest cost card in your hand is
    discarded and Shield of Passion appears; with Central Laboratory Ruins in play its progress
    counts each discard and tune.
  - [ ] **In-game:** with Yun Jin, use Opening Flourish; she gains Shield of Swirling Clouds,
    uses Spear Flourish on her next turn by herself, and the shield leaves with it.
  - [ ] **In-game:** with Kaveh and a Dendro Core on your side, use Artistic Ingenuity; before the
    next action Burst Scan discards your deck's top card and deals Dendro equal to its cost.
  - [ ] **In-game:** challenge weekly guest Yae Miko (game 2341) and let her use her Burst with
    Sesshou Sakura out; the summon leaves, Tenko Thunderbolts appears, and as her side's next turn
    opens it deals 3 Electro to your active character and leaves.
  - [ ] **In-game:** against Yae Miko, let Sesshou Sakura reach 4 or more usages; when her side
    declares the end of its round it deals 1 Electro and its usages drop by one.
  - [ ] **In-game:** with Kazuha, use Chihayaburu on a Cryo-affected character; the team switches
    to the next character, Kazuha shows Midare Ranzan: Cryo, switching back to him is a fast
    action, and he then uses a Cryo Normal Attack by himself.
  - [ ] **In-game:** with Nilou's party of Hydro and Dendro characters, use her Elemental Skill,
    then trigger Bloom on the opponent; Bountiful Core appears as your summon instead of Dendro
    Core.
  - [ ] **In-game:** with Hanachirusato in play, let summons of either side leave play; its
    Cleansing Ritual Progress counts up to 3, and the next weapon or artifact costs 2 less and
    discards it.
  - [ ] **In-game:** challenge weekly guest Klee (game 2221); her Sparks 'n' Splash appears on
    your side and deals 2 Pyro to your active character after each of your skills, twice.
  - [ ] **In-game:** challenge The Oceanid (220101) with the starter deck; the duel loads, its
    Elemental Skills summon Oceanid Mimics of different kinds with the usages the client shows,
    and play reaches round 3 without a desync.
  - [ ] **In-game:** challenge tavern game 40003 with the starter deck; Mirror Maiden's Elemental
    Skill puts Refraction on the target, and Xiangling's Guoba acts at the End phase.
  - [ ] **In-game:** with the starter deck, use Diluc's Elemental Skill three times in one round;
    the third deals 5 (2 more than the first two).
  - [ ] **In-game:** with the starter deck, play a food card on a character, then another; the
    second is refused while Satiated shows on that character.
