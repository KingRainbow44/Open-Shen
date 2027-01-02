# Index of `open-shen-world-ability/`

Abilities for one world task (plans 044 and 045, M3): ability instances and embryos, applied
modifiers and ability states, global and override values, the ability invoke stream, the actions
and mixins the server runs, client ability init and the ability sync late joiners and new
authorities read.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/commands.rs`: The plugin's admin command `train call <player>`, `commands` and `register`.
- `src/error.rs`: `AbilityError`, whose message is the `AbilityInvocationFailNotify` reason.
- `src/exec/actions/`: Stage 1 action executors: `HealHP`, `LoseHP` and `AttackByEnergy`
  (`hp/mod.rs`; a parented `LoseHP` and `AttackByEnergy` name their ability on the `HpChange`), `AvatarSkillStart` (emitting `AvatarSkillStarted`; spends the skill's energy cost times the site's
  energy ratio; a burst with a special energy start cost spends the whole gauge unless that ratio is 0) and `ReviveElemEnergy`
  (`skill/mod.rs`), `ReviveStamina` (an avatar's player or a vehicle), `DeductStamina` and `ManipulateDiveStamina` (`stamina.rs`), the server override map and global value actions
  (`SetOverrideMapValue`, `SetGlobalValueToOverrideMap`, `SetRandomOverrideMapValue`,
  `SetGlobalValueByTargetDistance`, `GetTeamTotalMaxEnergyToOverridemap`,
  `SetTeamFightPropertyToOverrideMapKey`, `ResetAbilitySpecial`, `SetCrashDamage`,
  `GetFightProperty`, `SetGlobalValueV2`, `CopyGlobalValue`, in `values.rs`), `EquipAffixStart` with the seam's
  `AffixCooldowns` (player-core saves them) and `equip_affix_list`, `AvatarInfo`'s cooling affixes (`affix.rs`), `DebugLog` and `ServerMonsterLog` (`log.rs`), `AddHPDebts` and
  `ReduceHPDebts` through `HpDebtHooks`, which init fills with world-combat's debt calls
  (`HpDebtHooks::COMBAT`), as does `HealHP` on an avatar (`hp/debt.rs`), `ReviveAvatar` and
  `ReviveDeadAvatar` on the `HealHP` amount (`hp/revive.rs`; `ReviveDeadAvatar` reaches every
  player's field avatars under `isReviveOtherPlayerAvatar`, each within `range` of the target's
  player location), `AddServerBuff` and `RemoveServerBuff` on an avatar target through
  world-combat's `add_avatar_buff`, `del_avatar_buff` and, for a held team buff,
  `del_team_buff_id`, and on a monster or gadget through `add_creature_buff` and
  `del_creature_buff` (`buff/mod.rs`), `AddClimateMeter`, `ResetClimateMeter` and
  `ChangeEnviroWeather` over world-scene's climate meter and weather areas (`climate.rs`),
  `ChangeTag` into the target's `EntityTags`, with an `EntityTagChangeNotify` to its whole scene
  on every change (none off any scene) and the tags in `SceneEntityInfo`'s `tag_list` (`tag.rs`),
  `UseItem` into the `UseItemFromAbility` intent for an avatar using it on itself (`item.rs`),
  `AddRegionalPlayVarValue` and `SetRegionalPlayVarValue` on the target's player through the
  seam's `RegionalPlayVarHooks`, relayed only without them (`regional_play.rs`),
  `RequestEscoffierFood` emitting `AbilityCookRequested` for the target avatar or the target's
  top owner avatar (`cook.rs`), `CallPlayerSnezhnayaTrain` emitting `PlayerTrainCalled` for the
  target avatar's player, with the invoke body's train state (`train.rs`), `LevelBankAddStuff`,
  `LevelBankRemoveStuff` and `LevelBankClearZone` on the target's player (`level_bank.rs`),
  `CaptureAnimalByAvatar` emitting `AvatarCaptureRequested`
  for an invoke on the sender's avatar or what it owns, aimed at a target (`capture.rs`), 7.2's
  `ChangePhlogiston` emitting `PhlogistonChanged` by its `value` for the mixin tick's player,
  `VehiclePhlogistonChanged` for its holder on target `Vehicle` (`phlogiston.rs`), skill
  cooldowns (`skill/cooldown.rs`): the cooldown `AvatarSkillStart` queues into the avatar's
  `SkillCooldowns`, changed by the granted talents' `ModifySkillCD`, `ModifyAvatarSkillCD`, and
  `AvatarShareCDSkillStart` and `ClearShareCD` over
  world-combat's share cooldowns; `ModifySkillCDByModifierCountMixin`'s invoke executor, registered
  in `mixins/mod.rs`, and `AttachAbilityStateResistance` (`buff/resistance.rs`: official
  `ConfigBuffDebuffResistance` on the target until its modifier or ability detaches, and
  `state_duration_ratio`, official `getAbilityStateDurationRatio`), and Nod-Krai's (`nod_krai.rs`):
  `ChangeMagnetPower` with `add_magnet_power` on the team's charge, seeded at 0, `TriggerSingleMagnet`,
  the `ForceCancel..AbsorbThrow..` actions and `SetLunarisLevel`.
- `src/exec/damage.rs`: S4, run when world-combat works out a hit (`[game.combat] recompute_damage`
  on, or a challenge counts the hit's absorb): `DamageHooks.attack` (official `fromClient`: the attacker config's anim
  event by `hashed_anim_event_id`, a gadget's damage trigger action, else the hit's
  `DamageByAttackValue`, `TriggerAttackEvent` or `TriggerAttackTargetMapEvent` site by its
  `ability_identifier`, floats through `eval`, and a bullet's `bulletWane`; none for a modifier
  attack, a level element or global value ability, `canHitHead` or a 7.2 wane its unnamed keys
  leave open) and `DamageHooks.mixins` (an actor's mixins in official `foreachMixin` order:
  `ModifyDamageMixin` on `onHittingOther`, `ModifyBeHitDamageMixin` on `onBeHittingOther`,
  `MonsterDefendMixin` and `ClampDamageReceivedMixin` on `onBeingHit`, and `ElementShieldMixin`
  there, which takes a hit inside its `shieldAngle` of the hit's force angle to no damage, and
  `EliteShieldMixin` and `GlobalMainShieldMixin`, which absorb such a hit by official
  `tryCostEliteShield` and write `costShieldRatioName`, then, once the hit's mixins all resolve
  it, emit world-combat's `ShieldAbsorbed` and, under `recompute_damage`, heal the hit creature by
  `amountByGetDamage` of the absorb (an avatar's through `SwitchHealToHPDebtsMixin` first; a global main shield's then sends
  world-combat's heal entry), and an avatar's
  `GlobalSubShieldMixin`, which hands the hit to the team entity's main shield of its modifier);
  `ByTargetForwardAndSelfPosition` reads the hit's entity angle. The hit keeps the client number
  when a listed damage mixin holds an unread key or predicate (`ByHitBoxType`), an attacker holds
  `ModifyDamageCountMixin`, either holds a
  7.2 mixin with no 3.4 hook that changes, absorbs or rejects a hit (`DEFENDER_7_2`,
  `ATTACKER_7_2`, audited against the whole 7.2 pack), or the attacker's or defender's team entity
  holds `AreaLevelOverrideMixin` (walked as official `AbilityGlobalSubShieldMixin` walks it).
  `DamageHooks.hit_source` runs whatever the switch: the hit's ability from its caster's instance,
  and its modifier's applier, else the modifier owner, else the applier the dead owner's
  `DieRecord` kept (filled by its `KillHooks::dead_modifiers`).
- `src/exec/lua.rs`: `ServerLuaCall` as the ability half of official `handleAbilityLuaCall`: the
  `AbilityLuaCall` intent for the script side to run, resolved when the action runs (`LuaCallSrc`:
  the source or, under `isTarget`, the target, its gadget owner under the `Owner` call types,
  with its entity id, owner uid, and the group, config and gadget ids from `LuaCallHooks`, which
  world-group and world-gadget install; the source and target entity ids, the ability hash and
  the group a marked attach tied it to (`source_group`), the sender's uid; the params evaluated only under a non-zero `paramNum`, none past 3).
- `src/exec/mixins/`: Stage 1 mixins: `MixinHooks` run on invoke, add and remove
  (`attach_ability`, `attach_modifier`), `owner_killed` (official `onKill` on every mixin of a
  dying creature, a `KillFn` hook handed the `CreatureDied`; no subscriber yet), `MixinStates`
  and `recover_infos` (official
  `fillRecoverInfo`), 7.2's `AreaLevelOverrideMixin` listing its level and world level for its holder's
  scene, whose last held entries are `held_area_level` (`area_level.rs`), `AvatarCombatMixin` writing
  world-combat's `InCombat` (`combat.rs`),
  `ModifySkillCDByModifierCountMixin` (executor in `actions/skill/cooldown.rs`),
  `DamseletteMoonPhaseAreaMixin` (`on_blessed_ground` and `BlessedGroundChanged`, `moon_phase.rs`),
  `CostStaminaMixin` (an avatar's player or a vehicle, `stamina.rs`), `DebugMixin`, `ResistClimateMixin` into the player's
  `ClimateResists` and `climate_resist_ratio`, world-scene's `ClimateResistHook` (`climate.rs`),
  `ReviveElemEnergyMixin` (`energy.rs`), Snezhnaya's `ChangeSnezhnayaFrigidVarMixin` ticks,
  `ResistSnezhnayaFrigidMixin` and `SnezhnayaFrigidMixin` on the player's `FrigidMeter`, shown as
  the team entity's `SGV_SnezhnayaFrigid` and `SGV_SnezhnayaEnergy`, the highest-priority site
  per tick window acting (`frigid.rs`), 7.2's `ChangePhlogistonMixin` ticks emitting
  `PhlogistonChanged` for the frigid tick's player, `VehiclePhlogistonChanged` for its holder on
  target `Vehicle` (`phlogiston.rs`), Nod-Krai's `SingleMagnetMixin`, `MixedMagnetMixin`,
  `AbsorbThrowMixin`, `AbsorbThrowGadgetMixin` and `PluginMoveAbsorberGadgetMixin`, whose holds are
  `SGV_` values on both ends, and `LunarisLinkManagerMixin`, whose links are values on each tied
  plant (`hold.rs`),
  `FieldEntityCountChangeMixin` and `ScenePropSyncMixin`,
  kept only for their recover info (`recover.rs`), `DrawPlaySyncMixin`'s `PaintBoard` of an object's
  shots, read with `synced_paint` (`paint.rs`), `PartMoveMixin`'s `PartMove`, where a moving part
  started, when and whether it arrived, for who sees it later (`part_move.rs`), the
  element, shield bar, elite and global shields (`shield.rs`, a global main shield's capacity from
  its client's invoke as official, with official
  `shield_ability_name_map_`: an avatar's sub, element and elite shield mixins per ability, and
  `ShieldSourceNumUpdated` with their ability count on each add), `AvatarSteerByCameraMixin`'s
  stamina hold (`steer.rs`), and `LimitHpDebtsByTagMixin` with `SwitchHealToHPDebtsMixin`, whose
  `switch_heal` `HealHP` asks first with its heal tag (`debt.rs`; inert while its predicates hold
  a kind the server cannot read, and its invoke ignored under a heal tag check).
- `src/exec/mod.rs`: `Executors` (one `ActionFn` per `ActionKind`, `MixinHooks` per `MixinKind`,
  one `PredicateFn` per `PredicateKind`), `ExecCtx` (with the invoke's `sender`, none in server
  hooks), `ExecError`, `UnimplementedStats`,
  `run_site` (invokes with a `local_id`; an unstored modifier or team instance is unseen; a mixin
  invoke runs only on a mixin of its modifier or ability, as official `getMixin`, an ability
  mixin on the ability's caster),
  `run_lose_hp` (official `metaHandleLoseHp`: the `LoseHP` site of the head's modifier, on its
  parent instance or else its named config, where `LoseHP` reads fixed values only) and `eval`
  (or `eval_with` on a given instance and config specials) of a `DynamicFloat` (a malformed one
  is 0; a config special holds its `AbilityOverrideExcelConfigData` value too; a server global value
  is read only under `use_server_dynamic_value`), `try_eval` (none
  for a lone key nothing holds); test `Stage`.
- `src/exec/predicates.rs`: The 16 Stage 1 predicates as official checks them (`run_predicates`,
  `PredicateCtx`, official target resolution), the S4 hit predicates on `PredicateCtx::hit`
  (`ByAttackTags`, `ByAttackType`, `ByHitElement`, `ByElementReactionType`; false without a
  hit), 7.2's heal tag check on `PredicateCtx::heal_tag` (`EKFEGIIACOL`; false outside a heal),
  `FeatureTags` and `GadgetEntityType`.
- `src/grant/area.rs`: `sync_area_groups`, the 7.2 world area team and avatar ability groups of the
  player's level 1 `CurrentArea` and the groups of its scene's `Server/SceneAbilityGroup.json` rows,
  held while it stands there (only the groups one side names move, only the names the hold added
  leave, an area of another scene lends nothing), and `drop_on_scene_change`, the joining hook that drops
  them before a new scene's entities build.
- `src/grant/group.rs`: `SkillLock` and `set_allow_use_skill`, which sends `CanUseSkillNotify` only on
  a change; `AbilityGroups` on the player (official `PlayerAbilityGroupComp`'s none, team and
  avatar filters as sets, with the abilities' source groups), `GroupTarget`,
  `with_group_source` (official `markAbilityGroupSource` over a step's attaches) and
  `ability_source_group`, `attach_ability_groups` and `detach_ability_groups`,
  which change a list of names, `attach_avatar_ability_groups` and
  `detach_avatar_ability_groups`, which change (avatar id, name) pairs an avatar of that id
  alone holds, its own ahead of the none filter's, then reconcile the player's synced avatars
  or its team entities once (`Origin::Group`, last in the list) and send `AbilityChangeNotify`
  for a changed, initialised entity in a scene; a name the pack lacks warns once per world;
  `teams_of`, a player's team entities (the game seam's phlogiston mirror reads it too).
- `src/grant/lent.rs`: `lend_ability` and `take_back_ability`, what a script lends one avatar id of a player
  (`LentAbilities`), last in that avatar's list unless it is there already, also for one that joins
  later; the joining hook ends all on a scene change.
- `src/grant/mod.rs`: `sync_granted_abilities` on a new avatar or a `GrantedAbilities` or
  `GrantedTalents` change (config abilities, the `avatarAbilities` of each level entity config
  its scene holds, in order (`scene_levels`), `defaultAvatarAbilities`, then grants in source order, then the owner's avatar ability
  groups;
  talent `ModifyAbility` specials (the holder's top owner's talents, else its own), then
  `AbilityOverrideExcelConfigData` values (any holder), into the server override map before the
  added hooks run, those under 7.2's unnamed
  `Hexenzirkel` condition left out, `UnlockTalentParam` into `TalentParams`),
  `sync_field_grants` (official `RefreshAbilityGuard` of a team change: the same sync for every
  listed avatar, run by the seam before a team change's scene team update so it carries every
  avatar's embryos; a changed one is marked `UntoldGrants` and `tell_field_grants`, world-scene's
  `team_updated` hook, tells a client-initialised one in the scene by `AbilityChangeNotify` after
  the update, which the 7.2 client must read the resonance from first; either sync sends only
  when the embryos or the talent effects actually changed),
  `init_monster_abilities` and
  `init_gadget_abilities` (excel `FeatureTags` on avatars and monsters, `MonsterConfigId` on
  monsters for their anim events, `GadgetEntityType` on gadgets; official `getAllCommonAbility` order; none for a monster or moving
  gadget while the pack leaves `nonHumanoidMoveAbilities` unnamed, nor for a gadget whose move
  type 7.2 obfuscates), `init_play_team_abilities` (a play team entity's gadget config
  abilities alone, official `PlayTeamEntity::initAbility`), the embryo diff
  `reconcile` (a dropped embryo's id keeps a client instance of another name) and its once-per-hash warning for an ability the pack lacks.
- `src/grant/team.rs`: `init_server_entity_abilities`, the scene, team and mp level default lists on
  `InfoHooks::spawned`, then the `abilities` of every level config the scene holds, dungeons too,
  and on a team entity the `teamAbilities` of every level config its scene holds, then its
  owner's team ability groups, then its held zone abilities, then its level banks'
  (`server_entity_wanted`);
  `level_configs_changed` rebuilds the scene entity's list on `InfoHooks::level_configs_changed`.
- `src/grant/zone.rs`: `sync_zone_abilities`, the `Server/TeamAbilityZone.json` names whose zone
  holds the player's position, kept as `HeldZones` before the area sync; `refresh_zone_abilities`,
  which gives them to its team entities after it (`zone_wanted` skips a name the list already
  holds); and `drop_on_scene_change`, the joining hook that drops them before a new scene's team
  entity builds.
- `src/level_bank.rs`: `LevelBanks`, what each level bank holds for a player: `add`, `remove` and
  `clear` move the team's `SGV_` values and its ability by `Server/LevelBank.json`, a timer drops
  what ran out, `on_lua_call` empties a bank on the call it names, `drop_on_scene_change` all.
  `carry` puts a group's gadget in, `carried` names it again, `put_back` takes it out of every bank.
- `src/instance/ids.rs`: `InstancedAbilityId` and `InstancedModifierId`.
- `src/instance/mod.rs`: `Abilities` (instances by id, the server-owned `Embryo` list client meta
  never touches, `InitState`), `AbilityInstance` (client and server override maps), `Origin`,
  `add_ability`, `remove_ability` (with its modifiers on any entity), `find_by_hash`.
- `src/invoke/init.rs`: `ClientAbilityInitFinishNotify`, `ClientAbilitiesInitFinishCombineNotify`
  and
  `ClientAbilityChangeNotify` handlers with official's caps (200 for a `securityLevel` BOSS monster); each dispatches, finishes init and
  forwards the notify once to the other players official's `getCreatureNotifyPlayerUid` names
  (every other scene player for a change notify), dropped for the sender's own entities while
  its entry is still `Notified`; `clear_abilities`, official's `clearAbilityComp` on
  `InfoHooks::avatar_left`, which leaves no embryos; `rebuild_abilities` on `avatar_entered`,
  the clear, then feature tags and talent params, then the embryos of the avatar's new scene.
- `src/invoke/meta.rs`: The meta invoke rows: modifier change (its `Actor_HpThresholdRatio`, fight
  prop
  properties, `duration` (shortened by the holder's state resistances) and `elementDurability` evaluated on the parent instance, the last two
  with the holder's global values after the override map, ahead of the specials, under a level
  element or global value ability, as official `addModifierOnIndex`; an applied one with a
  `server_buff_uid` marks that buff added through world-combat's `record_modifier_added`, and
  every applied one passes `modifier/reaction_source.rs`), lose
  HP, special float argument, override params, global values, one or a batch (dropped past
  `MAX_BATCH_VALUES`), a shooter's rounds (`AmmunitionChanged`, for the game seam), add and remove ability (the
  client's echo of a held embryo only replaces its client override map, an add of another
  ability at an embryo id is refused while the embryo's instance is live), modifier apply entity and durability (one with both named floats 0, as every 7.2 one is, keeps
  the stored durability), pose parameter, element reaction (world-combat's `record_reaction`),
  special energy delta (argument 25, the 7.2 client's own `ReviveSpecialEnergy` change, into
  world-combat's `add_special_energy`).
- `src/invoke/mod.rs`: `AbilityInvocationsNotify` and `AbilityInvocationFixedNotify` handlers: a
  notify of more than 49 entries is dropped whole, every entry is forwarded by its
  `forward_type` to official's `notify_players` (nobody for a non-authority sender without
  `is_ignore_auth`, nor for the scene entity), then dispatched when `is_ignore_auth` or
  `can_handle`: to `exec` with a `local_id`, else to `meta`.
- `src/lib.rs`: Module list, re-exports, `PLUGIN` (with world-combat's; grants sync before
  `CombatSet::Recalc` and world-scene's `ResonanceResend`) and the `InfoHooks` it registers.
- `src/modifier/mod.rs`: `AppliedModifier` (with `added_by`, the player whose invoke added it),
  `Modifiers` keyed by scope and id, `AbilityConfig` (the modifier id bound, official 2000 by
  default, and the `use_server_override_map` switch, off),
  `AbilitySwitches` (`use_server_dynamic_value` and `expire_modifiers`, both off),
  `apply_modifier` and `remove_modifier` (with their mixin hooks), `tick_modifiers`, which under
  `expire_modifiers` removes a modifier one second past its `duration`.
- `src/modifier/props.rs`: `ModifierProperty`, `PropPiles` (official `PileValue` sums, limited
  entries in their `AbilityProps` row), the `PropSource::Ability` map with official's clamp props,
  the max HP refill of a non-avatar, `Actor_FallingDamageRatio` into world-combat's
  `FallingDamageRatio` and the mute and rock ratio props into its `DamageProps`.
- `src/modifier/reaction_source.rs`: Official `recordElementReactionModifierSource`, for a scene
  caster's modifier: `ElementAbility_Electric`'s shock modifiers keep their applier as the target's
  world-combat `ShockSource`, `ElementAbility_Freeze`'s freeze modifiers report a `Freeze`
  `WatchedReaction` for the applier's player, and `ConductShock` or `ConductShock_Alter` takes
  the applier's first source of `ElementShock` as the target's `ShockSource`.
- `src/modifier/state.rs`: `AbilityStates` as counted piles and `AbilityStateChanged` on 0 to 1 and back,
  which also set world-combat's `HpGuards` slots (`Invincible`, `LockHP`, `NoHeal`, `Limbo`) as
  official `addAbilityState`; `HpThresholdRatios`, official's `Actor_HpThresholdRatio` pile
  (`Top`), which sets `HpGuards::hp_threshold_ratio` and so the limbo line; `TalentParams`
  (ability name and `talentParam` pairs, for `ByUnlockTalentParam`). `StateSources` keeps each
  state's first source (`first_source`) and, on a holder `StateTimerHooks::timed` accepts, its
  source's player and player clock, so the state's end emits `AbilityStatePassed`.
- `src/sync.rs`: `ability_control_block` (the embryo list), `ability_sync_state` (with
  `mixin_recover_infos`; a modifier's `parent_ability_entity_id` is 0 for the holder's own
  ability and all ones for a gone caster, and a `"Default"` override name is left out, as
  official), `send_ability_change` (to the entity's
  owner only, a team entity's included),
  `PoseParameters` (replayed in `name_id` order in `pose_para_list`), and the entity, avatar enter,
  team avatar, team enter and mp level enter info hooks (the entity and team avatar ones send an
  avatar's state not inited, so a peer's 7.2 client builds it from the embryos; the entity one
  also fills an avatar appear's `SceneWeaponInfo.ability_info` from its weapon entity, and each
  gun's of a shooter, as new while the gun has no modifiers), and
  `on_transfer_finished` (to an arriving player, peers' team entity abilities as their owners'
  init adds, then their override maps by name, then their live modifiers as their owners' adds).
- `src/testing.rs`: Test harness with a small ability pack; `watch_guarded_adds` records what
  `Test_Guarded`'s added hooks see in `SeenOnAdd`.
- `src/values.rs`: `OverrideMap`, `KeyNames` (override keys by the names clients sent them),
  `GlobalValues`, `ServerGlobalValues`, `key_of`,
  `set_global_value` (client writes to `SGV_` keys are ignored, hashed ones too, a 7.2 entry without a float
  is 0), `set_server_global_value`
  (`SGV_` keys only, sent to every player in the scene), `seed_server_global_values` (the same
  keys on an entity not yet shown, no notify), `add_server_global_value` (an add to a team's
  held key raises `TeamServerGlobalValueChanged`, official `TeamServerGlobalValueChangeEvent`),
  `dynamic_value` (client values, then server ones, official's single map),
  `send_global_value_update` (a `ServerUpdateGlobalValueNotify` add or set the server does not
  keep, raising `GlobalValueUpdated`), `ServerDynamicValues` with `set_server_dynamic_value` and `read_dynamic_float`
  (official `server_dynamic_value_map_`, never synced) and the server-side global value writes
  the value actions share.
- `tests/pack.rs`: With `OPEN_SHEN_TEST_PACK`: a 7.2 hilichurl's embryos (the non-humanoid list,
  then its config abilities), the scenes whose rows lend the saurian transfer, and the frigid
  scenes' warm spots.
