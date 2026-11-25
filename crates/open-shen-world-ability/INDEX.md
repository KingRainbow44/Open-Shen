# Index of `open-shen-world-ability/`

Abilities for one world task (plans 044 and 045, M3): ability instances and embryos, applied
modifiers and ability states, global and override values, the ability invoke stream, the actions
and mixins the server runs, client ability init and the ability sync late joiners and new
authorities read.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/error.rs`: `AbilityError`, whose message is the `AbilityInvocationFailNotify` reason.
- `src/exec/actions/`: Stage 1 action executors: `HealHP`, `LoseHP` and `AttackByEnergy`
  (`hp.rs`; a parented `LoseHP` and `AttackByEnergy` name their ability on the `HpChange`), `AvatarSkillStart` (emitting `AvatarSkillStarted`; a burst with a special energy
  start cost spends the gauge unless the site's energy ratio is 0) and `ReviveElemEnergy`
  (`skill.rs`), `ReviveStamina` and `DeductStamina` (`stamina.rs`), the server override map and global value actions
  (`SetOverrideMapValue`, `SetGlobalValueToOverrideMap`, `SetRandomOverrideMapValue`,
  `SetGlobalValueByTargetDistance`, `GetTeamTotalMaxEnergyToOverridemap`,
  `SetTeamFightPropertyToOverrideMapKey`, `ResetAbilitySpecial`, `SetCrashDamage`,
  `GetFightProperty`, `SetGlobalValueV2`, `CopyGlobalValue`, in `values.rs`), `EquipAffixStart` with the runtime
  `AffixCooldowns` (`affix.rs`), `DebugLog` and `ServerMonsterLog` (`log.rs`), `AddHPDebts` and
  `ReduceHPDebts` through `HpDebtHooks`, which init fills with world-combat's debt calls
  (`HpDebtHooks::COMBAT`), as does `HealHP` on an avatar (`debt.rs`), `ReviveAvatar` and
  `ReviveDeadAvatar` on the `HealHP` amount (`revive.rs`; `ReviveDeadAvatar` reaches every
  player's field avatars under `isReviveOtherPlayerAvatar`, each within `range` of the target's
  player location), `AddServerBuff` and `RemoveServerBuff` on an avatar target through
  world-combat's `add_avatar_buff`, `del_avatar_buff` and, for a held team buff,
  `del_team_buff_id` (`buff.rs`), `AddClimateMeter`, `ResetClimateMeter` and
  `ChangeEnviroWeather` over world-scene's climate meter and weather areas (`climate.rs`),
  `ChangeTag` into the target's `EntityTags`, with an `EntityTagChangeNotify` to its whole scene
  on every change (none off any scene) and the tags in `SceneEntityInfo`'s `tag_list` (`tag.rs`),
  `UseItem` into the `UseItemFromAbility` intent for an avatar using it on itself (`item.rs`),
  `RequestEscoffierFood` emitting `AbilityCookRequested` for the target avatar or the target's
  top owner avatar (`cook.rs`), skill cooldowns (`cooldown.rs`): the cooldown
  `AvatarSkillStart` queues into the avatar's `SkillCooldowns`, changed by the granted talents'
  `ModifySkillCD`, `ModifyAvatarSkillCD`, and `AvatarShareCDSkillStart` and `ClearShareCD` over
  world-combat's share cooldowns; `ModifySkillCDByModifierCountMixin`'s invoke executor, registered
  in `mixins/mod.rs`.
  - [ ] **In-game:** with Noelle (her passive that cuts Breastplate's cooldown per four hits
    unlocked), use her elemental skill, land a dozen normal attack hits, note when the client's
    countdown would end, then relog at once; after the relog the cooldown ends at that same
    moment, and the server log shows no failed invoke for the mixin.
  - [ ] **In-game:** with Yun Jin at constellation 1 (an 18% shorter skill cooldown, her
    `ModifySkillCD`), use her elemental skill, note when the client's countdown would end, then
    relog at once; after the relog the cooldown ends at that same moment, not later.
  - [x] **In-game:** use an avatar's elemental skill, log out while its cooldown runs with more
    than 5 s left, and log back in; the skill button shows the cooldown still running from where
    it was, and the skill cannot be used again until it ends.
  - [x] **In-game:** use a two-charge skill (Sucrose at constellation 1) twice; both charges show
    as cooling, the first returns after one cooldown and the second after another.
  - [ ] **In-game:** in the diving activity, use the swordfish slash, then the other skill sharing
    its share cooldown; the second is refused while the first cools, and the server log shows
    the refused share cooldown start.
  - [ ] **In-game:** with Razor, use his elemental skill, then his burst while the skill cools;
    the skill cooldown resets (his passive's `ModifyAvatarSkillCD`), and after a relog the skill
    is still ready.
  - [ ] **In-game:** once the Pitch Pot or the toy brick gadget is reachable, use its throw, then
    the action that clears its share cooldown; the throw can be used again at once.
  - [ ] **In-game:** once the seam routes `UseItemFromAbility` to the player's materials, with
    item 100084 in the bag, throw during the quest that grants `Avatar_PlayerBoy_FindCatThrow`;
    the bag holds one fewer after each throw.
  - [ ] **In-game:** capturing packets, hold Escoffier's elemental skill until her cook progress
    reaches 150; an `AbilityInvocationsNotify` entry for her pot's `RequestEscoffierFood` site
    reaches the server.
  - [ ] **In-game:** capturing packets, use Columbina's elemental burst, then have a co-op guest
    join while its field is up; the host receives an `EntityTagChangeNotify` when the tag is
    added, the field entity in the guest's `SceneEntityAppearNotify` carries `tag_list`
    `["Columbina_ElementalBurst_MoonField"]`, and both clients receive an `EntityTagChangeNotify`
    when the tag is removed.
  - [ ] **In-game:** in co-op, let the guest's avatar fall, then have the host, with Qiqi at
    constellation 6, use her burst while its constellation 6 cooldown is ready, standing within
    40 m of the guest; the guest's avatar returns to the field, and one standing farther away
    stays down.
  - [ ] **In-game:** once `AbilitySource::EquipAffix` grants land (plans 056 and 044), equip a
    weapon whose passive has a cooldown (Favonius Sword) and land a crit that procs it;
    particles drop, and the passive does not proc again until its 12 s cooldown ends.
  - [ ] **In-game:** fight a deep-sea drake with low energy and let its energy-draining attack
    land; the avatar's energy drains first, then it loses HP, and an invincible avatar (mid-dash)
    keeps its HP.
  - [ ] **In-game:** in co-op, both players use their skills and bursts on a hilichurl camp; the
    effects play as before on both clients while the server sends `ServerUpdateGlobalValueNotify`
    for each `SetGlobalValueV2` without `randomInRange` (a random one stays relayed), and the
    server log has no `AbilityInvocationFailNotify` other than `invoke target ... is not in the
    scene` for a monster that died a moment before (official 3.4 fails those the same way).
  - [ ] **In-game:** with Qiqi at constellation 6 in the team, let another avatar fall, then use
    Qiqi's burst; the fallen avatar returns to the party with half its max HP.
  - [x] **In-game:** use a Pyro avatar's elemental skill on a hilichurl; the hilichurl shows the
    Pyro aura and the server log has no `AbilityInvocationFailNotify`.
  - [x] **In-game:** fill a burst, then use it; the energy bar empties when the burst starts and
    refills from particles afterwards.
  - [x] **In-game:** with Skirk on the field, use her elemental skill; Serpent's Subtlety rises
    by 45 and drains while Seven-Phase Flash lasts, and after another skill fills it past 50 her
    burst is castable.
  - [x] **In-game:** with Skirk on the field and Serpent's Subtlety filled by the `energy`
    command, use her burst; it fires and the gauge empties when it starts.
  - [x] **In-game:** with Mavuika on the field, use her skill and normal attacks; Fighting Spirit
    rises, and once at 100 her burst is castable.
  - [ ] **In-game:** with Mavuika on the field and Fighting Spirit filled to 200 by the `energy`
    command, use her burst; it fires with the full Fighting Spirit bonus and the gauge empties
    when it starts.
  - [x] **In-game:** apply Hydro then Pyro to one monster; Vaporize shows on the hit.
  - [x] **In-game:** heal with Barbara's skill after taking damage; the HP bar rises and stays
    there after swapping avatars.
  - [x] **In-game:** hold a claymore charged attack; stamina drains while held and matches the
    client's bar after release.
  - [ ] **In-game:** in Dragonspine with the cold meter partly filled, stand by a warming source
    (a lit bonfire or a Scarlet Quartz); the Sheer Cold meter drops and the props follow.
  - [ ] **In-game:** fight a boss whose ability runs `ChangeEnviroWeather` (Andrius, Azhdaha or
    the Raiden Shogun weekly boss); the arena's sky changes with a smooth transition and returns
    after the phase.
- `src/exec/damage.rs`: S4 behind world-combat's `[game.combat] recompute_damage` (off, every
  hook returns at once): `DamageHooks.attack` (the hit's `DamageByAttackValue` or
  `TriggerAttackEvent` site by its `ability_identifier`, floats through `eval`; none for an anim
  event, a modifier attack, a level element ability, `canHitHead` or `bulletWane`) and
  `DamageHooks.mixins` (an actor's mixins in official `foreachMixin` order: `ModifyDamageMixin`
  on `onHittingOther`, `ModifyBeHitDamageMixin` on `onBeHittingOther`, `MonsterDefendMixin` and
  `ClampDamageReceivedMixin` on `onBeingHit`, and `ElementShieldMixin` there, which takes a hit
  inside its `shieldAngle` of the hit's force angle to no damage, and `EliteShieldMixin` and
  `GlobalMainShieldMixin`, which absorb such a hit by official `tryCostEliteShield` and write
  `costShieldRatioName`); `ByTargetForwardAndSelfPosition` reads the hit's entity angle. The hit
  keeps the client number when a listed damage mixin holds an unread key or predicate
  (`ByHitBoxType`), an attacker holds `ModifyDamageCountMixin`, the defender holds a global sub
  shield or a shield that heals by absorbed damage, or either holds a 7.2 mixin with no 3.4 hook that changes, absorbs or
  rejects a hit (`DEFENDER_7_2`, `ATTACKER_7_2`, audited against the whole 7.2 pack), or the
  attacker's or defender's team entity holds `AreaLevelOverrideMixin` (walked as official
  `AbilityGlobalSubShieldMixin` walks it). `DamageHooks.hit_source` runs whatever the switch: the
  hit's ability from its caster's instance, and its modifier's applier, else the modifier owner.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true` and
    `open_shen_world_combat=debug`, hit a hilichurl with a physical normal attack while an
    ability holding a `ModifyDamageMixin` for normal attacks is up; the HP bar drops by the
    client's numbers and the server log has no "server damage" line.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true`, land big physical hits in La
    Signora's boss fight; no single hit takes more than about 30% of her max HP (20% while she is
    the `LaSignora_Harbinger` monster), as the client shows.
  - [x] **In-game:** with `[game.combat] recompute_damage = true`, hit a shield hilichurl's
    shield from the front; the client shows the block and its HP bar does not move.
  - [x] **In-game:** with `[game.combat] recompute_damage = true`, hit an Abyss Mage while its
    elemental shield is up; its HP bar does not move until the shield breaks, then drops by the
    client's numbers.
  - [x] **In-game:** with `[game.combat] recompute_damage = true`, put up Zhongli's Jade Shield
    and take hits from a hilichurl; the avatar's HP bar holds while the shield absorbs them.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true`, solo with Noelle, put up her
    Breastplate and take hilichurl hits; the avatar's HP bar holds until the shield breaks, then
    drops by the client's numbers.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true`, put up Dehya's E field and
    take hilichurl hits on the active avatar; its HP bar matches the client's after each hit.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true` and
    `open_shen_world_combat=debug`, hit a Lloigor or an abyss monster while its
    `DamageShieldBarMixin` or `FrequencyShieldBarMixin` shield holds; the log says "a 7.2 damage
    mixin has no 3.4 hook" and the HP bar moves by the client's numbers.
  - [ ] **In-game:** blocked on a known 7.2 team that puts
    `TeamAbility_StarSuperconductor_Buff_AddHurt` on the active avatar (none found yet): with
    `[game.combat] recompute_damage = true` and `open_shen_world_combat=debug`, hit a monster
    while it holds; the log says "a 7.2 damage mixin has no 3.4 hook" and the HP bar moves by the
    client's numbers.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true` and
    `open_shen_world_combat=debug`, hit a monster in The Grey's level 3 gallery, whose team
    ability holds `AreaLevelOverrideMixin`; the log says "the team's area level override is not
    modelled" and the HP bar moves by the client's numbers. Waits for a pack defining
    `AbilityGroup_TheGrey_AreaLevelOverride_Team`, or for the server to apply the gallery's
    `teamAbilityGroupList`.
  - [ ] **In-game:** blocked on a 7.2 play that spawns the `TowerDefenceV4` shooter or trap
    towers: with `[game.combat] recompute_damage = true` and `open_shen_world_combat=debug`,
    upgrade a tower to an element level and let it hit a monster; the log has a "server damage"
    line for the hit, not an unread mixin, and the HP bar moves by the client's numbers.
- `src/exec/lua.rs`: `ServerLuaCall` as the ability half of official `handleAbilityLuaCall`: the
  `AbilityLuaCall` intent for the script side to run, resolved when the action runs (`LuaCallSrc`:
  the source or, under `isTarget`, the target, its gadget owner under the `Owner` call types,
  with its entity id, owner uid, and the group, config and gadget ids from `LuaCallHooks`, which
  world-group and world-gadget install; the source and target entity ids, the ability hash, the
  sender's uid; the params evaluated only under a non-zero `paramNum`, none past 3).
- `src/exec/mixins/`: Stage 1 mixins: `MixinHooks` run on invoke, add and remove
  (`attach_ability`, `attach_modifier`), `owner_killed` (official `onKill` on every mixin of a
  dying creature, a `KillFn` hook handed the `CreatureDied`; no subscriber yet), `MixinStates`
  and `recover_infos` (official
  `fillRecoverInfo`), `AvatarCombatMixin` writing world-combat's `InCombat` (`combat.rs`),
  `ModifySkillCDByModifierCountMixin` (executor in `actions/cooldown.rs`),
  `CostStaminaMixin` (`stamina.rs`), `DebugMixin`, `ResistClimateMixin` into the player's
  `ClimateResists` and `climate_resist_ratio`, world-scene's `ClimateResistHook` (`climate.rs`),
  `ReviveElemEnergyMixin` (`energy.rs`), the
  element, shield bar, elite and global shields (`shield.rs`), `AvatarSteerByCameraMixin`'s
  stamina hold (`steer.rs`), and `LimitHpDebtsByTagMixin` with `SwitchHealToHPDebtsMixin`, whose
  `switch_heal` `HealHP` asks first with its heal tag (`debt.rs`; inert while its predicates hold
  a kind the server cannot read, and its invoke ignored under a heal tag check).
  - [ ] **In-game:** use a skill or burst whose config holds `ReviveElemEnergyMixin`; the energy
    bar fills while it lasts and holds the same value after swapping avatars.
  - [x] **In-game:** in co-op, the host fights an Abyss Mage with its elemental shield up, then
    the guest joins; the guest sees the mage's shield bar.
  - [ ] **In-game:** in co-op, the host fights a monster with an elite shield, then the guest
    joins; the guest sees the shield, full until S4 and `ShieldAbsorbed` track the host's hits.
  - [ ] **In-game:** on the 7.2 pack, heal Clorinde from another avatar while her skill is up;
    the heal becomes Bond of Life instead of HP, while her own skill's heal still lands as HP,
    and the bond is still there after a relog.
  - [ ] **In-game:** once 018 names `maxHpDebtRatio` and `hpDebtTags` (7.2 hides both), with an
    avatar whose ability holds `LimitHpDebtsByTagMixin`, stack Bond of Life past the limit; the
    bond stops at the cap while the modifier lasts.
  - [ ] **In-game:** steer an ability that holds `AvatarSteerByCameraMixin` (no
    `canReviveStamina`); stamina does not refill while steering and resumes about a second
    after.
  - [ ] **In-game:** with `open_shen_world_combat=trace`, sprint across deep water with Mona's or
    Ayaka's alternate sprint until stamina runs out; a stamina line naming `Ability` with the cost
    reaches 0, the team drowns and reloads at the shore, with no `AbilityInvocationFailNotify`.
  - [ ] **In-game:** once 045's Snezhnaya frigid is built, walk into a Snezhnaya frigid zone in
    the open world; the team gets `SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_Basic` and the frigid
    UI appears.
  - [ ] **In-game:** stand in the zone; the frigid bar rises at the official pace for the zone's
    level, and at full the current avatar loses HP each second.
  - [ ] **In-game:** with the bar partly full, stand by a warm point or in a warm area; the bar
    falls and stops rising, as official.
- `src/exec/mod.rs`: `Executors` (one `ActionFn` per `ActionKind`, `MixinHooks` per `MixinKind`,
  one `PredicateFn` per `PredicateKind`), `ExecCtx` (with the invoke's `sender`, none in server
  hooks), `ExecError`, `UnimplementedStats`,
  `run_site` (invokes with a `local_id`; an unstored modifier or team instance is unseen; a mixin
  invoke runs only on a mixin of its modifier or ability, as official `getMixin`, an ability
  mixin on the ability's caster),
  `run_lose_hp` (official `metaHandleLoseHp`: the `LoseHP` site of the head's modifier, on its
  parent instance or else its named config, where `LoseHP` reads fixed values only) and `eval`
  (or `eval_with` on a given instance and config specials) of a `DynamicFloat` (a malformed one
  is 0; a server global value is read only under `use_server_dynamic_value`); test `Stage`.
  - [ ] **In-game:** with `open_shen_world_ability=debug`, fight until a monster's modifier sends
    an `ABILITY_META_LOSE_HP` invoke; its HP bar drops and the server log has no
    `AbilityInvocationFailNotify` for it.
  - [ ] **In-game:** in Dragonspine, stand inside a warm bonfire's range while the cold rises;
    the meter stops rising (`ResistClimateMixin`), and it rises again once out of range.
- `src/exec/predicates.rs`: The 16 Stage 1 predicates as official checks them (`run_predicates`,
  `PredicateCtx`, official target resolution), the S4 hit predicates on `PredicateCtx::hit`
  (`ByAttackTags`, `ByAttackType`, `ByHitElement`, `ByElementReactionType`; false without a
  hit), 7.2's heal tag check on `PredicateCtx::heal_tag` (`EKFEGIIACOL`; false outside a heal),
  `FeatureTags` and `GadgetEntityType`.
- `src/grant.rs`: `sync_granted_abilities` on a new avatar or a `GrantedAbilities` or
  `GrantedTalents` change (config abilities, the `avatarAbilities` of its scene's level entity
  config, `defaultAvatarAbilities`, then grants in source order, then the owner's avatar ability
  groups;
  talent `ModifyAbility` specials into the server override map, those under 7.2's unnamed
  `Hexenzirkel` condition left out, `UnlockTalentParam` into `TalentParams`),
  `init_monster_abilities` and
  `init_gadget_abilities` (excel `FeatureTags` on avatars and monsters, `GadgetEntityType` on
  gadgets; official `getAllCommonAbility` order; none for a monster or moving
  gadget while the pack leaves `nonHumanoidMoveAbilities` unnamed, nor for a gadget whose move
  type 7.2 obfuscates), the embryo diff
  `reconcile` (a dropped embryo's id keeps a client instance of another name) and its once-per-hash warning for an ability the pack lacks.
  - [ ] **In-game:** with `open_shen_world_ability=debug`, walk into a hilichurl camp and fight
    it; the server log has no `AbilityInvocationFailNotify` line for the hilichurls.
  - [ ] **In-game:** with `open_shen_world_ability=debug`, walk up to a group gadget with config
    abilities (a wind current or a puzzle gadget) and let it act; the server log has no
    `AbilityInvocationFailNotify` "no instance" line for it.
  - [x] **In-game:** log in fresh and swap through the team; each avatar's normal attack combo
    plays and hits, with no `AbilityInvocationFailNotify` in the server log.
  - [ ] **In-game:** with `[game.ability] use_server_override_map = true`, unlock Bennett's second
    constellation through admin commands and drop him below 70% HP; Energy Recharge on the
    attributes page rises by 30%.
  - [ ] **In-game:** unlock a constellation through admin commands while that avatar is on the
    field, then use its skill and burst; both play and hit, and the server log has no
    `AbilityInvocationFailNotify`.
  - [x] **In-game:** with quest 35721 running (`quest clear 357 @<uid>`, then
    `quest accept 35721 @<uid>` if it did not come back), `tp 2252 216 -888 3` to the domain
    entrance by the Mondstadt fountain (scene 3 point 67), enter Stormterror's domain (dungeon
    2004) and left-click at Dvalin; the Traveler fires wind blades that hit its weak points
    instead of plunging.
  - [ ] **In-game:** log in fresh and enter the big world; normal attack, skill and burst work on
    every team avatar, the server log has no `AbilityInvocationFailNotify` or no-ability-config
    warning for `GrapplingHookSkill_Ability`, and at a Sumeru grappling point the hook prompt
    appears and works.
- `src/group.rs`: `SkillLock` and `set_allow_use_skill`, which sends `CanUseSkillNotify` only on
  a change; `AbilityGroups` on the player (official `PlayerAbilityGroupComp`'s none and team
  filters as sets), `GroupTarget`, `attach_ability_groups` and `detach_ability_groups`, which
  change a list of names, then reconcile the player's synced avatars or its team entities once
  (`Origin::Group`, last in the list) and send `AbilityChangeNotify` for a changed, initialised
  entity in a scene; a name the pack lacks warns once per world.
- `src/ids.rs`: `InstancedAbilityId` and `InstancedModifierId`.
- `src/init.rs`: `ClientAbilityInitFinishNotify`, `ClientAbilitiesInitFinishCombineNotify` and
  `ClientAbilityChangeNotify` handlers with official's caps; each dispatches, finishes init and
  forwards the notify once to the other players official's `getCreatureNotifyPlayerUid` names
  (every other scene player for a change notify), dropped for the sender's own entities while
  its entry is still `Notified`; `clear_abilities`, official's `clearAbilityComp` on
  `InfoHooks::avatar_left`, which leaves no embryos; `rebuild_abilities` on `avatar_entered`,
  the clear, then feature tags and talent params, then the embryos of the avatar's new scene.
  - [ ] **In-game:** B alone in its world, A asks to join and B accepts; after B's reload, B's
    Kaeya normal attacks and casts his skill, and so does B's Traveler after a switch.
  - [ ] **In-game:** in co-op, the guest walks up to a hilichurl camp the host already sees; the
    guest's monsters play their idle and attack abilities in sync with the host's.
  - [x] **In-game:** put up a shield (Zhongli or Noelle skill), then teleport to a waypoint in a
    domain; after loading the avatar has no shield, takes damage and its skills still work.
- `src/instance.rs`: `Abilities` (instances by id, the server-owned `Embryo` list client meta
  never touches, `InitState`), `AbilityInstance` (client and server override maps), `Origin`,
  `add_ability`, `remove_ability` (with its modifiers on any entity), `find_by_hash`.
- `src/invoke.rs`: `AbilityInvocationsNotify` and `AbilityInvocationFixedNotify` handlers: a
  notify of more than 49 entries is dropped whole, every entry is forwarded by its
  `forward_type` to official's `notify_players` (nobody for a non-authority sender without
  `is_ignore_auth`, nor for the scene entity), then dispatched when `is_ignore_auth` or
  `can_handle`: to `exec` with a `local_id`, else to `meta`.
  - [ ] **In-game:** with `open_shen_world_ability=trace`, log in and enter the big world; the
    log shows "scene ability invoke ... dispatched" and no "unknown entity 0x98100001" or
    "unknown entity 2551185409" line.
  - [x] **In-game:** use an avatar's elemental skill and burst; both animate and hit, and the
    server log has no `AbilityInvocationFailNotify`.
  - [x] **In-game:** in co-op, the host uses a skill near the guest; the guest sees the skill's
    effects (a shield, a summon) appear on the host's avatar.
  - [ ] **In-game:** in co-op, both players in the world, the host's Zhongli at constellation 2
    uses his burst within 40 m of the guest; the guest's own avatar shows the Jade Shield shell
    and the guest's shield bar (only this burst path shields other teams, the plain skill shield
    stays on the caster's team).
  - [ ] **In-game:** in co-op, the host uses Zhongli's burst near the guest; the guest sees the
    meteor fall.
- `src/lib.rs`: Module list, re-exports, `PLUGIN` (with world-combat's; grants sync before
  `CombatSet::Recalc`) and the `InfoHooks` it registers.
  - [x] **In-game:** change an avatar's weapon to one whose passive raises a stat; the attributes
    page shows the new value at once, without a relog.
- `src/meta.rs`: The meta invoke rows: modifier change (its `Actor_HpThresholdRatio`, fight prop
  properties and `duration` evaluated on the parent instance; an applied one with a
  `server_buff_uid` marks that buff added through world-combat's `record_modifier_added`, and
  every applied one passes `reaction_source.rs`), lose
  HP, special float argument, override params, global values, add and remove ability (the
  client's echo of a held embryo only replaces its client override map, an add of another
  ability at an embryo id is refused while the embryo's instance is live), modifier apply entity and durability (one with both named floats 0, as every 7.2 one is, keeps
  the stored durability), pose parameter, element reaction (world-combat's `record_reaction`),
  special energy delta (argument 25, the 7.2 client's own `ReviveSpecialEnergy` change, into
  world-combat's `add_special_energy`).
  - [x] **In-game:** eat an ATK-boosting dish, then teleport to a waypoint; after loading the
    attributes page shows the dish's ATK bonus once and the buff icon is still there.
  - [x] **In-game:** log in, teleport to a waypoint in the same scene, then let the current
    avatar die to a monster and revive the team at a Statue or with a revive dish or `heal`;
    E, Q and normal attacks work on every avatar without a relog.
  - [x] **In-game:** log in, `tp` within the same scene, let monsters wipe the team and press
    Revive; Amber's E casts (Baron Bunny appears, the cooldown starts) without a relog.
  - [x] **In-game:** with `[game.combat] recompute_damage = true` and
    `open_shen_world_combat=debug`, set up Amber, Bennett, Zhongli and Kaeya (Pyro resonance),
    then hit a Lv1 hilichurl with Kaeya's E and another with Zhongli's normal attacks; each
    "server damage" line matches the client's number and the HP bar drops by it.
- `src/modifier.rs`: `AppliedModifier`, `Modifiers` keyed by scope and id, `AbilityConfig` (the
  modifier id bound, official 2000 by default, and the `use_server_override_map` switch, off),
  `AbilitySwitches` (`use_server_dynamic_value` and `expire_modifiers`, both off),
  `apply_modifier` and `remove_modifier` (with their mixin hooks), `tick_modifiers`, which under
  `expire_modifiers` removes a modifier one second past its `duration`.
- `src/props.rs`: `ModifierProperty`, `PropPiles` (official `PileValue` sums, limited entries in
  their `AbilityProps` row), the `PropSource::Ability` map with official's clamp props, the
  max HP refill of a non-avatar, `Actor_FallingDamageRatio` into world-combat's
  `FallingDamageRatio` and the mute and rock ratio props into its `DamageProps`.
  - [ ] **In-game:** use Bennett's burst and stand in its field; the attributes page shows the
    attack bonus while inside and drops it after leaving.
- `src/reaction_source.rs`: Official `recordElementReactionModifierSource`, for a scene caster's
  modifier: `ElementAbility_Electric`'s shock modifiers keep their applier as the target's
  world-combat `ShockSource`, `ElementAbility_Freeze`'s freeze modifiers report a `Freeze`
  `WatchedReaction` for the applier's player, and `ConductShock` or `ConductShock_Alter` takes
  the applier's first source of `ElementShock` as the target's `ShockSource`.
- `src/state.rs`: `AbilityStates` as counted piles and `AbilityStateChanged` on 0 to 1 and back,
  which also set world-combat's `HpGuards` slots (`Invincible`, `LockHP`, `NoHeal`, `Limbo`) as
  official `addAbilityState`; `HpThresholdRatios`, official's `Actor_HpThresholdRatio` pile
  (`Top`), which sets `HpGuards::hp_threshold_ratio` and so the limbo line; `TalentParams`
  (ability name and `talentParam` pairs, for `ByUnlockTalentParam`). `StateSources` keeps each
  state's first source (`first_source`) and, on a holder `StateTimerHooks::timed` accepts, its
  source's player and player clock, so the state's end emits `AbilityStatePassed`.
  - [ ] **In-game:** dash through a monster's attack (the sprint's `Avatar_SprintBS_Invincible`
    state); no HP is lost, and the HP bar after a relog shows the same value.
  - [ ] **In-game:** fight a boss into a phase change that holds it at an HP line (an invincible
    or limbo phase) and keep hitting it there; after a relog the HP bar is still at the line,
    and the next phase does not end on the first hit.
- `src/sync.rs`: `ability_control_block` (the embryo list), `ability_sync_state` (with
  `mixin_recover_infos`; a modifier's `parent_ability_entity_id` is 0 for the holder's own
  ability and all ones for a gone caster, and a `"Default"` override name is left out, as
  official), `send_ability_change` (to the entity's
  owner only, a team entity's included),
  `PoseParameters` (replayed in `name_id` order in `pose_para_list`), and the entity, avatar enter,
  team avatar, team enter and mp level enter info hooks (the entity and team avatar ones send an
  avatar's state not inited, so a peer's 7.2 client builds it from the embryos), and
  `on_transfer_finished` (to an arriving player, peers' override maps by name, then their live
  modifiers as their owners' adds).
  - [ ] **In-game:** in co-op, the host's Zhongli at constellation 2 uses his burst within 40 m of
    the guest; the guest sees the meteor fall, the Jade Shield shell on its own avatar and its
    shield bar.
  - [ ] **In-game:** in co-op, the host uses Beidou's elemental skill near the guest; the guest
    still sees the skill's lightning arc on the host's Beidou.
  - [ ] **In-game:** in co-op, the host puts up a shield (Zhongli or Noelle skill), then the guest
    joins; the guest sees the shield on the host's avatar.
  - [ ] **In-game:** in co-op, the host accepts a join and holds Zhongli's E before the guest's
    loading screen clears; once in, the guest sees the Jade Shield shell and its rotating stone
    fragments around the host's Zhongli, not only the stele and its ground wave.
  - [ ] **In-game:** in co-op, the host holds a skill pose (Wanderer hovering in his skill), then
    the guest joins; the guest sees the host's avatar in the same pose.
- `src/team.rs`: `init_server_entity_abilities`, the scene, team and mp level default lists on
  `InfoHooks::spawned`, then the scene's level config `abilities` outside dungeons, and on a team
  entity its scene's level config `teamAbilities` (dungeons too), then its owner's team ability
  groups (`server_entity_wanted`).
  - [x] **In-game:** log in fresh and enter the big world; the scene loads and the server log has
    no `AbilityInvocationFailNotify` for the scene, team or mp level entity.
  - [ ] **In-game:** with mist trial schedule 5114001 open, enter the Howling Trial (dungeon 8301,
    scene 47201) through the activity page; the `PlayerEnterSceneNotify` team ability info lists
    `ActivityAbility_MistTrialV3_Team_47201`, within a few seconds the client's `ServerLuaCall`
    runs `SLC_MistTrial_TryStartChallenge` on group 247201001, and the challenge timer and gallery
    31001 start.
- `src/testing.rs`: Test harness with a small ability pack.
- `src/values.rs`: `OverrideMap`, `KeyNames` (override keys by the names clients sent them),
  `GlobalValues`, `ServerGlobalValues`, `key_of`,
  `set_global_value` (client writes to `SGV_` keys are ignored, a 7.2 entry without a float
  is 0), `set_server_global_value`
  (`SGV_` keys only, sent to every player in the scene), `seed_server_global_values` (the same
  keys on an entity not yet shown, no notify), `add_server_global_value`,
  `dynamic_value` (client values, then server ones, official's single map),
  `send_global_value_update` (a `ServerUpdateGlobalValueNotify` add or set the server does not
  keep), `ServerDynamicValues` with `set_server_dynamic_value` and `read_dynamic_float`
  (official `server_dynamic_value_map_`, never synced) and the server-side global value writes
  the value actions share.
- `tests/pack.rs`: With `OPEN_SHEN_TEST_PACK`: a 7.2 hilichurl's embryos (the non-humanoid list,
  then its config abilities).
