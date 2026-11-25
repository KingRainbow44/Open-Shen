# Index of `open-shen-world-gadget/`

Gadgets, monsters and NPCs for one world task (plans 048 and 049, M2): spawning from group
members, gadget states and interactability, the interact check and apply halves, chests, world
drops (trifles) and their pickup, gather points with respawn, worktops, the group save part,
monster weapons and the monster death pipeline.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_gadget` with `InternalBuild`.
- `examples/missing_chest_drops.rs`: Writes `docs/wiki/missing-resources/` from a pack: common
  chests with no drop (after the pack's `Server/ChestDropFix` rows), chests on an empty drop row,
  the empty drop rows by table, and the script gadgets with no level the server refuses. Prints and
  counts each script that fails to load; stops on a Lua memory failure.
- `proto/save.proto`: Save parts `GroupGadgetsCompBin` (with the fish pool's `FishPoolPartBin`,
  105) and `GroupMonstersCompBin`; pinned by `proto/schema.lock`.
- `src/ability.rs`: The gadget ability executors registered in `lib.rs`, official 3.4
  `AbilityComp` handlers: `CreateGadget` (`byServer` only, at the payload's pose and in its room,
  owned by the source or target, `AbilityGadget` filling `SceneGadgetInfo.ability_gadget`),
  `CreateMovingPlatform` (an `Ability` platform at the source, with `AbilityGadget` too),
  `KillServerGadget` (the target's `SubCreature` gadgets of one id) and
  `ServerCreateGadgetOnKillMixin`'s kill hook (in the killed creature's room). A created gadget
  with no props of its own takes its owner's (042's `init_gadget_props` creator). Every created
  gadget is `Viewer`; `CreateGadget`
  and `CreateMovingPlatform` ones are first held by their owner's authority peer
  (`force_authority`) and move on when that peer leaves. Its
  `on_creature_died`, subscribed before the death handlers, kills alive-by-owner sub creatures and
  runs world-ability's `owner_killed`. `spawn_at_avatar` (`ITEM_USE_MAKE_GADGET`) has no caller.
  - [ ] **In-game:** cast Albedo's elemental skill; the Solar Isotoma platform appears for both
    co-op players and lifts the avatar standing on it. Cast it again; the first one vanishes.
  - [ ] **In-game:** defeat a Cryo Abyss Mage; its on-kill gadget (44000606) appears where it
    died, for a co-op partner too.
  - [ ] **In-game:** in co-op, the guest stands nearer a monster that casts a `byServer`
    `CreateGadget` while the host is closer to where the gadget lands; the gadget acts for the
    guest's client. When the guest leaves, it keeps acting on the host's client.
  - [ ] **In-game:** in dungeon 2002 (scene 20018), knock Stormterror down so he lies on a
    platform, climb him and strike the seal until he flies off; the climb collider (42901069) and
    seal (42901087) leave with him, so the spot he lay on can be walked across with no invisible
    wall, and the log has no "invoke target ... is not in the scene" for either.
- `src/blossom_chest.rs`: `BlossomChest` (official `BlossomChestComp`): `create` on a group
  config (every player in the world qualified, the row's `chest_gadget_id` in place of the
  script's gadget, the first appear carrying `blossom_chest`), the claim `check` (804, 815, 814,
  816 and 817 in official order, after which the seam opens resin) and `plan` (`check`, then
  original resin times the row's `resin` once per claim (`claim_times`, up to two) with one roll
  each, none on a free chest, a stand-in (`reward::stand_in_cost`: one Condensed, Fragile or
  Transient Resin, or the day's resin purchase in Primogems) for three (7.2's recipe, official
  3.4 rolled two) only where it replaces that resin, else 681) and `apply` (the claim, state 102,
  `BlossomChestOpened`, then gone with `ANY_GADGET_DIE`, `VISION_DIE` and
  `EVENT_BLOSSOM_CHEST_DIE`, or in co-op a 10 s life with `BlossomChestInfoNotify`), and `start`,
  the life timer of a chest back from its save. The seam pays and grants. `create` records the
  chest's reward point, `apply` takes the claimer off it and the chest's going drops it.
  - [ ] **In-game:** on a day the Mondstadt ley line blossom sits at group 133001375 (scene 3),
    `tp 1561 268 -1325 3`, touch it and defeat its monsters; the chest (config 375006) appears
    as the script's gadget 70210106. Open it with at least 20 Original Resin; the
    resin drops by 20, the rewards reach the bag once and the chest fades.
  - [ ] **In-game:** as above, but `give 220007 1` first and pick Condensed Resin; one condensed
    resin goes, the rewards come three times and the chest fades.
  - [ ] **In-game:** as above, but `give 107012 1` first and pick Transient Resin; one Transient
    Resin goes, the rewards come three times and the chest fades.
  - [ ] **In-game:** as above, but pick Primogems; the day's resin price (50 for the first)
    goes, the resin purchase count in the resin panel rises by one, and the rewards come three
    times.
  - [ ] **In-game:** as above, but `give 107009 1` first and pick Fragile Resin if the dialog
    offers it; one Fragile Resin goes and the rewards come three times.
  - [ ] **In-game:** as above, with at least 40 Original Resin, and pick "Use 40 Original Resin
    to claim 2 times"; the resin drops by 40, the rewards reach the bag twice and the chest fades.
  - [ ] **In-game:** in co-op, with the guest at the host's world level, clear the same blossom;
    each player opens the chest once, and 10 s after the first claim the chest fades for both.
- `src/boss_chest.rs`: `BossChest` (official `BossChestComp`, outside dungeons only): a boss's
  death (`on_boss_died`, from the monster pipeline) activates its live chest with
  `BossChestActivateNotify`, else waits on the group (`BossDeaths`, unsaved) for a chest made within
  300 scene seconds (`prepare`, before the appear; a live boss leaves it locked). Qualified are the
  drop owners and the scene owner, until the script's `life_time` (0 a week). `check` (804, 810,
  812, 809 and 813 in official order, then the claim with the script's resin and take count and the
  drop at the boss's level), `apply` (state 102, the last claimer destroys it with
  `ANY_GADGET_DIE` and `VISION_DIE`), the life timer, and the appear's `boss_chest` content. The
  seam checks the week's takes, pays and grants.
  - [ ] **In-game:** with at least 40 Original Resin, defeat the Electro Hypostasis (scene 3,
    group 133001313); its chest (config 3279) appears, opens for 40 resin, the rewards reach the
    bag once and the chest fades.
  - [ ] **In-game:** defeat the Electro Hypostasis and leave its chest for ten minutes; the chest
    fades unclaimed.
  - [ ] **In-game:** defeat the Electro Hypostasis, log out before claiming and log back in within
    ten minutes; the chest is still there and opens.
- `src/chest.rs`: `Chest` (with the script's `autopick` as `auto_pick`), `ChestKind`,
  `ChestOpened`, the chest check (boss chests in dungeons refuse, the others claim through
  `boss_chest`, and so do blossom chests `blossom_chest`
  did not make), the `Finish` reward (the script's nonzero `chest_drop_id` once, else the `drop_tag`
  row of 017's `ChestDrops` at the script level, else `FAIL`) and open in official `ChestComp`
  order (die event, `ChestOpened`, state 102, then dead and gone with `VISION_DIE`), and the
  opened chest record that outranks script and saved state. A `Server/ChestDropFix` row (017's
  `ChestDropFixes`, by scene, group and config id) replaces the script's `chest_drop_id` and
  `drop_tag` at spawn. `set_chest_drop` gives a client-made chest its `chest_drop_id`. The
  chests the 7.2.0 pack leaves without a drop, and how to add a row, are in
  `docs/wiki/missing-resources/` at the repository root.
  - [x] **In-game:** open a common chest in Mondstadt (a `drop_tag` chest such as
    `解谜低级蒙德`); it plays the open animation, fades, and its loot falls around it.
  - [ ] **In-game:** open a puzzle search point in Mondstadt (`drop_tag` `搜刮点解谜通用蒙德`,
    gadget 70210101); its loot falls beside it and can be picked into the bag.
  - [x] **In-game:** pick the Radiant Spincrystal at scene 3 group 133002141 config 141001
    (gadget 70217013, `chest_drop_id = 21920001`); it vanishes at once and the spincrystal (141001,
    `autoPick` in `Server/DropMaterial.json`) goes straight to the bag.
  - [ ] **In-game:** investigate the search point at scene 3 group 133001126 config 1841
    (`drop_tag` `搜刮点解谜通用蒙德`); its sparkle is gone at once.
  - [x] **In-game:** pick the Radiant Spincrystal at scene 3 group 133009360 config 360001, which
    has neither `chest_drop_id` nor `drop_tag`; it refuses (`FAIL`) and stays.
  - [x] **In-game:** open a chest, walk out of range until its group unloads, return; the chest
    is gone and nothing can be opened in its place.
  - [ ] **In-game:** open a chest whose group a script then refreshes keeping chest records
    (`ChestRecords::Keep`); the chest comes back opened and cannot be opened again.
  - [ ] **In-game:** open a chest, have its script refresh the group with `ChestRecords::Keep`,
    then with `ChestRecords::Clear` keeping the chest; it opens again.
  - [ ] **In-game:** blocked until a console or test-only setup can give a common chest a
    `drop_tag` with no `Server/ChestDrop` row at its level (every 7.2 common chest's tag has a
    row from level 1): try that chest; it refuses to open (`FAIL`) and stays closed.
  - [ ] **In-game:** try to open a world boss chest in Mondstadt after the boss falls (gadget
    70210106, a `boss_chest` table); it refuses (`GADGET_INTERACT_COND_NOT_MEET`) and stays closed.
  - [ ] **In-game:** try to open a chest still locked by its puzzle; the client shows the locked
    message and nothing drops.
  - [ ] **In-game:** with the weapon bag at its limit, open a chest that drops a weapon; the
    full-bag notice shows and the weapon is not added. With one free slot, a chest dropping two
    weapons adds both.
- `src/client.rs`: `ClientGadget` and `ClientGadgetLife`, official `GadgetClientComp`: the
  gadgets the client announces with `EvtCreateGadgetNotify` (arrows, bullets, fields), spawned
  under the client's own entity id with `Gadget::owner` (whose origin owner it inherits) and
  abilities, seen by every viewer
  with no appear to its creator (official `exclude_uid`), forwarded by `forward_type`;
  `EvtDestroyGadgetNotify` from the creator only (forwarded even once gone, official), the
  creator's `LeftScene`, and a `ByOwner` gadget's owner dying despawn them. `LocalGadgetOwner`
  marks a `ByOwner` gadget's owner; its death, its despawn or an avatar owner leaving the scene
  sends the scene `EvtLocalGadgetOwnerLeaveSceneNotify`. The gadget gets its fight props at the
  config's `levelOption` level (`client_gadget_level`: owner's `CreatureLevel`, which an avatar
  lacks so it reads 1, sender's world level or config). An id must carry the client mark of the
  sender's `ProtocolVersion` (`sender_mark`), the common mark when the version is unknown. It
  spawns in the notify's `room_id`, which the 7.2 mapping lacks, so a 7.2 gadget lands in the lobby.
  - [x] **In-game:** stand in a hilichurl archer's line of fire; each arrow that hits takes HP
    off the avatar, and the server log has no `client gadget` drop warning.
  - [x] **In-game:** use Sucrose's or Amber's skill that spawns a gadget in co-op; the partner
    sees the gadget and it vanishes when it expires.
  - [x] **In-game:** in co-op, the guest stands near the host while a hilichurl archer the host's
    client controls shoots; the guest sees the arrows fly, and they vanish when they land.
  - [x] **In-game:** in co-op, the guest fires a charged shot with a bow; the host sees the arrow
    fly, and the server log has no `has no client mark, dropped` warning.
  - [ ] **In-game:** solo on a 7.2 client, cast the Anemo Traveler's skill, then fire a charged
    shot with a bow at a hilichurl; the vortex and the arrow appear and hit, and the server log
    has no `has no client mark, dropped` warning.
  - [ ] **In-game:** fight the Zharptitsa until it raises its ice pillars
    (`Zharptitsa_01_IcePillar_Impulse`, `levelOption` `Creator`, 999 HP); hitting a pillar wears
    it down and it breaks, and the server log has no `client gadget` drop warning.
- `src/consts.rs`: `GadgetState` and `GadgetType` (official 3.4 codes, `IMMOVABLE` as official
  `Entity::isMovable`), the `GadgetState`,
  `GadgetBornType` (official `NONE` and `GROUND` only), `RouteType` and `RouteRecordMode` Lua
  tables and `SANDBOX_TABLES`.
  - [ ] **In-game:** a group script sets a gear to `GadgetState.GearStart`; the gear starts moving.
  - [ ] **In-game:** solve a gear puzzle whose script sets `GearAction1` or `GearAction2`; the gear
    animates as in the official game (the recovered state values).
- `src/death.rs`: `GadgetDied` (room, killer, owners: the killer else the world owner, the
  script's drop) and `DieDrop`, the official `Gadget::onDie` order on world-combat's `CreatureDied` for a
  gadget killed through its HP: the event, `GadgetDieHooks` (053's controller `OnDie`) while the
  gadget is still there, a gather point's refresh time, `VISION_DIE`, then `ANY_GADGET_DIE`
  naming the killer.
  - [ ] **In-game:** break a wooden crate in Mondstadt with normal attacks; it shatters and
    disappears, and a group trigger on its death fires.
  - [ ] **In-game:** mine an ore vein (crystal or iron chunk) with a claymore until it breaks; it
    disappears and its ore drops. The 7.2 vein has 99999 HP and breaks when its `Gather_Ore`
    shield runs `KillSelf`; the ore is its controller's subfield drop (`src/subfield.rs`).
- `src/elem_ball.rs`: The `GenerateElemBall` ability action registered in `lib.rs`, official
  `generateElemBallHandler`: `ceil(baseEnergy * ratio / per_ball)` balls of the material (a 7.x
  phlogiston ball's `per_ball` is its param 0, after Starlight (kitkat-multiverse) 7.0), more
  than 20 refused, `BigWorldOnly` skipped outside the big world, each scene player getting their
  own owner-only trifles at the payload's position and room, born `IN_AIR` under `ABILITY`. Its real-pack
  tests drive the logged 7.2 Anemo Traveler tap invoke to `AvatarSkillStarted` for skill 10067,
  and `DropBall_Base_1` applied to a monster to two Anemo particles.
  - [x] **In-game:** use an elemental skill that makes particles on a hilichurl; the particles
    fly to the avatar, picking them fills the burst bar, and the burst can then be used.
  - [ ] **In-game:** solo, tap the Anemo Traveler's skill on hilichurls about 10 times; each tap
    that hits drops 2 Anemo particles, each pickup adds 3 energy to the Traveler, and the burst
    becomes usable once the bar is full.
  - [x] **In-game:** in co-op, the guest uses a particle skill on a monster; both players get their
    own particles, and each player's pickups fill only their own team.
  - [ ] **In-game:** as Kachina in Natlan, drill a glowing phlogiston rock pile
    (`SceneObj_Area_Nt_Property_Ani_Stone_FireStonePile_01`) with her skill until it breaks; two
    red phlogiston balls (item 2030) drop where it stood and can be picked up.
  - [ ] **In-game:** as Kachina in Natlan, fight a Hookwalker Primo
    (`Monster_Natsaurus_Hookwalker_Primo`) until its fireball explodes
    (`Monster_Natsaurus_Hookwalker_Primo_FireBall_01`); one red phlogiston ball (item 2030)
    drops there and can be picked up.
- `src/env_animal.rs`: Official `GadgetEnvAnimalComp` on `EnvAnimal` gadgets (butterflies,
  fireflies): `EnvAnimal`, `EnvAnimalRules`, the catch (dead, then `VISION_PICKUP`) and the
  one-second pass (far-away death, alive time and escape radius `VISION_GATHER_ESCAPE`; the
  alive-time leave hands a scene spawn's zone slot back through `scene_env_animal.rs`).
  - [x] **In-game:** spawn a butterfly with the console `spawn gadget 70590006` (no 7.2 group
    places one) and catch it within 2 s; it vanishes and item 100072 is in the bag. The console
    spawns on the avatar, so the escape clock starts at the first pass and it flies off 2 to 3 s
    after the spawn.
  - [ ] **In-game:** `tp -358 202 -695 3` (a butterfly zone in a sunny weather area) and stand
    still until `scene_env_animal.rs` places a butterfly 5 to 40 m away; walk more than 40 m
    from it and wait 7 s; it disappears.
  - [ ] **In-game:** `tp -358 202 -695 3`, wait for a spawned butterfly, then stay between 5 m
    and 40 m from it for 61 s; it flies off (gather escape) without a death.
  - [ ] **In-game:** `tp -358 202 -695 3`, wait for a spawned butterfly, then step within 4 m
    of it; it flies off and is gone within 3 s.
- `src/equip_parts.rs`: The monster equip part actions `TriggerDropEquipParts`,
  `TriggerThrowEquipPart` and `TriggerCreateGadgetToEquipPart` (official `Monster`'s weapon gadget
  map, here `Monster.weapons`): a part is a weapon's `EquipPart`, else its gadget config's
  `equipment.attachTo`; a dropped or thrown weapon leaves the monster's info but stays in the
  scene, and a created one (hidden, `Viewer`, first held by the monster's authority peer) joins
  with `TriggerCreateGadgetToEquipPartNotify` to the viewers.
  - [ ] **In-game:** break a shield Mitachurl's shield until it drops, then have a co-op guest
    join and walk up; the guest sees the Mitachurl without its shield.
  - [ ] **In-game:** with a co-op partner, `tp 1708 302 -920 3` (scene 3 group 133002426) and
    fight a Cryo Hilichurl Grenadier (monster 21011301) until it lifts a slime bomb to throw
    (gadget 42101019 on `equip03`, its `Monster_Hili_Ice_CreateBomb` ability); the bomb shows in
    its hand for the partner too.
- `src/error.rs`: `SpawnError` with its conversion to 046's spawn error, `GadgetError`,
  `SubfieldError`, `BlossomChestError`,
  `NoEnvAnimalRefresh` (the game refuses such a pack at load), `VehicleError`.
- `src/fish_pool/`: `FishPool`, `FishPoolSave` and `Fish` (official `FishPoolComp` and
  `MonsterFishComp`) on a `FishPool` gadget with a script `fishing_id`. `mod.rs`: the types,
  `FishingRules` (`CONST_VALUE_FISHING`, agent slot order), `attach`, `AnglerExited`, the hurt
  dispersal, the leaving hooks and the pool and fish infos. `angler.rs`: the cast steps the seam
  calls (`check_enter`, `enter`, `start`, `cast`, `check_bite`, `bite`, `begin_battle`,
  `check_battle_end`, `take_catch`, `empty_after_catch`, `finish_battle`, `exit`) and the cast
  filter. `upkeep.rs`: the one-second timer (anglers and their timeouts, the flee radius
  dispersal, the 5 s fish refresh, the daily count). `stock.rs`: the pure refresh plan over the
  stocks (official `refreshFish` and `selectFish`).
  - [ ] **In-game:** `tp 1850 196 -1271 3` (scene 3 group 133001055, pool 1002, gadget
    70950099); fish swim in the pond, walking into it scatters them, and 10 s after leaving it
    they come back.
  - [ ] **In-game:** blocked on the 7.2 `FishCastRodReq` recovery (069): enter fishing at that
    pond and cast near the fish; one swims to the bait and bites, the QTE starts, and winning it
    removes that fish.
  - [ ] **In-game:** blocked as above: cast straight onto a fish; it flees, and no cast draws
    it for 10 s.
  - [ ] **In-game:** enter fishing at that pond with the traveler outside the team, then walk
    more than 50 m away; fishing ends and the team the enter swapped comes back.
- `src/gadget.rs`: `Gadget`, `QuestGadget` (excel type `QuestGadget` with no interact row),
  `GadgetStateComp`, `StateBeginTime` (written at spawn),
  `Interactable`, `TalkState`, `StatueClaims` (050's reward statue claims), `GadgetSpawn`,
  `spawn_gadget` (an owned one inherits the owner's
  origin owner; a script gadget whose prop row has
  no curve at its level is refused, `NoGadgetCurve`; props from world-combat's
  `init_gadget_props` at its level, `DieDrop`, then world-ability's `init_gadget_abilities`),
  046's spawn and remove builders (a group gadget at `group_spawn_level`; a kill takes a living
  gadget's HP to zero), `report_death`, `record_left` (dead record through world-group's
  `record_deleted`, current suite only), `leave_dead` and `leave_dead_as`
  (`notify_dead`, `LifeStateChangeNotify` dead, then `VISION_DIE` or the given disappear), the
  `SceneGadgetInfo` hook (with `gadget_talk_state`, `ClientGadgetInfo` for a client gadget, and
  `statue_gadget` from `StatueClaims` for every reward statue)
  and the `KillHooks::gadget_owner` and `gadget_type` hooks, `lua_gadget_id`, 045's
  `LuaCallHooks::gadget_id`, and `movable`, 039's `InfoHooks::movable`.
  - [ ] **In-game:** at world level 0, walk to scene 3 group 133009054 (near x 3248, z 3); its fire
    basin 54024 (`gadget-levels.md`) is not there, and the server log names the missing
    `GadgetCurveExcelConfigData` row for level 0.
  - [ ] **In-game:** walk up to the gadget at scene 1 group 111101079 config 79001
    (`talk_state = 6800004`); it offers the talk that state names, not its default one.
  - [ ] **In-game:** walk towards a group of gadgets and away again; they appear as you approach
    and vanish once out of range.
  - [ ] **In-game:** a group script kills a gadget (after a worktop option, say); it vanishes at
    once. If it lingers, suspect the spawn `life_state` of 1 for an HP-less gadget.
  - [ ] **In-game:** walk up to a chest wrapped in brambles in Mondstadt (gadget 70211103,
    `GadgetState.ChestBramble`); the client offers no interact prompt.
  - [ ] **In-game:** burn the brambles off that chest; it becomes openable. Holds until the
    pack carries `Server/GadgetController.json`, whose controller 053's `ExecuteGadgetLua` action
    runs to set the chest to `Default`, and waits on the ability invoke path for gadget
    abilities.
  - [ ] **In-game:** a plain chest, a Sweet Flower and an investigation point, which get the
    same empty `ability_info` block as the bramble chest, still show their prompt and still
    open, pick or search.
  - [x] **In-game:** clear a domain, claim the reward statue, leave its view range and come back
    (or relog into the domain); the statue shows as already claimed and pressing F does not
    offer a second claim.
- `src/gather.rs`: `Gather`, `GatherConfig`, `Gathered` (with the gather row's area),
  `created_gadget_id` (the gather row's
  gadget replaces the script's placeholder), the gather check and pick (`DropHintNotify` to the
  gatherer first, then dead and gone with `VISION_DIE`), the respawn timer (main suite points
  only, as the load) and the load-time
  refresh of due points and of dead points with no refresh record (`GroupLoadHooks::restored`).
  - [ ] **In-game:** stand by a berry bush or sweet flower patch in Starfell Valley; the plants
    show (berries on the bush, apples on their tree) and one can be picked.
  - [ ] **In-game:** pick a Sweet Flower; it vanishes at once.
  - [ ] **In-game:** pick an apple; it vanishes at once.
  - [ ] **In-game:** pick a Windwheel Aster; it disappears, one is added to the bag, and a
    script watching `ANY_GADGET_DIE` reacts.
  - [x] **In-game:** pick a plant, leave until its group unloads, wait past `respawn_after` and
    return; the plant is there as soon as the group loads.
  - [ ] **In-game:** pick the Anemoculus at scene 3 group 133001801 config 1826 (gadget 70590004,
    `point_type` 4001001); it plays its pickup animation and sound, then is gone, and item 107001
    is in the bag.
  - [ ] **In-game:** pick an Anemoculus or Geoculus, then log out and back in; it stays gone.
- `src/gear.rs`: Official `GearComp` on excel type `Gear`: `Gear` (values, maxima, last times),
  `GearValue`, `gear_value` and `set_gear_value` (clamped, `EntityPropNotify` with
  `PROP_GEAR_START_VAL` or `PROP_GEAR_STOP_VAL` to the viewers on a change), and the one-second
  timer from spawn emitting `GearTicked` (unix seconds) for 053's controller `OnTimer`.
- `src/interact/check.rs`: `InteractDistance` from the const table, `InteractLogLimit`,
  `InteractLogRecord`, the visibility and distance checks, `record_distance` (nothing for a
  trifle, as official skips `INTERACT_TYPE_PICK_ITEM`), `flush_logs`.
  - [ ] **In-game:** interact with a chest at the first moment the client offers it; the server
    never answers `DISTANCE_LONG`.
- `src/interact/mod.rs`: `InteractPlan`, `plan` and `apply`, the two halves of 032's
  `GadgetInteractReq`, `reachable` (the visibility and distance checks alone, for the seam's
  statue and blossom chest paths) and `GadgetInteracted` (with the script's interact row); a
  monster target goes to `monster/env_animal.rs`, a gadget env animal to `env_animal.rs`, and a
  trifle plans its pickup (`PickItem`) with no distance check; a quest gadget (`QuestGadget`) dies on a `Finish`, out of its group, and its
  `GadgetInteracted` drives 059's `INTERACT_GADGET`; a viewpoint (`View`) goes to `view.rs`.
  A gadget only its interact row drives (`Consume`) answers `CONSUME`, as official.
  - [ ] **In-game:** `give 107006 1`, `tp 1586 280 -1507` and open the Shrine of Depths of group
    133001328 (config 328001, gadget 70360041) with its key; the key is used and the shrine opens.
- `src/kill_self.rs`: The `KillSelf` ability action (official `killSelfHandler`): at once or
  after its `duration` on a wall timer, a living creature dies through `change_hp(SubKillSelf)`
  with its `kill_self_type`, then the target leaves with `VISION_DIE`, at once or, when the HP
  step killed it, through `KillSelfLeave` queued behind the death pipeline.
  - [ ] **In-game:** start a kill challenge on a group whose monster ends itself with `KillSelf`
    (a cicin bursting, or a self-destructing slime); the challenge counter counts it, its drop
    appears, and after a relog no copy of it lingers in the scene.
  - [ ] **In-game:** in co-op with `open_shen_world_ability=debug`, set off a group gadget whose
    ability ends in `KillSelf`; it vanishes on both clients at once and the log has no
    "ability KillSelf not implemented" line.
- `src/lib.rs`: Module list, re-exports, `PLUGIN` (`world-gadget`; its init installs the
  `KillHooks` and `LuaCallHooks` gadget hooks) and the `MemberBuilders` dispatch by kind, `is_alive` (monsters live until killed, gadgets while `Life` is alive).
- `src/monster/alert.rs`: `MonsterAlert`, the alerted avatars, and `on_alert_change`, official
  `onMonsterAlertChangeNotify`: only the monster's authority client changes the set, and an add to
  an empty set raises `MONSTER_BATTLE` to the group; `on_ai_sync_alerts`, official
  `onEntityAiSyncNotify` from world-combat's `AiSyncAlerts`: the sender's player joins each listed
  monster's set with no authority check and leaves the monsters missing since its last list;
  `AlertMonsters`, the player's alert set
  (official `alert_monster_set_`, cleared on leaving or re-entering the scene and as a monster
  despawns), read by `player_in_alert` for world-combat's `StaminaHooks`.
  - [ ] **In-game:** walk into a camp whose script watches `EVENT_MONSTER_BATTLE` (the server log
    shows the trigger); it fires once as the hilichurls notice the avatar.
  - [ ] **In-game:** in co-op, the guest stands where the hilichurls notice them but never hits;
    the host kills the hilichurl and the guest gets its drops too.
  - [ ] **In-game:** in co-op, the guest walks into a camp the host's client controls until the
    hilichurls notice the guest, then walks away until they calm; while noticed the guest's sprint
    counts as in combat, and once calm it no longer does.
- `src/monster/death.rs`: `kill_monster` (official `killSuiteEntity`: a monster with HP goes to
  zero through world-combat's `kill` with `SubScript`, a one-off recorded dead at once; one without
  runs the pipeline), the official
  `Monster::onDie` order (the challenge kill counts before the despawn), `MonsterDied` (room,
  script `drop` and `drop_tag`, monster level, excel `kill_drop`, drop owners: engaged players and the
  killer, else the world owner), `BossKilledByHate` (the monster's group and config, engaged
  players and the killer, skipped on a `Disappear` kill-self), summons alive by their owner killed with `SubSummon`, and
  `on_creature_died`, world-combat's `CreatureDied` subscriber. A boss chest's boss reports its
  death to `boss_chest` before `MonsterDied`; its `kill_self_type` is
  `ANY_MONSTER_DIE`'s `param2` and its `HpReason` both death events' `param3`.
  - [ ] **In-game:** kill a camp's guards in combat; the camp's locked chest unlocks once the last
    one dies.
  - [ ] **In-game:** kill a hilichurl through a script or command kill; it plays its death
    animation, disappears, and its group raises `ANY_MONSTER_DIE` (a trigger watching it fires,
    the server log shows the trigger).
  - [ ] **In-game:** have a group script kill a monster whose group watches
    `EVENT_SPECIFIC_MONSTER_HP_CHANGE`; the server log shows that trigger with the new percent 0
    before the `ANY_MONSTER_DIE` one.
  - [ ] **In-game:** kill every monster of a camp, leave until the camp unloads, return; the camp
    stays empty until its refresh time.
  - [ ] **In-game:** kill a monster whose death animation is long (a ruin guard, a whopperflower);
    the whole animation plays from the `Die` disappear, with nothing cut short.
- `src/monster/env_animal.rs`: Official `MonsterEnvAnimalComp`: an env animal's plan (its
  `EnvAnimalGatherExcelConfigData` items, `FAIL` for any other monster or a missing row) and
  `capture`, recorded dead without a kill event, sent dead (`LifeStateChangeNotify`), then gone
  with `VISION_PICKUP`.
  - [ ] **In-game:** catch a lizard; it vanishes and a Lizard Tail is in the bag.
  - [ ] **In-game:** catch a crab on a beach; the crab disappears and the item is added.
  - [ ] **In-game:** catch a lizard, walk out of range until its group unloads, return; the lizard
    is still gone.
  - [ ] **In-game:** in co-op, catch a lizard while the second player watches it; it vanishes for
    the second player too and leaves nothing standing where it was.
- `src/monster/hate.rs`: `engaged_players`, official `getEngagedPlayerOnScene`: the owners of the
  alerted entities and the players whose `LastDeath` names this monster, less players outside the
  monster's scene. Damage alone engages nobody, as official never reads its hurt map there.
  - [ ] **In-game:** in co-op, the host never hits a hilichurl, dies to it, and revives at a
    waypoint in the same scene outside its camp's alert range; then the guest kills it. The host
    still gets its drop.
- `src/monster/hp_drop.rs`: Official `Monster::dropChangeHp`: `DroppedHpPercent` and, on
  world-combat's `HpRatioChanged`, `MonsterHpDropped` for each excel `hpDrops` threshold crossed
  for the first time, owned like `MonsterDied`'s drops with no killer; saved by `persist.rs`.
  Official `onChangeHp`: `SPECIFIC_MONSTER_HP_CHANGE` with the old and new whole percent when its
  tens digit changes, both from the HP the change carries.
  - [ ] **In-game:** hit a hilichurl below 60 percent HP without killing it; an energy particle
    drops beside it, and hitting it further drops no second one.
  - [ ] **In-game:** fight a monster whose group script watches
    `EVENT_SPECIFIC_MONSTER_HP_CHANGE`; the server log shows the trigger each time its HP crosses
    a tenth.
- `src/monster/level.rs`: `group_spawn_level`, official `Group::getAdjustedLevel`: a group
  monster's or gadget's script level plus world-group's `GroupRecords::revise_level` and the
  scene's `SceneReviseLevel` (a dungeon's level revise or a tower level's monster level), through
  world-combat's `adjust_monster_level` at the world owner's `WorldLevel`, unless the block entry
  sets `is_ignore_world_level_revise` or the group is in a dungeon scene without a
  `DungeonWorldLevel` (a dynamic level dungeon's created world level, which it then uses);
  `owner_world_level`, also a player vehicle's. `mp_scale`, the
  world's player count for co-op scaling, and `rescale_monsters`, official
  `PlayerWorld::onPlayerCountChange`: living group monsters in big world scenes take the new count
  through world-combat's `refresh_mp_props`.
  - [ ] **In-game:** count the normal attacks the same hilichurl in a Mondstadt camp takes on an
    account at world level 0 and on one at world level 2 or higher; the higher world level takes
    more hits.
  - [ ] **In-game:** on a fresh account at adventure rank 12 to 15 and world level 0, take the
    first day's commissions and go to commission 10106 (group 133002318); its slimes show level
    11 (script level 1 plus the band's revise level 10), not 1.
  - [x] **In-game:** in co-op, damage a hilichurl, then a guest joins; the hilichurl's HP bar
    shows the rescaled maximum.
- `src/monster/mod.rs`: `Monster` (with the script's `drop`), `MonsterKind` (official 3.4 codes), `MonsterWeapon`, `LevelRoute`,
  `spawn_monster` with its weapons, world-combat's `init_monster_props` and world-ability's
  `init_monster_abilities`, `affix_list`, `group_names` (official `Group::createMonster`: the type
  describe's title and a random name of its special name lab, a nonzero script value winning, an
  empty lab refusing the spawn; the row's `describeId` names the describe when the digit rule
  finds none), the
  group builder (a script spawn's born type and level route) raising `ANY_MONSTER_LIVE` (at the adjusted level,
  `param2` 1 for script and tide spawns), the `SceneMonsterInfo` hook (with the script's
  `ai_config_id` and the `LevelRoute` as `level_route_id`) and `force_alert`
  (`MonsterForceAlertNotify` to group viewers), `Summoned` (nothing writes it until plan 045's
  summon action), `leaving_with` (the weapons and the living summons alive by it leave with a
  monster), and the saved `DroppedHpPercent` restored at the group's load.
  - [ ] **In-game:** walk towards a hilichurl camp and away again; the hilichurls appear in their
    script poses with their clubs as you approach and vanish once out of range.
  - [ ] **In-game:** walk into a hilichurl camp; the hilichurls notice the avatar and attack (AI
    opened). Holds until 042 sends fight props.
  - [x] **In-game:** run `tp 1854 258 -578 3` and look at the Eye of the Storm guarding the
    Windwail Highland Statue of The Seven; its overhead name reads "Eye of the Storm" (with its
    special name), not "BOSS NAME".
  - [ ] **In-game:** walk into the region of group 133001112 near the ruins in the woods; the
    Eye of the Storm it raises shows its named top bar ("Eye of the Storm" with its special name),
    not just a red HP bar with its level.
- `src/monster/route.rs`: `MonsterRoute` and `set_monster_route`, official
  `Monster::setupMonsterRoute`: a point array route built as a platform's, with reach events, speed
  level and arrive range, sent to viewers in `MonsterPointArrayRouteUpdateNotify` and on appear in
  `SceneMonsterInfo` and, for the 7.2 client, `SceneEntityAiInfo`; `arrival_point`, 046's
  `MemberBuilders` hook for a client `PLATFORM_ARRIVAL` (a route point with a reach event only).
  - [ ] **In-game:** at group 133301512 below, once the fungus walks its route to a reach event
    point, the server log shows the group's `PLATFORM_ARRIVAL` trigger with the point array id
    and point id; a client arrival at another point raises nothing.
  - [ ] **In-game:** alone in group 133301512 (scene 3, near x -858, y 235, z 3897), walk into
    region 512004 and up to the fungus 512001 until it is startled; `Activity_CatchMushroomMonster`
    calls `SetPlatformPointArray` on it (point array 330100006) and it runs to the chosen point.
    Waits on the gallery and time axis script calls the module needs.
- `src/monster/watcher.rs`: `ServerFinishWatcherMixin`'s kill hook, official
  `AbilityServerFinishWatcherMixin::onKill`: a monster's non-`Disappear` death, its predicates on
  the killer with the kill's attack tag, then `WatcherProgressAdded` (one step) for the engaged
  players and the killer in the scene.
  - [ ] **In-game:** with achievement 82229 unfinished, defeat monster 23021101 (its ability holds
    the watcher's mixin with no predicates); the Achievements menu shows 82229 complete.
  - [ ] **In-game:** in co-op, the guest only draws monster 23021101's alert and the host lands
    the kill; achievement 82229 completes for both players.
- `src/npc/mod.rs`: `Npc` (its parent quest, 0 for a group NPC), `spawn_npc`, the group builder
  and the `SceneNpcInfo` hook, which reads the room from the room sight.
  - [ ] **In-game:** walk to a group whose script places an NPC in its `npcs` table; the NPC
    stands where the group places it and its name shows.
- `src/persist.rs`: `GADGET_PARTS`, `SavedGadgets`, `GadgetPart` (state, interactability, talk
  state, worktop options, platform, blossom chest, boss chest): persistent gadgets, chests and blossom chests
  per group, saved from live
  members and applied once, to each member's first spawn after load. A part the main suite does
  not take (an extra suite's included) spawns its gadget at load, as official `initEntity`; the
  load drops the rest (`GroupLoadHooks::created`), and all of them when it picks another suite,
  the saved one is gone from the script, or the group is a flow group (`GroupLoadHooks::cleaned`).
  A running `Config` platform marks the parts changed at every save, its index moving with time.
  `MONSTER_PARTS`, `SavedMonsters`: each live member monster's `DroppedHpPercent` in hundredths,
  as official `GroupMonsterBin`, restored to the monster the load's spawn creates; pool tide
  monsters are not saved.
  - [ ] **In-game:** hit a hilichurl below 60 percent HP without killing it, leave until its camp
    unloads, return and hit it below 60 percent again; no second particle drops.
  - [ ] **In-game:** at a group whose script creates a persistent gadget outside its suites
    (`CreateGadget`), change the gadget's state, leave until the group unloads and return; the
    gadget is there in the changed state.
  - [ ] **In-game:** in co-op, clear a ley line blossom and have only the host open its chest,
    then the host walks away until the camp's group unloads and returns within the 10 s; the
    chest is still there, the host's second claim is refused as taken and the guest can still
    claim it.
- `src/platform.rs`: `Platform`, `PlatformKind`, `RouteType`, `start`, `stop`, `set_route`,
  `set_point_array`, `build_route`, `platform_info` and the first sight start. An `Ability`
  platform (`CreateMovingPlatform`) has no route (official reads its config's `move.route`, not
  modelled) and reports its `PlatformOffset`, inactive. A `Config` platform's
  route is 017's `SceneRoutes` row (an undefined one is `UnknownRoute`, one failing official init
  is kept half built), simulated on the scene
  clock as official `PlatformComp`: the gadget moves with it, a reach timer raises
  `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` to the group, run before the stop notify, and stops
  at `reachStop` points. A one
  way end stops it only on its first `reachStop` arrival: restarted there (its reach is then
  ignored), or ending on a point without one, it stays started at its last point, as official. Each
  view entry, and each exit while still in the scene's sight (not a despawn), runs an update, which
  arms a restored running platform's timer. `PointArray` platforms follow their `ArrayRoutePoint`
  legs, turning as they go, and reach with the array id and point id; `set_route_index_to_next` and
  `platform_point_array` back the two script calls. `part` saves a route platform simulated to the
  save, only past point 0 and off its temp route, and a point array platform's point id by its
  `record_mode` (official `toBin`, `getPointIdToSave`). A restored platform, or a flow disk's `MOVING_PLATFORM_USE_CONFIG` one, spawns at its
  route index, in its script rotation. Every update writes the simulated rotation to the gadget,
  so a `ROT_ANGLE` or `ROT_ROUND` scene route turns it and `platform_info`'s `start_rot` follows.
  - [ ] **In-game:** walk into a seelie's region (scene 3 group 131061695); its region enter sets
    the second route, and walking up to the waiting seelie raises `AVATAR_NEAR_PLATFORM`, whose
    `StartPlatform` moves it on to its next waiting point.
  - [ ] **In-game:** a seelie leads to its court and, re-approached after finishing, behaves as
    official (scene 3 group 131061695 gadget 1695002): at the court the court lights up and the
    seelie vanishes; walking back later, the seelie stays gone and the court stays lit.
  - [ ] **In-game:** a one way platform stays at its last point at its route end; watch one from
    start to end, it does not move on and other players entering view see it there.
  - [ ] **In-game:** at scene 9 group 199004116, once gadget 116015 sets off on point array
    900400011 (`Prereach`), leave before it arrives until the group unloads and return; the group
    carries on as if it had reached point 1.
  - [ ] **In-game:** watch a moving platform from start to end; it follows its route and other
    players entering view see it at the same point.
  - [ ] **In-game:** at scene 3 group 133210358, follow the suspicious bubbles (config 358002) as
    the group's `MovePlatform` sets each point; they move to each point in turn, facing as the
    point array says, and the group moves them on at each reach.
  - [ ] **In-game:** start a long platform route, walk out of its view mid-route and come back; it
    is where its route has it by then, not where it was left.
  - [ ] **In-game:** let a seelie stop at a waiting point, leave until its group unloads and
    return; it waits at that point, not at its script position.
  - [ ] **In-game:** start a seelie and leave before it reaches its second point, until its group
    unloads; on return it waits at its script position, stopped, as official.
  - [ ] **In-game:** at scene 3 group 133210110, enter the suite whose disk starts platform
    110001; it runs route 321000060 from its first point.
- `src/proto.rs`: Generated `open_shen.world_gadget` messages.
- `src/reward.rs`: `CONDENSED_ROLLS`, `MAX_CLAIM_TIMES` and `claim_times` (the 7.2 multiple
  claim: one by default, two only with original resin, else 830), shared with 050's statue.
  `ClaimCost` and `stand_in_cost` (the 7.2 Condensed, Fragile, Transient Resin and Primogem
  claims, three rolls where the cost is 20 original resin, else 681).
  `GeneralReward` (official `GroupGadgetGeneralRewardParam`: reward or its
  `RewardDrop` drop form, qualified and remaining uids, resin, dead time, destroy cd), inserted on
  a spawned gadget; appear notifies carry it as `general_reward`. The take (official
  `GadgetGeneralRewardComp`): `plan` (`interactCheck`: 821, 820, 822, a material cost `FAIL`, the
  resin cost, the script's `autopick`) and `apply` (state 102, `GeneralRewardTaken`,
  `EVENT_GENERAL_REWARD_TAKEN`; destroyed with `EVENT_GENERAL_REWARD_DIE` at the last taker or
  outside co-op, else a `destroy_cd_s` life timer and `GadgetGeneralRewardInfoNotify` to viewers).
  `CONDENSED_ROLLS`, the rolls of a condensed resin claim, shared by the blossom chest and 050's
  statue.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5053001 5053
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, log in, `tp 1145 212 849 3` and defeat the
    treasure hoarders of group 133104674 until the camp's reward gadget (70210114) appears;
    interact with it. Reward 3031003's items arrive in the bag and the gadget opens and goes; a
    second interact before it goes is refused.
  - [ ] **In-game:** in co-op with a guest in the host's world, take a general reward gadget
    both players qualify for (one made by `CreateAsterMidGeneralRewardGadget`, once a 7.2 script
    calls it); it stays for the guest for 10 seconds and then goes, and a second take by the
    host is refused.
- `src/reward_point.rs`: `RewardPoints` (official `PlayerWorld`'s reward points: by group and
  config id, the create second and the qualified and remaining uids, never saved), `create`,
  `interact`, `destroy`, and `latest_reserved_time` (official
  `getRewardPointLatestReservedTimeForPlayer` over `CONST_VALUE_MP_REWARD_RESERVED_TIME_CONFIG`),
  which nothing reads yet (033's kick check and `quit_mp_valid_time`).
- `src/rotation.rs`: Official `Quaternion` math for routes: euler round trips, `delta_degrees`,
  `turn_towards` (official `calcQuaternion`), `spin` about an axis, and for scene routes
  `AxisAngle`, `round_turn` (official `calcAxisAngle` with rounds), `angle_axis` and `turned`;
  `child_pose` (official `createHomeGatherBundle`) for 052's home trees.
- `src/route.rs`: `SimRoute` (official `PlatformRoute::init` from a scene route, half built on a
  failed init: reversed, reciprocated, leg times by the next point's velocity, each point's
  `rotType` reach and leave rotations and its wait and move turns;
  `from_point_array`, official `ArrayRoutePoint::initByPointArray`, with pace and turn) and the
  pure simulation: `simulate`
  (official `simulatePlatformFromStartTime`, temp route then `simulateRoute`, turning a
  `ROT_ANGLE` or `ROT_ROUND` route as official `simulateTowardsThisPointByTime`, its target-point
  and whole-span wait quirks kept), `temp_delay_ms` and
  `next_check_ms` (official `checkNextReachTriggerPoint`, its current-wait formula and 10 s cap).
  - [ ] **In-game:** at scene 3 group 133003439, watch the moving target (config 3834, gadget
    70380002, `ROT_ANGLE` route 3003233) run, walk out of its sight and back; it reappears turned
    as the client keeps turning it, with no snap.
  - [ ] **In-game:** follow the seelie on `ROT_ROUND` route 310600152 (scene 3 group 131061695)
    to its first `reachStop`, then have a co-op partner join; the partner sees it at that point
    facing as the host does.
- `src/scene_env_animal.rs`: Official `SceneEnvAnimalComp` on every big world scene: `SpawnRules`
  from the const table, `SceneEnvAnimals` (tracked animals and zone counts, runtime only) and the
  pass every `interval_s` on the world root: groups the avatars, counts their animals, and per
  group under its cap draws a point 5 to 40 m from one avatar, keeps it in a `ZONE_ANIMAL` zone
  of that player's level-1 area, and spawns the zone's weighted animal for the scene owner's hour
  and climate. Spawned monsters die once every avatar has been far away too long; a spawned
  gadget carries its zone (`EnvAnimalZone`) and frees a slot of it when its alive time ends
  (`release_zone`, official `onEnvAnimalTimeout`, skipped for the first zone).
  `switch_scene_env_animals` backs 053's `SwitchSceneEnvAnimal` (official
  `setIsEnableRefreshEnvAnimal`, and `clearEnvAnimals` with `VISION_MISS` for type 0). Not built: the weather change escape, the fireworm blink and the zone
  counts' save.
  - [ ] **In-game:** `tp -358 202 -695 3` (scene 3, butterfly zone 165 of level-1 area 7, cap 5,
    in sunny weather area 2000) and stand still for a minute; up to five butterflies appear 5 to
    40 m away.
  - [ ] **In-game:** `tp -358 202 -695 3` and stand still; once the first butterflies fly off at
    the end of their 60 s alive time, new ones appear within a minute, long before the zone's
    600 s refresh.
  - [ ] **In-game:** `tp -2785 199 -4618 3` (crab zone 260 of level-1 area 11, Inazuma crabs)
    and wait a minute; crabs appear nearby. Walk more than 40 m from all of them and wait 12 s,
    then come back; they are gone.
  - [ ] **In-game:** `tp -358 202 -695 3 @<uid>` (butterfly zone 165, sunny weather area 2000),
    then `weather rain @<uid>`; the reply says `forced weather area 2000 to CLIMATE_RAIN`. Wait
    over 60 s so butterflies already out end their alive time (the weather change escape is not
    built), then stand still another minute; no new butterfly appears. `weather clear @<uid>`;
    butterflies appear within a minute.
- `src/state.rs`: `set_state`, `reset_state` (official `is_update_start_time`),
  `state_begin_time`, `set_interactable`, `set_talk_state` (`GadgetTalkChangeNotify` on a
  change), `revert_to_script`, `GadgetStateChanged` (with the gadget entity), the
  `GadgetStateNotify` send and the `ChangeGadgetState` ability action registered in `lib.rs`.
  - [ ] **In-game:** in co-op, trigger an ability whose config has `ChangeGadgetState` on a
    gadget; the gadget switches state for both players.
- `src/subfield.rs`: `drop_subfield`, official `Creature::internalDropSubfield`: the entity's
  017 `SubfieldDrops` row by kind and id, `SubfieldDropCount` up to its `maxCount`, the named
  subfield's drop at the entity's level emitted as `SubfieldDropped` (reason `SUBFIELD_DROP`;
  owners every player in its scene, none drops nothing) for the seam to roll; and the
  `DropSubfield` ability action on a gadget or monster target. No per-player daily count or
  guest ban. Inert on the 7.2 pack: it carries neither subfield overlay, so nothing drops yet.
  - [ ] **In-game:** strike an iron chunk ore vein (gadget 70520001) with a claymore until it
    breaks; the iron chunks drop where it stood and can be picked up. Cannot run until the pack
    carries `Server/DropSubfield.json` and `Server/EntityDropSubfield.json`.
- `src/testing.rs`: Test harness: a world from the real plugins, a small pack (or any pack through
  `Harness::with_data`), Lua probes.
- `src/trifle.rs`: Official `TrifleComp` world drops: `DropConfig` (`max_split_count`),
  `Landing`, `split_drops` (one line per weapon or artifact piece), `bag_items`, `Trifle`,
  `drop_origin` (a living monster gives `MONSTER_HIT`, a dead one `MONSTER_DIE`; the source's
  room, official `Scene::dropItem`),
  `spawn_world_drops` (owner-only, official scatter ring), `spawn_trifle` (one trifle of the
  item's or the default material gadget, `trifle_gadget` content, an optional lifetime), pickup
  and the 600 s expiry of drops and element balls, both dead then `VISION_DIE`.
  - [ ] **In-game:** open a common Mondstadt chest; its materials, artifacts, weapons and Mora
    fall around it, only adventure and character exp and the `autoPick` materials (Anemo Sigils)
    reach the bag at once, and walking to each drop picks it into the bag.
  - [ ] **In-game:** open the level 21 common Mondstadt chest at scene 3 group 133007023 config
    344 (`解谜低级蒙德`, drop 52010400); its 3 Anemo Sigils (305, `autoPick` in
    `Server/DropMaterial.json`) go straight to the bag while the rest falls.
  - [ ] **In-game:** open a chest whose loot holds an ore stack; it lies as single pieces up to
    `max_split_count`, plus one piece holding the rest.
  - [ ] **In-game:** open a chest and leave its drops lying; after 600 s they vanish.
  - [ ] **In-game:** open a chest that can drop an energy particle (material 2024); it opens, the
    particle lies on the ground and touching it removes it (no energy until 042).
  - [ ] **In-game:** in co-op, the host opens a chest; the guest sees none of its drops.
- `src/vehicle.rs`: `Vehicle` (official `GadgetVehicleComp`, on every excel type `Vehicle` gadget:
  owner, seats, stamina), `create_player_vehicle` (official `createPlayerVehicle`: needs type
  `Vehicle` and a `BinOutput/Gadget` vehicle block, `VISION_MEET`, the block's level and stamina,
  an older vehicle of the same owner and gadget dies with `SUB_REPLACE`), `enter`, `exit`,
  `riding`, the `VehicleInteractReq` handler (success to the scene, a refusal to the sender),
  the `LeftScene` cleanup (a guest's vehicles die with `SUB_PLAYER_LEAVE`), the
  `player_leaving` hook that gets a rider off as it leaves its scene, avatar guid intact, the
  `leaving` and `despawning` hooks that unseat riders of a vehicle or scene going away,
  `SceneGadgetInfo.vehicle_info` and the rider avatar's `cur_vehicle_info`, and the rider's
  `VehicleEntered` and `VehicleExited` (official `EnterVehicleEvent` and `ExitVehicleEvent`, with
  the seconds seated from each `Rider`'s wall clock entry; `VehicleExited` goes through
  `VehicleExitHooks`, inline). No distance or cooldown check: the `CONST_VALUE_VEHICLE_CONFIG`
  slot order is unrecovered.
  - [ ] **In-game:** at the unlocked Waverider waypoint 1003 (`tp 4887 440 4703 3`), summon a
    Waverider, board it and sail; the boat appears on the water, the avatar sits in it and steers
    it, and a co-op guest sees the avatar seated.
  - [ ] **In-game:** summon a second Waverider at the same waypoint; the first one disappears and
    the new one stays.
  - [x] **In-game:** on an account without achievement 81075, sail a Waverider for over three
    minutes, log out while seated and log back in; 81075 has completed.
  - [x] **In-game:** with two 7.2 clients in co-op, the guest summons a Waverider, boards it and
    logs out while seated; the host sees the boat emptied with no avatar left in its seat.
  - [ ] **In-game:** in co-op, the guest summons and boards a Waverider, then leaves the world; the
    host sees the boat disappear.
- `src/view.rs`: Official `GadgetViewComp` on `ViewPoint` gadgets: `View` (its info's
  `interact_id` is the gadget id), `SceneryViewed` for the codex, then the group death
  (`ANY_GADGET_DIE`, one-off record) and dead then `VISION_DIE` on a `Finish`.
  - [ ] **In-game:** `tp 2495 245 -1413 3` to the Starfell Lake viewpoint (scene 3, group
    133003635, config 635001, at 2498 242 -1416), walk into the floating marker and use its
    prompt; the camera pans and the marker vanishes.
  - [ ] **In-game:** after that, log out and back in, then return to the Starfell Lake viewpoint
    (one-off in its script); the marker is gone.
  - [ ] **In-game:** on a pack carrying `Server/ViewpointOneoff.json`, `tp 2426 246 4903 3` to
    the viewpoint of group 133403728 (config 728001, no `isOneoff` in its script, at 2429 243
    4906) and view it; log out and back in, walk away until the group unloads and return. The
    marker stays gone and the Archive's Scenery Spots page still lists it.
- `src/wave.rs`: `wave_layout`, official `CreateGadgetWave`'s grid: cells per axis truncated from
  the box over the gadget size, official's selection sampling then a shuffle, each cell's centre
  with official's float y; `MAX_WAVE_GADGETS` (80).
- `src/weapon.rs`: `WeaponGadget` and `sync_field_weapons`, official `AvatarWeaponGadget`: a
  hidden `Weapon` entity, `ChildOf` the avatar, under 041's `OnField.weapon_id` for each field
  avatar whose weapon has an excel row; replaced on a weapon change (same id) and despawned off the
  field. `AvatarEquipChangeNotify` is the game seam's; the weapon's scene info is player-core's.
  - [x] **In-game:** log in; the current avatar holds its weapon. Switch the weapon; the weapon in
    hand changes for the player and for a co-op partner.
  - [ ] **In-game:** hit a hilichurl with a catalyst or bow normal attack whose hit names the
    weapon entity; the hilichurl takes damage and the server log has no unknown attacker line.
- `src/worktop.rs`: `Worktop`, `set_options`, `del_option`, the `SelectWorktopOptionReq` handler
  and `WorktopSelected`. Options start as the script's `worktop_config.init_options`, and are
  saved only when the gadget is `persistent` and the config `is_persistent`.
  - [ ] **In-game:** walk to worktop 455006 of group 133106455 (scene 3, near x -944, y 208,
    z 1679); it offers option 751 from its `init_options`, with no script call setting it.
  - [ ] **In-game:** at a worktop whose script offers an option, pick it; the option's effect
    happens and the option list updates.
  - [ ] **In-game:** in co-op, have the guest pick an option on worktop 66016 of group
    133002066 (scene 3, near x 1113, z -437, `is_guest_can_operate = true`); the option runs.
    Waits on its quest: the group is `dynamic_load` (058 calling 046's `register_dynamic_group`).
- `src/world_spawns.rs`: `overlay_groups`, 049's `WorldSpawns` overlay: each 017
  `WorldSpawnRow` of a block with no scripted group becomes 046's `OverlayGroup`, one suite
  holding its monsters and gadgets (a spawn naming both is a monster), with the overlay's own
  load mesh and the row's optional `refreshId` as its `refresh_id`. The game builds and inserts
  it with `[game.world] world_spawns` on.
  - [ ] **In-game:** with `world_spawns = true` and a pack missing one block's script, walk into
    that block; its overlay monsters stand at their positions and can be killed.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every scene 3 gather point spawns as
  a modelled gadget, none as the `GatherPoint` placeholder.
