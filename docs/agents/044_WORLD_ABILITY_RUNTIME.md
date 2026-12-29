# Human - World Ability Runtime

"Official model"

"Ticket + first-packet fallback, mixed worlds allowed"

"One entity, components from both sides"

"Drain to fixpoint after each handler"

"M3 combat scope"

"Note that a more up-to-date Starlight is at `https://github.com/kitkat-multiverse/Starlight`. I
cannot guarentee the same level of quality or design, but it's worth having a more up-to-date
implementation."

---

# Agent - World Ability Runtime

## Scope

Builds `crates/open-shen-world-ability` minus the action, mixin and predicate implementations:
the ability config shape (in `open-shen-resources`), ability instances per entity built from
config and `GrantedAbilities`, ability hashes and instanced ids, invoke-site local ids,
modifiers (add, remove, durability, stacking, states, properties), global values, server global
values and override maps, the ability invoke stream (`AbilityInvocationsNotify`, the client init
notifies, the per-argument payloads and their forwarding), the sync of ability state to late
joiners and new authorities, ability groups, team resonance and talents, and the line between
what the server executes and what it only relays.

Left to other plans: the families that execute config (actions, mixins, predicates) and their
registration (045_WORLD_ABILITY_ACTIONS); forward rules (039); element auras, server buffs, HP
and props (042, 043); which talents, constellations, affixes and resonances a player has (056,
057); appear info and authority assignment, which embed this plan's sync structures (039, 040,
041); scene script calls from abilities (046, 053).

## Depends on

- 042 and 043 (world-combat): `FightProps`, `PropSources` writes for `PropSource::Ability`,
  `HpGuards`, `Pile`, `CombatSet`, `change_hp`, `kill`, `DieReason`, `InstancedAbilityId`,
  `InstancedModifierId`, `ElementAura`, `record_reaction`, `ReactionReport`,
  `record_buff_modifier`, `ServerBuffUid`, `DieRecords`.
- 020_ECS_CORE: prelude, the hash-only `GrantedAbilities` (`Vec<AbilityHash>` per
  `AbilitySource`) and `GrantedTalents` (`GrantedTalent { open_config, params }` per
  `AbilitySource`), both written by 056 and 057 and read here, `AbilitySource`, `Avatar`,
  `ActiveTeam`, `Outbox`, `HandlerCtx`, `Registrar`, `Phase`, `GameData`, `WorldRng`.
- 017_RESOURCES_TABLES: `binout/ability.rs` is the container; this plan defines its contents,
  plus `AbilityGroupTable` (`BinOutput/AbilityGroup`, held in `AvatarTables.ability_groups`
  beside the open configs, as player-core reads it), `TalentConfigs` (`BinOutput/Talent`),
  `ConfigAvatar.abilities`, `ConfigGlobalCombat.defaultAbilities` (keys read as spelt in the
  client data, so the elite key is `monterEliteAbilityName`), `AbilityPropRow`
  (`AbilityPropExcelConfigData`), `TeamResonanceRow`, `AvatarTalentRow`, `ProudSkillRow`,
  `EquipAffixRow` (the last four with `openConfig` and `paramList`), the scene row's
  `levelEntityConfig` and `BinOutput/LevelEntity` (`abilities`, `avatarAbilities`,
  `teamAbilities`), read with plain names after 018's 7.2 rename table for `LevelEntity` and
  `ConfigGlobalCombat` (`IJAKKGBINDD` becomes `defaultTeamAbilities`). This plan also defines
  `ConfigEntity` in `binout/entity.rs` (below).
- 039_WORLD_SCENE_CORE: `InScene { scene, id }`, `entity_by_id`, `PlayerOwned`, `Authority`,
  `peer_of`, `SceneRoot`, `InfoHooks` (`entity`, `team_enter`, `spawned` with `ServerEntity`),
  `refresh_authority`,
  `invoke::recipients(&World, sender: Uid, about: Option<Entity>, ForwardType, peers: &[PeerId])
  -> Vec<Uid>` and `plan_forwards`, so ability invokes forward by the same rules as combat
  invokes.
- 040_WORLD_SCENE_AOI: `viewers_of`. 041_WORLD_SCENE_ENTER: `ScenePresence`, `OnField`,
  `CurrentAvatar`, `TeamEntity`, `MpLevelEntity`, `InfoHooks::team_avatar` users.
- 048, 049 (callers): `init_creature_abilities` below, with `ConfigEntity` (defined by this
  plan in resources).
- 007_PROTOBUF_COMPILER: the typed `ability_invoke_entry::AbilityData` enum (typed variants per
  mapped argument, `Raw` otherwise), decoded with the packet.
- 003_TYPES (assumed): `AbilityHash(pub u32)`, `FightProp`, `ElementType`, `Guid`, `Uid`.

## Design

### Module layout

```
crates/open-shen-world-ability/src/
  lib.rs          PLUGIN, AbilitySet, re-exports (also InstancedAbilityId, InstancedModifierId)
  error.rs        AbilityError, InvokeFailure
  key.rs          re-exports AbilityKey and key_hash from resources
  instance.rs     Abilities, AbilityInstance, add_ability, remove_ability
  modifier.rs     Modifiers, AppliedModifier, ModifierScope, apply_modifier, remove_modifier,
                  tick_modifiers (tick system)
  state.rs        AbilityStates, TalentParams, ability state to HpGuards, AbilityStateChanged
  props.rs        modifier properties to PropSource::Ability, ability prop names
  values.rs       GlobalValues, OverrideMap, ServerGlobalValues, eval (DynamicFloat)
  invoke.rs       on_ability_invocations, on_ability_invocation_fixed, dispatch_entry
  meta.rs         one function per handled meta argument
  init.rs         client init begin, finish, combine, change notifies
  grant.rs        sync_granted_abilities (react system), embryo order, talents
  team.rs         init_server_entity_abilities (scene, team, mp level), team resonance, SGV sync
  group.rs        AbilityGroups, attach_ability_groups, detach_ability_groups, SkillLock,
                  set_allow_use_skill
  sync.rs         ability_control_block, ability_sync_state, send_ability_change, PoseParameters
crates/open-shen-resources/src/binout/ability.rs   ConfigAbility, ConfigModifier, LocalId, sites,
                                                   AbilityState, AbilityKey, key_hash
crates/open-shen-resources/src/binout/entity.rs    ConfigEntity
```

### Config shape (`open-shen-resources`, `binout/ability.rs`)

```rust
pub struct AbilityConfigs {
    by_name: HashMap<String, Arc<ConfigAbility>>,
    by_hash: HashMap<AbilityHash, Arc<ConfigAbility>>,   // a hash collision fails the load
}

pub struct ConfigAbility {
    pub name: String,
    pub hash: AbilityHash,
    pub specials: Vec<(String, DynamicFloat)>,           // abilitySpecials, file order
    pub actions: [Vec<ConfigAction>; ABILITY_SITES],     // AbilitySite order below
    pub mixins: Vec<ConfigMixin>,
    pub modifiers: Vec<ConfigModifier>,                  // sorted by name bytes
    pub is_dynamic: bool,
    sites: HashMap<LocalId, SitePath>,                   // built at load
}

pub struct ConfigModifier {
    pub name: String,
    pub duration: Option<DynamicFloat>,
    pub state: Option<AbilityState>,
    pub element: Option<(ElementType, DynamicFloat)>,    // elementType, elementDurability
    pub properties: Vec<(String, DynamicFloat)>,         // Actor_* keys
    pub is_limited_properties: bool,
    pub think_interval: Option<DynamicFloat>,
    pub actions: [Vec<ConfigAction>; MODIFIER_SITES],
    pub mixins: Vec<ConfigMixin>,
}

impl ConfigAbility {
    pub fn modifier(&self, local_id: u32) -> Option<&ConfigModifier>;
    pub fn invoke_site(&self, id: LocalId) -> Option<InvokeSite<'_>>;
}
pub enum InvokeSite<'a> { Action(&'a ConfigAction), Mixin(&'a ConfigMixin) }

/// Modifier `state` names (`AttackUp`, `Invincible`, `LockHP`, `ElementFrozen`, ...), one variant
/// per name in the 7.2 configs, `Other(AbilityHash)` for the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilityState { /* 7.2 names */ Other(AbilityHash) }

/// Key as the client sends it: AbilityString is either a hash or a string, hashed on arrival.
/// Here, not in world-ability, because 045's `DynamicFloat` (resources) names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityKey(pub AbilityHash);
pub fn key_hash(key: &str) -> AbilityKey;
```

`ConfigEntity` (`binout/entity.rs`) is the part of an avatar, monster or gadget config the world
crates share, built from `binout/avatar.rs`, `monster.rs` and `gadget.rs`: the `abilities` list,
the feature tags and the `combat` block.

`ConfigAction`, `ConfigMixin`, `ConfigPredicate`, `DynamicFloat` are 045's. Names and keys hash
with 003's `AbilityHash::of`. Ability files are
lists of `{ "Default": ConfigAbility }`; 1,420 files and 30,359 abilities in 7.2.

Modifier local ids are the index in the name-sorted list (the official
`iterateAbilitySubModifiers` sorts names with `std::sort`, byte order; Grasscutter sorts by key
too). The action containers, in config index order:

```rust
pub enum AbilitySite { OnAdded, OnRemoved, OnAbilityStart, OnKill, OnFieldEnter, OnFieldExit,
    OnAttach, OnDetach, OnAvatarIn, OnAvatarOut, OnTriggerAvatarRay, OnVehicleIn, OnVehicleOut }
pub enum ModifierSite { OnAdded, OnRemoved, OnBeingHit, OnAttackLanded, OnHittingOther,
    OnThinkInterval, OnKill, OnCrash, OnAvatarIn, OnAvatarOut, OnReconnect, OnChangeAuthority,
    OnVehicleIn, OnVehicleOut, OnZoneEnter, OnZoneExit, OnHeal, OnBeingHealed }
```

### Local ids (`LocalId`)

`AbilityInvokeEntryHead.local_id` and `AbilityIdentifier.local_id` name one action or mixin
inside one ability config. Layout from the official `AbilityCommonLocalID` (bits counted from 0):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalId {
    /// tag 1: config 3..9, action 9..
    AbilityAction { config: u8, action: u32 },
    /// tag 2: mixin 3..9, config 9..15, action 15..
    AbilityMixin { mixin: u8, config: u8, action: u32 },
    /// tag 3: modifier 3..9, config 9..15, action 15..
    ModifierAction { modifier: u8, config: u8, action: u32 },
    /// tag 4: modifier 3..9, mixin 9..15, config 15..21, action 21..32
    ModifierMixin { modifier: u8, mixin: u8, config: u8, action: u16 },
}
impl LocalId {
    pub fn decode(raw: i32) -> Option<LocalId>;   // tag 0 or above 4: None
    pub fn encode(self) -> i32;
}
```

Numbering at load: inside one container `action` starts at 0, and each action, visited in
pre-order, first increments it and takes the id, then its nested action lists are numbered with
the same counter (`iterateSubActions`, and Grasscutter's `preserveActionIndex`). A mixin takes
`action = 0`, as the official `iterateSubMixins` resets the counter per mixin; actions nested in
a mixin use the mixin's tag with their own counter (Starlight (kitkat-multiverse) keeps one index
across mixins, a bug not copied).

Nested lists follow the official rule. `iterateSubActions` takes an action's nested lists from
`ConfigAbilityAction::getAllSubActions`, which visits the generated config class's fields in
declaration order (`foreachMember`, base class fields first) and keeps every field that holds an
action list; a field holding a list of lists contributes each inner list in order. A list that is
absent or empty in the file numbers nothing. Mixins use the same rule through
`ConfigAbilityMixin::getAllSubActions`. The 3.4 order for the 8 action types that nest lists:

| Action type | Nested lists, in numbering order |
|---|---|
| `Predicated`, `Randomed` | `successActions`, `failActions` |
| `TryTriggerTrampolineJump` | `failActions`, `successActions` |
| `Repeated` | `actions` |
| `DoActionsLocal`, `DummyAction` | `actionList` |
| `CreateMovingPlatform`, `TryTriggerPlatformStartMove` | `failActions` |

The 88 mixin types with action lists are transcribed the same way from the 3.4 generated
`foreachMember` functions into a table in `binout/ability.rs` (for example
`AttachActionToModifierMixin`: `onAdded`, `onRemoved`; `ButtonHoldChargeMixin`: its seven charge
lists in declared order; `AttachModifierToSelfGlobalValueMixin`: each list of `actionQueues`).
23 action types in 7.2 nest action lists, some under obfuscated keys; a type the 3.4 table does
not have takes its member order from the 7.2 client's config class (`RECOVERED_NESTING`: the
order of the class's generated member visitor, see Progress 12-06), which also replaces the 3.4
members of a class 7.2 reworked, and a type that cannot be recovered is numbered in key order and
listed by the bring-up check. Like a 3.4 member, a list key outside the
3.4 table takes its config id even where a config leaves it out: the load gathers, per `$type`,
every such key any config in the pack holds (`ExtraLists` in `site.rs`), and a config holding one
is numbered again once every file is read, so a config read before the one naming a list still
counts it. A list-of-lists key a config leaves out or leaves empty takes no config id, as a 3.4
`Lists` member. A 7.2 mixin whose list keys are all members of one 3.4 class takes that class's
member order (`MIXIN_SIBLINGS`: `VehicleButtonHoldChargeMixin` holds `ButtonHoldChargeMixin`'s
seven charge lists). The bring-up check compares the local ids of a gate trace against the numbering
and logs every mismatch per ability.

### Ability instances (`instance.rs`)

```rust
#[derive(Clone, Debug)]
pub struct AbilityInstance {
    pub id: InstancedAbilityId,
    pub config: Arc<ConfigAbility>,
    pub override_name: AbilityKey,      // "Default" unless the config entry names one
    pub overrides: OverrideMap,         // client: AddNewAbility, OverrideParam, ReInitOverrideMap
    pub server_overrides: OverrideMap,  // talent specials (grant step 3), then SetOverrideMapValue
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin { Config, Default, Granted(AbilitySource), Group, Client }

#[derive(Component, Clone, Debug, Default)]
pub struct Abilities {
    instances: BTreeMap<InstancedAbilityId, AbilityInstance>,
    next_id: u32,                       // embryo ids are 1..n in embryo order
    pub init: InitState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InitState { #[default] Pending, Begun, Finished }

pub fn add_ability(world: &mut World, entity: Entity, name: AbilityHash, origin: Origin)
    -> Result<InstancedAbilityId, AbilityError>;
pub fn remove_ability(world: &mut World, entity: Entity, id: InstancedAbilityId) -> bool;
pub fn find_by_hash(world: &World, entity: Entity, name: AbilityHash) -> Option<InstancedAbilityId>;
```

Instanced ability ids are entity-local. The server gives embryos the ids 1..n in embryo order,
which the client adopts (Grasscutter's `getAbilityControlBlock` numbering, and its invoke lookup
by `instanced_ability_id - 1`); abilities added later by the client (`META_ADD_NEW_ABILITY`) keep
the id the client chose in `AbilityAppliedAbility.instanced_ability_id`, or the next free id when
it is 0 (agent). Removing an ability removes its modifiers on every entity (`parent_ability`
matches) and its mixin state.

### Grants (`grant.rs`)

020's `GrantedAbilities` holds `Vec<AbilityHash>` per source, and 020's `GrantedTalents` holds
`GrantedTalent { open_config, params }` per source; 056 and 057 write both, this crate reads.
Talents, constellations, equip affixes and team resonance are talent configs (`BinOutput/Talent`, keyed by `open_config`) whose entries
add abilities, modify specials with `params` (`"%1"` is `params[0]`) and unlock talent params.
056 already writes each config's `AddAbility` entries into `GrantedAbilities`, so this crate
never expands them again.

```rust
/// The enabled talents' `UnlockTalentParam` entries, by ability name and `talentParam`.
#[derive(Component, Clone, Debug, Default)]
pub struct TalentParams(BTreeSet<(AbilityHash, AbilityKey)>);
/// Official `ByUnlockTalentParam`, asked of the caster's top owner avatar.
pub fn has(&self, ability: AbilityHash, param: AbilityKey) -> bool;
```

Official `ByUnlockTalentParam` walks the enabled talents for an `UnlockTalentParam` whose
`abilityName` is the predicate's ability and whose `talentParam` is the predicate's, so the set
holds both names, not the param alone.

Talent configs hold 7 entry types in 7.2 (`ModifyAbility` 6,114 uses, `AddAbility` 946,
`UnlockTalentParam` 806, `AddTalentExtraLevel` 263, `ModifySkillPoint` 11, `ModifySkillCD` 9,
`UnlockControllerConditions` 1). World-ability executes `AddAbility`, `ModifyAbility`,
`UnlockTalentParam` and `ModifySkillCD` (045 stage 1). `UnlockControllerConditions` runs nothing
on the official 3.4 server (its mixin keeps `BaseTalentMixin::enable`, and nothing reads it), so
it stays `Other`. Player-core reads
the same configs for `AddTalentExtraLevel` and `ModifySkillPoint`, which change skill levels the
player side owns (056).

`sync_granted_abilities` is a react system on `Changed<GrantedAbilities>`,
`Changed<GrantedTalents>` and `Added<Abilities>`, in `Phase::World`,
`.before(CombatSet::Recalc)`:

1. Build the wanted list in embryo order. Embryo ids are positional, so a missing source shifts
   every later id; the order is Starlight (kitkat-multiverse)'s on 7.0:
   1. the entity config's own abilities (`ConfigAvatar_*.json` `abilities`, monster and gadget
      configs likewise), `Origin::Config`;
   2. avatars only: the `avatarAbilities` of the scene's level entity configs (the scene row's
      `levelEntityConfig`), `Origin::Default`, empty until 018's 7.2 rename table makes
      `BinOutput/LevelEntity` readable;
   3. avatars only: `ConfigGlobalCombat.defaultAbilities.defaultAvatarAbilities`,
      `Origin::Default`;
   4. `GrantedAbilities` in `AbilitySource` order, `Origin::Granted`. 056 writes `SkillDepot`
      as the depot's `skillDepotAbilityGroup` `targetAbilities`, and `Talent` as the
      `AddAbility` entries of each talent in 056's official `foreachMyTalent` order (unlocked
      talents, inherent proud skills, then each skill's proud skill at its level plus its
      talents' extra levels, by skill id);
      `EquipAffix` holds the weapon's affixes then the active set bonuses, each by affix id
      (056's `equip_affix_grants`).
2. Diff against instances with `Origin::Default`, `Config` or `Granted`: add missing, remove
   extra. A missing config logs `warn!` once per hash and is skipped (the client may still have
   it; it then shows in the forward stream only).
3. Apply `ModifyAbility`, `UnlockTalentParam` and `ModifySkillCD` from each `GrantedTalent`'s open
   config (with its `params`) to the matching instances' override maps and to `TalentParams` on
   the entity. The talent half of official `getAbilitySpecial`: each `ModifyAbility` resolves
   `paramDelta` and `paramRatio` (a number, or `"%n"` and `"-%n"` for `params[n - 1]`, anything
   malformed 0, official `evaluateParam`), the sums per (ability name, special) turn a listed
   special into `(1 + ratios) * (value + deltas)`, and a special the config does not list is left
   alone. The other half, `AbilityOverrideExcelConfigMgr::getParamOverrideValue` (7.2's
   `AbilityOverrideExcelConfigData`), is resources' `SpecialOverrides`
   (`crates/open-shen-resources/src/excel/ability.rs`), added in `grant.rs` after the talents. The
   result goes only into the server map: of each new instance (official `ActorAbility::init`
   calls `refreshServerTalentOverrideMap`), and of every held instance on a talent change (agent
   pick: official refreshes held instances only on the client's `ReInitOverrideMap`, which
   reaches the same values). The client map stays empty, as official `addNewAbility` leaves it:
   `initAllAbilities` runs `initOverrideMapByOwnerAvatar` only when `Creature::getOwner<Avatar>`
   is set, and `Creature::setOwner` is called for gadgets and monsters, never for an avatar, so it
   belongs to the avatar-gadget talents left out below. Official builds every instance anew on
   scene entry, and so does `rebuild_abilities` here; leaving clears them, so a talent change
   while the avatar is off-scene clears each server map before reseeding it. A 7.2
   `ModifyAbility` carrying the unnamed `LFHPNLONGMK` field (80 entries, every one
   `"Hexenzirkel"`, 49 of them on abilities outside the Hexenzirkel skills) is left out until
   what it gates is recovered.
4. If the entity has `InScene` and its init is `Finished`, send `AbilityChangeNotify
   { entity_id, ability_control_block }` to its owner only (official
   `refreshAbilityOnGuardFinish` after `RefreshAbilityGuard` uses `Player::sendProto`); a team
   entity's owner is `TeamEntity::owner`, which no view lists.

Monsters and gadgets have no grants. 049 and 048 call, at spawn:

```rust
/// Inserts Abilities from the entity config plus `extra` (monster affixes), in that order.
pub fn init_creature_abilities(world: &mut World, entity: Entity, config: &ConfigEntity,
    extra: &[AbilityHash]) -> Result<(), AbilityError>;
```

It runs steps 1 and 2 once, with `extra` appended after the config's own list.

### Server-owned entities (`team.rs`)

The scene entity, each player's team entity and the scene's mp level entity get server-built
ability sets, sent in `PlayerEnterSceneInfoNotify` (Starlight (kitkat-multiverse) on 7.0; the
official `initTeamEntityAbility` for the team). 039 and 041 run `InfoHooks::spawned` right after
spawning them, before any notify names them; this crate registers:

```rust
/// Inserts `Abilities` with `Origin::Default` embryos, in the order below.
pub fn init_server_entity_abilities(world: &mut World, entity: Entity, kind: ServerEntity);
```

- `ServerEntity::Scene`: `levelElementAbilities` (49 in 7.2), `levelDefaultAbilities` (10),
  `levelItemAbilities` (3), `levelSBuffAbilities` (57), the dungeon list in dungeon scenes, then
  the `abilities` of the scene's level entity configs. The dungeon list is the 3.4
  `defaultAbilities.dungeonAbilities`, added only when the scene is a dungeon scene
  (`AbilityComp::getAllStaticConfigAbilities`). 3.4's is empty and 7.2 ships none:
  `DGMMHCBBEJK` (12) is `evaluateGlobalValueAbilities`, whose four 3.4 entries are its first four,
  and the 7.2 file drops every empty list. A dungeon scene gets the level lists alone.
- `ServerEntity::Team`: `defaultTeamAbilities` (6 `TeamAbility_*` names in 7.2), the level entity
  configs' `teamAbilities`, then the player's ability groups (`AbilityGroups`, below) and team
  resonance.
- `ServerEntity::MpLevel`: `defaultMPLevelAbilities` (3).

`team_enter` and `mp_level_entity_info` carry their control blocks.

Team resonance grants sit on the player entity (`AbilitySource::TeamResonance`, written by 057);
`team.rs` applies them to the player's team entity, not to avatars (the official
`initTeamEntityAbility`; Grasscutter puts them on every avatar, which the 7.2 client tolerates
but which double-applies team-wide effects in co-op).

### Modifiers (`modifier.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModifierScope { Ability, ServerBuff }

#[derive(Clone, Debug)]
pub struct AppliedModifier {
    pub id: InstancedModifierId,
    pub parent_entity: Option<Entity>,       // parent_ability_entity_id; None: target_id unresolved
    pub parent_ability: InstancedAbilityId,
    pub config_index: u32,                   // modifier_local_id
    pub apply_entity: Option<Entity>,
    pub attached_to: Option<(Entity, ModifierScope, InstancedModifierId)>,
    pub remaining: Option<Duration>,
    pub durability: Option<(f32, f32)>,      // remaining, reduce ratio
    pub server_buff: Option<ServerBuffUid>,
    pub properties: Vec<(String, f32)>,      // evaluated at apply, plus client ModifierProperty
    pub applied_at: UnixMillis,
}

#[derive(Component, Clone, Debug, Default)]
pub struct Modifiers(BTreeMap<(ModifierScope, InstancedModifierId), AppliedModifier>);

pub fn apply_modifier(world: &mut World, target: Entity, m: AppliedModifier)
    -> Result<(), AbilityError>;
pub fn remove_modifier(world: &mut World, target: Entity, key: (ModifierScope,
    InstancedModifierId)) -> Option<AppliedModifier>;
```

Instanced modifier ids are chosen by the client (`AbilityInvokeEntryHead.instanced_modifier_id`)
and live in two spaces, ability and server buff (`is_serverbuff_modifier`), as the official
`findAppliedModifier(id, is_server_modifier)`. Official `metaHandlerModifierChange` refuses id 0
and ids above `modifier_id_error_num` (2000 without a config): `[game.ability]
max_instanced_modifier_id: u32`, 2000 by default, `u32::MAX` to lift it.

Side effects of apply, in order, undone in reverse by remove:

1. Insert into `Modifiers` (a replaced id is removed first, with `debug!`).
2. `state` (`AttackUp` 932 uses, `Invincible` 521, `DenyLockOn` 480, `Limbo` 410, `LockHP` 249 in
   7.2): push into `AbilityStates`; `Invincible`, `LockHP`, `NoHeal` and `Limbo` also push 042's
   `HpGuards` piles (`invincible`, `lock_hp`, `lock_heal`, `limbo`), as the official
   `addAbilityState`. A state whose pile goes from 0 to 1 emits `AbilityStateChanged { change:
   Added }`, and from 1 to 0 on remove `Removed`.
   M8, official `state_first_source_entity_id_map_` and `state_start_player_time_ms_map_`: at 0
   to 1 the state keeps its first source, the modifier's `apply_entity_id` (0 is the holder), and,
   on a holder `StateTimerHooks::timed` accepts (the game installs official's non-animal monster
   test) whose source is in the scene with an `original_player`, that uid and its player clock in
   ms. At 1 to 0 a timed state emits `AbilityStatePassed { uid, state, pass_time_ms }` (start at or
   past now is 0) while that player is still online; both entries go. `first_source` (official
   `findAbilityStateFirstSource`) finds the source in the holder's scene.

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct AbilityStates(pub BTreeMap<AbilityState, Pile>);
/// M8: per state, the first source and, when timed, the player and start ms; runtime only.
#[derive(Component)] pub(crate) struct StateSources(BTreeMap<AbilityState, StateSource>);
#[derive(Resource, Default)] pub struct StateTimerHooks { pub timed: Option<fn(&World, Entity) -> bool> }
pub struct AbilityStatePassed { pub uid: Uid, pub state: AbilityState, pub pass_time_ms: u64 }
pub fn first_source(world: &World, holder: Entity, state: AbilityState) -> Option<Entity>;
```
3. `element` with durability: `ElementAura::attach` (043).
4. `properties`: recompute this entity's `PropSource::Ability` (`props.rs`) and its
   `HpGuards::hp_threshold_ratio`.
5. `server_buff`: `record_buff_modifier` (043).
6. Server mixins of the modifier: 045's `MixinHooks::on_added`.

Stacking (`Unique` 8,651 uses, `Multiple` 1,835, `RefreshUniqueDurability` 518, ...) is decided by
the client, which sends add and remove for each instance; the server mirrors what it is told and
does not re-run stacking, as under the official model the authority client owns modifier
lifetimes. Official never expires a modifier; as a leak guard, off by default, the server can
expire one whose `duration` ran out without a remove, after a grace of one second
(`tick_modifiers`).

After an added modifier, `meta.rs` runs official `recordElementReactionModifierSource`
(`reaction_source.rs`) when the parent ability's caster is the scene entity: on
`ElementAbility_Electric`, `Shock_Modifier` or `Shock_Alter_Modifier` sets the target's 043
`ShockSource` to the applier (`apply_entity_id`, else the target); on `ElementAbility_Freeze`,
`FreezeModifier` or `Freeze_Alter_Modifier` emits 043's `WatchedReaction` (`Freeze`, drop 0, no
death, `site: Modifier`) for the applier's `original_player`, any target. The names compare as
`AbilityHash`es. M8 adds the `ConductShock` branch: on `ElementAbility_Electric`,
`ConductShock` or `ConductShock_Alter` sets the target's `ShockSource` to the applier's
`first_source` of `ElementShock`, and leaves it as it was when the applier or that source is not in
the scene. Tests on both modifiers, a non-scene caster and the conduct branch.

### Ability props (`props.rs`)

A modifier's `properties` use ability prop names. 140 distinct names in 7.2; `props.rs` maps them
through official 3.4's table (the `AbilityDataMgr` constructor). A name that table lacks (props
7.2 added, and props with no fight prop such as `Actor_EndureDelta`, `Animator_*`, `Entity_*`,
`Actor_ElemReact*Delta`) is dropped, as are the reaction crit props `FightProp` has no variant for.
Where a fight prop has a `NONEXTRA_` twin, the plain prop moves both and its `Extra` form moves
the fight prop alone:

| Ability prop | Fight prop |
|---|---|
| `Actor_MaxHPRatio`, `Actor_MaxHPDelta` | `HP_PERCENT`, `HP` |
| `Actor_AttackRatio`, `Actor_DefenceRatio` | `ATTACK_PERCENT`, `DEFENSE_PERCENT` |
| `Actor_AttackDelta`, `Actor_DefenceDelta` | `ATTACK` and `NONEXTRA_ATTACK`, `DEFENSE` and `NONEXTRA_DEFENSE` |
| `Actor_AttackExtraDelta`, `Actor_DefenceExtraDelta` | `ATTACK`, `DEFENSE` |
| `Actor_CriticalDelta`, `Actor_CriticalHurtDelta`, `Actor_AntiCriticalDelta`, `Actor_ChargeEfficiencyDelta`, `Actor_ElemMasteryDelta` | the fight prop and its `NONEXTRA_` twin; the `ExtraDelta` form the fight prop alone |
| `Actor_<Element>AddHurtDelta`, `Actor_<Element>SubHurtDelta` (7 elements and physical) | `<ELEMENT>_ADD_HURT`, `<ELEMENT>_SUB_HURT` and their `NONEXTRA_` twins; the `ExtraDelta` form the fight prop alone |
| `Actor_SkillCDMinusRatio`, `Actor_ShieldCostMinusRatio` | `SKILL_CD_MINUS_RATIO`, `SHIELD_COST_MINUS_RATIO` and their `NONEXTRA_` twins; the `ExtraRatio` form the fight prop alone |
| `Actor_AddHurtDelta`, `Actor_SubHurtDelta`, `Actor_HealAddDelta`, `Actor_HealedAddDelta` | `ADD_HURT`, `SUB_HURT`, `HEAL_ADD`, `HEALED_ADD` |
| `Actor_EffectHitDelta`, `Actor_EffectResistDelta`, `Actor_FreezeResistDelta`, `Actor_DizzyResistDelta`, `Actor_FreezeShortenDelta`, `Actor_DizzyShortenDelta` | `EFFECT_HIT`, `EFFECT_RESIST`, `FREEZE_RESIST`, `DIZZY_RESIST`, `FREEZE_SHORTEN`, `DIZZY_SHORTEN` |
| `Actor_HitHeadDmgRatio` | `HIT_HEAD_ADD_HURT` |
| `Actor_DefenseIgnoreRatio`, `Actor_DefenseIgnoreDelta` | `DEFENCE_IGNORE_RATIO`, `DEFENCE_IGNORE_DELTA` |

`Actor_HpThresholdRatio` (the official `ACTOR_HP_THRESHOLD_RATIO`) is not a fight prop: it is an
official `Top` pile (default 0 at index 0, each modifier at the lowest free index, the highest
index wins), and its value is written to 042's `HpGuards::hp_threshold_ratio`, which the limbo
rule reads.

`PropSource::Ability` follows official `AbilityComp::addProperty` and `FightPropComp`: each
ability prop is a `Sum` pile per entity, its unlimited entries summed and its limited ones
(`isLimitedProperties` with an `AbilityPropExcelConfigData` row, 63 rows) summed and clamped to
that row's `overallMin`..`overallMax`; each fight prop sums the piles of every prop naming it,
and the fight props official defines with `defineAbilityClampFightProp` (crit, crit hurt, anti
crit, charge efficiency, element and physical add and sub hurt, skill CD and shield cost) clamp
that sum to their prop's row. Only the 3.4 prop names count. It is written through 020's
`PropSources::set`, so an unchanged sum costs nothing downstream. Player-core's `fight_prop_map`
(`AvatarInfo` and `AvatarUpgradeRsp`) and the game seam's `AvatarInfo` fill for an avatar in a
scene follow official `getFightPropValueMap(is_include_ability = false)`: the `Ability` source
reaches only max HP and the max energy props, as world-combat's `appear_map`.

### Values (`values.rs`)

`AbilityKey` is the resources type above, re-exported from `key.rs`.

For 053's `AddTeamServerGlobalValue`, `add_server_global_value(world, entity, key, delta) ->
Option<f32>` is official `Creature::addOrCreateServerGlobalValue`: a key the entity's
`dynamic_value` lacks (global values, then server global values: official's single map, so an
`SGV_` key `SetGlobalValueV2` wrote counts) takes `delta` as it is and a held one adds it clamped
to 0 and above, written and sent through `set_server_global_value`; it returns the new value, or
`None` when `set_server_global_value` refuses the key. `set_server_global_value` also overwrites a
global values copy of the key, so `dynamic_value` reads what it wrote. `dynamic_value` is public
for 053's `GetTeamServerGlobalValue` and ability value getters.

For 053's global value update calls, `send_global_value_update(world, entity, to, key,
GlobalValueUpdate::Add(delta) | Set(value)) -> bool` sends `ServerUpdateGlobalValueNotify` with the
entity's id to `to` and stores nothing, as official: the client applies it and reports its value
back. It is false, sending nothing, for an entity outside a scene. The 7.2 client still handles
it (plan 009, 11-25-2026): 26688 reaches an entity handler that applies the update to the
entity's global values.

```rust
#[derive(Clone, Debug, Default)]
pub struct OverrideMap(BTreeMap<AbilityKey, f32>);   // per instance

#[derive(Component, Clone, Debug, Default)]
pub struct GlobalValues(BTreeMap<AbilityKey, f32>);  // per entity, client-reported

#[derive(Component, Clone, Debug, Default)]
pub struct ServerGlobalValues(BTreeMap<AbilityKey, f32>);   // SGV_*, server-owned

pub fn set_server_global_value(world: &mut World, entity: Entity, key: &str, value: f32) -> bool;
pub fn seed_server_global_values(world: &mut World, entity: Entity, values: &BTreeMap<String, f32>);
pub fn eval(value: &DynamicFloat, scope: &EvalScope) -> f32;
pub struct EvalScope<'a> { pub overrides: &'a OverrideMap, pub globals: &'a GlobalValues,
    pub sgv: &'a ServerGlobalValues, pub props: Option<&'a FightProps> }
```

`DynamicFloat` (045) is a number, a key, or a postfix expression (`[0.2, "HealAmount", "MUL"]`;
8,267 expressions in 7.2 using `MUL`, `ADD`, `SUB`, `DIV` and fight prop names). `eval` resolves a
key in official `evaluateFloatSpecial` order: server overrides under the switch, the override
map, the holder's dynamic value when evaluating a level element or global value ability's
modifier `elementDurability` or `duration` (official `addModifierOnIndex`, 043's 11-28 entry),
the ability's `abilitySpecials` entry (as adjusted by talent `ModifyAbility`), the entity's
dynamic value (the client's value, else the server global value, which goes first under official
`is_use_server_dynamic_value`, off by default), fight props by name, else 0. Official 3.4 reads 0
for a key only the server holds, but 7.3's configs heal, hurt and time by such keys. Under that
switch official also reads 0 for a key the server map lacks whose name ends
with `ElementDefine.SUFFIX_REACTION_DAMAGE`; the suffix is server config the 7.2 pack does not
carry and keys are held as hashes, so that rule is not built (switch off by default).
A `%key` string reads `key` and a string that parses as a number is that constant
(official `createNodeFromStr`); official has no `-%key`. A
client write to a key starting `SGV_` is ignored (the official
key in order: override map, global values, server global values, fight props by name, else 0 with
a throttled `debug!`. Before the lookup, a `%key` reads `key` and `-%key` reads it negated; a key
that parses as a number is a key hash. Last before 0 comes the ability's `abilitySpecials` entry.
Talent `ModifyAbility` reaches `eval` through the server map grant step 3 seeds, read first only
under `use_server_override_map`, and otherwise through the client's `ReInitOverrideMap` values, as
official, not by adjusting the specials (Starlight (kitkat-multiverse), 7.0, adjusts the
fallback). A client write to a key starting `SGV_` is ignored (the official
`isServerGlobalValueKey`); a non-finite value is dropped and a 7.2 entry without a float
(proto3 omits 0) is 0. `set_server_global_value` sends
`ServerGlobalValueChangeNotify { entity_id, key_hash, value }` to the viewers.
that parses as a number is a key hash. Last before 0 comes the ability's `abilitySpecials` entry,
as adjusted by talent `ModifyAbility` (delta, ratio) (Starlight (kitkat-multiverse), 7.0). A
client write to a key starting `SGV_` is ignored (the official
`isServerGlobalValueKey`); a non-finite value is dropped and a 7.2 entry without a float
(proto3 omits 0) is 0. `set_server_global_value` refuses a
key without that prefix and sends `ServerGlobalValueChangeNotify { entity_id, key_hash, value }`
to every player in the entity's scene. `seed_server_global_values` is official's create param
`server_global_value_map` (`setServerGlobalValue` with no notify before the entity enters the
scene): 046's `spawn_member_with_values` writes the `SGV_` keys onto the entity before its appear,
which then carries them in `sgv_dynamic_value_map`, and logs any other key as refused. A gadget's or
monster's own config gives start values too (`globalValue.initServerGlobalValues`, official
`Gadget::init` and `Monster::init`): `insert_start_values` puts them under what the script set.

### Invoke stream (`invoke.rs`, `meta.rs`)

Handlers (all `on_notify`): `AbilityInvocationsNotify`, `AbilityInvocationFixedNotify` (six named
fields, handled in order 1st to 6th), `ClientAbilityInitBeginNotify`,
`ClientAbilityInitFinishNotify`, `ClientAbilitiesInitFinishCombineNotify`,
`ClientAbilityChangeNotify`.

`on_ability_invocations` (official `AbilityHandler::onAbilityInvocationsNotify`):

1. The sender must have a `ScenePresence`. A notify of more than 49 entries is dropped whole with
   a throttled `warn!` (official `onAbilityInvocationsNotify`).
2. Forward every entry unchanged to official's `getCreatureNotifyPlayerUid` set: nobody when
   `is_ignore_auth` is unset and the sender is not the resolved entity's authority (world-scene
   `controls`); every scene player for team, mp level and play team entities; the viewers of the
   sender's current avatar for an avatar, a massive entity or an unknown id; nobody for the
   scene entity, which is never in sight; else the entity's viewers. `forward_rule` then applies `forward_type`; `TO_PEER` and `TO_PEERS` go to
   `forward_peer` whatever the authority, grouped with `group_receivers` into one
   `AbilityInvocationsNotify` per receiver group, pushed before any dispatch (agent: the
   official server sends HP notifies from dispatch before its batch flush; pushing the forwards
   first keeps one rule for every effect and only reorders server-owned state notifies).
3. Per entry, in order: resolve `entity_id` in the sender's scene, falling back to `DieRecords`.
   The client's fixed scene entity id (`SCENE_ENTITY_ID`; 7.2 `0x98100001`, 3.4 `0x13800001`;
   the client hard-codes it and official `Scene::findEntity` answers it) resolves to the scene
   root; no notify carries it except a modifier's `parent_ability_entity_id` and the scene's
   `ServerGlobalValueChangeNotify`.
4. If found and `is_ignore_auth` or `can_handle(sender, creature)`: `dispatch_entry`.
   `can_handle` is official `canHandleAbilityInvoke`: true for the scene, weather and team
   entities, else `controls` (an avatar's owner, otherwise its `Authority` peer); the mp level
   entity goes through `controls`, so only the host drives it.

`dispatch_entry` (official `dispatchSingleAbilityInvoke`): `head.local_id == 0` goes to the meta
handler for `argument_type`; otherwise to the server-executed path: find the ability (by
`instanced_modifier_id` and its parent ability, else by `instanced_ability_id`), find the site
with `LocalId::decode(local_id)` and `invoke_site`, resolve the target (`head.target_id`, else
the entity), and call 045's executor for the site's kind with the entry's typed
`ability_invoke_entry::AbilityData`. Each failure
(no ability, no modifier, no site, no target) sends `AbilityInvocationFailNotify { invoke, reason,
entity_id }` to the sender, as the official `invokeFailNotify`, and logs at `debug!`.

Meta arguments the server handles, everything else is forward-only:

| Argument | Payload | Server action |
|---|---|---|
| 1 `MetaModifierChange` | `AbilityMetaModifierChange` | apply or remove the modifier (target from head); `server_buff_uid` links a buff |
| 3 `MetaSpecialFloatArgument` | `AbilityMetaSpecialFloatArgument` | set the instance's argument while `is_on` (relay-only on 7.2, below) |
| 4 `MetaOverrideParam` | `AbilityScalarValueEntry` | set one override |
| 5 `MetaClearOverrideParam` | `AbilityScalarValueEntry` | remove one override |
| 6 `MetaReinitOverridemap` | `AbilityMetaReInitOverrideMap` | replace the map (relay-only on 7.2) |
| 7 `MetaGlobalFloatValue` | `AbilityScalarValueEntry` | set `GlobalValues` (not `SGV_`) |
| 8 `MetaClearGlobalFloatValue` | `AbilityScalarValueEntry` | remove it |
| 9 `MetaAbilityElementStrength` | element strength | store on the instance (recompute input) |
| 11 `MetaSetKilledSetate` | `AbilityMetaSetKilledState` | none: official stores an unread `is_killed_`; 7.2 has no message |
| 13 `MetaAddNewAbility` | `AbilityMetaAddAbility` | `add_ability(Origin::Client)` with the given id and override map (on 7.2: marks the entity, below) |
| 14 `MetaRemoveAbility` | ability name | `remove_ability` |
| 15 `MetaSetModifierApplyEntity` | `AbilityMetaSetModifierApplyEntityId` | set `apply_entity` (relay-only on 7.2) |
| 16 `MetaModifierDurabilityChange` | `AbilityMetaModifierDurabilityChange` | update durability; `ElementAura::set_durability` |
| 18 `MetaSetPoseParameter` | `AbilityMetaSetPoseParameter` | store in `PoseParameters` on the entity for late joiners |
| 19 `MetaUpdateBaseReactionDamage` | not built: `getElementLevelCo` server value, 7.2 lacks `reaction_type` and `source_caster_id`, read only under `use_server_dynamic_value` |
| 20 `MetaTriggerElementReaction` | `AbilityMetaTriggerElementReaction` | 043 `record_reaction` |
| 21 `MetaLoseHp` | `AbilityMetaLoseHp` | run the `LoseHP` action at `lose_hp_config_idx` of the modifier's parent instance, else its named config (fixed values only, no caster terms), through 045 |
| 22 `MetaDurabilityIsZero` | `AbilityMetaDurabilityIsZero` | mark the modifier durability zero |
| 27 `MetaBatchGlobalFloatValue` | `AbilityMetaBatchGlobalFloatValue` | row 7 for each value: post-3.4, what a `CopyGlobalValueList` or `SetGlobalValueListV2` wrote |

Forward-only metas and arguments: 0, 2, 10, 12, 17, 23 to 49 but 25 (045) and 27, and every
action (50 to 66) and mixin (100 to 127) argument that arrives with `local_id == 0`. With a
non-zero `local_id` the argument type only tells which `AbilityData` variant the entry carries.

The payloads arrive already transcoded to base encoding by the gate and leave the same way;
forwarded entries are sent as they arrived, and the gate re-encodes per receiver.

The 7.2 definitions have no `AbilityMetaSpecialFloatArgument`, `AbilityMetaReInitOverrideMap`,
`AbilityMetaAddAbility` or `AbilityMetaSetModifierApplyEntityId`, so rows 3, 6, 13 and 15 reach
the server as `AbilityData::Raw` and are relayed only. A raw row 13 sets `unseen_adds` on the
entity's `Abilities`; from then on a missing instance id on it is `AbilityError::Unseen`, logged
at `debug!` with no `AbilityInvocationFailNotify`, since the server could not have seen it. So is
a missing modifier (`ModifierChange` `REMOVED`, `ModifierDurabilityChange`) whose parent holder,
`head.target_id` or else the entry's entity, carries the flag. A raw row 14 for an unseen id still
removes every modifier whose parent is that `(entity, id)`, so a modifier the client applied
under an unseen ability (stored from `parent_ability_name`) releases its `AbilityState`.

An unresolved non-zero `target_id` stores the modifier with `parent_entity: None`, official's null
parent ability: no `remove_ability` sweep reaches it, and sync sends `parent_ability_entity_id: 0`.

The 7.2 `AbilityMetaModifierDurabilityChange` carries `reduce_durability` at 5 and
`remain_durability` at 9 (7.2 gate traces, 045's 11-28-2026 entry). A change whose named
floats are both 0 leaves the stored durability as it was instead of storing zeros that sync would
send to joining viewers.

### Client init (`init.rs`)

- `ClientAbilityInitBeginNotify { entity_id }`: `init = Begun`; drop any client-origin state left
  from a previous authority.
- `ClientAbilityInitFinishNotify { entity_id, invokes }`: at most 200 invokes (500 for a team
  entity; official 3.4 takes 50 from an entity that is no boss, 7.3 gadgets send up to 57), each through
  `dispatch_entry` (no forwarding per entry), `init = Finished`, then the whole notify is sent
  once to official's `getCreatureNotifyPlayerUid` set with the authority check, minus the sender.
- `ClientAbilitiesInitFinishCombineNotify`: the same per contained entity, at most 50 entities
  of 200 invokes each.
- `ClientAbilityChangeNotify { entity_id, invokes, is_init_hash }`: accepted only for avatar and
  team entities; the first 500 invokes are dispatched, the rest skipped with a `warn!`, then
  `init = Finished` and the whole notify goes to every other player of the scene (official
  `onClientAbilityChangeNotify`, `foreachPlayer` with the sender excluded). With `is_init_hash`
  on an avatar already `Finished` (official's `is_inited_before` case), every `Ability`-scope
  modifier on it goes through `remove_modifier` before the invokes: the 7.2 client re-inits a
  revived avatar this way and drops every modifier stored on it, other parents' too (team,
  passives, climate), then re-adds what still applies under new ids, never removing the old ones.
  Server buff modifiers stay, and a team entity keeps its modifiers (avatar-parented ones such as
  Zhongli's shield sit there and its own notify does not resend them). Official 3.4 only re-reads
  the config hash there.
- An avatar leaving its scene (world-scene `InfoHooks::avatar_left`, official
  `delAvatarAndWeaponEntity`) runs official `clearAbilityComp`: every modifier goes through
  `remove_modifier`, `PoseParameters` and client instances are dropped, `init = Pending`, and the
  embryos are rebuilt from 1; `GlobalValues` and `ServerGlobalValues` stay, as official `init`.
  Each removal pops its state, so all four guards (invincible slot 1, lock HP, no heal and limbo
  slot 0) clear as their last state goes, as official `clearAllModifier`, whose
  `ActorModifier::detach` calls `removeAbilityState` for each modifier.

### Sync to clients (`sync.rs`)

```rust
/// Embryos in instance id order: ability_id, name hash, override name hash.
pub fn ability_control_block(world: &World, entity: Entity) -> AbilityControlBlock;
/// The mirror for late joiners and new authorities.
pub fn ability_sync_state(world: &World, entity: Entity) -> AbilitySyncStateInfo;
pub fn send_ability_change(world: &mut World, entity: Entity);   // AbilityChangeNotify

/// Client-set pose parameters (meta row 18), replayed to late joiners.
#[derive(Component, Clone, Debug, Default)]
pub struct PoseParameters(pub BTreeMap<u32, f32>);
```

`ability_sync_state` fills `is_inited` (`init == Finished`, so only after client init),
`applied_abilities` (name, override name, override map, instanced id), `applied_modifiers`
(every field of `AppliedModifier`, with `exist_duration` from `applied_at`), `dynamic_value_map`
(`GlobalValues`), `sgv_dynamic_value_map` (`ServerGlobalValues`) and `mixin_recover_infos`
(045's server mixin state). From Starlight (kitkat-multiverse) on 7.0: `applied_abilities` lists
only avatar and team entities' instances, or an instance with overrides; dynamic values are
sorted by key hash. A `"Default"` override name (`ability_override`, `parent_ability_override`)
is left out, as official `toClient` does; Starlight's empty `AbilityString` is a form the 7.2
client never writes (it sends `"Default"` as a string).
Registered by this crate in 039's `InfoHooks`: `entity` (appear info and, through
`refresh_authority`, `EntityAuthorityInfo.ability_info`), `team_enter` (the team entity's
`AbilityControlBlock`), `avatar_enter` and `team_avatar` (`ability_control_block` per avatar and
weapon in `AvatarEnterSceneInfo` and `SceneTeamUpdateNotify`).
A remote client learns a peer avatar's instances from these, never from the invoke stream. The
`entity` and `team_avatar` hooks send an avatar's state with `is_inited` false, where official
sends `is_client_inited_`: the 7.2 client builds a peer's avatar from its `ability_control_block`
only when that state arrives not inited. In that trace it also resolved no hashed `AbilityString`
(L6-4), because the login reply left `is_use_ability_hash` off (see 12-23 in the progress).
So a joiner learns peers' abilities, override maps and live modifiers another way: on
`TransferFinished`, `sync.rs` sends the arriving player, for every other player's team entity, a
`ClientAbilityChangeNotify` of `ADD_NEW_ABILITY` entries as the owner's client sends at its init
(string name, `"Default"` or a named override, the override map by name), since `TeamEntityInfo`
carries no embryos; for every other player's avatar, one `REINIT_OVERRIDEMAP` per ability with a
client override map; then the
`MODIFIER_CHANGE` adds, in the form the owner's client sends live (config local id in the head;
ability on another entity: also `target_id` and the ability's name as a string). Override
keys go by the names clients sent them under (`KeyNames`); a key no client named goes by its hash.
Server-buff and `is_mute_remote` modifiers are left out, as no peer holds them live.
Official sends nothing of the kind; a 3.4 client read them from the inited sync state.

### Ability groups (`group.rs`)

`BinOutput/AbilityGroup` (69 files) maps a group name to `abilityGroupTargetType` (team, avatar,
...) and `targetAbilities`. Galleries, quests and activities add and remove groups.

Adding applies each target ability with `Origin::Group` to the team entity or to every avatar of
the player; avatars and team entities appearing later read `AbilityGroups`. Callers: 053
(`ScriptLib`), 051 galleries, the seam for activity intents. Groups are not saved, as the official
`PlayerAbilityGroupComp` has no bin.

As built for 053 batch 8 (agent), read against official 3.4 `PlayerAbilityGroupComp`. The caller
picks the target, as official does (`addNoneFilterAbilityGroup` for avatars,
`addTeamAbilityGroup` for the team entity); `abilityGroupTargetType` is not read, which matches
every 7.2 gallery list (selectable groups are `ABILITY_GROUP_TARGET_AVATAR`, team lists
`ABILITY_GROUP_TARGET_TEAM`).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupTarget { Avatars, Team }
/// On the player; official's none filter and team filter, by group name.
#[derive(Component, Clone, Debug, Default)]
pub struct AbilityGroups { avatars: BTreeSet<String>, team: BTreeSet<String> }
/// Every name of the list, then one refresh; false when none was added (empty, unknown, held).
pub fn attach_ability_groups<'a>(world: &mut World, player: Entity, target: GroupTarget,
    names: impl IntoIterator<Item = &'a str>) -> bool;
/// Every name of the list, then one refresh; false when none was held.
pub fn detach_ability_groups<'a>(world: &mut World, player: Entity, target: GroupTarget,
    names: impl IntoIterator<Item = &'a str>) -> bool;
```

- A held set, not official's count: official counts only with `is_allow_duplicate`, which no
  caller here passes, so a second add is refused and one detach removes it.
- A call changes the whole list, then refreshes once, as official queues `add_group_set_` and
  `del_group_set_` and calls `tryRefreshAbilityGroup` once (051's gallery start and stop pass a
  row's lists). A name the pack lacks is skipped with a warning once per world (official logs
  `findAbilityGroupConfig fails` each time); most 7.2 gallery group names have no definition in
  the pack (`079#gallery-and-activity-ability-groups`).
- The refresh runs as official `tryRefreshAbilityGroup`: every `Avatar` child of the
  player that holds `Abilities` is reconciled against `avatar_wanted`, which now ends with the
  owner's avatar groups (`Origin::Group`, each group's `targetAbilities` in group name order),
  and every team entity of the player's uid against the team list, the owner's team groups last.
  An entity in the scene that changed gets `AbilityChangeNotify`, its client init finished or
  not: official `refreshAbilityOnGuardFinish` checks only the entity id, and an avatar fielded
  just before the attach (069's fishing swap) has to hear it. A team entity spawned later reads the groups in
  `init_server_entity_abilities`; an avatar entering a scene reads them in `rebuild_abilities`.
- Avatar filter (agent, CMB-167), read against official 3.4 `addAvatarFilterAbilityGroup`,
  `delAvatarFilterAbilityGroup`, `reloadFilterAndFillInMap` and
  `fillTargetAbilityAndTalentVecFromMap`. A group held for an avatar id reaches only the
  player's avatars of that id; it is kept on the player, so a team change, a scene entry and an
  avatar fielded later read it as they read the none filter. Every 3.4 caller (Aster's
  `initAbilityGroup`, the MP play battle join, `World::playerLeave`) passes one id and one name
  and never `is_allow_duplicate`, so it is a set like the others and the call takes pairs.

  ```rust
  pub struct AbilityGroups { avatars, team,
      /// Official `filter_avatar_group_map_`.
      by_avatar: BTreeMap<AvatarId, BTreeSet<String>> }
  impl AbilityGroups { pub fn held_for(&self, avatar_id: AvatarId) -> Option<&BTreeSet<String>>; }
  /// Every pair, then one refresh; false when none was added (unknown or already held).
  pub fn attach_avatar_ability_groups<'a>(world: &mut World, player: Entity,
      groups: impl IntoIterator<Item = (AvatarId, &'a str)>) -> bool;
  /// Every pair, then one refresh; false when none was held.
  pub fn detach_avatar_ability_groups<'a>(world: &mut World, player: Entity,
      groups: impl IntoIterator<Item = (AvatarId, &'a str)>) -> bool;
  ```

  An avatar's group abilities are its own id's groups in name order, then the none filter's
  groups it does not already hold (official fills the filter set first and skips a none group
  the set names). Tests (`group.rs`): an avatar group reaches only the avatars of its id, a later
  avatar of that id and one that enters a scene; a held or unknown pair is refused; detaching
  removes only that id's abilities; a name in both filters gives its abilities once.
- Ability group source (CMB-177), official `markAbilityGroupSource` with
  `tryRegisterAbilitySourceGroupId` and `getAvatarAbilitySourceGroupId` /
  `getTeamAbilitySourceGroupId`. A mark lasts for the attaches of one step, as official's lasts up
  to the `tryRefreshAbilityGroup` that ends the step, and a mark made while one is live is refused
  with a warning (official "duplicate mark"), so the live one stays and still ties what the inner
  step attaches. Official's inner refresh ends the live mark early; here it lasts the whole outer
  step (agent). A group attached under a mark ties each of its `targetAbilities` (by name hash)
  to the source group, in the avatar map for the none and avatar filters and in the team map for
  the team filter. The first tie of an ability wins (official
  logs a second source and keeps the first); a detach unties the group's abilities whether marked
  or not; a source group id 0 ties nothing (official `getCurAbilityGroupSourceGroupId` 0). The
  maps live on `AbilityGroups`, runtime only.

  ```rust
  /// Official `markAbilityGroupSource`: `run`'s attaches tie to `source`; a live mark is kept.
  pub fn with_group_source<R>(world: &mut World, player: Entity, source: GroupId,
      run: impl FnOnce(&mut World) -> R) -> R;
  /// An avatar reads its player's avatar map, a team entity its owner's team map.
  pub fn ability_source_group(world: &World, entity: Entity, ability: AbilityHash)
      -> Option<GroupId>;
  ```

  Marked steps, as official: a gallery's start lists, a selectable attach, the coin collect
  skill groups (official `addCoinCollectAbilityGroupToPlayer`) and the effigy V2 host group
  (official `EffigyChallengeV2Gallery::addHostAbilityGroup`) (051, the row's `controlGroupId`,
  official `ABILITY_GROUP_SOURCE_GALLERY`), and a challenge's team groups on
  grant (050, the challenge's group, `ABILITY_GROUP_SOURCE_CHALLENGE`). The reader is
  `LuaCallType::AbilityGroupSourceGroup`: `ServerLuaCall` resolves it into
  `AbilityLuaCall.source_group` from the source entity and the invoke's ability, and the script
  side runs the function in that group, loading it as official `Scene::findGroup`; world-group's
  `ServerLuaTriggerEvent` raises its `EVENT_LUA_NOTIFY` there the same way.
- Not built, with no caller here: `targetTalents` (official `TalentComp::addDynamicTalent`, a
  talent built from the group's talent name; only `AbilityGroup_Activity_EnergyDisk` and
  `AbilityGroup_Activity_Rogue_V2` carry them in 7.2, both raising a skill level, and this
  server's talents are only the owned constellations), and the guid filter (official
  `addGuidFilterAbilityGroup`, called only by the team chain gallery's host groups and the
  Dragonspine activity, neither built). The feature tag filter's only 3.4 caller, the watchers'
  `COMBAT_CONFIG_COMMON` group, is built in player-watcher over `GrantedAbilities` (its
  `client.rs`), so the filter itself is not needed.
- Tests (`group.rs`): `attaching_an_avatar_group_adds_its_abilities_to_every_avatar_of_the_player`,
  `attaching_a_team_group_adds_its_abilities_to_the_team_entity`,
  `an_unknown_or_held_group_is_refused`, `detaching_removes_the_abilities_and_notifies_only_the_owner`,
  `a_list_of_groups_refreshes_each_avatar_once`,
  `a_team_entity_spawned_later_holds_the_team_groups`. No in-game item of its own: 051 and 053
  carry the checks of their callers.

Skill lock, for 053's `SetIsAllowUseSkill` (M3), as the official
`PlayerAvatarComp::setIsAllowUseSkill`:

```rust
#[derive(Component, Clone, Copy, Debug)]
pub struct SkillLock { pub allowed: bool }   // on the player entity, runtime only, default true
/// Sends `CanUseSkillNotify`; returns false and sends nothing when the flag already matches.
pub fn set_allow_use_skill(world: &mut World, player: Entity, allowed: bool) -> bool;
```

`ScriptLib::SetIsAllowUseSkill` applies it to every player of the script's scene and logs a
player whose flag already matches. The flag is not saved (a fresh login starts allowed), as the
official field has no bin. The client enforces the lock; the official server only writes a log
and an anti-cheat record for a skill cast while the flag is false (`onEvtDoSkillSuccNotify`,
`SkillComp`), so nothing here rejects a cast.

### Authority: executed versus relayed

- The authority client runs every ability. The server mirrors instances, modifiers and values from
  the authority's invokes and executes only the sites whose config type it implements (045 lists
  them); everything else is forwarded unchanged.
- Server-originated changes: grants (`sync_granted_abilities`), ability groups, team resonance,
  server global values, server buffs (043, which the client turns into modifiers).
- A non-authority sender's invokes are neither forwarded nor dispatched unless `is_ignore_auth`
  is set, except that any player may drive weather, scene and team entities.
- HP debts (M3) are server-executed: 045's debt actions and mixins call 043's `debt.rs`, and
  `LimitHpDebtsByTagMixin`'s limit follows its modifier's apply and remove here.
- Under co-op, the authority of a monster can change; 039's `refresh_authority` sends
  `EntityAuthorityChangeNotify` with `ability_sync_state` through `InfoHooks`, and the new
  authority's
  `ClientAbilityInitBeginNotify` resets client-origin state.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum AbilityError {
    #[error("no ability config with hash {0:?}")]
    UnknownAbility(AbilityHash),
    #[error("{0:?} has no ability instance {1:?}")]
    NoInstance(Entity, InstancedAbilityId),
    #[error("{0:?} has no modifier {1:?}")]
    NoModifier(Entity, InstancedModifierId),
    #[error("ability {0:?} has no invoke site {1:?}")]
    NoSite(AbilityHash, LocalId),
    #[error("modifier id {0} is out of range")]
    ModifierIdRange(u32),
}
```

`Display` of each variant is the `reason` string of `AbilityInvocationFailNotify`.

## Persistence

None. Ability state is rebuilt from config and grants on spawn and from the client's init
invokes; the official server saves no ability bin either. Override values that talents set are
recomputed from grants.

## Events and intents

- Consumed: `GrantedAbilities` and `GrantedTalents` changes (mechanism 3, shared components);
  `AddAbilityGroup` and
  `RemoveAbilityGroup` intents (feature-activity and quest, executed by the seam calling
  `attach_ability_groups`).
- Published: `AbilityStateChanged { entity, state: AbilityState, change: StateChange }` with
  `enum StateChange { Added, Removed }`, for 047 challenges (`ElementFrozen` for `FrozenLess`).

## Packets

Handled: `AbilityInvocationsNotify`, `AbilityInvocationFixedNotify`,
`ClientAbilityInitBeginNotify`, `ClientAbilityInitFinishNotify`,
`ClientAbilitiesInitFinishCombineNotify`, `ClientAbilityChangeNotify`.

Sent: `CanUseSkillNotify` (`set_allow_use_skill`), `AbilityInvocationsNotify` (one per receiver
group, as 039 groups combat),
`ClientAbilityInitFinishNotify` (forwarded), `AbilityChangeNotify`, `AbilityInvocationFailNotify`,
`ServerGlobalValueChangeNotify`. Embedded: `AbilityControlBlock` and `AbilitySyncStateInfo` in
appear, team and authority messages.

Ordering: in one handler, forwarded ability invokes reach peers before any HP or life state
notify the invokes caused. An `AbilityChangeNotify` caused by an equip goes before the fight prop
notifies (032 equip order).

## Data

| Source | Use | 7.2 |
|---|---|---|
| `BinOutput/Ability` | `ConfigAbility` | present: 1,420 files, 30,359 abilities, 1,997 `$type` values (045) |
| `BinOutput/AbilityGroup` | ability groups | present: 69 files |
| `BinOutput/Talent` (`AvatarTalents`, `EquipTalents`, `RelicTalents`, `TeamTalents`) | talent configs | present: 146 files |
| `BinOutput/Avatar`, `BinOutput/Monster`, `BinOutput/Gadget` | entity `abilities` lists | present |
| `BinOutput/Common/ConfigGlobalCombat.json` | `defaultAbilities` | present; `monterEliteAbilityName` read as spelt; `defaultTeamAbilities` (`IJAKKGBINDD`) and two other lists obfuscated, renamed by 018; `DGMMHCBBEJK` is `evaluateGlobalValueAbilities`, and no 7.2 key is the (empty) dungeon list |
| `BinOutput/LevelEntity`, `SceneExcelConfigData.levelEntityConfig` | level entity `abilities`, `avatarAbilities`, `teamAbilities` | present (66 files), keys obfuscated: blocked until 018's 7.2 rename table |
| `AbilityPropExcelConfigData` | property clamps | present: 63 rows |
| `AvatarTalentExcelConfigData`, `ProudSkillExcelConfigData`, `TeamResonanceExcelConfigData`, `EquipAffixExcelConfigData` | `openConfig`, `paramList` | present |

Obfuscated keys: 18 of the top ability-level keys are named, but some modifier fields and nested
action lists are still 11-letter keys; fields this plan needs that are obfuscated wait for 018's
name map, and the local id numbering treats them as described above.

## Tests

Unit tests:

- `binout/ability.rs` (resources): `config_hashes_match_the_client_embryo_hashes` (`AbilityHash::of`
  `"Default"` and of an avatar ability compared with the 7.2 client's embryo hashes),
  `modifier_local_ids_follow_byte_order_of_names`, `a_hash_collision_fails_the_load`,
  `local_id_round_trips_for_every_tag`, `an_ability_action_local_id_packs_config_and_action`
  (`AbilityAction { config: 0, action: 1 }` is 513),
  `a_modifier_action_local_id_packs_modifier_config_and_action`
  (`ModifierAction { modifier: 2, config: 1, action: 3 }` is 98,835),
  `a_modifier_mixin_local_id_packs_every_field` (`{ modifier: 1, mixin: 0, config: 0, action: 0 }`
  is 12), `nested_actions_continue_the_parent_counter`,
  `predicated_numbers_success_then_fail_actions`,
  `try_trigger_trampoline_jump_numbers_fail_before_success`,
  `a_list_of_lists_numbers_each_inner_list_in_order`, `an_empty_nested_list_numbers_nothing`,
  `a_kind_missing_from_the_3_4_table_uses_its_recovered_order`,
  `a_predicated_action_local_id_matches_the_recording` (golden id from a 7.2 client session),
  `the_cryo_traveler_embryo_hashes_match_the_config_hashes` (the 7.2 Cryo traveler's 15 embryo
  name hashes),
  `invoke_site_finds_a_nested_action`, `a_modifier_reads_its_duration_and_properties`.
- `binout/ability/dynamic.rs` (resources): `a_percent_string_is_the_key_without_its_prefix`,
  `a_numeric_string_is_a_constant`, `an_array_parses_as_a_postfix_expression`.
- `excel/ability_prop.rs` (resources): `ability_prop_rows_load_by_name`,
  `a_repeated_ability_prop_name_fails_the_table`.
- `tests/load.rs` (resources): `ability_prop_rows_load_with_the_ability_area`,
  `a_repeated_ability_prop_name_fails_the_load_naming_the_table`, and with `OPEN_SHEN_TEST_PACK`
  `the_real_pack_ability_tables_match_the_7_2_data` (63 prop rows, `Actor_CriticalDelta` -3..3,
  Bennett's `UNIQUE_WarmField_AttackUp` duration, property and `isLimitedProperties`).
- `instance.rs`: `embryos_get_ids_one_to_n_in_embryo_order`,
  `a_client_added_ability_keeps_its_id`, `removing_an_ability_removes_its_modifiers`.
- `binout/ability_group.rs` (resources): `a_group_reads_its_target_abilities_in_order`,
  `a_group_without_target_abilities_has_none`, `stray_entries_and_list_files_are_not_groups`,
  `a_malformed_group_is_an_error_naming_the_file_and_key`, `a_name_in_two_files_keeps_the_first`;
  with `OPEN_SHEN_TEST_PACK`, `the_real_pack_avatar_rows_match_the_7_2_data` checks depot 701's
  group and the 748 groups.
- `grant.rs`: `avatar_embryo_order_matches_the_documented_sources`,
  `a_depot_swap_keeps_the_talent_instances_and_refreshes_the_owner`,
  `a_removed_grant_removes_its_instance`, `a_talent_modify_ability_resolves_percent_params`,
  `an_unlock_talent_param_lands_in_talent_params`,
  `an_unknown_ability_hash_is_skipped_with_a_warning`,
  `team_resonance_lands_on_the_team_entity`.
- `team.rs`: `scene_team_and_mp_level_entities_get_their_default_lists`,
  `a_dungeon_scene_adds_the_dungeon_list`, `a_world_scene_never_gets_the_dungeon_list`.
- `group.rs`: `setting_the_same_skill_lock_value_sends_nothing`,
  `a_new_player_is_allowed_to_use_skills`.
- `modifier.rs`: `an_invincible_modifier_pushes_and_pops_the_guard`,
  `a_limbo_modifier_pushes_and_pops_the_limbo_pile`,
  `the_threshold_ratio_is_the_highest_pile_index`,
  `server_buff_modifiers_use_their_own_id_space`, `an_element_modifier_attaches_an_aura`,
  `a_modifier_past_its_duration_and_grace_is_expired`, `modifiers_never_expire_by_default`,
  `a_modifier_id_above_2000_is_refused_by_default`,
  `a_raised_bound_accepts_a_larger_modifier_id`,
  `a_state_emits_added_once_and_removed_when_its_pile_empties`.
- `props.rs`: `modifier_properties_sum_into_the_ability_source`,
  `limited_properties_are_clamped_by_the_ability_prop_row`,
  `a_clamp_prop_clamps_the_whole_fight_prop_ability_value`,
  `unmapped_ability_props_do_not_touch_fight_props`,
  `removing_a_modifier_takes_its_properties_back`,
  `a_max_hp_property_refills_a_monster_but_not_an_avatar`.
- `avatar/props.rs` (player-core): `ability_props_reach_only_max_hp_and_max_energy`.
- `seam/avatar.rs` (game): `avatar_info_leaves_ability_buffs_out_of_the_attack`.
- `values.rs`: `a_client_write_to_an_sgv_key_is_ignored`, `a_non_finite_global_value_is_dropped`,
  `adding_a_server_global_value_creates_it_unclamped_then_floors_the_sum_at_zero`,
  `adding_to_an_sgv_key_held_as_a_dynamic_value_sums_the_single_map`.
- `exec/mod.rs`: `a_key_reads_the_override_then_the_special_then_global_values_then_a_fight_prop`,
  `a_malformed_expression_evaluates_to_zero_and_fails_nothing`,
  `a_server_global_value_gives_way_to_the_clients_except_under_the_switch`,
  `lose_hp_runs_the_lose_hp_site_of_the_modifier`,
  `lose_hp_without_a_parent_instance_runs_the_named_config_on_fixed_values`,
  `lose_hp_without_a_parent_ignores_a_same_id_instance_on_the_holder`,
  `lose_hp_with_no_parent_instance_and_an_unknown_config_fails`,
  `lose_hp_without_the_modifier_fails`, `lose_hp_at_a_site_that_is_not_lose_hp_fails`.
- `invoke.rs`: `only_fifty_entries_are_handled`,
  `a_non_authority_invoke_is_neither_forwarded_nor_dispatched`,
  `team_entity_invokes_are_dispatched_for_any_sender`,
  `a_scene_entity_invoke_is_dispatched_and_forwarded_to_nobody`, `forward_peer_reaches_that_peer`,
  `a_missing_site_sends_an_invocation_fail_notify`, `forward_only_arguments_change_no_state`.
- `meta.rs`: one test per handled row of the meta table, named for the state it changes
  (`modifier_change_added_applies_the_modifier`, `reinit_override_map_replaces_the_map`, ...),
  plus `modifier_change_evaluates_its_config_properties_on_the_parent_instance`.
- `init.rs`: `init_finish_dispatches_then_forwards_once`, `init_begin_clears_client_state`,
  `init_finish_caps_invokes_by_entity_kind`, `a_change_notify_for_a_monster_is_ignored`.
- `sync.rs`: `sync_state_lists_every_applied_modifier`, `control_block_is_in_instance_order`,
  `default_override_name_encodes_as_an_empty_ability_string`,
  `applied_abilities_skip_a_monster_without_overrides`,
  `a_modifier_parented_by_the_scene_syncs_the_scene_entity_id`,
  `entity_info_replays_pose_parameters_in_name_id_order`.

In-game checks live in `docs/CATALOGUE.md` under the feature each proves:

- `invoke.rs`: CMB-91.
- `team.rs`: CMB-90, ACC-190, CMB-152.
- `grant.rs`: CMB-88.
- `sync.rs`: CMB-96.
- `modifier.rs`: CMB-73.

## References

- hk4e-sources: `gameserver/src/handler/ability_handler.cpp` (`onAbilityInvocationsNotify`,
  `onClientAbilityInitBeginNotify`, `onClientAbilityInitFinishNotify`,
  `onClientAbilitiesInitFinishCombineNotify`, `onClientAbilityChangeNotify`, the 50-entry limit),
  `gameserver/src/ability/ability_comp.cpp` (`dispatchSingleAbilityInvoke`,
  `metaRemoteInvokeHandler`, `serverCommonInvokeHandler`, every `metaHandle*`, `toClient`,
  `getProtoAbilityControlBlock`, `findAppliedAbility`, `findAppliedModifier`,
  `isServerGlobalValueKey`, `initTeamEntityAbility`, `invokeFailNotify`),
  `gameserver/src/ability/actor_ability.cpp`, `gameserver/src/ability/actor_modifier.cpp`,
  `gameserver/src/ability/config_impl/config_ability_impl.cpp` (`AbilityCommonLocalID`,
  `iterateSubActions`, `iterateAbilitySubModifiers` sorting, container order),
  `hk4e_data/src/config_ability_common_impl.cpp` (`ConfigAbilityAction::getAllSubActions`,
  `ConfigAbilityMixin::getAllSubActions`),
  `hk4e_data/src/json_data_auto/ComponentDefines/Ability/ConfigAbilityAction.cpp` and
  `ConfigAbilityMixin.cpp` (`foreachMember` per type: the nested list field order),
  `gameserver/src/ability/ability_comp.cpp` (`addAbilityState`, `getAllStaticConfigAbilities`
  for the dungeon list),
  `gameserver/src/creature/fight_prop_comp.h` (`AbilityClampFightPropValue`),
  `gameserver/src/talent/` (talent configs), `gameserver/src/player/ability_group/`,
  `gameserver/src/player/avatar/player_avatar_comp.cpp` (`setIsAllowUseSkill`,
  `notifyAllowUseSkill`), `gameserver/src/script/script_lib.cpp` (`SetIsAllowUseSkill`),
  `gameserver/src/handler/fight_handler.cpp` (`onEvtDoSkillSuccNotify`).
- Grasscutter: `src/main/java/emu/grasscutter/game/ability/AbilityManager.java` (invoke handling,
  modifier id bound), `src/main/java/emu/grasscutter/game/ability/AbilityLocalIdGenerator.java`,
  `src/main/java/emu/grasscutter/data/binout/AbilityData.java` (container order, sorted
  modifiers), `src/main/java/emu/grasscutter/game/entity/EntityAvatar.java`
  (`getAbilityControlBlock`), `src/main/java/emu/grasscutter/utils/Utils.java` (`abilityHash`).
- AstaPS: `src/main/java/emu/grasscutter/game/ability/AbilityManager.java` (7.2-era fixes),
  `src/main/java/emu/grasscutter/game/ability/PredicateEvaluator.java`.
- Starlight (kitkat-multiverse), 7.0 evidence: `Game/Starlight.Game.Ability/AbilityInitializer.cs`
  (embryo order, scene, team and mp level lists), `Game/Starlight.Game.Ability/AbilityProtocol.cs`
  and `AbilityManager.cs` (sync rules, invoke caps),
  `Game/Starlight.Game.Ability/DynamicProps/AbilityDynamicFloat.cs` (key prefixes, specials
  fallback), `Game/Starlight.Game.Resources/Binary/AbilityLocalIdIndex.cs` (nested order).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_ability.proto` (`AbilityInvokeArgument`,
  `AbilityInvokeEntryHead`, every `AbilityMeta*`, `ClientAbilityInitFinishNotify`,
  `AbilityInvocationFailNotify`, `AbilityChangeNotify`, `ServerGlobalValueChangeNotify`),
  `define.proto` (`AbilitySyncStateInfo`, `AbilityControlBlock`, `AbilityEmbryo`,
  `AbilityAppliedAbility`, `AbilityAppliedModifier`, `AbilityScalarValueEntry`).
- animegamedata2: `BinOutput/Ability`, `BinOutput/AbilityGroup`, `BinOutput/Talent`,
  `BinOutput/Common/ConfigGlobalCombat.json`, `ExcelBinOutput/AbilityPropExcelConfigData.json`.

## Tasks

- [x] Resources: the embryo hash golden test against 003's `AbilityHash::of`. Built:
  `the_cryo_traveler_embryo_hashes_match_the_config_hashes` (11-30-2026 entry).
- [x] Resources: `LocalId` encode and decode tests, then the type. Built:
  `crates/open-shen-resources/src/binout/ability.rs`.
- [x] Resources: `ConfigAbility`, `ConfigModifier`, site numbering tests on small inline configs,
  then the loader into `AbilityConfigs`; load all of 7.2 in an ignored test and record the counts.
  Built: `crates/open-shen-resources/src/binout/ability.rs` and `ability/site.rs`; the real-pack
  counts are pinned in `tests/load.rs`, run under `OPEN_SHEN_TEST_PACK` rather than ignored.
- [x] Resources: transcribe the 3.4 nested list field order (8 action types, 88 mixin types) from
  the generated `foreachMember` functions. Built: `ACTION_NESTING` and `MIXIN_NESTING` in
  `crates/open-shen-resources/src/binout/ability/site.rs`.
- [x] Resources: recover the field order of the 7.2 types the table lacks from the 7.2 client's
  config classes and mark each as recovered; list the types that cannot be recovered. Built:
  `RECOVERED_NESTING` in `binout/ability/site.rs`, 116 types (Progress 12-06). The 22 types listed
  there as unrecovered still number in key order, every key the type holds anywhere in the pack
  taking its config id (11-28-2026 19:40 entry), and a mixin holding only one 3.4 class's keys
  takes that class's order (11-28-2026 19:12 entry).
- [x] Bring-up: compare a gate trace's local ids against the numbering and fix the table
  where they disagree. Done over the gate traces (11-30-2026 entry); the fixes are CMB-166's,
  and each logged id is pinned in a real-pack site test.
- [x] Identify the 7.2 dungeon ability list among the obfuscated `defaultAbilities` keys from the
  7.2 data and client. None is: `DGMMHCBBEJK` is `evaluateGlobalValueAbilities` (Scene above);
  018's rename table row is pack-repository work.
- [x] Create `crates/open-shen-world-ability` (Cargo.toml, `lib.rs`), add to `crates/INDEX.md`.
  Built: `crates/open-shen-world-ability/src/lib.rs`, listed in `crates/INDEX.md`.
- [x] `values.rs` and `key.rs`: tests, then implementation (with 045's `DynamicFloat`). Built:
  `crates/open-shen-world-ability/src/values.rs`; `lib.rs` re-exports `AbilityKey` and `key_hash`,
  so there is no `key.rs`.
- [x] Resources: `AbilityState`, `AbilityKey`, `key_hash` in `binout/ability.rs`, and
  `ConfigEntity` in `binout/entity.rs` with a fixture per config kind. Built:
  `crates/open-shen-resources/src/binout/{ability,entity}.rs`.
- [x] Resources: `ConfigEntity` (`binout/entity.rs`) reads `entityTags.initTags` from
  `ConfigGadget` and `ConfigMonster`, test-first on an inline config, for 048 and 049 to insert
  into 045's `EntityTags` at spawn without a notify.
- [x] Resources: `Stacking` is not read. The official 3.4 gameserver reads no modifier `stacking`
  (only `PileValue`'s stack method), and the client owns stacking (11-20-2026 17:43:52 entry).
- [x] `grant.rs` tests on `GrantedAbilities` and `GrantedTalents`, then `sync_granted_abilities`.
  Built: `crates/open-shen-world-ability/src/grant.rs`.
- [x] `instance.rs`, `modifier.rs`, `state.rs`, `props.rs`: tests, then implementation. Built:
  `crates/open-shen-world-ability/src/{instance,modifier,state,props}.rs`; the state tests live in
  `modifier.rs`.
- [x] `invoke.rs`, `meta.rs`: tests per row, then the handlers (server-executed path calls 045's
  registry; until 045 lands every site is forward-only). Built:
  `crates/open-shen-world-ability/src/{invoke,meta}.rs`.
- [x] `init.rs`, `sync.rs`: tests, then implementation; hand `ability_sync_state` to 039, 040, 041.
  Built: `crates/open-shen-world-ability/src/{init,sync}.rs`, on 039's `InfoHooks`.
- [x] `team.rs`, `group.rs`: tests, then implementation; register `init_server_entity_abilities`
  in `InfoHooks::spawned`; hand `set_allow_use_skill` to 053 for `SetIsAllowUseSkill` (M3). Built:
  `crates/open-shen-world-ability/src/{team,group}.rs`, `lib.rs` registers the spawned hook,
  `crates/open-shen-script-world-ability/src/skill.rs` binds `SetIsAllowUseSkill`.
  - [x] Resources: `AbilityGroupTable` from `BinOutput/AbilityGroup`, read by 056's
    `SkillDepot` writer.
- [x] Tell 056 the `SkillDepot` and `Talent` grant order step 1 relies on. Done:
  `docs/agents/056_PLAYER_AVATAR.md` follows official `foreachMyTalent` order (11-20).
- [x] M8 state first source and start time ("Modifiers" step 2): `StateSources`,
  `StateTimerHooks`, `AbilityStatePassed`, `first_source`, and the `ConductShock` branch; tests on
  `todo!()` stubs seen failing first.
- [x] M8 `reaction_source.rs` (Modifiers design): tests on a `todo!()` stub seen failing, then
  the shock source and the freeze reaction; `ConductShock` waits on a state's first source.

## Open questions

- Answered (human, 11-21-2026): scene leave clears every guard slot, as official and as built
  (each modifier's state is popped, so invincible, lock HP, `NoHeal` and `Limbo` all clear); it
  supersedes the 11-20 slots 1 and 0 answer.

## Progress

- [11-19-2026] (00:24:00) M3 first slice, branch `feat/world-ability-runtime`, design step. 042 and
  043 (`world-combat`) and 045 are not on main, so this slice builds the half that needs none of
  them, in dependency order, and leaves every call into them out (listed below):
  - Resources: `AbilityKey`, `key_hash`, `LocalId` with the packing tests above, `AbilityState`
    (the 35 `state` names in the 7.2 configs, `Other` for the rest), `ConfigAbility` reduced to
    `name`, `hash`, `is_dynamic` and the name-sorted `modifiers` (`ConfigModifier { name, state }`),
    `AbilityConfigs` from every `BinOutput/Ability/**` file (a hash shared by two names fails the
    load; the 63 names 7.2 defines twice, under `Temp/GadgetAbilities` and
    `Temp/VehicleAbilities`, keep the first in path order with one `debug!`; entries keyed
    other than `"Default"` are the two test overrides and are skipped), `ConfigEntity` with the
    `abilities` list of every `BinOutput/Avatar` file keyed by pack path (an avatar finds its own
    through `combatConfigHash` and `Index/PathHash.json`), and `DefaultAbilities` from
    `ConfigGlobalCombat.json` under plain names. All in an `AbilityTables` area; a pack without
    these files loads them empty.
  - World-ability: `Abilities` and instances (embryo ids 1..n), `sync_granted_abilities` for
    avatars (config, `defaultAvatarAbilities`, then `GrantedAbilities`; no level entity lists),
    `init_server_entity_abilities` for the scene, team and mp level entities (no dungeon list:
    neither 7.2 key is identified, so the 3.4 behaviour with no 7.2 list), values, modifiers with
    `AbilityStates` and `AbilityStateChanged`, the invoke and init handlers with forwarding, the
    meta rows below, the sync builders on 039's `InfoHooks`, and `SkillLock`.
  - Meta rows built: 1, 3, 4, 5, 6, 7, 8, 13, 14, 15, 16, 18, 22. Left out: 9 and 19 (recompute
    inputs with no reader until 045 S4), 11 (043 `kill`), 20 (043), 21 (045). Every
    `local_id != 0` entry is forward-only until 045.
  - Unit tests per the Tests list for each piece built; the rest of the list waits with its code.
    In-game checks: the `invoke.rs`, `team.rs` (first item) and `sync.rs` items above, plus one
    each for normal attacks, skills and gadget or monster ability sync.
- [11-19-2026] (03:10:00) M3 first slice built on `feat/world-ability-runtime`: the resources
  area and the `open-shen-world-ability` crate as designed above, registered first among the
  stock plugins, with `[game.ability]` preset as `AbilityConfig`. Where official 3.4
  (hk4e-sources) disagrees with this plan, official was built:
  - `onAbilityInvocationsNotify` drops a notify of more than 49 entries whole, not the entries
    past 50.
  - An entry is dispatched when `is_ignore_auth` is set or `canHandleAbilityInvoke` passes (team
    and scene entities, weather, else `controls`); every entry is forwarded first, to the set the
    first fix pass below describes.
  - `AbilityInvocationFixedNotify` is forwarded as an `AbilityInvocationsNotify`, then dispatched.
  - Modifier id 0 is refused, and ids above 2000 (official `modifier_id_error_num`) since the
    first fix pass.
  - In `ModifierChange`, `head.target_id` names the parent ability's owner and the modifier is
    stored on the entry's entity; a missing parent instance falls back to `parent_ability_name`.
  - `SpecialFloatArgument` sets the instance's argument while `is_on`, not an override key.
  - Init finish caps at 50 invokes, 500 for the team entity, each invoke resolving its own entity;
    combine at 50 entities of 50 invokes; `ClientAbilityChangeNotify` only for avatars and the
    team entity. Each forwards the notify once (recipients corrected in the first fix pass).
  - Deviations: grants carry `Origin::Granted` without their source, a client-added instance is
    never an embryo, `PoseParameters` keeps the value pairs only, and the boss cap of 200 waits
    for 049's monster kinds.
  - Left for later: 042 and 043 call sites (`HpGuards`, `ElementAura`, props, buff modifiers,
    `kill`), meta rows 9, 11, 19, 20 and 21, 045's executor, 056 and 057 grants, the monster and
    gadget `init_creature_abilities` callers, pose parameter replay, ability groups, modifier
    expiry and the level entity lists.
- [11-19-2026] (06:30:00) First review fix pass on `feat/world-ability-runtime`, all against
  official 3.4: forwards go to `getCreatureNotifyPlayerUid`'s set with its authority check
  (`notify_players`), `can_handle` drops the mp level and ownership shortcuts, a non-zero
  `local_id` is forward-only again (3846ac99 reverted), `ClientAbilityChangeNotify` truncates at
  500 and finishes init, an unresolved `target_id` takes the named config, the modifier id bound
  defaults to 2000, an avatar leaving its scene clears its ability state, the mp level entity's
  ability info is sent, and the 7.2 raw rows 3, 6, 13 and 15 are relayed only, a raw add
  silencing fails for ids the server could not see. Rows 3, 6, 13 and 15 stay unbuilt for 7.2
  until its protocol defines their payloads.
- [11-19-2026] (01:42:12) Second review fix pass: a missing modifier whose parent holder has
  `unseen_adds` is `Unseen`, a raw row 14 for an unseen id sweeps that id's modifiers, an
  unresolved `target_id` leaves `parent_entity` as `None`, and the `max_instanced_modifier_id`
  default edits to 022 and 030 are reverted to progress lines in those plans.
- [11-19-2026] (02:29:11) Follow-ups on `fix/world-ability-official-defaults`, human answers of
  11-19-2026 ("Official 2000 on", "Give it an id, as official"):
  - `[game.ability] max_instanced_modifier_id` keeps its 2000 default (official
    `modifier_id_error_num`), already built with its 2000 and 2001 tests and the example config;
    022's TOML sample and 030's config table still read "unset", which their progress lines
    record.
  - The scene root answers official's `SCENE_ENTITY_ID` (`0x13800001`) in world-scene's
    `entity_by_id`, so scene ability invokes and init notifies dispatch; its category is
    `Scene`, forwards for it go to nobody (official's scene entity is never on a grid), and a
    modifier it parents syncs that id. Tests `the_scene_entity_id_finds_the_scene_itself`,
    `a_scene_entity_invoke_is_dispatched_and_forwarded_to_nobody` and
    `a_modifier_parented_by_the_scene_syncs_the_scene_entity_id`, seen failing first. The 6.5 to
    7.0 layouts (shift 21) cannot decode that id, so those clients' notifies naming it still fail
    at the gate.
- [11-19-2026] (02:50:27) Review fixes on `fix/world-ability-official-defaults`: the Tests list
  names the 2000 default and scene entity tests, and `dispatch` traces each invoke on the scene
  root, so the scene entity's in-game check looks for that line rather than a missing one.
- [11-19-2026] (02:47:38) 043 knock-on: `DieReason` is not built. `kill(world, entity, HpReason,
  Option<Entity>) -> HpOutcome` takes 042's `HpReason`, so row 11 `MetaSetKilledSetate` calls
  `kill(.., HpReason::SubAbility, ..)`.
- [11-19-2026] (04:25:05) M3 exit blockers, branch `feat/world-ability-m3-blockers`, design step,
  all against official 3.4:
  - Guards (E16): official `addAbilityState` and `removeAbilityState` set a slot of a
    `PileBoolValue(OnceTrue)` when a state's count leaves or returns to 0: `Invincible` slot 1 of
    `is_invincible`, `LockHP` slot 0 of `is_lock_hp` (the slot monster and gadget configs also
    write), `NoHeal` slot 0 of `is_lock_heal_hp`. `Limbo` is read as a state by
    `isSubHpLimbo`; here it sets slot 0 of 042's `limbo` pile. 042's `Pile` becomes a set of
    slots (`PileSlot::Base` 0, `PileSlot::InvincibleState` 1) with `set(slot, on)`, replacing the
    counting `push`/`pop`. Tests `an_invincible_modifier_pushes_and_pops_the_guard`,
    `a_limbo_modifier_pushes_and_pops_the_limbo_pile`,
    `removing_lock_hp_clears_the_config_lock`, `a_no_heal_state_locks_heals`.
    Official `clearAllModifier` clears only the invincible and lock HP slots; `clear_abilities`
    still pops each modifier, so a `NoHeal` or `Limbo` held when an avatar leaves its scene is
    cleared too (agent pick: no stuck heal lock).
  - Row 11 (E9): official `metaHandleSetKilledState` only stores `AbilityMetaSetKilledState.killed`
    in `is_killed_`, which nothing in 3.4 reads; it never kills. The 02:47:38 line above is
    obsolete. Nothing is built: the flag has no reader and its 7.2 field is not recovered.
  - Creature abilities (E25): `init_monster_abilities` and `init_gadget_abilities` in `grant.rs`,
    called by world-gadget before the spawn, in official `getAllCommonAbility` order. Monster:
    pre-add affix abilities (`preAdd`), `nonHumanoidMoveAbilities` (every monster), the config
    list without `lightWeightRemove` entries on a light config monster, the elite ability, the
    other affixes; level entity `monsterAbilities` (E27, obfuscated) are left off the tail.
    Gadget: `nonHumanoidMoveAbilities` when the excel row `hasMove` and the config `move` is a
    `ConfigSimpleMove`, `ConfigRigidbodyMove`, `ConfigAnimatorMove` or `ConfigMixinDriveMove`,
    then the config list (see the 05:14:15 entry for obfuscated move types). 7.2 obfuscates the
    `nonHumanoidMoveAbilities` key (one of `ECKEKIALKKH` or `DGMMHCBBEJK`, unrecovered), and
    embryo ids are positional, so an entity that needs that list gets no `Abilities` while the
    pack does not name it; until 018 names it, monsters and moving gadgets keep today's
    behaviour. Resources load `BinOutput/Monster` (by pack path) and `BinOutput/Gadget` (by
    name) into `AbilityTables`, `ConfigEntity` gains `combat.property` (`isLockHP`,
    `isInvincible`), `move` and `lightWeightRemove`, `MonsterAffixRow` gains `preAdd`,
    `GadgetRow` gains `jsonName` and `hasMove`, 019's `MonsterScript` gains `is_light_config`.
    Unit tests for the embryo order of each kind and for the unnamed list; the invoke dispatch
    is an in-game check.
- [11-19-2026] (04:50:56) M3 exit blockers built on `feat/world-ability-m3-blockers`: the E16 guard
  slots (`state.rs`), the monster and gadget embryos (`init_monster_abilities`,
  `init_gadget_abilities`, called from world-gadget's spawn) and 045's `KillSelf`. E9 is not
  built, see the 04:25:05 entry. Not built: `props.rs`. Official `AbilityComp::addProperty`
  and `AbilityClampFightPropValue` split limited and unlimited properties in a way not yet
  traced, and modifier `properties` with `isLimitedProperties` plus
  `AbilityPropExcelConfigData` (plain keys in 7.2) are not loaded. Still open: level entity
  monster abilities (E27) and the 7.2 `nonHumanoidMoveAbilities` key.
- [11-19-2026] (05:14:15) Review fixes on `feat/world-ability-m3-blockers`, design step:
  - Gadget move classes: official `Gadget::initAbility` counts four move types as non-humanoid
    (above). 7.2 obfuscates some move `$type`s (`OGIPABMABBA` and others) and names no
    `ConfigSimpleMove`, so a `hasMove` gadget whose move type is not a plain `Config*` name is
    unknown and gets no `Abilities`, named list or not. Tests
    `a_mixin_drive_gadget_gets_the_non_humanoid_list_first`,
    `a_gadget_with_an_obfuscated_move_gets_no_abilities`.
  - Limbo line: official `changeCurHp` floors limbo damage at `max(1, ratio * max_hp)`, `ratio`
    being `AbilityComp::getProperty("Actor_HpThresholdRatio")`: a `PileValue` with default 0,
    stack method `Top`, no clamp, and no `AbilityPropExcelConfigData` row, so never limited.
    `ActorModifier::attach` adds each config `properties` entry, evaluated on the parent
    ability, at the lowest free pile index (0 holds the default) and removal deletes that index;
    `Top` reads the highest index. Resources: `ConfigModifier` gains
    `hp_threshold_ratio: Option<DynamicFloat>` from `properties` (plain in 7.2). World-ability:
    `AppliedModifier` gains `hp_threshold_ratio: Option<f32>`, which `modifier_change` evaluates
    as `exec::eval` does, on the parent instance; `state.rs` keeps the pile in a
    `HpThresholdRatios` component and writes 042's `HpGuards::hp_threshold_ratio` on each add
    and remove. Other modifier properties stay unread (`props.rs`). Tests
    `a_modifier_reads_its_hp_threshold_ratio`, `the_threshold_ratio_is_the_highest_pile_index`,
    `a_threshold_modifier_change_evaluates_on_the_parent_instance`.
- [11-19-2026] (05:25:33) Review fixes built as designed at 05:14:15: four non-humanoid gadget
  moves and no abilities for an obfuscated one, the `Actor_HpThresholdRatio` pile behind the
  limbo line (so E16's limbo phases now hold at their line), and 045's `KillSelf` leave and
  `configIdArray` filter. Other modifier properties (`props.rs`) stay unread.
- [11-19-2026] (05:38:42) Second review fixes: with no held parent instance (every 7.2 monster,
  whose `Abilities` wait on the `nonHumanoidMoveAbilities` key), `modifier_change` evaluates the
  threshold on the named config's `abilitySpecials`, so the keyed limbo lines of
  `Watcher_Primo_02` and `Volkodlak` hold at 60% and 25%, not 1 HP. Test
  `a_threshold_modifier_change_without_an_instance_reads_the_named_config_specials`.
- [11-19-2026] (09:58:33) Modifier props, branch `feat/world-ability-modifier-props`, design step,
  against official 3.4 (the Design text above now says the same):
  - Resources: `ConfigModifier` gains `duration`, `properties` (every entry, by name, as
    `DynamicFloat`) and `is_limited_properties`; `element`, `stacking` and `think_interval` stay
    unread until a reader exists (043 `element.rs`). `AbilityTables.props` holds
    `AbilityPropRow { prop_name, overall_min, overall_max }` from `AbilityPropExcelConfigData` by
    name (a missing field is 0, a missing file loads empty, a name twice keeps the first). Tests
    `a_modifier_reads_its_duration_and_properties`, `ability_prop_rows_load_by_name`,
    `a_repeated_ability_prop_row_keeps_the_first`.
  - `DynamicFloat` strings as official `createNodeFromStr`: `%key` is `key`, a numeric string is
    a constant (not a key hash, Starlight's reading); `-%key` has no official form and stays a
    plain key; 3.4 infix strings do not occur in 7.2 and are not built. Tests
    `a_percent_string_is_the_key_without_its_prefix`, `a_numeric_string_is_a_constant`.
  - `eval_with` as official `evaluateFloatSpecial`: a key held in `GlobalValues` or
    `ServerGlobalValues` reads the client value, else the server value, which goes first when `AbilitySwitches::use_server_dynamic_value` (official `is_use_server_dynamic_value`,
    off like `use_server_override_map`; `[game.ability]` wiring is left to the 022/030 owner).
    Test `a_server_global_value_gives_way_to_the_clients_except_under_the_switch`.
  - `props.rs` (official `ActorModifier::addProperties`, `AbilityComp::addProperty`,
    `PileValue::updateValue`, the `AbilityDataMgr` constructor, `AbilityClampFightPropValue`):
    `AppliedModifier.ability_properties` holds each config property official's 3.4 table maps to a
    fight prop, evaluated like the threshold (parent instance, else the named config's specials);
    `AbilityProps` keeps one `Sum` pile per prop (limited entries clamped by the last row set, as
    `setLimit` leaves it); the per fight prop sum, clamped for the clamp props, is written as
    `PropSource::Ability` without zeros. A max HP property refills a non-avatar to full (official
    `setCurHpFull`). Props 7.2 added, props without a fight prop and the reaction crit props
    `FightProp` lacks change nothing. Official moves fight props only after server ability init;
    here every modifier arrives after it. Tests `modifier_properties_sum_into_the_ability_source`,
    `limited_properties_are_clamped_by_the_ability_prop_row`,
    `a_clamp_prop_clamps_the_whole_fight_prop_ability_value`,
    `unmapped_ability_props_do_not_touch_fight_props`,
    `removing_a_modifier_takes_its_properties_back`,
    `a_max_hp_property_refills_a_monster_but_not_an_avatar`,
    `modifier_change_evaluates_its_config_properties_on_the_parent_instance`.
  - E21 `tick_modifiers` in the tick schedule: official never expires, so it runs only under
    `AbilitySwitches::expire_modifiers` (off); the config `duration`, evaluated at apply, counts
    when above 0, plus one second. Tests `a_modifier_past_its_duration_and_grace_is_expired`,
    `modifiers_never_expire_by_default`.
  - T10e: `sync_granted_abilities` runs `.before(CombatSet::Recalc)`; in-game check only.
  - E12 row 21 (official `metaHandleLoseHp`): the head's modifier (none: "ability config not
    found"), the site at `lose_hp_config_idx` in its parent config (none, or not `LoseHP`: fail),
    run through 045's `LoseHP` executor with the entry's entity, the modifier's parent holder as
    caster and `target_id` (else the entity) as target. Tests
    `lose_hp_runs_the_lose_hp_site_of_the_modifier`, `lose_hp_without_the_modifier_fails`,
    `lose_hp_at_a_site_that_is_not_lose_hp_fails`.
  - E35b (official `EntityAnimatorComp::toClient`): `PoseParameters` fill
    `EntityAuthorityInfo.pose_para_list` in name id order. Test
    `entity_info_replays_pose_parameters_in_name_id_order`.
- [11-19-2026] (10:12:00) Modifier props built as designed at 09:58:33. `meta::handle` now
  returns `ExecError` so row 21's failures reach `AbilityInvocationFailNotify`; `invoke.rs`
  drops its now identity `map_err`. `AbilitySwitches` is a resource of its own because
  `AbilityConfig` is built field by field in the game preset; wiring both switches into
  `[game.ability]` is left to the 022/030 owner.
- [11-19-2026] (10:33:32) Review fixes: row 21 runs on the modifier's named config when its parent
  instance is not held (official `getParentConfig`), and `LoseHP` with no parent ability reads
  fixed values only and skips the caster terms, as official `calcLoseHpAmount`; player-core's
  `fight_prop_map` leaves the `Ability` source out but for max HP and max energy; a repeated
  `AbilityPropExcelConfigData` name now fails the load as official (7.2 repeats none; the earlier
  claim that it repeats `Actor_MaxHPRatio` was wrong); the real pack test pins the 63 prop rows and
  one limited modifier. The `SUFFIX_REACTION_DAMAGE` rule under `use_server_dynamic_value` is not
  built: its suffix is not in the 7.2 pack and keys are held as hashes.
- [11-19-2026] (10:45:19) Second review fixes: `LoseHP` treats an unparented modifier as having no
  parent ability even when its holder has an instance with the same id; the game seam's
  `AvatarInfo` fill uses `appear_map`, so a buffed avatar in a scene no longer sends its buffs;
  the co-op check reads the attributes page; the tests list names only real tests.
- [11-19-2026] (10:27:52) Talent params, branch `feat/world-ability-talent-params`, design and
  build, against official 3.4:
  - Resources: `TalentMixin` gains `ModifyAbility { ability_name, param_special, param_delta,
    param_ratio }` and `UnlockTalentParam { ability_name, talent_param }`; `TalentArg` (number or
    `%n` string, default 0) with `resolve(params)` as official `evaluateParam`. Tests
    `a_talent_arg_resolves_to_its_param_value`,
    `modify_ability_and_unlock_talent_param_read_their_fields`.
  - World-ability: `sync_granted_abilities` also runs on `Changed<GrantedTalents>`, writes
    `TalentParams` and refreshes server overrides, and sends `AbilityChangeNotify` on a talent
    change alone (official `BaseTalent::enable` sets `is_need_refresh_`); `reconcile` seeds new
    instances as grant step 3 says. Tests `a_talent_modify_ability_resolves_percent_params`,
    `an_ability_granted_after_init_gets_only_the_server_talent_override`,
    `a_talent_change_refreshes_only_the_server_overrides`,
    `an_unlock_talent_param_lands_in_talent_params`,
    `a_talent_change_after_init_refreshes_the_owner`, each seen failing first.
  - Not built: `UnlockControllerConditions` (no official server effect, above); `ModifySkillCD`
    (no skill cooldown state yet); the depot `abilityGroup` writer (needs a
    `BinOutput/AbilityGroup` loader in resources, outside this branch); talents of an avatar's
    gadgets (official reads the caster's top owner); official's cap of 100 `ModifyAbility`
    entries per special (no 7.2 special comes near it); client-added instances get no server
    seeding, as `meta.rs` inserts them directly; each active skill's level proud skill is not a
    `GrantedTalent` (056 leaves its place open), so skill level `ModifyAbility` entries (the
    5,980 `%n` deltas) do not apply yet.
- [11-19-2026] (10:46:49) Talent params review fixes on `feat/world-ability-talent-params`:
  - Talent specials go into the server override map only; an avatar's own client map stays
    empty, as official (grant step 3). Off-scene talent changes clear each server map first.
  - `ModifyAbility` reads 7.2's unnamed `LFHPNLONGMK` condition, and entries carrying it are left
    out. Tests `a_modify_ability_reads_its_unnamed_7_2_condition`,
    `a_modify_ability_with_the_unnamed_condition_is_left_out`,
    `a_talent_removed_off_scene_rebuilds_the_server_overrides`, each seen failing first.
  - Not built: the `Hexenzirkel` condition (unrecovered); `AbilityOverrideExcelConfigData`
    (official `getParamOverrideValue`, needs a resources excel loader).
  - The `grant.rs` in-game check now exercises a constellation `ModifyAbility`; the skill level
    check stays on player-core's `skill.rs`.
- [11-19-2026] (10:57:13) Second talent params review: test
  `a_talent_change_in_scene_only_overwrites_the_server_overrides` pins the in-scene side (seen
  failing with the clear made unconditional); the instance sketch and the eval note now name the
  server map as where talents land.
- [11-19-2026] (10:23:16) E24 on `feat/world-ability-s1-actions`, design step, official
  `Creature::setServerGlobalValue`: `set_server_global_value` refuses a key without the `SGV_`
  prefix (returns `false`, official -1), stores it, then sends `ServerGlobalValueChangeNotify` to
  every player in the entity's scene (official `Scene::notifyAllPlayer`, not the viewers, so a
  hidden team entity and the scene entity reach the clients), with `SCENE_ENTITY_ID` for the
  scene root. 045's `GetFightProperty` writes `ServerGlobalValues` under a non-`SGV_` key, so the
  store and notify sit in a crate-private step it calls directly. Tests
  `a_server_global_value_reaches_every_scene_player`, `a_key_without_the_sgv_prefix_is_refused`,
  `a_scene_value_names_the_scene_entity`.
- [11-19-2026] (10:40:11) E24 built as designed at 10:23:16. `set_server_global_value` still has
  no ScriptLib caller.
- [11-19-2026] (10:56:40) Modifier step 5 built: an applied `META_MODIFIER_CHANGE` with a nonzero
  head `server_buff_uid` calls world-combat's `record_modifier_added` on the modifier's holder, as
  official `metaHandlerModifierChange` calls `BuffComp::tryRecordModifierAdded` after
  `addModifierOnIndex` (a holder with no `ServerBuffs`, not an avatar, is left alone). Tests
  `an_added_server_buff_modifier_records_the_buff_as_added`,
  `a_server_buff_modifier_that_fails_to_apply_leaves_the_buff_pending`.
- [11-19-2026] (11:18:47) E31 on `feat/script-world-ability`: `SetIsAllowUseSkill` bound on
  `set_allow_use_skill` in the new `open-shen-script-world-ability` (053), with the server global
  value setters. Added `add_server_global_value` and `is_server_global_key` for
  `AddTeamServerGlobalValue`; test
  `adding_a_server_global_value_creates_it_unclamped_then_floors_the_sum_at_zero`, seen failing
  first. Official's `TeamServerGlobalValueChangeEvent` (a team value change raised to the
  player's watchers) is not built.
- [11-19-2026] (11:41:01) E31 review fixes: `add_server_global_value` reads the held value through
  `dynamic_value` (official's single map) and returns `None` on `set_server_global_value`'s
  refusal; `is_server_global_key` is gone. `set_server_global_value` overwrites a global values
  copy of its key. `dynamic_value` is public for 053's `GetTeamServerGlobalValue`. Test
  `adding_to_an_sgv_key_held_as_a_dynamic_value_sums_the_single_map`, seen failing first.
- [11-19-2026] (12:05:30) 043 knock-on on `fix/world-combat-small-gaps`: `props.rs` keeps
  `Actor_FallingDamageRatio`, a prop with no fight prop, in its piles (official `Sum`, default 0)
  and writes its value to world-combat's `FallingDamageRatio` on every add and remove, which fall
  damage reads. Test `a_falling_damage_ratio_property_lands_on_its_entity`.
- [11-19-2026] (12:34:30) E20 and E35c built with 045's S1 mixins on
  `feat/world-ability-trigger-path` (045's 11:51:21 entry). E20: `MixinHooks` run on every
  modifier apply and removal and every ability instance add and removal (official `addMixins`,
  `removeMixins`), `LimitHpDebtsByTagMixin` sets and clears world-combat's debt cap, and `HealHP`
  on an avatar asks each held `SwitchHealToHPDebtsMixin` first. E35c: `ability_sync_state` fills
  `mixin_recover_infos` from `MixinStates`, abilities then modifiers, as official `toClient`;
  `is_serverbuff_modifier` is set for a server buff modifier, though 7.2 does not map it.
- [11-19-2026] (14:32:20) E35c orders `mixin_recover_infos` as official `foreachMixin`: abilities,
  then server buff modifiers, then ability modifiers; E20's `HealHP` runs every held switch, and a
  switch is inert on 7.2 (045's 14:32:20 entry).
- [11-19-2026] (21:25:00) Depot ability groups, branch `fix/player-core-depot-abilities`, for the
  human-reported "the Traveler cannot attack" (056's entry of the same time has the writer):
  - Resources: `AbilityGroupTable` (`binout/ability_group.rs`) from every
    `BinOutput/AbilityGroup/**` file, `AbilityGroup { target_type, target_abilities:
    Vec<EntityAbility> }` (official `ConfigAbilityGroup`'s target abilities are entity ability
    entries), `get(name)`. 7.2 mixes other data into the folder (four files are lists, and stray
    keys such as `BFEAKGELHBP`, `events` and `cdGroupConfigMap` sit beside groups), so a file
    that is not an object is skipped, and so is an entry without `abilityGroupTargetType`, which
    every group carries; a name in two files keeps the first in path order. 7.2 loads 748
    groups. Agent pick: the table sits in `AvatarTables.ability_groups`, not the ability area,
    because player-core reads it and runs without the ability area, as with `open_configs`; it is
    named `AbilityGroupTable` because `AbilityGroups` is `group.rs`'s player component.
  - World-ability needed no change: `sync_granted_abilities` already reconciles a `SkillDepot`
    swap and refreshes the viewers. The test
    `a_depot_swap_keeps_the_talent_instances_and_refreshes_the_owner` pins that and passed on
    its first run, as it exercises existing code.
  - Not built: `targetTalents` (two 7.2 groups have them; `group.rs` reads them when built).
- [11-19-2026] (21:57:00) An `AbilityGroup` entry that carries `abilityGroupTargetType` but fails to parse now fails
  the load as `PackError::Entry` naming the file and key; entries without the key are still
  skipped.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the moon phase
  and Hexenzirkel avatars. `MoonPhaseConstValueExcelConfigData`
  `MOON_PHASE_CONST_VALUE_FEATURE_TAG_ID` is 2001, which `FeatureTagGroupExcelConfigData` puts on
  ten avatar groups (10000116, 10000119 to 10000122, 10000124 to 10000127, 10000130), and
  `HexenzirkelTopicExcelConfigData` lists twelve `avatarId`s. Also the unnamed ability key behind
  the `Hexenzirkel` condition (above).
- [11-20-2026] (00:58:40) Human answer "match official (clear guard slots 1 and 0 only, not all
  four)" checked against official 3.4; the code is unchanged and the question is reported back.
  `clearAllModifier` calls `ActorModifier::detach` on every applied modifier, and `detach` calls
  `removeAbilityState(state)` on the modifier's owner whenever the config has a state, the same
  call `attach` made. `removeAbilityState` clears `is_invincible` slot 1, `is_lock_hp` slot 0 and
  `is_lock_heal_hp` slot 0 when a count reaches 0, so a held `NoHeal` is cleared on leave too.
  The two `containsState` checks after the loop (invincible slot 1, lock HP slot 0) only catch a
  state whose modifier had no owner to detach from; `clearAbilityComp` then empties
  `state_count_map_`, so `Limbo`, which official reads as a state, ends as well. Popping each
  modifier's state, as `clear_abilities` does, is therefore already official, and the 04:25:05
  line's "official clears only the invincible and lock HP slots" was a misreading. Clearing only
  slots 1 and 0 would leave a `NoHeal` lock that official releases.
- [11-20-2026] (03:30:41) A 7.2 `AbilityScalarValueEntry` has only `key` and a plain
  `float_value`, so a zero goes unsent; `float_of` now reads a missing value as 0, as official
  reads the field's default, for global values, override params, the reinit map and added
  ability overrides. Test `an_omitted_float_value_is_stored_as_zero`. Monster init modifier
  changes failing on `AbilityHash(0)`: official `metaHandlerModifierChange` also tries the head's
  `instanced_ability_id` first and the name second, as built; they fail because 7.2 monsters have
  no `Abilities` (E25 above), so nothing changed (Open questions).
- [11-20-2026] (06:11:40) A 7.2 `AbilityMetaModifierDurabilityChange` names neither float (they
  arrive as unknown fields 5 and 9), so a change whose named floats are both 0 now keeps the
  stored durability instead of storing zeros for sync to send. Test
  `an_empty_7_2_durability_change_keeps_the_stored_durability`.
- [11-20-2026] (05:40:20) `fix/world-combat-forward-raw-invokes`: the 7.2 `nonHumanoidMoveAbilities` key is
  `ECKEKIALKKH` (client recovery, evidence in 018's row), read through a serde alias on
  `DefaultAbilities`, so E25 is live on the 7.2 pack: every monster gets `Unique_AbilityCrash`
  ahead of its config abilities, and a moving gadget with a plain non-humanoid move type gets it
  ahead of its config list. That should end the `AbilityInvocationFailNotify` a 7.2 monster drew
  for every invoke while it held no `Abilities`; not yet seen in-game. Real-pack test
  `a_7_2_hilichurl_gets_the_non_humanoid_list_then_its_config_abilities` (world-ability
  `tests/pack.rs`, hilichurl 21010101: `Unique_AbilityCrash`, then the 37 abilities of
  `ConfigMonster_Hili_None_01`), seen failing before the alias. The same branch makes ability and
  combat invokes keep the client's unknown fields when forwarded (007's entry). In-game checks on
  world-ability `src/grant.rs` and world-scene `src/invoke.rs`, not run.
- [11-20-2026] (06:12:00) Review fixes on the same branch: the dungeon list text above and 018's
  name map paragraph now name `DGMMHCBBEJK` as the only `dungeonAbilities` candidate, 017 records
  the `ECKEKIALKKH` alias as a rule 3 exception, and world-gadget's `KillSelf` kill-challenge check
  no longer waits on the key. The reflective codec passes a shared message's unknown fields raw
  (006's entry).
- [11-20-2026] (06:25:01) Second review round on the same branch: 018's name map row for
  `DGMMHCBBEJK` no longer reads "if either", and the log lines above match what changed.
- [11-20-2026] (11:40:00) Dropped the open question on monsters waiting for the
  `nonHumanoidMoveAbilities` key: 7.2's `ECKEKIALKKH` is now read as that list, so 7.2 monsters get
  their `Abilities` and the hash-0 fail notify no longer fires for them.
- [11-20-2026] (11:11:25) `SCENE_ENTITY_ID` is the 7.2 client's `0x98100001`, not 3.4's
  `0x13800001`, which reads as a monster at the neutral shift of 27. With the old value every
  modifier parented by the scene (the food server buffs, avatar init level modifiers) was stored
  without its parent, so Sweet Madame's two `HealHP` invokes failed on instance 66.
- [11-20-2026] (13:45:00) 056's talent source now follows official `foreachMyTalent` order, with
  each skill's level proud skill after the inherent ones; step 1.4 points there.
- [11-20-2026] (15:44:36) 056's level proud skills now count their talents' extra levels, so
  `GrantedTalents[Talent]` carries the raised row's parameters; step 1.4 says so.
- [11-20-2026] (16:24:32) Meta rows on `feat/world-combat-element-share-cd`, against official 3.4:
  - Row 20 is built: `meta.rs` calls 043's `record_reaction` with the invoke's entity as target,
    `trigger_entity_id` and `element_reaction_type` (official `metaHandleUpdateElementReaction`;
    only a monster's reaction counts). The 7.2 `AbilityMetaTriggerElementReaction` maps only
    `hit_index` and 6.5 to 7.0 add `trigger_entity_id`, so no client's reaction reaches a consumer
    until 007 recovers the reaction type. Test `trigger_element_reaction_records_the_reaction`.
  - Row 11 stays unbuilt, as the 04:25:05 entry says: official stores `killed` in an unread
    `is_killed_` and never kills, and 7.2 has no `AbilityMetaSetKilledState`.
  - Row 19 is not built: official `metaHandleUpdateBaseReactionDamage` writes a server dynamic
    value from `getElementLevelCo` (`ElementCoeffExcelConfigData`, the caster's element level and
    reaction add hurt props, which `FightProp` lacks) keyed by `reaction_type` and
    `source_caster_id`, neither mapped in 7.2, and that value is read only under
    `use_server_dynamic_value` (off).
- [11-20-2026] (17:43:52) `Stacking` on `feat/world-ability-actions-rest`: not built. No official
  3.4 gameserver file reads a modifier's `stacking`; the client re-runs it and sends each add and
  remove, as the Stacking paragraph above says. The 7.2 values, for whoever needs them later:
  `Unique` 8,651, `Multiple` 1,835, `RefreshUniqueDurability` 518, `MultipleAllRefresh` 199,
  `MultipleRefresh` 169, `MultipleRefreshNoRemove` 147, `Overlap` 31, `Prolong` 30,
  `RefreshAndAddDurability` 15, `GlobalUnique` 5, `OverlapRefreshDuration` 4; 3.4's default is
  `Refresh`.
- [11-20-2026] (18:33:55) `Stacking` is out of the `ConfigModifier` design, matching
  the 17:43:52 entry (`feat/world-ability-actions-rest` review fix).
- [11-20-2026] (19:29:00) Open task: `ConfigEntity` reads `entityTags.initTags`, the field 048's
  and 049's spawn tasks insert into `EntityTags` (`feat/world-ability-actions-rest` review fix).
- [11-21-2026] (00:55:00) Fix from an in-game report: when a guest joined, the host's client
  reloaded its own world and first sent `ABILITY_META_REMOVE_ABILITY` for every ability of its
  avatars; the server applied them, so the host's avatars came back with no abilities and could
  not attack. The init and change handlers now drop notifies for the sender's own entities while
  its entry is still `Notified`, where official has those avatars out of the scene
  (`removals_sent_while_a_reload_begins_leave_the_avatar_whole`, seen failing first).
- [11-21-2026] (06:55:00) In-game: after a guest joined and the host reloaded, the host's Kaeya
  and Traveler normal attacked and cast their skills on hits; the `init.rs` check is ticked.
- [11-21-2026] (14:20:00) Skills locked after death, fixed on `fix/world-ability-skills-after-death`.
  The 7.2 client answers its scene init with a `ClientAbilityChangeNotify` that echoes every
  avatar and team embryo as `META_ADD_NEW_ABILITY`, same id, name and override (all 112 echoes of
  a traced login matched). `add_new_ability` replaced each embryo with a `Client` instance, so
  every later `ability_control_block` was empty: the `SceneTeamUpdateNotify` of the next
  same-scene teleport or scene entry carried no embryos, the client rebuilt the avatars without
  their skill abilities and E stopped casting until a relog. The deaths in the report only
  followed such a teleport. Design: an add whose id holds an embryo of the same name and override
  merges the client's override map into it and keeps its origin, server map and mixin state
  (`the_client_echo_of_an_embryo_keeps_it_in_the_control_block`, seen failing first); any other
  add is unchanged. Official 3.4 `addNewAbility` refuses a name the entity already holds
  ("duplicate ability", a fail notify) and builds the control block from its own
  `target_ability_id_list_`, never touched by a client add; merging silently instead of failing
  is an agent pick, since the 7.2 client sends the echo on every init. In-game check recorded
  unticked in `INDEX.md` (`src/meta.rs`).
- [11-21-2026] (14:38:29) Review fix pass on `fix/world-ability-skills-after-death`. The
  control block now comes from a server-owned embryo list on `Abilities`, as official
  `target_ability_id_list_`: `add_ability` and the grant reconcile write it, `clear_abilities`
  resets it, and client `META_ADD_NEW_ABILITY` and `META_REMOVE_ABILITY` only touch live
  instances (`a_client_remove_of_an_embryo_leaves_the_control_block_whole`, seen failing first).
  A client add of another ability at an embryo id is refused with `AbilityError::HeldEmbryo` and
  an `AbilityInvocationFailNotify`, as official `addNewAbility`
  (`a_client_add_of_another_name_at_an_embryo_id_is_refused`, seen failing first). The echo of a
  held embryo no longer merges the client's override map; it returns without a fail, an agent
  pick of a silent refusal over official's fail notify, since the 7.2 client sends it on every
  init (the same notify's `REINIT_OVERRIDEMAP` sets the map anyway). Corrections to the 14:20
  entry: v72 now decodes `AbilityMetaAddAbility`, so row 13 dispatches to `add_new_ability` and
  the relay-only text above no longer holds for it; all three empty blocks in the traced
  session (17:45:37, 17:49:06, 17:49:22) followed a same-scene `ENTER_GOTO`, so the trigger is
  that teleport only (a despawned avatar's `clear_abilities` rebuilds its embryos); and the
  client answered the first empty `SceneTeamUpdateNotify` at 17:45:38 with
  `META_REMOVE_ABILITY` for every embryo of all four avatars (20, 23, 32 and 37).
- [11-21-2026] (14:49:28) Second review fix pass on `fix/world-ability-skills-after-death`.
  Correction to the 14:38 entry: official 3.4 never checks `target_ability_id_list_` on a client
  add; `addNewAbility` refuses only a name in `ability_name_hash_set_` and `attachAbility` only an
  id already in `applied_ability_map_`. `AbilityError::HeldEmbryo` now fires only while the
  embryo's instance is live, so once the client removes it an add at that id is accepted and the
  embryo stays in the control block
  (`a_client_add_at_an_embryo_id_the_client_removed_is_accepted`, seen failing first). The grant
  reconcile drops an embryo's live instance only when it still has the embryo's name
  (`a_removed_grant_leaves_a_client_instance_at_its_id`, seen failing first).
- [11-21-2026] (18:21:31) Design for the Stormterror fight (dungeon 2004, scene 20020): left-click
  plunges instead of firing wind blades because the avatar's embryos never hold
  `Dvalin_S01_AirGun`, the `avatarAbilities` of the scene's level entity config
  `Level_Dvalin_S00` (official `getAllDynamicConfigAbilities`, run by `Avatar::initAbility` from
  `Scene::addAvatarAndWeaponEntity`). 017 gains `SceneRow.level_entity_config`
  (`levelEntityConfig`, named in 7.2) and `AbilityTables.level_entities: HashMap<String,
  LevelEntity>` from `BinOutput/LevelEntity` (a name in two files keeps the first in path order),
  `LevelEntity { avatar_abilities: Vec<EntityAbility> }`. 7.2 hides `avatarAbilities` as
  `KNNDIKNGIJP` and the entry's `abilityName` as `FNKFMMKPGBP`, read through serde aliases as
  rule 3 exceptions until 018's `LevelEntity` table names them (located against
  AstaPS-Resource's readable 7.2 `LevelEntity` files: every list and entry name of the 41 shared
  files). `avatar_wanted` puts the list of the avatar's current scene after its config abilities
  (step 2 of the embryo order). World-scene's new `InfoHooks::avatar_entered` runs on each avatar
  right after `spawn_entities` gives it `InScene`, as official `addAvatarAndWeaponEntity`, and
  world-ability rebuilds the embryos there through `clear_abilities`, ahead of any appear and of
  the `SceneInitFinishReq` burst. Unit tests: the reader by plain and 7.2 keys, the folder load,
  the real pack's scene 20020, and an avatar's embryos from the big world into a level dungeon
  and back. In-game check on `grant.rs`. The scene's `abilities`, `teamAbilities` and
  `monsterAbilities` stay unread.
- [11-21-2026] (23:55:55) Review fixes on the same branch: `avatar_left` runs `clear_abilities`
  alone, as official `delAvatarAndWeaponEntity` (no embryos until the next entry, so leaving
  dungeon 2004 no longer re-adds `Dvalin_S01_AirGun`), and `avatar_entered` runs the new
  `rebuild_abilities`, which inserts missing `FeatureTags` and `TalentParams` before the embryos
  attach, as a spawn may beat `sync_granted_abilities` in the same tick. The scene entity now gets
  its level config `abilities` (`IBCDACLGKLN`, 018's evidence) after the four level lists, as
  official `getAllStaticConfigAbilities` appends `addInitLevelConfig`'s entries; a dungeon scene
  keeps the level lists alone, since official's dungeon list goes before those entries and 7.2's
  is unnamed. Tests: the rebuild with stripped tags and params, an emptied leave, a world scene's
  level `abilities` and a dungeon's none, the real pack's `Dvalin_S00_ResetSkyBox`, all seen
  failing first. In-game checks: Level_BigWorld's avatar list (`GrapplingHookSkill_Ability`) on
  `grant.rs`, and `team.rs`'s big world check unticked. Not built: the scene's
  `specifiedAvatarList` and `maxSpecifiedAvatarNum` (official `Player` restricts the fielded team
  to the listed avatars on entering such a scene; scene 20020 lists the two Travelers, max 1), so
  the Stormterror fight runs with the full team; left to world-scene or player-core.
- [11-21-2026] (19:20:00) Design for the specified avatars (branch
  `feat/world-scene-specified-avatars`). Official 3.4 `Player::initEnterSceneAvatar` checks the
  scene row's `specified_avatar_list` before the quest lock, the tower and the dungeon teams: each
  listed id's formal avatar in list order (trial avatars never), cut to `max_specified_avatar_num`,
  the first one appearing; none owned refuses the entry (`beginEnterScene` too). Only the scene
  team changes, so leaving restores the selected team at the next entry, and
  `checkIsInSafeStateForChangeTeam` refuses team changes in such a scene with 159. The 7.2 pack
  keeps the plain keys (`specifiedAvatarList`, `maxSpecifiedAvatarNum`; scene 20020 lists 10000005
  and 10000007, max 1). Build: resources reads both on `SceneRow`; player-core's new
  `team/specified.rs` holds `specified_avatars` (the pick, unit tested), `SpecifiedTeam` (unsaved)
  as `TeamMode::Specified` above the quest lock, `set_specified` and `enter_scene`; world-scene's
  new `InfoHooks::joining` runs at `SceneInitFinishReq` before the field is placed (unit tested),
  and the seam registers `enter_scene` there and refuses team changes with
  `IS_IN_LOCK_AVATAR_QUEST`. In-game check on `specified.rs`: dungeon 2004 of quest 357 fields
  only the traveler. Not built: the entry refusal when no listed avatar is owned (the list is
  dropped and the selected team fields instead).
- [11-21-2026] (19:30:19) Specified avatars built as designed: `SceneRow` reads both keys,
  player-core's `team/specified.rs` picks and holds `SpecifiedTeam` over the quest lock,
  world-scene's `InfoHooks::joining` runs before `place_field_avatars`, and the seam registers
  `specified::enter_scene` there and refuses team changes in such a scene. Unit tests: the real
  pack's scene 20020 row, the pick (order, unowned ids, max, a repeated id), the traveler alone,
  the selected team back on a scene without a list, none owned, the list over a quest lock, and a
  joining hook shaping the field before placement, all seen failing first. In-game check on
  `specified.rs`, unticked. Not built: the entry refusal when no listed avatar is owned.
- [11-21-2026] (19:44:39) Review fixes for the specified avatars: a quest lock or unlock after entry
  drops `SpecifiedTeam`, as official `lockTeamAvatarByQuest` and `unlockTeamAvatarByQuest`
  replace the scene team at once (tests seen failing first); the seam's 159 refusal reads the
  current scene row's `specifiedAvatarList`, as official `checkIsInSafeStateForChangeTeam`;
  an unticked in-game check for room scene 1005 sits on the seam's `team.rs`; 057 and 041 carry
  the design. Still not built: the entry refusal when no listed avatar is owned, since no
  world-scene or world-dungeon transfer check can see player-core's roster without a new hook.
- [11-21-2026] (20:02:00) Dungeon entry now refuses (`FAIL`) when the dungeon's scene lists specified avatars and
  the player owns none (player-core's `specified::may_enter`, called from the seam's
  `enter_checked`, official `beginEnterScene`). Non-dungeon entries (room scenes 1005, 1013,
  1068) still need a world-scene pre-transfer hook. Test
  `a_listed_scene_admits_only_an_owner_of_a_listed_avatar`, seen failing first.
- [11-21-2026] (20:11:55) Every transfer into a scene listing specified avatars now refuses (`FAIL`,
  official `beginEnterScene`'s -1, which `jumpToScene` returns as is, so `SceneTransToPointRsp`
  and `tp` answer it) when the player owns none: world-scene's new `InfoHooks::may_enter`
  runs in `begin_transfer` once the destination resolves here, and the seam's `team.rs` fills it
  with `specified::may_enter` on the destination scene row. The dungeon special case in the
  seam's `dungeon.rs` is gone, since world-dungeon's `enter` transfers each member through the
  same hook (the requester's refusal fails the entry, a later member owning none is refused
  alone, as official; 20:33:14 line). Login and a cross-world arrival are not checked. Test
  `a_may_enter_hook_refuses_the_transfer_before_it_starts`, seen failing first. In-game checks on
  the seam's `team.rs` (room 1005 still entered with the traveler, `tp` into 51334 refused),
  unticked.
- [11-21-2026] (20:33:14) Review fixes: world-dungeon's `enter` transfers the requester first
  and, on a refusal (the `may_enter` hook included), answers it at once with nobody else moved
  and a scene it created dropped, as official `enterDungeon`; later members are still refused
  alone. Test `a_refused_leader_takes_nobody_in`, seen failing first. The world-scene test
  `a_may_enter_hook_refuses_the_transfer_before_it_starts` now vetoes a scene the player is not
  in, so it shows the destination is the one checked.
- [11-22-2026] (01:33:51) For 053 batch 8: `group.rs` with `AbilityGroups` on the player,
  `attach_ability_group` and `detach_ability_group`, read by `avatar_wanted` and the team entity's
  wanted list under `Origin::Group`, so later avatars and team entities pick them up. Tests seen
  failing on `todo!()` first. Not built: `markAbilityGroupSource` and the target talents.
- [11-22-2026] (03:06:21) Review fixes for 053 batch 8: `attach_ability_groups` and
  `detach_ability_groups` take a list and refresh once, as official's one
  `tryRefreshAbilityGroup`; a name the pack lacks warns once per world
  (`079#gallery-and-activity-ability-groups`). Test `a_list_of_groups_refreshes_each_avatar_once`,
  seen failing on `todo!()` first.
- [11-22-2026] (11:07:40) Task boxes synced with main, each tick naming its file: `LocalId`, the
  `ConfigAbility` loader, `AbilityState` and `ConfigEntity`
  (`crates/open-shen-resources/src/binout/`), the crate, `values.rs`, `grant.rs`, `instance.rs` to
  `props.rs`, `invoke.rs` and `meta.rs`, `init.rs` and `sync.rs`, `team.rs` and `group.rs`
  (`crates/open-shen-world-ability/src/`), and the 056 grant order. Left open: the embryo hash
  golden test (its vectors come from the formula, not 7.2 packets); the nested list task, since
  7.2-only types are numbered in key order and none is recovered from the 7.2 client or listed as
  unrecoverable; the traced local id bring-up; the 7.2 dungeon ability key (`DGMMHCBBEJK` is still
  only a candidate); `entityTags.initTags`, which `binout/entity.rs` does not read; the `INDEX.md`
  task, since the full gate was not run for this sync. Docs only.
- [11-24-2026] (06:32:20) Design for the mist trial's missing team ability (dungeon 8301, scene
  47201): official `getAllDynamicConfigAbilities` gives a `PROT_ENTITY_TEAM` entity the
  `teamAbilities` of every level entity config of its scene, dungeons included, after the default
  team list and before the team ability groups (`initTeamEntityAbility`).
  `LevelEntity_Activity_V3_3_LostCity_47201` lists `ActivityAbility_MistTrialV3_Team_47201` there,
  whose think interval calls `SLC_MistTrial_TryStartChallenge` on group 247201001; without it the
  challenge and gallery 31001 never start. 017's `LevelEntity` gains `team_abilities`
  (`teamAbilities`, 7.2 `GAKBFMMJCNM` per 018, confirmed against AstaPS-Resource's readable
  `TestLevel_Cold`), and `server_entity_wanted` puts the team entity's scene list between the
  defaults and the groups. Unit tests: the reader by plain and 7.2 keys, and a team entity in a
  level dungeon holding the default then the level team ability. In-game check on `team.rs`.
- [11-24-2026] (10:52:00) M8 `reaction_source.rs` on `feat/world-combat-server-reactions`: a scene
  caster's shock modifier keeps its applier as the target's `ShockSource`, a freeze modifier
  reports `Freeze` for its applier's player. `ConductShock` stays unbuilt (no state first-source
  tracking). Tests seen failing on `todo!()` first.
- [11-24-2026] (14:25:52) M8 state sources on `feat/m8-sweep-e-batch-3`: `StateSources` (first source,
  and on a holder `StateTimerHooks::timed` accepts the source's player and player clock),
  `AbilityStatePassed` at the state's end while that player is online, `first_source`, and the
  `ConductShock` branch taking the applier's first `ElementShock` source. The game installs the
  non-animal monster test and routes the event to 061. Tests seen failing on `todo!()` first. No
  in-game check: the shock source only moves server-side reaction credit.
- [11-24-2026] (19:33:52) On `fix/game-midsession-abilities` (B-1): a team ability group change
  (the seelie's `DynamicAbility_Toys_Seelie03`) sent its `AbilityChangeNotify` to the team
  entity's viewers, and no view lists a team entity, so nobody got it; a hidden field avatar's
  went nowhere either. `send_ability_change` now sends to the entity's owner only, as official
  `refreshAbilityOnGuardFinish` (`Player::sendProto`). Tests seen failing first.
- [11-24-2026] (19:35:00) On `fix/world-combat-recompute-ratio` (L6-3): with
  `recompute_damage` on, Kaeya's E and Zhongli's normal attack landed exactly 1/1.25 of the
  client's damage. Both teams held two Pyro avatars, and the server's attack lacked the Pyro
  resonance's 25%. On a team change the server grants `TeamResonance_Fire_Lv2` as an embryo; the
  7.2 client answers with `META_ADD_NEW_ABILITY` for that id, carrying its override map
  (`TeamResonance_Fire_Lv2_AttackRatio` 0.25), then the `UNIQUE_TeamResonance_Fire_Lv2` modifier
  change. The echo was ignored, and no `REINIT_OVERRIDEMAP` follows for an embryo granted
  mid-session (none names a resonance in the gate trace), so the modifier's
  `Actor_AttackRatio` read the config special, 0. Design: the echo of a held embryo replaces the
  instance's client override map with the echoed one, as `REINIT_OVERRIDEMAP` does (official
  `initOverrideMap`), and still keeps the embryo, origin, server map and mixin state. The echo is
  the 7.2 client's only report of that map; official 3.4 refuses the duplicate add, so taking its
  map is an agent pick. Tests: `the_client_echo_of_an_embryo_sets_the_map_its_modifiers_read` in
  `meta.rs` (seen failing first), and world-combat's
  `the_observed_hits_differ_only_by_the_pyro_resonance`, which pins both observed pairs to the
  formula (it passes on main: the formula was right). The two `meta.rs` in-game checks behind the
  echo are unticked, and a resonance check is added there.
- [11-24-2026] (19:52:12) On `fix/world-ability-join-sync` (L6-4: a guest joining while the
  host's Jade Shield is up never sees its shell). The guest's burst does carry the state: the
  `SyncTeamEntityNotify` lists the host team entity's `UNIQUE_Zhongli_RockShield_*` main modifier
  (parent Zhongli's `Avatar_Zhongli_RockShield`) with its `GlobalMainShieldMixin` recover info,
  and the host avatar's appear lists the child modifier. The one field that differs from
  official is `parent_ability_entity_id`: hk4e-sources `ActorModifier::toClient` writes the
  caster's entity id only when the caster is not the modifier's owner, leaves 0 when it is, and
  writes `0xFFFFFFFF` when the caster is gone; `sync.rs` wrote the owner's own id. A remote
  avatar is created from its appear, so a self-parented modifier named an entity the client is
  still building. Design: `applied_modifier` takes the owner and maps the parent as official
  (owner -> 0, despawned caster -> `u32::MAX`, unresolved `target_id` stays 0 as official's null
  parent ability). Unit tests in `sync.rs`: a self-parented modifier syncs 0, another entity's
  ability syncs its id, a despawned caster syncs `u32::MAX`. In-game check on `sync.rs`: the
  host holds Zhongli's E right after accepting the join; the guest sees the shell. Whether this
  field alone is what the 7.2 client drops the shield on is not recovered; the check decides.
- [11-24-2026] (22:37:24) On `fix/world-ability-guest-shield` (L6-4 still fails after the parent
  id fix, both with the shield up before the join and raised during the guest's load). Compared
  field by field with hk4e-sources: `SceneTeamAvatar::toClient` (scene entity info,
  `AbilityComp::toClient` as `avatar_ability_info`, buffs, weapon, avatar and scene avatar info
  in co-op, control block), `Creature::toClient` (the appear's `ability_info`, unconditional),
  `AvatarTeamEntity::toClient`, `ActorModifier::toClient`, the mixin recover lambda
  (`GlobalMainShieldMixin` is the only shield mixin with recover data, `cur * 1000, max * 1000`)
  and `Scene::playerEnter`'s order (player info, team update, team entities). The traced
  guest burst matches it: the team entity holds the main modifier (local id 11, parent
  Zhongli's ability 7, `apply_entity_id` Zhongli) with its recover info, the avatar holds the
  child modifier (local id 8, ability 7, no attach or apply id, exactly as the host's add
  carried it), and official relays `ClientAbilityChangeNotify` to the other players as we do.
  No field differs. One gap official shares: `ShieldBornEffect` (team, 0.1 s) fires the shell's
  `ShieldBorn2` effect trigger on the cast only, so a late joiner never gets it. A peer present
  at the cast sees the shell (the ticked `invoke.rs` co-op check), so what the 7.2 client needs
  to draw a restored shell is a client value not recovered; nothing is built. The gate now logs
  fan-out bodies under `log_packets`, and a runtime trace is requested for the in-game lead.
- [11-24-2026] (23:37:17) On `fix/world-ability-team-shield` (L6-4 second pass: the runtime trace
  shows the guest never takes the shell effect out of its pool, present at the cast or not, and
  the host's shell follows the local avatar). The premise "a peer present at the cast sees the
  shell" in the entry above does not hold. Checked the relay against hk4e-sources:
  `getForwardSendPlayerUidVec` sends a team or mp level entity's invokes to every player, and
  `onClientAbilityChangeNotify` forwards the whole notify to the others; ours does both. The
  traced cast confirms it: the host's main modifier on its own team entity
  (`UNIQUE_Zhongli_RockShield_NoHeal`, local id 11), `ShieldBornEffect` with its effect action
  and the child shield on Zhongli all reach the guest within 10 ms. The one entry withheld is the
  `Blank` step of the main modifier's `AttachModifierToSelfGlobalValueMixin`, which the 7.2
  client itself marks `is_mute_remote` and sends `ONLY_SERVER`. The config (3.4 and 7.2 alike)
  attaches the plain skill shield with `target: Team`, the caster's team entity only; only the
  constellation 2 burst path (`_ABILITY_Zhongli_GeoOrderASMaxShield_Mark` 1) uses `AllTeams`
  within 40 m. So the plain Jade Shield is not team-wide across players in official either, and
  a guest's own avatar never holds it. Whether the 7.2 client draws another team's main shield
  at all is a client value not recovered; nothing is built, and a client trace is requested. An
  in-game check for the constellation 2 path (the guest's own avatar shielded) is added to
  `invoke.rs`.
- [11-25-2026] (00:46:37) On `fix/world-ability-burst-forward` (L6-4 third pass, the guest saw
  neither the constellation 2 shield nor the burst's meteor). Every entry the host sent for the
  cast was matched against what the guest received: every `TO_ALL_EXCEPT_CUR` ability entry
  and every `ANIMATOR_STATE_CHANGED` reached the guest in order, unchanged apart from field order,
  including the meteor's `GeoOrder_Start` modifier (ability 8), its `FireEffect` sites and the
  two action entries aimed at the guest's team entity. Only the `ONLY_SERVER` entries and the
  `NOTIFY` and `FIGHT` moves stayed back, as official's `getForwardSendPlayerUidVec` and
  `processEntityMoveInfo` do. No invoke class is dropped; a regression test replays the traced
  entries. The one divergence from official found on the guest's side is the sync of the host's
  avatar: every applied ability and modifier carried an empty `AbilityString` override, which
  official leaves out and the 7.2 client never writes. It now is left out. Whether the 7.2
  client failed to rebuild the host's abilities from that is a client value not recovered.
- [11-25-2026] (02:36:01) On `fix/world-ability-local-entity-forward` (L6-4 fourth pass, the
  `Default` override fix did not change the result). The two `ClientAbilityInitFinishNotify`s the
  host sends after the burst (0xA83003F1 and 0xA83003F2) name client-allocated regions: category
  21 is the client bit 31 over `Region` 5, peer 1, index 0x3F1 and 0x3F2. Every 7.2 client inits
  the same ten (indexes 0x3ED to 0x3F6, under its own peer) at each login, so they exist before
  any cast and are no meteor or shield entity. Official `onClientAbilityInitFinishNotify` finds no
  creature for such an id and neither dispatches nor forwards it, as ours does; forwarding would
  also land on the guest's own regions of the same id. The host sends no `EvtCreateGadgetNotify`
  for the burst: the meteor is the `FireEffect` of `GeoOrder_Start` on Zhongli, which reaches the
  guest. The guest client trace then showed the host's avatars with no abilities at all on the
  guest: the 7.2 client builds a peer's avatar from its `ability_control_block` only when the
  avatar's `AbilitySyncStateInfo` is not inited at component init, and an inited one is applied
  as a diff by name, which this client resolves to "" for every hashed `AbilityString`. The
  `entity` and `team_avatar` hooks now send an avatar's state with `is_inited` false (tests
  `an_avatar_appears_not_inited_with_its_sync_state` and
  `only_an_avatar_is_synced_to_peers_as_not_inited`, seen failing first). A late joiner still
  gets no restored modifiers from those lists; the client has no way to read them.
- [11-25-2026] (06:15:38) On `fix/world-ability-remote-avatar-init` (L6-17). A guest joining while
  the host's Jade Shield is up saw the stele but no shell: the not-inited sync of the host's avatar
  makes the 7.2 client build it from the embryos, which carry no modifiers. Official 3.4 sends the
  applied modifiers in the inited sync state, which the 7.2 client cannot apply. The joiner now
  gets peers' live modifiers replayed as the owners' own `MODIFIER_CHANGE` adds once its transfer
  finishes (test `a_joiner_gets_each_peers_live_modifiers_as_their_adds`, seen failing first).
  `AppliedModifier` keeps `is_mute_remote` so muted adds stay out. A replayed modifier starts its
  duration again on the joiner's client.
- [11-25-2026] (07:13:49) On `fix/world-ability-remote-avatar-init` (L6-17 rerun, and the L6-4
  shield bar). The replay reached the guest in full (sixteen adds, among them the Jade Shield main
  modifier on the host's team entity and the child on Zhongli), and the host's own client re-sent
  the child add after its reload; the guest still drew no shell. The guest's copy of the host's
  abilities, built from the embryos, has no override map: the host's client sends
  `REINIT_OVERRIDEMAP` (string keys) only at its own init, long before the guest joins, so
  `Avatar_Zhongli_RockShield` keeps its config defaults on the guest, `ShieldBaseDuability`,
  `ShieldRatioDuability` and `ShieldTime` all 0, where the host has 1232.41, 0.128 and 20. A shield
  of 0 HP and 0 s explains both the missing bar on the guest's own avatar after a constellation 2
  burst and the missing late-join shell. The joiner now gets each peer ability's override map, by
  the names the client sent (`KeyNames`, filled by the override meta rows), before the modifier
  adds (tests `override_keys_sent_by_name_are_remembered_and_hashed_ones_not` and
  `a_joiner_gets_each_peers_named_overrides_then_live_modifiers_as_their_adds`, seen failing
  first). Not built: replaying to peers already in when an arrival re-appears (a host reloading in
  place after the guest's replay); the 7.2 client's handling of a repeated add is not recovered.
- [11-25-2026] (08:31:40) On `fix/world-ability-late-join-shield` (L6-17 with the shield up before
  the join). The guest got the override maps (client read: the host Zhongli's
  `Avatar_Zhongli_RockShield` holds 1232.41, 0.128 and 20 on the guest) and the child shield on
  Zhongli, but not the main `UNIQUE_Zhongli_RockShield_NoHeal` on the host's team entity. The
  replayed add of a modifier whose ability sits on another entity left `modifier_config_local_id`
  out of the head, on the word of an older gate trace; the 7.2 client's live add carries it (local
  id 11 for the main shield), and the child, whose head had it, was the one add that landed. The head
  now always carries it (test
  `a_joiner_gets_each_peers_named_overrides_then_live_modifiers_as_their_adds`, seen failing
  first). A client read of a true late join (13:28, shield up before the accept) also showed the
  guest's copy of the host's team entity with no abilities and no modifiers: the owner's client
  adds its team abilities once, at its own init, as `ADD_NEW_ABILITY` in a
  `ClientAbilityChangeNotify`, and `TeamEntityInfo` carries no embryos. The joiner now gets each
  peer team entity's abilities in that form before the override maps and modifiers (test
  `a_joiner_gets_each_peer_team_entitys_abilities_as_the_owners_adds_first`, seen failing first).
  The guest's missing shield bar after a constellation 2 burst is not this: its own shield mixin
  holds 1389.09 bound to its avatar (client read), so the bar reads another source, not recovered.
- [11-25-2026] (11:49:00) On `fix/proto-v72-gcg-unlock-and-make-help`, checked that the 7.2 client
  still handles `ServerUpdateGlobalValueNotify`: its cmd id getter returns 26688 and the entity
  message dispatch routes it to a handler that finds the entity by `entity_id` and applies
  `key_hash`, `value`, `delta` and `update_type`. Nothing built.
- [11-25-2026] (19:31:07) On `feat/combat-equip-affix-abilities` (CMB-153): 056 now writes the
  `EquipAffix` grants and talents, so weapon passive and set bonus abilities reach
  `sync_granted_abilities` like any other source; no change in this crate.
- [11-25-2026] (23:08:27) On `feat/world-monster-alert-friendly-and-controller-die` (049's
  WLD-310): `ConfigEntity` reads a monster's `aibeta.friendliness` as `ai: ConfigAiBeta`, 0 when
  the block or key is absent (official embeds `ConfigAIBeta` in `ConfigMonster`). 049's
  `alert.rs` reads it for official `Monster::isLogIgnored`. Test
  `a_monster_config_reads_its_ai_friendliness_and_one_without_reads_zero`.
- [11-26-2026] (00:31:02) On `feat/world-gadget-init-tags-and-distance-consts`: `ConfigEntity`
  reads `entityTags.initTags` as `entity_tags: ConfigEntityTags { init_tags }`, for gadgets and
  monsters alike; test `a_gadget_config_reads_its_initial_entity_tags_in_file_order`, seen failing
  first. 048's gadget spawn inserts them; 049's monster spawn does not yet.
- [11-26-2026] (14:20:00) On `fix/proto-v72-field-audit-batch-2` (009's batch 3 entry): 7.2 now
  maps `is_serverbuff_modifier` on `AbilityAppliedModifier` (16), `AbilityAttachedModifier` (6)
  and `AbilityMixinRecoverInfo` (10), so E35c's server buff flag reaches the 7.2 client; the
  applied modifier's flag sat at 14, a durability bool. No change in this crate.
- [11-26-2026] (16:52:59) On `fix/world-ability-team-entity-resonance` (L16-6, L16-7):
  `sync_granted_abilities` now runs before world-scene's `ResonanceResend`. Both ran in
  `Phase::World` unordered, and when a guest joined, the resonance resend went out with the old
  embryos; the guest's avatars were not yet initialised, so no `AbilityChangeNotify` followed and
  its client never added `TeamResonance_Fire_Lv2`. Test
  `a_resonance_resend_carries_the_embryos_granted_in_the_same_pass`. Read against official 3.4:
  the resonance is a talent whose `AddAbility` mixin the client runs, its `Actor_AttackRatio`
  lands in the ability layer, and `notifyDiffProp` builds its map without that layer, so no
  `ATTACK_PERCENT` in the server's notifies is official. L16-7 needs no change: official
  `onClientAbilityInitFinishNotify` drops a whole init whose entity the sender has no authority
  over (`canHandleAbilityInvoke`, which passes weather, scene and team entities), entries on the
  sender's own team entity included, and `metaHandlerModifierChange` answers a `REMOVED` it cannot
  find with `invokeFailNotify`. In-game checks under CMB-152 and CMB-160, not run.
- [11-26-2026] (16:54:00) on `fix/game-fishing-enter-ability-order` (R01-6): the group refresh
  sends `AbilityChangeNotify` to an entity in the scene whether or not its client init finished,
  as official `refreshAbilityOnGuardFinish`; the traveler fishing fields right before the pool's
  groups attach heard nothing, and the groups never reached the 7.2 client. Grants keep their
  init check. Test `a_group_attached_after_a_swap_reaches_the_avatar_that_joined`, seen failing
  first.
- [11-26-2026] (18:15:24) On `fix/world-ability-monster-modifier-local-id` (V1-1, CMB-89), design
  step: the 7.2 client builds a monster's ability list itself (no control block reaches it) and
  builds a repeated name and override once, without spending an id on it. Ice hilichurl 21010901's
  config lists `TurnToSleep`, `OutOfSleep`, `TurnToSit` and `OutOfSit` twice, so from the repeats
  on its ids ran one ahead of ours: its init added `UNIQUE_MonsterEliteAffix_DefaultState`
  (local id 0 of `Monster_Hili_Ice_EliteSet`, its id 20) where we held the second
  `Hili_None_TurnToSit`, which has no modifiers. The traced fails of Fatuus Maiden, the ice
  Brute, Dvalin and the Regisvines fit the same shift, each after its config's first repeat.
  Official 3.4 `addTargetAbility` numbers a repeat and logs "duplicate ability"; ours now follows
  the 7.2 client instead: `init_monster_abilities` drops every repeated name and override from the
  whole list (pre-affixes through affixes; agent pick, the gate traces show only config repeats).
  Gadgets keep official numbering: six 7.2 gadget configs repeat an entry and no gate trace shows
  their ids. Tests `a_monster_skips_a_repeated_entry_so_its_ids_match_the_7_2_client` and, against
  the pack, `an_ice_hilichurl_holds_its_elite_set_at_the_id_its_7_2_client_names`; the CMB-89
  hilichurl check reruns in-game.
- [11-26-2026] (17:36:24) On `fix/world-scene-single-team-update-with-resonance` (041, 11-26
  entry): `sync_uninitialised_grants(world, avatars)` runs the grant sync now for the listed
  avatars whose client init has not finished, without sending; the game seam calls it from
  world-scene's `team_changed` hook, so the one scene team update carries a joiner's resonance
  embryos. An initialised avatar is left to `sync_granted_abilities`, which sends its one
  `AbilityChangeNotify` as before. Test
  `a_team_change_carries_a_joiners_new_embryos_and_tells_the_initialised_avatar_once`, seen
  failing first.
- [11-26-2026] (18:18:39) Review fixes (041, the second 11-26 entry on the branch):
  `sync_uninitialised_grants` is now `sync_field_grants`, official `RefreshAbilityGuard` of a
  team change: every listed avatar's embryos and talent effects, and `AbilityChangeNotify` at once
  for a client-initialised one in the scene. `sync_granted_abilities` and it send only when the
  embryo list or the talent effects (`TalentParams`, a server override) actually changed, so a
  grant change the hook or a group refresh already told sends nothing again; a talent change on
  its own still notifies, as official `BaseTalent::enable` asks its guard to. Test
  `a_team_change_tells_the_loaded_avatar_first_and_its_update_carries_every_new_embryo`, seen
  failing first.
- [11-26-2026] (18:42:06) On `fix/proto-v72-recover-fields-b` (q162, "Verify from client."): the
  7.2 key `Summon` reads as `aliveByOwner` is not verified, and the data says it is the wrong key.
  What holds: the 7.2 client's metadata has one action config class whose fields are exactly the
  keys of the pack's 272 `Summon` rows, and the alias key is a plain `bool` on it. What breaks it:
  23 `Summon` rows of the official 3.4 data pair one to one with 7.2 rows of the same ability file
  (same branch, monster, slot, attach point and predicate). The alias key is true on all 23,
  including the 4 whose 3.4 row sets `aliveByOwner: false` (the Fatuus cryo mage's fail branch,
  the grass slime's no-lifetime branch); all 23 set `hasDrop: false`. Another bool of the same
  class (set on 222 of the 272 rows, and in the module's second test fixture) follows
  `aliveByOwner` on all 23: true on the 19 that set it, absent on the 4 that clear it. So the
  alias key behaves like a no-drop or no-experience flag, and the other key is the alive-by-owner
  flag. The client's owner death path that reads it cannot be seen without the binary. Code
  unchanged, as asked; the current alias marks those 4 summons alive-by-owner.
- [11-26-2026] (20:33:27) On `fix/feature-widget-waverider-toolbox-heal` (072's L18-7): 7.2
  dumps 75 abilities a second way, with a root `$type`, obfuscated types and shifted keys (six
  `Temp/GadgetAbilities` and `Temp/MonsterAbilities` files), and 62 of those names also exist as
  a plain copy. Keeping the first in path order kept the obfuscated copy for the 50 vehicle
  names and some monster ones, so their server-run actions, the Waverider's `HealHP` among them,
  were unknown types. `AbilityConfigs::load` now keeps the plain copy of a name in both, else the first in
  path order; the real pack's site counts move to match. Tests
  `a_name_in_both_7_2_dumps_keeps_the_plain_copy` and
  `the_waverider_repair_heal_site_matches_the_7_2_client_invoke`, seen failing first.
- [11-26-2026] (19:29:43) On `feat/world-apply-human-answers-20261126` (human answer 2026-11-26,
  adopt the summon alias): 045's `Summon` reads 7.2's `PJEGBFJJDOB` as `aliveByOwner`, following the
  client check of the 23 `Summon` rows paired with official 3.4 (that bool matches `aliveByOwner` on
  all 23; `ODMJLJOHHCN` is true even on the 4 that clear it).
- [11-26-2026] (22:57:15) On `fix/game-team-resonance-swap-order` (L19-1, 041, 11-26 entry):
  `sync_field_grants` no longer sends; it marks each avatar whose grants changed `UntoldGrants`,
  and `tell_field_grants`, registered as world-scene's `team_updated` hook, sends each marked,
  loaded avatar its `AbilityChangeNotify` after the team update. Told first, the 7.2 client added
  a stayer's new resonance ability before the update named the resonance, so its `AttackRatio`
  stayed 0.
- [11-28-2026] (03:00:03) On `fix/proto-v72-field-audit-batch-21` (q277, 045's open question on
  the head's 15): base types `AbilityInvokeEntryHead.is_serverbuff_modifier` as the 7.2
  `ModifierSource` enum (`NORMAL` 0, `SERVER_BUFF` 1, `SERVER` 2), so a head the client sends
  with `SERVER` is forwarded as 2, not 1 (009's batch 21 entry). `modifier_key` takes every
  source but `NORMAL` as the server buff space, as the bool read did; official 3.4 has only the
  bool. Test `a_head_from_any_server_source_keys_the_server_buff_space`, seen failing first.
- [11-28-2026] (03:36:22) On `fix/proto-v72-modifier-source-rest`: base types the server buff flag of
  `AbilityAppliedModifier`, `AbilityAttachedModifier`, `AbilityMixinRecoverInfo` and
  `AbilityIdentifier` as `ModifierSource` too (009's batch 21 entry). `ModifierScope::from` takes
  every source but `NORMAL` as the server buff space, for `modifier_key` and the hit's modifier
  applier lookup alike, and a server buff modifier or its mixin syncs as `SERVER_BUFF`, the bool's
  true. Tests `a_scope_writes_the_source_its_own_reads_back` and
  `a_server_buff_hit_finds_its_modifier_in_the_server_buff_scope`, now over all three sources,
  seen failing first.
- [11-28-2026] (09:16:30) Coverage sweep of the 13 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`).
  - STALE, the 8 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under CMB-73, CMB-88, CMB-90, CMB-91, CMB-96, CMB-152 and ACC-190, where their state
    lives (most are ticked there, none here, as none was run in this task). The list now names
    the catalogue features per file.
  - DONE, the 3.4 nested list transcription: `ACTION_NESTING` and `MIXIN_NESTING`
    (`binout/ability/site.rs`), tests `nested_lists_and_structs_of_a_mixin_take_one_config_each`
    and `an_unknown_type_numbers_its_action_lists_in_key_order_without_predicates`. The 7.2 half
    is split into its own task, BLOCKED on client recovery.
  - DONE, the dungeon list: there is none in 7.2. Official reads eleven `defaultAbilities` keys;
    7.2 names seven and obfuscates three, `IJAKKGBINDD` and `ECKEKIALKKH` already located.
    `DGMMHCBBEJK` opens with the four OverGrow abilities 3.4's `evaluateGlobalValueAbilities`
    holds, 3.4's `dungeonAbilities` is empty, and the 7.2 file holds no empty list anywhere, so
    the missing eleventh key is the empty dungeon list. `team.rs` already sends none; its two
    comments are reworded (`fix(world-ability)`).
  - BLOCKED, kept open: the embryo hash golden test and the local id bring-up, both on a traced
    session's `AbilityControlBlock` and invokes kept as a fixture, which the repository lacks
    (the 11-21 entry's 112 matching echoes back the formula but left no fixture).
  - STALE, removed: "The in-game items in `docs/CATALOGUE.md`; run the full gate": the items are
    the catalogue's, and every change merged to main runs the gate (AGENTS.md).
  - Not built, found on the way: official `isLevelElementAbility` also counts
    `evaluateGlobalValueAbilities`, so their attacks take global values from the modifier owner
    as level element ones do. Since built: `exec/damage.rs` checks both lists through
    `is_level_element_ability` (043's 10:05:30 entry).
- [11-28-2026] (11:18:53) On `fix/world-ability-level-element-durability-holder`: a level element
  or global value ability's modifier evaluates its `elementDurability` and `duration` with the
  holder's global values ahead of the specials, as official `addModifierOnIndex`; `eval_with`
  takes that source. Design, 7.2 OverGrow notes and tests in 043's entry of the same time.
- [11-28-2026] (12:17:00) On `fix/world-ability-killed-caster-resolves`, for CMB-165's failed
  burst check: a Bloom core's hits logged "its caster does not resolve". The cause is not
  `ABILITY_META_SET_KILLED_STATE`, which official `metaHandleSetKilledState` only stores in an
  `is_killed_` flag nothing reads (ours still ignores it). The core's `ONLY_SERVER` invokes earlier
  in the same union run its `KillSelf`, and ours despawned the core before the hits. Official
  `killSelfHandler` returns at once when the target holds a `GadgetClientComp`: a client gadget
  stays in the scene until its creator's `EvtDestroyGadgetNotify`, so the burst's caster is
  expected to resolve and reach the level element check, pending CMB-165's rerun. Fixed in the
  shared action, world-gadget's `kill_self`, not in the damage site; test
  `kill_self_leaves_a_client_gadget_in_the_scene_for_its_creator`, seen failing first. In-game:
  CMB-165's burst item (rerun) and a new WLD-266 item.
- [11-28-2026] (19:40:00) On `fix/world-ability-missing-invoke-sites`: the live trace of
  Arlecchino's burst with Bond of Life logged "no invoke site" for
  `Avatar_Arlecchino_HealToHpDebts` (3704414032) at local ids 34306 and 165378, ability mixin 0,
  config 3, actions 1 and 5. Its only mixin is the 7.2-only `HPDebtsMixin`, which holds one list
  (`PCHKKPAMFJL`) there, so the key order numbering gave that list config 0. Across the pack the
  type holds four lists (`IIHEAEEODAI`, `JIJNCMIHHEB`, `LFFPKMPAFGA`, `PCHKKPAMFJL`), and in key
  order `PCHKKPAMFJL` is the fourth, config 3, as the client sends. Root cause: a list key outside
  the 3.4 table took a config id only where present, while official `getAllSubActions` counts
  every member of the class. Fixed in the numbering for every type: the load gathers each type's
  extra list keys (`ExtraLists`, `binout/ability/site.rs`) and renumbers the configs holding one
  at the end (`Loaded`, `binout/ability.rs`). In the 7.2 pack this moves the ids of 235 mixins of
  21 types in 172 abilities, counted by replaying the old and new numbering over the pack; no
  action-owned id moves (an empty action list takes no id) and no site is added or lost. Tests
  `a_7_2_list_absent_from_a_config_keeps_the_id_another_config_gives_it`,
  `a_config_read_before_another_shows_a_7_2_list_takes_that_lists_id` (seen failing on `todo!()`
  first) and the pack test `the_arlecchino_bond_of_life_sites_match_the_7_2_client_invokes`.
  In-game: CMB-166.
  - Other abilities in the run logs with "no invoke site": 10 distinct hashes, the other 9 from
    older runs (11-23 to 11-26). `Avatar_Attack_ReviveEnergy` (8422420, 6326308) already resolves
    on main. `Avatar_Columbina_ElementalArt` 4228156 (modifier 7, mixin 2, config 1, action 2) is
    its `AvatarCombatMixin`'s `DALABPIBIAE` list numbered as `onExitCombat`: live evidence for
    045's open question on renamed 3.4 keys, not built while it stays open. The rest name ids no
    config of the resolved ability holds at all (`Avatar_Venti_PressShoot` 4,
    `Avatar_Gorou_Arrow_FX` and `Avatar_Kaeya_DamageHandler` 12, `Avatar_Mavuika_ExtraAttack` and
    `Avatar_Odette_ExtraAttack` 20, two `Monster_Regisvine_Ice_*` ability action ids on configs
    without that list), which points at the instanced ability id resolving to another ability
    rather than at the numbering; not built, needs a fresh trace.
- [11-28-2026] (19:12:00) On `fix/world-ability-missing-invoke-sites`, review fixes to the 19:40
  entry's numbering:
  - A 7.2 mixin whose list keys are all members of one 3.4 class takes that class's member order
    (`MIXIN_SIBLINGS`, `binout/ability/site.rs`), so the six configs holding only
    `VehicleButtonHoldChargeMixin`'s `onBeginUncharged`
    (`Vehicle_Natsaurus_Hookwalker_ElementalArt_Free` and others) give it config 0 again. Checking every 7.2 type's pack-wide key set against the
    table found 12 such mixins: `VehicleButtonHoldChargeMixin`, `ActivityButtonHoldChargeMixin` and
    `FEOKPPCNNDN` (`ButtonHoldChargeMixin`); `ModifyBeHitDamageCountMixin`,
    `ModifyBeHitNewElementReactionDamageCountMixin` and `FirmamentPaintMixin`
    (`ModifyDamageCountMixin`); `ALANFIMKEMJ` and `CKJHGFBPGCF` (the `enterActions`,
    `exitActions` classes); `CalamityCrystalGrowManagerMixin` (`WidgetMpSupportMixin`);
    `AvatarDieTeleportReviveMixin` (`DoReviveMixin`); `DoActionByAimMixinV2`
    (`DoActionByAimMixin`); `PGGDOIHBPFA` (`AttachActionToModifierMixin`). Types matching only
    one-member classes gain nothing and are left out. The action types holding `failActions` and
    `successActions` (`OIDAEPDOMEP`, `KHDEMEKNJOE`, `SpecialChangeAvatar`,
    `MoleMole.Config.Predicated`) match `Predicated` and `TryTriggerTrampolineJump`, which order
    the two differently, so they stay in key order.
  - A list-of-lists key outside the table takes no config id where a config leaves it out or
    empty, and one per inner list otherwise, as a 3.4 `Lists` member (`Shape` in `ExtraLists`).
    No id moves in the 7.2 pack: each such key is its type's only extra list.
  - Replaying main's and the new numbering over the 7.2 pack: 234 mixins of 26 types in 172
    abilities move, no action-owned id moves and no site is added or lost.
  - Tests `a_7_2_mixin_holding_a_3_4_class_list_keys_takes_that_class_member_order` and
    `a_7_2_list_of_lists_absent_or_empty_takes_no_config_id`, and the pack test
    `the_hookwalker_hold_charge_lists_take_the_3_4_member_order`, seen failing on the branch's
    previous numbering; the Hookwalker and Arlecchino pack tests seen failing on main's.
  - In-game: CMB-166 gains checks for Mavuika's battle weapon, a Yumkasaur hold charge, Kinich's
    scan and a Nod-Krai magnet area, and its Arlecchino check now names the debug level, without
    which "no invoke site" never logs. Base-class order evidence is open in 045.
- [11-29-2026] (21:30:00) On `fix/world-climate-after-death`, for the in-game failure L31-3 (the
  cold meter held after a team wipe and revive until a relog, WLD-83):
  - Cause, from the run's packet log: the revive to waypoint 212 stood at a warm point, whose
    `UNIQUE_WarmBuff` (a -999 `Current` `ResistClimateMixin`, `ClimateAbility_Cold` modifier 15,
    parented by the level entity) the client applied as modifier 24 on the current avatar. The
    revival entry (`ENTER_GOTO`, reason 32) keeps the avatar, as official's same-scene entry does,
    but the 7.2 client re-inits it: a `ClientAbilityChangeNotify` with `is_init_hash` carries only
    the modifiers whose parent ability is on that avatar, while the client drops every modifier
    stored on it, other parents' included (team abilities, other avatars' passives, the climate's
    warmth), and re-adds those still applying later in `AbilityInvocationsNotify` under new ids
    (the team's within about 100 ms, the warmth about 1.5 s on), never removing the old ones. The
    server kept 24 and its resist, so the player's rise ratio stayed 0 (039's `update_by_area`
    holds on a zero ratio) after the player left the warmth; a relog cleared it. The climate
    itself already sits on the player, as official.
  - Fix: `on_ability_change` with `is_init_hash` on an avatar whose init is `Finished` runs
    `remove_modifier` on each `Ability`-scope modifier first, so every mixin detaches (resists,
    shields, states), matching the client's own reset. Server buff modifiers stay (the client
    resends them under the same ids). A team entity keeps its modifiers: avatar-parented ones
    (Mona's, Mavuika's, Zhongli's shield) live there and its own notify does not resend them. A
    first init (`Pending`) or a plain change keeps everything. Official 3.4 only re-reads the
    config hash there; this follows the 7.2 client. From a revival at a warm point to the
    client's re-add the warmth is briefly gone, so one climate tick may raise the meter there.
  - Tests `a_reinit_of_an_inited_avatar_drops_its_client_modifiers_but_not_server_buffs` and
    `a_warmth_the_client_dropped_at_its_revival_reinit_stops_holding_the_meter` (the warmth
    parented by a level entity), seen failing on the `todo!()` stub;
    `a_first_init_hash_or_a_plain_change_keeps_the_modifiers`, seen failing with each half of
    the guard (`is_init_hash`, `Finished`) removed;
    `a_reinit_of_an_inited_team_entity_keeps_its_modifiers`, seen failing before the avatar gate. An avatar switch and a teleport inside the area never
    touch the resist list or the meter's tick, so they get no test.
  - In-game: WLD-83 gains a check that revives at waypoint 212's warmth and then leaves it, with
    L31-3's FAIL line, fixed for rerun.
- [11-30-2026] (03:40:00) CMB-101 on `feat/ability-runtime-gaps`, build-first sprint.
  - Golden hash test: the 7.2 Cryo traveler's `AbilityControlBlock` embryos (15, every override
    hash 1178079449, `"Default"`'s) are kept as a fixture; each embryo's name hash is the hash
    of the config named for it (`the_cryo_traveler_embryo_hashes_match_the_config_hashes`, seen
    failing on a perturbed hash first). `AbilityHash::of` needed no change.
  - Local id bring-up: the gate traces' `AbilityInvocationFailNotify` "no invoke site" reasons
    all fell on `Gadget_Mavuika_BattleWeapon` (local ids 2097188 and 4194340, before CMB-166's
    renumbering landed); the other fail reasons name a missing instance or modifier, not the
    numbering. Every local id a trace disagreed on is pinned by a real-pack site test (CMB-166's
    list).
  - The 7.2 types the 3.4 table lacks keep numbering in key order with CMB-166's rules, a
    documented guess built on; the recovery task above stays open, and its in-game check under
    CMB-101 carries the client recovery blocker.
- [11-30-2026] (03:55:00) CMB-98 and CMB-99 ticked as built on `feat/ability-runtime-gaps`, no
  code change: `AbilityGroupTable` already loads every file under `BinOutput/AbilityGroup`, so the
  next pack's server group file (`AbilityGroup_Other_Server.json`) resolves 42 more gallery names
  and the Cryo traveler groups through `attach_ability_groups` and `depot_abilities` alike. The
  names still undefined (364 gallery ones, the Pyro and Hydro traveler groups) keep the neutral
  fallback: skipped with one warning per world, or no depot group abilities. Data lines in
  `079#gallery-and-activity-ability-groups` and `079#traveler-pyro-hydro-and-cryo-ability-groups`;
  in-game checks under CMB-98 and CMB-99, blocked on that data.
- [12-01-2026] CMB-167 on `feat/world-ability-avatar-filter-groups` (build-first sprint): the
  avatar filter of official `PlayerAbilityGroupComp` (`attach_avatar_ability_groups`,
  `detach_avatar_ability_groups`), as the ability groups section says, for 062's activity
  ability groups (FEA-369). Each test failed on `todo!()` first. No in-game check of its own:
  FEA-369's covers it, not run.
- [12-01-2026] (17:41:16) CMB-90 on `fix/world-dungeon-level-entity-configs` (build-first
  sprint): the scene, team and avatar lists read every level config the scene holds (world-scene
  `LevelConfigs`: the scene row's, then the ones 050 adds, official `findConfigLevelEntityPtrVec`),
  and a dungeon scene takes its row's `abilities` too: the dungeon list official puts before them
  is empty in 3.4 and absent in 7.2 (the 11-20 finding), so nothing shifts. A scene whose configs
  change after spawn rebuilds its embryos (world-scene's `InfoHooks::level_configs_changed`).
  Tests seen failing first; the domain check is unticked. Known limit: the hook rebuilds only the
  scene entity. Team entities and avatars already in the scene keep their lists, since their
  client would need the change sent; every caller adds before anyone arrives, as official's
  `tryAddLevelConfigBeforeNotify` does.
- [12-03-2026] (06:45:00) CMB-177 on `feat/feature-social-chat-ban`: official
  `markAbilityGroupSource` is built as `with_group_source` and `ability_source_group` (group.rs):
  a marked attach ties its groups' abilities to the source group per target, a detach unties them.
  Gallery start and selectable attaches mark the row's control group (world-play), a challenge's
  team groups mark its group (world-group), and `AbilityGroupSourceGroup` lua calls and trigger
  events run in the tied group (`AbilityLuaCall.source_group`). `targetTalents` and the guid
  filter stay unbuilt with no caller here; the feature tag filter's only caller is player-watcher's
  own grant. Tests seen failing on `todo!()` stubs first:
  `a_marked_attach_ties_its_abilities_to_the_source_group_per_target`,
  `the_mark_ends_with_its_calls_and_a_detach_unties_the_abilities`,
  `an_avatar_filter_group_ties_its_abilities_too`,
  `the_galleries_groups_take_its_control_group_as_their_abilities_source`,
  `a_challenges_team_groups_take_its_group_as_their_abilities_source`,
  `an_ability_group_source_group_call_loads_and_runs_the_marked_group`. In-game check under
  CMB-177, not run.
- [12-03-2026] (09:30:00) CMB-177 review fixes on `feat/feature-social-chat-ban`: a mark made
  while one is live keeps the live one, as official's "duplicate mark" refusal; the coin collect
  skill groups and the effigy V2 host group now mark the gallery's control group, as official.
  Tests: `a_mark_inside_a_live_mark_keeps_the_outer_source`, seen failing before the fix,
  `the_skill_groups_take_the_galleries_control_group_as_their_abilities_source`, and
  `an_ability_group_source_trigger_event_notifies_the_group_its_ability_is_tied_to` for the
  trigger event path, which was built already. The effigy V2 mark is one call in the seam, wiring
  with no test of its own.
- [12-03-2026] (17:59:00) On `feat/resources-client-runtime-recovery-12-03`, the 7.2 field
  order task, client recovery (nothing for 079): not recovered in this run. What the widget
  recovery (072, same date) shows applies here: the pack's `$type` names are not 7.2 class names,
  but each loaded config object's runtime class ties a `$type` to one class, and that class's
  binary reader gives its field order. A runtime read of a loaded ability's mixins is the next
  step; every type the table lacks stays unrecovered until then.
- [12-06-2026] On `docs/client-recovery-12-06-1`, the 7.2 field order task (CMB-101), client
  recovery by static read of the 7.2 client and its dump (nothing for 079).
  - The pack's obfuscated config keys are the 7.2 config classes' own field names: 7.2 hashes a
    member name per version, so one name gives one key in every class (the same key holds
    `successActions` in the predicated actions and in `ModifyDamageCountMixin`). A `$type` names
    the one class whose fields hold all of its obfuscated keys. A plain key the pack tool named is
    placed where it is the class's only unplaced action member, and that placement then holds in
    every class (`actions`, `actionQueue`, `onEnter` and 16 more were placed so).
  - Each config class has a generated member visitor (dump slot 17, `Action<object>`) that hands
    every reference member to its callback, its parents' first. Its order is the original
    declaration order, not the field offset order: `ButtonHoldChargeMixin`'s class visits its
    dynamic float first, then the seven charge lists, then the charge state list, as official 3.4
    declares them, while its field offsets interleave them. Arlecchino's `HPDebtsMixin` visits five
    lists, `GJDEPALJKHI` (in no pack config), `IIHEAEEODAI`, `LFFPKMPAFGA`, `PCHKKPAMFJL`,
    `JIJNCMIHHEB`, so `PCHKKPAMFJL` is config 3, as the client's invokes say.
  - Recovered, 100 types (`RECOVERED_NESTING`): 89 mixins and 8 actions the 3.4 tables lack, each
    with every action member in visitor order up to the last one a pack config holds, members no
    config holds included; and three reworked 3.4 classes: `ListenWindZoneMixin` holds one list
    (`HPCKEGNBAOA`, so config 0, where 3.4's `onWindZone` gave it 1), `VelocityDetectMixin`
    `CFFBCBJINHF` then `onNegedge`, and `AttachToWidgetStateMixin` `DHKHIFJGOCA` then `onActive`,
    as the 7.2-only `WidgetUseableMixin` (both candidate classes visit them so). 42 of the
    7.2-only types move at least one list, among them `PredicatedBySelectTarget` (`successActions`,
    `failActions`, then `KHNBKLMBLPM`, where key order put `KHNBKLMBLPM` first) and
    `DoActionByMultiAimMixin` (`CKOINIKAIFD`'s lists after three lists and a list of lists no
    config holds). Unchanged by the read: `AttachModifierToGlobalValueMixin`,
    `GrapplingHookMoveMixin`, `InputActionHoldChargeMixin` and `ModifyDamageCountMixin` already
    number their extra keys after their 3.4 members.
  - Not recovered, still in key order: 20 mixins and 2 actions with no unique class (every pack key
    plain, or the obfuscated keys shared by classes that visit them in different orders):
    `AttachToWeaponOverrideMixin`, `AvatarFollowRouteStateChangeMixin`,
    `AvatarStruggleInteractionMixin`, `CheckVehicleVelocityChangeMixin`, `DHFEOAKMPOO`,
    `DoActionByCreateShieldMixin`, `DoActionByNyxInstantMixin`,
    `DoActionBySelfArkheReactionMixin`, `DoActionByShieldChangeMixin`,
    `DoActionBySkillEventMixin`, `DoActionOnEquipOwnerAndEquipsReadyMixin`,
    `DoActionOnVehicleInteractPostMixin`, `EnergyCrystalTargetMixin`, `GHFKNABJGLL`,
    `KIJJBJEKELN`, `LIFBJIECEDK`, `MoonShockDamageDelayMixin`, `OnAttackReceivedMixin`,
    `SkillDepotIdChangedMixin`, `TpsAimButtonTriggerMixin`; `DoActionsByAbilityStartTriggerEvent`,
    `MultiTargetGlobalValueCount`. `ModifyBeHitNewElementReactionDamageCountMixin` (only plain
    keys) keeps `ModifyDamageCountMixin`'s order through `MIXIN_SIBLINGS`. `AvatarStrafeMixin`, a
    reworked 3.4 class whose new key is plain, visits two lists (`JMBDDIGGKAJ`, `DECGKJJDPOF`)
    and nothing ties either to `onEnterStrafeStates` or `onExitStrafeStates`: `onExitStrafeStates`
    keeps its 3.4 config 0 and `onEnterStrafeStates` takes 1, an even-odds guess.
  - Review fixes, same day: 16 more types in `RECOVERED_NESTING`, 116 in all.
    - `ModifyNewElementReactionDamageCountMixin`: all three candidate classes visit
      `successActions`, `KFNJNNEOFCB`, then `NEHFOLEBPGM` (config 2, where key order gave it 0).
    - `DoActionBySelectTargetsInShape` and its `V2`: their other obfuscated keys narrow them to two
      classes, both visiting `NKNBACPDMCN` before `KHNBKLMBLPM`.
    - `KHDEMEKNJOE`, `MoleMole.Config.Predicated` and `OIDAEPDOMEP` hold `targetPredicates`; every
      action class with that field and both lists visits `successActions` first (only
      `TryTriggerTrampolineJump`'s class, which lacks it, visits `failActions` first).
    - `MoonCrystallizeWaterResonanceMixin` gains `KMFNOPFEKEE` and `FMFEJAJPIEJ`, typed as one
      action class (`DKLODEPOLDC[]`), so their actions carry no `$type`; config 3's three bullets
      now take ids (the real-pack site count goes from 383 715 to 383 718).
    - Six types whose key order already matched the visitor are now listed, so they number final:
      `BlockVehicleSwimMixin`, `EntityAreaMixin` (`onEnter`), `SpecialEnergyMonitorMixin`,
      `MoonCrystallizeWaterResonanceBulletMixin`, `TimeTrackEventReceiverMixin` (`actionQueue`,
      the only candidate with a list) and `DoActionByTargetElementType`.
    - The four reworked 3.4 classes pin their obfuscated lists at the visitor positions. Their
      plain keys keep their 3.4 config ids where that slot is free, a guess a gate trace settles:
      `OnAvatarUseSkillMixin` (`KCJFDINOJLA` 3, `DKCLDLLGDMK` 4), `ElectricCoreMoveMixin`
      (`FJOBAHLOFGI` 0, `KLJAPKGLLNK` 1, `onStartSuccess` 2), `DoActionByEnergyChangeMixin`
      (`FAFLEGNHBPD` 2, `onGainEnergyByBall` 0, `onGainEnergyMax` 3) and `TumbleweedMoveMixin`
      (`OLGLINPGCAD` 1; `onStartMove`'s 3.4 slot is taken, so it goes to 2, after
      `onDirectionChanged`).
    - Tests seen failing first: `a_new_element_reaction_damage_count_numbers_success_actions_first`,
      `a_shape_select_action_numbers_its_target_list_before_the_other`,
      `a_7_2_predicated_action_numbers_success_before_fail`,
      `a_list_typed_as_one_action_class_counts_its_untyped_actions`,
      `a_reworked_3_4_mixin_puts_its_obfuscated_lists_at_the_visitor_positions`.
  - Tests seen failing on the key order first:
    `a_recovered_7_2_mixin_counts_the_members_no_config_holds`,
    `a_recovered_7_2_action_numbers_its_lists_in_the_client_order`,
    `a_recovered_order_replaces_a_3_4_class_the_7_2_client_reworked`; the two extra-lists tests
    (`a_7_2_list_absent_from_a_config_keeps_the_id_another_config_gives_it` and
    `a_config_read_before_another_shows_a_7_2_list_takes_that_lists_id`) now use an unrecovered
    type, as `HPDebtsMixin` takes the client's order. In-game: CMB-101's check, reworded.
- [12-23-2026] (18:05:34) `fix/ability-hash-login`: `PlayerLoginRsp.is_use_ability_hash` is now on. Nothing ever
  set it, so the client dropped every `AbilityString` sent as a hash: `sgv_dynamic_value_map`,
  `dynamic_value_map` and the names in `applied_abilities`. Seen on 7.3 as a phlogiston bar that
  stays empty. Static analysis of the 7.3 client: the login handler copies the bool into a static;
  with it on, the reader takes strings and hashes, one builder sends a hash and the other a hash
  or, for some names, a string, so both forms arrive. The handler reads neither
  `ability_hash_code` nor the two hash maps official 3.4 sends beside the switch, so they stay
  unset. What had read a key's name only:
  - the refusal of client writes to `SGV_` keys, which now looks a nameless key up in
    `AbilityTables::server_value_keys`, the hashes of every `SGV_` name in the ability, gadget and
    monster configs;
  - the co-op joiner's override maps and team abilities, which left out a key without a name.
- [12-23-2026] (18:58:00) On `fix/world-exploration`, CMB-95: an entity's init finish is cut at 200
  invokes, combined or not, whatever its `securityLevel`. Official 3.4 cuts an entity that is no
  boss at 50, but gadgets of Nod-Krai send up to 57 to a 7.3 server, and the ones past the cut were
  lost. The cut stays to bound one notify. A co-op client still gets the whole notify, as before.
- [12-26-2026] (20:45:00) On `feat/server-0114`, CMB-185: argument 27 is kept. The 7.3 client reports what
  a `CopyGlobalValueList` or `SetGlobalValueListV2` wrote as one `AbilityMetaBatchGlobalFloatValue`,
  its zeros too; the server knew no payload for it and only relayed it. The object still counted as
  `Finished`, so the next `SceneEntityAppearNotify` said `is_inited` with a `dynamic_value_map` short
  of those values, and the client runs no `onAdded` for an inited object. A magnetic ruin seen twice
  offered no push. A single copy or set that changes nothing is never sent, so the map holds all the
  client has. Not chosen: running the lists on the server too (their predicates and later changes
  are the client's), and `is_inited` false once nobody views the object (its `onAdded` would run
  again over a moved platform or a carried object, and official keeps the state). `GlobalValues`
  still takes no `SGV_` key from a batch.
- [12-27-2026] (06:15:00) On `feat/server-0116`, CMB-186 and CMB-185: argument 155 is kept.
  `PartMoveMixin` reports the part's place and rotation as it starts, then only a time and a state (0
  waits, 1 moves, 2 has arrived). The 7.3 client recovers a part from nine numbers: the time's two
  halves, the state, and place and rotation times 1000. Arguments 24 and 28 stay relayed only. A
  batch of values is dropped past 64 entries; the longest list of the configs has 23.
