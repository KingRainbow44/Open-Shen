# Human - World Ability Actions

"Official model"

"World first"

"Own resource pack repo"

"World / player / features"

"M3 combat scope"

"Note that a more up-to-date Starlight is at `https://github.com/kitkat-multiverse/Starlight`. I
cannot guarentee the same level of quality or design, but it's worth having a more up-to-date
implementation."

---

# Agent - World Ability Actions

## Scope

Builds the config-execution half of `crates/open-shen-world-ability`: the polymorphic config
types (actions, mixins, predicates, talent mixins, dynamic floats) in `open-shen-resources`, the
three executor families as tables of functions keyed by config kind, the signature each family
uses, how crates above world-ability register executors for kinds they own, the list of kinds the
server executes (taken from the official 3.4 registration, plus the HP debt kinds and two value
actions from Starlight (kitkat-multiverse)), their implementation stages by usage and roadmap
milestone, and how every unimplemented kind degrades.

Left to other plans: instances, modifiers, values, local ids and the invoke stream that calls into
these tables (044); HP, energy, stamina, buffs, kills and share cooldowns that the stage 1
executors call (042, 043); gadget creation, drops and monster equip parts (048, 049); running
Lua (046, 053; the Lua intents are defined here); weather state (039); climate meters (039's
`ClimateMeter`, which the climate actions and the resist mixin below move and resist); regional
play and logic state (activities, stub-only, blocked).

## Depends on

- 044_WORLD_ABILITY_RUNTIME: `ConfigAbility`, `ConfigModifier`, `InvokeSite`, `LocalId`,
  `Abilities`, `Modifiers`, `ModifierScope`, `InstancedAbilityId`, `InstancedModifierId`,
  `OverrideMap`, `GlobalValues`, `ServerGlobalValues`, `EvalScope`, `eval`, `AbilityError`,
  `dispatch_entry` (the caller), `TalentParams`, `AbilityStates`, `AbilityState`; `AbilityKey`
  from `open-shen-resources` `binout/ability.rs` (044 puts it there, re-exported by
  world-ability); 020's `GrantedTalents` for talent mixins.
- 042 and 043: `change_hp`, `HpChange`, `HpReason`, `heal`, `HealAmount`, `revive`, `ReviveHp`,
  `add_energy`, `EnergyGain`, `spend_energy`, `change_stamina`, `kill`, `DieReason`,
  `add_server_buff`, `del_server_buff`, `BuffId`, `try_start_share_cd`, `ShareCdId`,
  `change_hp_debts`, `set_hp_debt_limit`, `clear_hp_debt_limit`, `heal_paying_debts`, `FightProps`,
  `ElementAura`, `HpGuards`, `Life`, `InCombat` (042's component, written here),
  `ShieldAbsorbed` (043's event, emitted here).
- 039_WORLD_SCENE_CORE: `WeatherAreaId`, `EntityKind` (for `ByEntityTypes`);
  `set_ability_climate` and `weather_area_by_position` for `ChangeEnviroWeather`;
  `change_climate_meter`, `reset_climate_meter` and the `ClimateResistHook` this crate fills.
- 007_PROTOBUF_COMPILER: the typed `ability_invoke_entry::AbilityData` enum.
- 020_ECS_CORE: prelude, `Registrar::init_world`, `request` (intents), `emit`, `WorldRng`,
  `Timers`, `GameData`.
- 017_RESOURCES_TABLES: `binout/ability.rs` (this plan adds `binout/ability/action.rs`,
  `mixin.rs`, `predicate.rs`, `talent.rs`, `dynamic.rs`), `MaterialRow.item_use`,
  `AvatarSkillRow { cost_elem_val, cost_stamina, cd_time }`.
- Executors registered by other crates (assumed names, owned by those plans):
  048 `world_gadget::ability::{create_gadget, summon, kill_server_gadget, change_gadget_state,
  create_moving_platform, drop_subfield}` and the intent `SpawnTrifles`; 049
  `world_gadget::monster::equip_parts`; 046 `world_group::ability::server_lua_trigger_event`.
  World-scene is below world-ability and registers nothing.
- Intents defined here and executed by 053: `AbilityLuaCall` (`exec/lua.rs`). `ExecuteGadgetLua`
  is an action executor 053 registers, not an intent: official runs it synchronously.
- 003_TYPES: `AbilityHash`, `ElementType`, `EntityCategory`, `GroupId`, `AvatarId`; assumed
  `ItemId`, `FightProp::from_excel_name` (never fails; an unmatched name is `FightProp::Unknown`,
  which an executor treats as a config error and skips with a throttled `warn!`).

## Design

### Module layout

Built (the stage 1 first slice):

```
crates/open-shen-resources/src/binout/ability/
  action.rs      ActionKind, MixinKind, ConfigAction, ConfigMixin, ActionParams, MixinParams,
                 ConfigTypeName (actions and mixins share one file)
  dynamic.rs     DynamicFloat, Token, Op
  site.rs        Site, Sites, the numbering of every action and mixin by local id
  non_action.rs  NON_ACTION_TYPES: obfuscated predicate and config kinds site.rs skips
crates/open-shen-world-ability/src/exec/
  mod.rs         Executors, ExecError, ExecCtx, UnimplementedStats, run_site, eval
  actions/hp.rs, actions/skill.rs, actions/stamina.rs, actions/values.rs, actions/log.rs,
  actions/debt.rs (HpDebtHooks)
  mixins/stamina.rs
```

Planned then, since built in another shape: resources has `binout/ability/predicate.rs` (its
planned `talent.rs` is superseded, see Tasks); `exec/` has `lua.rs` and `predicates.rs` (predicate
targets resolve there, talents in `grant.rs`), and the S1 actions and mixins live by area in
`exec/actions/` and `exec/mixins/` (the crate's `INDEX.md` lists each file).

### Config types (`open-shen-resources`)

Every polymorphic config object has a `$type`. The loader reads each one into its typed struct,
or keeps it raw when its kind has none, so an unimplemented kind keeps its nested action lists
(044's local id numbering needs them) and fails nothing:

```rust
/// Interned `$type` string, kept for logs and for kinds the enum does not name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConfigTypeName(pub Arc<str>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum ActionKind {
    // one variant per server-executed kind (the 54 below), then:
    Other,
}
impl ActionKind {
    pub const COUNT: usize;
    pub fn from_type(name: &str) -> ActionKind;   // unknown names: Other
}

pub struct ConfigAction {
    pub kind: ActionKind,
    pub type_name: ConfigTypeName,
    pub target: ActionTarget,
    pub predicates: Vec<ConfigPredicate>,
    pub sub: Vec<Vec<ConfigAction>>,    // nested lists in 044's numbering order
    pub params: ActionParams,           // typed fields for typed kinds, else the raw object
}

pub enum ActionParams { Raw(Box<RawValue>), HealHp(HealHpParams), LoseHp(LoseHpParams),
    KillSelf(KillSelfParams), GenerateElemBall(ElemBallParams), AvatarSkillStart(SkillStartParams),
    /* one per typed kind */ }

pub struct HealHpParams {
    pub amount: DynamicFloat,
    pub by_target_max_hp: DynamicFloat,
    pub by_caster_max_hp: DynamicFloat,
    pub by_caster_attack: DynamicFloat,
    pub ignore_ability_property: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTarget { SelfEntity, Caster, Target, Owner, OriginOwner, Applier, Team,
    CurTeamAvatars, CurLocalAvatar, AllPlayerAvatars, SelfAttackTarget, Other(u16) }

pub struct ConfigMixin { pub kind: MixinKind, pub type_name: ConfigTypeName,
    pub sub: Vec<Vec<ConfigAction>>, pub params: MixinParams }
pub struct ConfigPredicate { pub kind: PredicateKind, pub type_name: ConfigTypeName,
    pub target: ActionTarget, pub params: PredicateParams }
pub struct ConfigTalentMixin { pub kind: TalentKind, pub type_name: ConfigTypeName,
    pub params: TalentParamsConfig }
```

`MixinKind`, `PredicateKind` and `TalentKind` follow the `ActionKind` pattern. Parsing is typed
from the start: every kind the server executes, and every kind that nests action lists (044's
numbering table), has its own `Deserialize` struct, dispatched on `$type` (serde's internally
tagged form, which accepts `$type` anywhere in the object). A kind with no struct, relay-only or
unknown, keeps its object raw (`Box<serde_json::value::RawValue>`) in `ActionParams::Raw` (and
the mixin, predicate and talent equivalents); its nested action lists are still found for 044's
numbering, by the recovered field order or file order. All 1,420 files load at start-up; task 2
records the load time.

```rust
pub enum DynamicFloat { Const(f32), Key(AbilityKey, Arc<str>), Expr(Box<[Token]>) }
pub enum Token { Num(f32), Key(AbilityKey, Arc<str>), Op(Op) }
pub enum Op { Add, Sub, Mul, Div }
```

JSON forms: a number, a string key, or an array evaluated in postfix order
(`[0.2, "HealAmount", "MUL"]`). `exec::eval` runs the stack; a malformed expression (stack
underflow, leftover values) evaluates to 0 with a throttled `debug!`. Talent strings `"%N"` are
`paramList[N - 1]` of the granting row, resolved when the talent runs, never by `eval`.

### Executor tables (`exec/mod.rs`)

Built: one table per family the invoke stream reaches, plain function pointers indexed by kind.

```rust
pub type ActionFn = fn(&mut World, &ExecCtx, &ConfigAction) -> Result<(), ExecError>;
/// A mixin invoke (`local_id` names the mixin); the only mixin hook so far.
pub type MixinFn = fn(&mut World, &ExecCtx, &ConfigMixin) -> Result<(), ExecError>;

#[derive(Resource)]
pub struct Executors {
    actions: [Option<ActionFn>; ActionKind::COUNT],
    mixins: [Option<MixinFn>; MixinKind::COUNT],
}

impl Executors {
    pub fn action(&mut self, kind: ActionKind, f: ActionFn) -> Result<(), ExecError>;
    pub fn mixin(&mut self, kind: MixinKind, f: MixinFn) -> Result<(), ExecError>;
}

/// `Display` is the `reason` of `AbilityInvocationFailNotify`.
#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    Duplicate(&'static str),
    NoTarget(u32),
    NoSite(AbilityHash, i32),
    /// A server kind whose params did not parse.
    Invalid(ConfigTypeName),
    Ability(#[from] AbilityError),
}
```

Planned with server triggers: `PredicateFn`, `TalentFn` and the mixin hooks `on_added`,
`on_removed`, `on_owner_killed` and `on_tick`, beside `MixinFn` as `on_invoke`. The S4 damage
hooks (`onHittingOther`, `onBeHittingOther`, `onBeingHit`) are no `MixinHooks` field: they run
through world-combat's `DamageHooks.mixins`, filled by `exec/damage.rs`.

A table instead of one `match` because the executors for gadget, monster and group kinds live in
crates above world-ability, which world-ability cannot call (001 section 2). They
are not traits: each family has one shape and every implementation is a function (agent).

Registration: world-ability's `init_world` inserts `Executors` with its own stage executors.
Every plugin above it that owns kinds registers them in its own `init_world`, which 020 runs after
its dependencies:

```rust
// in world-gadget's init_world
let mut exec = world.resource_mut::<Executors>();
exec.action(ActionKind::CreateGadget, ability::create_gadget)
    .expect("one executor per ability action kind");
```

The registration set is static code, so a duplicate is a programming error and `expect` names
that invariant. A compose-your-own server that leaves world-gadget out simply has no executor for
those kinds; they degrade as below.

### Contexts (`exec/mod.rs`)

Built: one context for actions and mixins run from an invoke.

```rust
pub struct ExecCtx<'a> {
    pub entity: Entity,                 // the invoke's entity, official `creature_`
    pub caster: Entity,                 // holder of the instance, official `getCaster`
    pub target: Entity,                 // head.target_id, else entity
    pub ability: InstancedAbilityId,
    pub modifier: Option<ModifierKey>,
    pub payload: &'a AbilityData,
}
```

Planned with server triggers: `Trigger`, a `PredicateCtx` and a `TalentCtx` (`open_config` and
`params` from one 020 `GrantedTalent`); server hooks will build an `ExecCtx` without a payload.

### Lua intents and results (`exec/lua.rs`)

An intent lives in the lowest crate that pushes it (032), so world-ability defines the ability Lua
call; 053 executes it. There is no result event: official only logs a non-zero Lua return.
`ExecuteGadgetLua` is no intent: 053 registers its action executor and runs the gadget
controller at once, as official `executeGadgetLuaHandler` does.

The intent runs at the next settle, after every entry of the notify, so a `KillSelf` later in
the same action list may already have despawned `src`. Everything official
`getLuaCallScriptAndCtxVec` reads from the creatures is therefore resolved when the action runs,
and the intent holds no entity handle but the scene's.

```rust
pub struct AbilityLuaCall {
    pub call_type: LuaCallType,
    pub scene: Entity,                  // the invoking entity's scene
    pub src: Option<LuaCallSrc>,        // None: gone, or no owner under an Owner call type
    pub source_id: EntityId,            // context.source_entity_id, the invoking entity
    pub target_id: Option<EntityId>,    // context.target_entity_id, 0 when None
    pub ability: Option<AbilityHash>,   // AbilityGroupSourceGroup's lookup key
    pub function: String,
    pub params: [f32; 3],               // all three evaluated under a non-zero param_num
    pub param_num: u32,
    pub call_param_list: Vec<u32>,      // SpecificGroup's groups
    pub uid: Option<Uid>,               // the invoke's sender, official context.uid
}
pub struct LuaCallSrc {
    pub entity_id: EntityId,
    pub config: Option<ConfigRef>,      // Entity::getGroup and the config id, group members
    pub gadget_id: Option<GadgetId>,    // Gadget::getScript's controller key, gadgets only
    pub owner_uid: Option<Uid>,         // getAncestryOwnerPlayer, CurGalleryControlGroup's uid
}
/// Filled at init by the crates above world-ability; unset, `config` or `gadget_id` stays None.
#[derive(Resource, Default)]
pub struct LuaCallHooks {
    pub group_member: Option<fn(&World, Entity) -> Option<ConfigRef>>,   // world-group
    pub gadget_id: Option<fn(&World, Entity) -> Option<GadgetId>>,       // world-gadget
}
```

`src` is the target under `isTarget`, else the invoking entity; under `OwnerGadget` and
`OwnerFromGroup` it is that entity's owner (official `Creature::getOwner`), here gadgets only,
through world-combat's `KillHooks::gadget_owner`. `owner_uid` is world-combat's
`original_player`. `uid` comes from `ExecCtx::sender`, which `run_site` and `run_lose_hp` fill
with the invoke's sender and server hooks leave `None`, as official's null `from_player_ptr`.

`config` and `gadget_id` come through `LuaCallHooks`, since world-group and world-gadget depend on
world-ability and it cannot read their components: world-group's init installs `group_member`
(its `FromGroup`), world-gadget's installs `gadget_id` (its `Gadget`). `ConfigRef` is only the
type here; no entity carries world-scene's `ConfigRef` component. Reading both when the action
runs matters for the `Gadget` call type most: in the 7.2 pack, 41 of the 96 `Gadget`-type
`ServerLuaCall` sites have a `KillSelf` later in the same action list, all sampled ones on group
scene objects (`SceneObj_RogueDungeon_WoodenBox` and `Byobu`, `LevelEntityBroken_*`). A gadget
with no HP or one already dead leaves at once through `remove_member` or `despawn_entities`, so
053 finds no live `Gadget` when the intent settles and builds the controller and the context
gadget from the `gadget_id` and `config` read at the action instead (see 053).

### World-ability components used by predicates and actions

```rust
/// Config feature tags; inserted by 044's `init_creature_abilities` from `ConfigEntity`.
#[derive(Component, Clone, Debug, Default)]
pub struct FeatureTags(pub BTreeSet<AbilityHash>);
/// Entity tags set by `ChangeTag`; strings, as `EntityTagChangeNotify` and `tag_list` carry them.
#[derive(Component, Clone, Debug, Default)]
pub struct EntityTags(pub BTreeSet<String>);
```

`run_action(world, ctx, action)`:

1. `Trigger::Invoke`: the executor runs on `ctx.target` without evaluating the action's
   predicates or target selection, as the official server does: `commonInvokeEntryDispatch` calls
   the site's `doAction`, which calls the `AbilityComp::*Handler` directly, and
   `evaluatePredicates` is called only from server-side mixin hooks
   (`AbilityModifyDamageMixin::checkConditionAndPredicates`,
   `AbilityServerFinishWatcherMixin::onKill`). The authority client evaluated them before it sent
   the invoke.
2. `Trigger::ServerHook` (server mixins, kills, ticks): evaluate `predicates` with
   `run_predicates`; resolve `target` with `resolve_targets`; `otherTargets` selection is not
   implemented and logs once, leaving the primary target.
3. Look up the executor; none: degrade (below). `Err`: 044 sends
   `AbilityInvocationFailNotify` with the error's `Display` for invokes, `debug!` for hooks.
4. Server hooks run nested lists (`sub`) only for kinds whose executor asks for it (`Predicated`
   is not server-executed, so server hooks never walk client-only structure).

### Degradation

- An unknown `$type` loads as `Other` with its `ConfigTypeName`; nested lists are kept; no load error
  (017 rule).
- A kind with no executor (unimplemented, or its crate not compiled in): `Unimplemented::note`
  logs `debug!("ability {kind} not implemented on the server, relayed only")` the first time per
  world and counts every hit in the world-ability resource
  `UnimplementedStats(BTreeMap<ConfigTypeName, u64>)`, which 030 may read through `WorldHandle::run`.
  Nothing is sent to the client; the invoke was
  already forwarded by 044, so peers behave as with any relayed invoke. No
  `AbilityInvocationFailNotify` goes out, since the official server would have succeeded and a
  fail notify for it is a client reaction nobody has observed.
- A predicate with no executor evaluates to `false` and logs once (fail closed for server hooks;
  invokes never reach it).
- A mixin with no hooks does nothing; its invokes are forwarded.
- A talent mixin with no executor logs once; the ability it would have changed keeps its config
  values.

### Server-executed kinds

From the official `AbilityConfigImplMgr::init` registration (hk4e-sources
`gameserver/src/ability/config_impl/ability_config_impl_mgr.cpp`): 54 actions, 32 mixins, 21
predicates, 8 talent mixins. Ability counts are from 7.2 `BinOutput/Ability`. Stage, milestone and
the crate that registers the executor:

- **S1, M3 combat**: world-ability itself, needs only 042 and 043. HP debts are in S1: M3 scope
  and server-executed by human decision, though the 3.4 registration predates them, so their rows
  follow Starlight (kitkat-multiverse) on 7.0 and the debt in-game check.
- **S2, M3 drops and M2 content**: world-gadget, world-group, script, world-scene.
- **S3, later milestones**: climate, regional play, activities (M7 and M8+).
- **S4, M3 combat, behind `[game.combat] recompute_damage`** (off by default): damage recompute
  (043's `recompute.rs`), skill cooldown tracking and resistances, built with combat. With the
  switch off, these executors are registered but return at once, so the kinds behave as relayed;
  with it on, they run as the official server's do.

Actions:

| Kind | Abilities | Stage | Owner | Server behaviour |
|---|---|---|---|---|
| `AvatarSkillStart` | 647 | S1 | ability | energy skill: `spend_energy` of its cost times the site's energy ratio; stamina cost `costStamina * costStaminaRatio` through 043's `change_avatar_stamina` with `force_zero_die` false; the skill cooldown ("Skill cooldowns") |
| `HealHP` | 432 | S1 | ability | sum of `amount`, ratios of target max HP, caster max HP and attack; times `1 + HEAL_ADD + HEALED_ADD` unless `ignoreAbilityProperty`, times `healRatio`; nothing for a dead target or under the target's `lock_heal` (official `healHPHandler`); on an avatar, a matching `SwitchHealToHPDebtsMixin` first, else 043's `heal_paying_debts` with `muteHealEffect` through `HpDebtHooks.heal_paying` (043's packet order; 043's call takes no heal tag); other creatures `heal` and `EvtBeingHealedNotify` to viewers |
| `AddHPDebts`, `ReduceHPDebts` | 22, 1 | S1 | ability | 043 `change_hp_debts` on an avatar target with `+value` or `-value` and `hpDebtTag`, through `HpDebtHooks.change`; unimplemented while the hook is empty; 7.2 still obfuscates `hpDebtTag` (`MCGBHGCGDMN`), so it reads empty until 018 names it |
| `LoseHP` | 305 | S1 | ability | same amount fields, `amount` alone floored at 0 first; a `lethal: false` loss that would kill loses nothing (official sets it to 0); `change_hp` with `SubAbility` |
| `KillSelf` | 4,028 | S1 | ability | `kill(KillSelf)` on the target, after `duration` on a timer; nothing on a client gadget, which its creator destroys |
| `ReviveAvatar`, `ReviveDeadAvatar` | 9, 24 | S1 | ability | `revive` with the configured ratio or amount |
| `ReviveElemEnergy` | 275 | S1 | ability | `add_energy(Flat(value))` |
| `ReviveStamina`, `DeductStamina` | 62, 5 | S1 | ability | `ReviveStamina`: `change_stamina`; `DeductStamina`: `change_avatar_stamina` (`is_swim` as `force_zero_die`), nothing when the payload does not decode |
| `AddServerBuff`, `RemoveServerBuff` | 0, 7 | S1 | ability | 043 buffs |
| `GenerateElemBall` | 300 | S1 | ability, then 048 | count `ceil(baseEnergy * ratio / per_ball)`, `per_ball` from the material's item use param index 1 for `ITEM_USE_ADD_ELEM_ENERGY`, index 0 for `ITEM_USE_ADD_ALL_ENERGY` and `ITEM_USE_ADD_PHLOGISTON`; 21 or more balls spawn nothing, with `warn!`; valid position and rotation from the payload; `dropType BigWorldOnly` only in world scenes, `LevelControl` (or empty) skipped when the scene's level entity config disables element ball drops; intent `SpawnTrifles` for every player in the scene (Starlight (kitkat-multiverse), 7.0, for the indexes, the limit and `LevelControl`) |
| `AvatarShareCDSkillStart` | 20 | S1 | ability | the skill row's share cooldown through 043's `check_share_cd` and `update_share_cd` ("Skill cooldowns") |
| `ClearShareCD` | 2 | S1 | ability | post-3.4: 043's `clear_share_cd` for the top owner's player ("Skill cooldowns") |
| `EquipAffixStart` | 50 | S1 | ability | affix cooldown on the avatar (`AffixCooldowns`, saved by 056) |
| `AttackByEnergy` | 15 | S1 | ability | `change_hp` with `AttackByEnergy`; a target whose `HpGuards::blocks_damage()` is skipped (official `attackByEnergyHandler`) |
| `SetCrashDamage` | 1 | S1 | ability | the payload's `damage` into the server override map under `key`, its `hit_pos` into the target's global values `key_0` to `key_2`; no damage (official `setCrashDamageHandler`) |
| `SetGlobalValueToOverrideMap`, `SetOverrideMapValue`, `SetRandomOverrideMapValue`, `SetSystemValueToOverrideMap`, `CopyGlobalValue`, `SetGlobalValueByTargetDistance`, `GetTeamTotalMaxEnergyToOverridemap`, `SetTeamFightPropertyToOverrideMapKey`, `SetCrystalShieldHpToOverrideMap`, `SetOvergrowDamgeToGlobalValue`, `ResetAbilitySpecial` | 1,064, 509, 243, 860, 793, 71, 3, 2, 4, 6, 0 | S1 | ability | write global values, or the override map; `SetOverrideMapValue` writes the instance's server override map (official `setServerFloatParam`), which evals and the sync read first only under `[game.ability] use_server_override_map` (official `is_use_server_override_map`, off by default); official also seeds that map with the specials a talent or `AbilityOverrideExcelConfig` changes (`initOverrideMapByOwnerAvatar`, `refreshServerTalentOverrideMap`), which waits for talents, so until then the switch covers only `SetOverrideMapValue` keys; the random value comes from the payload (none reads 0, as official); `SetRandomOverrideMapValue` refuses a payload value outside `valueRangeMin..valueRangeMax` (official, and Starlight (kitkat-multiverse), 7.0) |
| `GetFightProperty` | 179 | S1 | ability | the `fightProp` of `fightPropSourceTarget` (`Self` or absent the invoke's own entity, `Target`, `Caster`, `CasterOriginOwner`; any other source, or one without fight props, stays relayed) into the target's `GlobalValues`, the server override map and `ServerGlobalValues` under `globalValueKey`; `ServerGlobalValueChangeNotify` to every player of the scene (Starlight (kitkat-multiverse), 7.0) |
| `SetGlobalValueV2` | 3,098 | S1 | ability | set the target's `GlobalValues` entry, clamped into `minValue..maxValue` under `useLimitRange`; `ServerUpdateGlobalValueNotify` (`UPDATE_TYPE_SET`) to every player of the scene (Starlight (kitkat-multiverse), 7.0); a `randomInRange` site is the client's roll and stays relayed |
| `DebugLog`, `ServerMonsterLog` | 1,881, 360 | S1 | ability | `trace!` with the entity |
| `ChangeTag` | 784 | S2 | ability | `EntityTags` on the target, then `EntityTagChangeNotify` to every player in its scene (none off any scene); the config's `entityTags.initTags`, which official inserts at spawn without a notify, are inserted at gadget spawn (048) and not yet at monster spawn (049); 7.2's hidden `LKDEJCOIJIA` flag, true on 55 of 1,062 sites (`PARKOUR_COIN`, `FuelDoor`, `SpiritDoor`), is unread, client recovery |
| `CreateGadget`, `CreateMovingPlatform`, `Summon`, `KillServerGadget`, `ChangeGadgetState`, `DropSubfield` | 1,847, 2, 65, 65, 1,174, 22 | S2 | gadget (048) | server gadgets and summons, gadget state, subfield drops; `CreateGadget` runs only when `byServer`, `ownerIsTarget` makes the target the owner, `campTargetType` maps Alliance 1, Enemy 2, Self 3, SelfCamp 4, All 5, AllExceptSelf 6, AllianceIncludeSelf 7 (Starlight (kitkat-multiverse), 7.0) |
| `GadgetReborn` | 12 | S2 | gadget (048) | the target group gadget leaves without a death and its script entry spawns anew after `EGLJJILAGAC` seconds, a number or the gadget's server value; the client does nothing itself |
| `KillTrueIceGadget` | 6 | S2 | gadget (048) | the target melts when it is True Ice; `FFHMALAGOJK` false gives no material back, absent it does |
| `TriggerDropEquipParts`, `TriggerThrowEquipPart`, `TriggerCreateGadgetToEquipPart` | 6, 9, 16 | S2 | monster (049) | monster equipment parts |
| `ExecuteGadgetLua` | 527 | S2 | script (053) | the controller of the ability's own gadget (`ExecCtx::entity`, not the target) `OnClientExecuteReq(param1, param2, modifier owner id)`, registered by `script-world-gadget`, run at once as official `executeGadgetLuaHandler` (agent, inferred: the decompile hides the cast source; 900 of the 7.2 pack's 963 leave `target` unset, the rest name `Applier` 31, `Target` 11, `Caster` 10, `Owner` 9, `SelfAttackTarget` 1, `OriginOwner` 1) |
| `ServerLuaCall` | 1,761 | S2 | ability | intent `AbilityLuaCall`, resolved as the Lua intents section says (053 runs it); `lua_call_type` `Gadget` (the default when `luaCallType` is absent) and `OwnerGadget` instead run `funcName(context, p1..p_param_num)` on the controller of `src` (the target when `is_target`, else the source; its owner under `OwnerGadget`) with the evaluated float params and a context holding the invoking uid and the source and target entity ids, and read the int it returns, through 053's `call_gadget` on the controller of the captured `LuaCallSrc::gadget_id`, since 41 of the 96 `Gadget`-type sites in the 7.2 pack `KillSelf` later in the same list and `script-world-gadget`'s `gadget_call(Entity)` needs the live `Gadget` (053 lists what `call_gadget` still lacks); `call_param_list` is never passed, as official `Scene::handleAbilityLuaCall` |
| `ServerLuaTriggerEvent` | 562 | S2 | group (046) | raise the configured group event; under `Gadget` and `OwnerGadget` no controller function runs: `src` resolves as for `ServerLuaCall`, must have a controller (none: logs and drops the event), and the event goes to `src`'s group, as official `Scene::handleAbilityLuaTriggerEvent` |
| `UseItem` | 2 | S3 | ability, then seam | official `useItemHandler`: only when the invoke's entity is its target and an avatar with a player, intent `UseItemFromAbility { uid, item, count }` with `itemId` and `itemNum`; the seam takes the smaller of `count` and the player's material count, nothing at 0, with `ACTION_REASON_ABILITY` (official `subItem`) |
| `RequestEscoffierFood` | 1 | S3 | ability, then seam | Escoffier's cook progress reaching 150; when it reaches the server inside an ability invoke (recovered from the 7.2 client, 068's task), emit `AbilityCookRequested { uid, avatar: AvatarId }` for the target, or its top owner when the target is no avatar (7.2 runs the action on Escoffier's `SkillObj_Escoffier_CookFood` gadget), which 032 does not route (068 Open question 4: only `AvatarEscoffierSkillCookReq` cooks); if the client sends it as its own command instead, the executor never runs |
| `CallPlayerSnezhnayaTrain` | 1 | S3 | ability, then seam | post-3.4, no official handler; the 7.2 call trigger gadget's `CallingTrain` modifier runs it on `CurLocalAvatar` (argument `ABILITY_ACTION_CALL_PLAYER_SNEZHNAYA_TRAIN` 78, body the 7.2 train state); emit `PlayerTrainCalled { uid, state }` with the body's state for the target avatar's player when that player sent the invoke, nothing for any other target, which the seam raises as the quest's `PlayerTrainCalled` and world-gadget answers by bringing the player's train ("Snezhnaya trains"; `actions/train.rs`) |
| `CaptureAnimalByAvatar` | 1 | S3 | ability, then seam | post-3.4, no official handler; Linnea's aimed shot arrow (`Bullet_Linnea_ShootArrow_Special`) runs it at the animal its shape picked (`target` `Other`), its tags in the unnamed `IICNFAPHEGO` (1001 to 1003); emit `AvatarCaptureRequested { uid, avatar: AvatarId, target, capture_tags }` when the invoke's entity is the sender's avatar or owned by it and names a target other than itself, which 072's seam settles as a net's catch (`actions/capture.rs`); the arrow's second site aims at the gadgets 73045051 and 73045146, which the seam ignores as no monster; if the 7.2 client does not send it as an ability invoke, only the GM `widget catch` reaches it |
| `ChangePhlogiston` | 212 | S3 | ability, then seam | post-3.4, no official handler; 7.2's one-shot phlogiston change (Mualani, Ifa, Chasca, the saurians): emit `PhlogistonChanged` for the invoke's player as 055's `ChangePhlogistonMixin` tick does (ACC-305), `By(-value)` under `Cost`, `By(value)` under `Add`, `To(value)` under `Set`, none for target `Vehicle` (`actions/phlogiston.rs`); the 7.2 client sends every run as an `ONLY_SERVER` entry with no argument or payload (009 12-02 r94) |
| `KillPlayEntity` | 4 | blocked | none | play team entities belong to scene plays, stub-only (051); relayed |
| `ChangeEnviroWeather` | 14 | S3 | ability | official `changeEnviroWeatherHander` on the invoke's entity: the scene's open height area `areaId`, else for an avatar with a player that player's current area (none: nothing), else the area at the entity's position; sets that area's ability climate (`climateType`, 0 back to the area's own) and `transDuration` through 039's `set_ability_climate`, which sends `SceneAreaWeatherNotify` to the players in it (`actions/climate.rs`) |
| `AddClimateMeter`, `ResetClimateMeter` | 28, 0 | S3 | ability | official `changeCurClimateMeter(climateType, delta)` and `resetCurClimateMeter` on the target's player through 039's `change_climate_meter` and `reset_climate_meter`, with `climate_meter` on; a `climateType` with no known code moves nothing (`ColdHideAndSeek` is 14, from the 7.0 client) (`actions/climate.rs`) |
| `SetRegionalPlayVarValue`, `AddRegionalPlayVarValue` | 1, 11 | S3 | ability, then seam | official `setRegionalPlayVarValueHandler` and `addRegionalPlayVarValueHandler` on the target's player (`owner_of`, as `AddClimateMeter`): `setVarValue(varType, varValue)`, and `addVarValue(varType, addValue)`, a negative amount `subVarValue`, 0 refused (069's `set_var` and `add_var` carry the range, lock and notify); reached through `RegionalPlayVarHooks`, which the seam fills when feature-exploration runs (absent: relayed only); 7.2's `DirtyWaterErosion` and `MoonFatigueValue` reach 069 too, which refuses them (`NoPlay`) while their play is not held; an unknown `varType` changes nothing (`actions/regional_play.rs`) |
| `SetLogicStateValue`, `AddLogicStateValue` | 0, 0 | blocked | none | logic state belongs to activities, stub-only; relayed |
| `ModifyAvatarSkillCD` | 102 | S1 | ability | the queued skill cooldowns ("Skill cooldowns"); not behind `recompute_damage` |
| `AttachAbilityStateResistance` | 654 | S4 | ability | official `AttachAbilityStateResistanceImpl::doAction`: the action's `resistanceBuffDebuffs` joined with the `AbilityStateResistanceByIDExcelConfigData` row of `resistanceListID` (`None` padding dropped), with `durationRatio` (1 when absent), on the target until the modifier or ability that ran it detaches; a modifier change of a listed state takes `1 - durationRatio` of its `duration` per live resistance (official `getAbilityStateDurationRatio` in `addModifierOnIndex`) (`actions/resistance.rs`) |
| `AttachElementTypeResistance` | 15 | S4 | ability | element type resistance list; not built (its only reader, `getElementTypeDurationRatio`, scales the same duration) |

`AddServerBuff`, `ResetAbilitySpecial`, `ResetClimateMeter`, `SetLogicStateValue` and
`AddLogicStateValue` do not appear in 7.2 ability files; they are kept because gadget, monster or
level configs may still use them (task 2 counts those folders too).

Mixins (all reached through `on_invoke` unless noted):

| Kind | Abilities | Stage | Owner | Server behaviour |
|---|---|---|---|---|
| `CostStaminaMixin` | 39 | S1 | ability | `change_avatar_stamina` per invoke (`is_swim` as `force_zero_die`), nothing when the payload does not decode |
| `SwitchHealToHPDebtsMixin` | 2 | S1 | ability | hook in `HealHP` before the heal: when its predicate matches the heal tag, 043 `change_hp_debts(+heal * ratio)` and no HP is healed; its invoke payload (not in the dump) is decoded by hand, field 1 float `heal_amount`, field 2 string `heal_tag`; a switch holding a heal tag check ignores its invoke, since that layout is unverified on 7.2 |
| `LimitHpDebtsByTagMixin` | 1 | S1 | ability | `on_added`: 043 `set_hp_debt_limit(maxHpDebtRatio, hpDebtTags, modifier)`; `on_removed`: `clear_hp_debt_limit` |
| `ReviveElemEnergyMixin` | 16 | S1 | ability | periodic `add_energy` (`on_tick`) |
| `ElementShieldMixin`, `EliteShieldMixin`, `GlobalMainShieldMixin`, `GlobalSubShieldMixin`, `ShieldBarMixin` | 192, 11, 38, 33, 223 | S1 | ability | shield value mirror for late joiners (`mixin_recover_infos`); on a hit the server works out, S4's absorbs emit 043's `ShieldAbsorbed { defender, attacker, amount }` |
| `AvatarCombatMixin` | 41 | S1 | ability | combat flag on the avatar (042's `InCombat`, not read yet) |
| `AvatarSteerByCameraMixin`, `DebugMixin` | 58, 1 | S1 | ability | mirror only, `trace!` |
| `ServerCreateGadgetOnKillMixin` | 90 | S2 | gadget (048) | `on_owner_killed`: create the configured gadget |
| `ServerFinishWatcherMixin` | 58 | S2 | gadget (049) | `on_owner_killed`, official `AbilityServerFinishWatcherMixin::onKill`: a monster only, not a `Disappear` kill, its predicates with the killer as target and the kill's attack tag; then `WatcherProgressAdded { uid, watcher_id }` for each player official `getEngagedPlayerOnScene` names (the engaged players and the killer, in the scene), which 032 routes to 061's `add_raw(.., 1)` (official `tryAddWatcherProgress(id, 1)`: one step, not a finish); registered from world-gadget, which owns the engaged players; 7.2's `predicatesForeach` is not read |
| `FieldEntityCountChangeMixin`, `ScenePropSyncMixin`, `MoveStateMixin`, `WindSeedSpawnerMixin` | 79, 12, 1, 0 | S2 | gadget (048) | field entity counts, scene prop sync, move state, wind seeds |
| `VoxelRockIceExcavationMixin` | 1 | S2 | gadget (048) | the pieces an ice pickaxe broke off a rock, recovered as a bit mask in `data_list` |
| `DrawPlaySyncMixin` | 11 | S2 | gadget (048) | the shots of paint on an object, recovered in `draw_play_info` (a guest's blank board doesn't replace a painted one; only the authority's client paints, `DrawPlayBulletHitMixin` being `authorityOnly` unless its config says `false`); world-gadget serves the synced or saved board and refuses a finished state no shot allows |
| `ResistClimateMixin` | 29 | S3 | ability | official `addResistClimateMixin` and `delResistClimateMixin` (also on kill): on an avatar of a player only, a `ClimateResist` (`climateTypes`, `source`, `trend`, `ratio` evaluated once, avatar stage `type`) in the player's `ClimateResists`, 101 at most; `climate_resist_ratio`, installed as 039's `ClimateResistHook`, is official `calcTotalClimateMeterResistRatio`: 1 plus the ratios of the resists of the player's field avatars that count, never below 0; a resist naming a type with no recovered code is not listed (`mixins/climate.rs`) |
| `FireworksLauncherMixin`, `UGCTimeControlMixin`, `DeathZoneRegionalPlayMixin`, `EraseBrickActivityMixin`, `BreakoutMixin` | 1, 4, 1, 1, 1 | relay only | none | stub-only area (UGC, activities): never executed |
| `ModifySkillCDByModifierCountMixin` | 2 | S1 | ability | official `handleMixinInvokeEntry`, per client invoke, not behind `recompute_damage` (orchestrator ruling): the skill's oldest charge changed by the evaluated `cdDelta` ("Skill cooldowns") |
| `ModifyDamageMixin`, `ModifyDamageCountMixin`, `ModifyBeHitDamageMixin`, `ClampDamageReceivedMixin`, `ElementHittingOtherPredicatedMixin`, `DamageStatisticsMixin`, `EntityDefenceMixin`, `MonsterDefendMixin`, `DoActionBySelfModifierElementDurabilityRatioMixin` | 755, 25, 21, 2, 12, 7, 1, 53, 5 | S4 | ability | damage modifiers, `on_being_hit` |

Predicates, all registered by world-ability:

| Kind | Abilities | Stage | Meaning |
|---|---|---|---|
| `ByAnd`, `ByAny`, `ByNot` | 249, 1,294, 1,891 | S1 | combinators over nested predicates |
| `ByTargetIsSelf`, `ByTargetIsCaster` | 63, 27 | S1 | identity |
| `ByEntityTypes` | 3,839 | S1 | target's kind (039's `EntityKind`) in the list |
| `ByTargetGlobalValue` | 8,511 | S1 | compare a target global value (`compareType`, `value`, `maxValue`) |
| `ByTargetHPRatio` | 271 | S1 | compare HP ratio |
| `ByHasAbilityState` | 133 | S1 | 044 `AbilityStates` |
| `ByHasElement` | 256 | S1 | 043 `ElementAura` |
| `ByHasFeatureTag` | 283 | S1 | config feature tags (`FeatureTags`, this crate) |
| `ByHasShield` | 74 | S1 | a shield mixin is active |
| `ByUnlockTalentParam` | 506 | S1 | 044 `TalentParams` |
| `ByCompareWithTarget`, `ByTargetLayoutArea`, `ByTargetForwardAndSelfPosition` | 2, 5, 37 | S1 | values and geometry from 039 transforms |
| `ByAttackTags`, `ByAttackType`, `ByHitBoxType`, `ByHitElement`, `ByElementReactionType` | 1,589, 64, 34, 477, 11 | S4 | only meaningful with a hit context |

Talent mixins: `AddAbility`, `ModifyAbility` (`paramSpecial` gets `paramDelta` added or
`paramRatio` multiplied), `UnlockTalentParam`, `ModifySkillCD` in S1 by world-ability;
`UnlockControllerConditions` stays `Other` (no official server effect, 044); `ModifySkillCost` (not in 7.2 talent files) in S4; `AddTalentExtraLevel` and
`ModifySkillPoint` are read by player-core (056), not executed here.

### Special energy (7.2, post-3.4)

Mavuika's Fighting Spirit and Skirk's Serpent's Subtlety are a gauge in place of the burst's
elemental energy. Official 3.4 has none of it, so this follows the 7.2 client, the 7.2 pack and
Starlight (kitkat-multiverse).

- Fight props `MAX_SPECIAL_ENERGY` 77, `START_SPECIAL_ENERGY` 78 and `CUR_SPECIAL_ENERGY` 1007
  (Starlight and AstaPS agree; open-shen-types). The 7.2 pack writes them by name only.
- `AvatarSkillExcelConfigData`: 7.2 keeps the three columns scrambled, `DLHLHKFPKDI` (the
  `SPECIAL_ENERGY_*` type), `GCDLBAKIMND` (the gauge size: 200 Mavuika, 100 Skirk) and
  `KMGPLDMAFNC` (the burst's cost to start: 100, 50); located by value against
  AstaPS-Resource's `specialEnergyCostType`, `specialEnergyCostMax` and `specialEnergyCostStart`
  on rows 11065, 11145 and 11147, read through aliases (017's `AvatarSkillRow`). Only Mavuika
  and Skirk have one in 7.2.
- 056's `rebuild_base` puts max and start into `Base` (Starlight's `SetEnergyProperties`), so
  `AvatarInfo` and the appear info carry the gauge; 042's `FightProps::special_energy` is the
  gauge, `burst_pool` is whichever pool the burst uses (recalc clamp, save and restore).
- Who changes it: the 7.2 client runs `ReviveSpecialEnergy` itself (it is not server-executed;
  no action invoke for it reaches the server) and reports each change as
  `ABILITY_META_ADD_SPECIAL_ENERGY_VALUE` (argument 25), `forward_type` `ONLY_SERVER`, head empty,
  payload one fixed32 float at field 5: the delta (client recovery, read from the 7.2 client's own
  invokes: `+45` on Skirk's skill, `-1.4` per drain tick in Seven-Phase Flash, `-100` when it
  ends). The protocol carries it as base `ABILITY_META_ADD_SPECIAL_ENERGY_VALUE` 25 with
  `AbilityMetaAddSpecialEnergyValue { float special_energy_delta }` (7.0's name; 7.2 at 5, a
  client override in the protocol's v72 tool). `meta.rs` applies a finite delta through 042's
  `add_special_energy` (clamped into the gauge, sent back with `PROP_CHANGE_REASON_ABILITY`), so
  `GetFightProperty` on `CUR_SPECIAL_ENERGY` (Mavuika's `_ABILITY_Mavuika_BurstEnergy`, Skirk's
  `_SKIRKNEW_CUR_SPECIAL_ENERGY`, read just before each burst's `AvatarSkillStart`) reads the
  gauge the client filled.
- Spending: `AvatarSkillStart` on a skill whose `specialEnergyCostStart` is above 0 clears the
  gauge with `CHANGE_ENERGY_REASON_SKILL_START`, unless the site's scrambled `NKOFINBNOOK` (1 on
  841 sites, 0 on the two of Skirk's free `SkirkNew_ElementalBurst_Special`, which starts the
  burst through `ForceUseSkillSuccess`) evaluates to 0 (agent pick: both bursts spend all of the
  gauge in game, and AstaPS clears Mavuika's on this start). Particles, energy items and
  `ReviveElemEnergy` never reach the gauge.
- `SpecialEnergyMonitorMixin` (Mavuika's constellation 1) and `ClearSpecialEnergyOnRemoveMixin`
  (Skirk's Seven-Phase Flash handler) run on the client and stay relay only.
- Saved in 042's `cur_energy` (official `AvatarBin.cur_elem_energy` saves an element's energy;
  an avatar has one pool or the other).

### Snezhnaya cold

Snezhnaya's cold ("frigid") is not 039's climate meter: no `ClimateType`, no `ConfigClimate`
template, no climate area and no `CUR_CLIMATE_*` prop is involved. It is a pair of server global
values on the team entity, moved by client mixin invokes the server answers. Official 3.4 has
none of it. Recovered from the 7.2 pack and the maintainer-supplied 7.2 version dump, and, since
the 7.2 client carries no recovered names, from the 7.0 client (the mixin classes below are
7.0's obfuscated names; the 7.2 pack's configs have the same shape).

**Recovered**

- Abilities (`BinOutput/Ability/Temp/GadgetAbilities/ConfigAbility_Scene_V7_0_Frigid.json`), all
  `isDynamicAbility` team abilities: `SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_Basic` (the
  frigid itself), `_Lv2`, `_Lv3`, `_HighPriority_Lv1`, `_HighPriority_Lv2`,
  `_HighPriority_TPS` and `_WarmArea`; `_SnezBookAvailable` is in
  `QuestAbilities/ConfigAbility_Quest_V7_1_Vesna.json`. No client file attaches any of them
  (no ability group, level entity, scene or climate config names them; the gallery rows of scenes
  51300 and 51301 name the group `DynamicAbility_SnezhnayaFrigid_HighPriority_TPS`, which no
  7.2 `AbilityGroup` file holds). Which zone adds which is server data: `079#snezhnaya-frigid`.
- State, `ConstValueExcelConfigData`: `CONST_VALUE_SNEZHNAYA_FRIGID_GV` `SGV_SnezhnayaFrigid`,
  `CONST_VALUE_SNEZHNAYA_FRIGID_LIMIT` 100, `CONST_VALUE_SNEZHNAYA_ENERGY_GV`
  `SGV_SnezhnayaEnergy`, `CONST_VALUE_SNEZHNAYA_ENERGY_LIMIT` 500,
  `CONST_VALUE_SNEZHNAYA_INIT_ENERGY` 0.5, `CONST_VALUE_SNEZHNAYA_FRIGID_PRIORITY_GV`
  `GV_SnezhnayaFrigid_CurPriority` (a client global value). The `SGV_` keys are server global
  values (044's `ServerGlobalValues`, sent by `ServerGlobalValueChangeNotify`, 7.2 cmd 21972).
  The basic ability's `SnezhnayaFrigid_Basic_Team` reads `SGV_SnezhnayaFrigid` on the team
  entity: from 99.5 it attaches `SnezhnayaFrigid_LoseHp`, which each second runs `LoseHP` on the
  current avatar by the frigid level in the client global value `SnezBookWeatherId` (`amount`
  150 and `amountByTargetMaxHPRatio` 0.01 at level 1, 90 in the TPS gallery; 300 and 0.05 at 2;
  300 and 0.2 at 3; `DieTypeTipsExcelConfigData` 63 and 64 name the death). The level comes from
  the client's `GVPriorityMixin`s of the basic, `_Lv2`, `_Lv3` and `_HighPriority_*` abilities,
  whose ticks are `speed` 1, 3 and 200 (level 3 also starts `CountToDie`, `LoseHP` of the whole
  max HP every 5 s). `LoseHP` is server-executed and built (S1), so that part works once the
  value reaches 99.5.
  `SnezhnayaFrigid_WarmSearch_CrystalBuff` reads `SGV_SnezhnayaEnergy` (steps -0.5 to 40.5).
- Inputs: `ChangeSnezhnayaFrigidVarMixin` sends invoke argument 161
  (`ABILITY_MIXIN_CHANGE_SNEZHNAYA_FRIGID_VAR` in both the 7.0 client and the 7.2 dump; base stops
  at 127, so it arrives as a raw entry). The 7.0 client fills an empty message (one with no
  fields, shared with seven other mixins), so the server learns only the head: which mixin site
  of which ability or modifier on the team entity is ticking. Its config (7.0 `FGJANIHHDLP`):
  `speed` (dynamic float: -999, -25, 0, 1, 3, 5, 10, 50, 200, or a key such as
  `GV_CurElectric` and `AbsorbEnergyPer`), `priority` (`Level_0` to `Level_6`, 7.0 enum
  `EIJOFKHJGDJ` 0 to 6, none meaning `Level_0`), `NCLCCLKGFMH` (the only float besides `speed`,
  1.0 on every site that carries it: the client's send interval in seconds; the one-shot
  `SetElectric_ToServer` of `DynamicAbility_ZDNerveDoor_7_0` carries none), `MEMACNMBBDG`
  (7.0 enum `NOODFHMNAKD`: `Cost` 0, the default, `Add` 1, `Set` 2), and two bools, of which
  7.2 sets only `DIGOOGMLKFG`.
- The client's frigid component (7.0 `NAOBLBLCBDB`, on the team) keeps the held
  `ChangeSnezhnayaFrigidVarMixin`s in a list sorted by a static comparator and enables only the
  first, and only while a `SnezhnayaFrigidMixin` (no params) is held. The enabled one sends once
  on enabling when one of its bools is set, then every interval from a timer
  (`KBHINKKHJNN`: `HKFGDLECEJN`, `JDHCCNDEFHE`, `FGGKGMHBJHL`). So at any moment the server gets
  ticks from one site only, and arbitration is the client's.
- Resists: `ResistSnezhnayaFrigidMixin` `{ ratio }` on avatars (-999 warm buff and warm area,
  -0.6 to -0.2 items and fire, 0.2 wet or frozen, 1.8 swimming, 4.0 one quest) is not registered
  with the client component, so it acts on the server, as 3.4's `ResistClimateMixin` does.
  `SnezhnayaFrigidDisableResistMixin` (no params) sits on the nerve door handlers.
  `SnezhnayaFrigidMuteMixin` (7.0 `FEPKBPLHAJB`) registers with the client component, which
  reads the highest of their floors (`FNDKNGCODAM`, `MuteEnergyFloorValue`); its other two
  fields are unnamed.
- UI: the client component keeps the frigid and energy values and the two limits for the HUD
  (`BJHKCJCJLAE`); the values come from the server's `SGV_` writes. The HUD's bar (7.0
  `BLFHNEJEMAN`, which owns `MonoInLevelFrigidBar`) shows only while the frigid component is
  active and open state 7001 `OPEN_STATE_SNEZHNAYA_ENERGY_UNLOCK` is open; otherwise it hides,
  whatever the `SGV_` values. The 7.2 row of 7001 has no cond, no `defaultState` and no
  `allowClientOpen`; the official unlock is main 7011's step 701113, whose finish exec
  `QUEST_EXEC_BATCH_SET_OPEN_STATE` (`["7001,7008", "1,1"]`) opens 7001 and 7008. Screen
  effects, cold breath, sounds and the reminder before `CountToDie` are client-only modifiers.
  `allowClientOpen`, so the server never opens it alone: what opens it officially is server data
  (`079#snezhnaya-energy-open-state`). The component reads the two values off its own entity's
  global values only through watchers it binds on the entity's init and on its `Appear` or
  `Revive` (7.0 `NAOBLBLCBDB.NFINAENNCAJ`, from `LAGIGGKDMPC` and `AEPBEMHABMK`), and a key the
  entity does not hold at that moment gets no watcher, so a later `SGV_` write never reaches
  the HUD (B-54: the bar showed 0% energy after 250 was sent to a team entity that appeared
  before). Screen effects, cold breath,
  sounds and the reminder before `CountToDie` are client-only modifiers.
- 039's names: `ColdHideAndSeek` is `JsonClimateType` 14 (7.0 enum `PMOFIPFDJAB`, `Count` 15;
  the 7.2 pack uses no further name). It is the HideAndSeek V5 activity's climate, not
  Snezhnaya's, and is built: `AddClimateMeter` and `ResistClimateMixin` with it now move and
  resist the meter under code 14, which has no `ConfigClimate` template (no rise, no buffs).

**The server's part (built 11-30-2026, on fallbacks where the rules are server data)**

Official 3.4 has none of it and the meter rules are server data (079 "Snezhnaya frigid"), so
the rules below follow the Fandom wiki's "Snezhnaya Temperature Zones" and "Kresnik Energy" pages
(cold zone 1 per second, frigid zone 3, subzero 200, which are the sites' `speed`s; modifiers
stack additively, -100% or lower stops a rise and never lowers the bar; Kresnik Energy above 0
stops the rise and drains at the zone's rate) and, where the wiki is silent, a documented
fallback.

- Zone attach: the 7.2 client's `WorldAreaConfigData` level 1 rows of Snezhnaya's areas 55 to 61
  name `DynamicAbility_IceCreature_V7_0_Team`, whose
  `SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_Basic` is the frigid itself; "World area ability
  groups" below holds them. The pack defines the group; areas 60 and 61's
  `DynamicAbility_IceCreature_V7_2_Team` is still missing (`079#world-area-ability-groups`).
  Which zone adds `_Lv2`, `_Lv3`, the
  `_HighPriority_*` and `_WarmArea` stays server data.
- State, `exec/mixins/frigid.rs`: `FrigidMeter { frigid, energy }` on the player, runtime only,
  mirrored to the player's team entity as `SGV_SnezhnayaFrigid` and `SGV_SnezhnayaEnergy`
  (044's `set_server_global_value`; both keys read from `CONST_VALUE_SNEZHNAYA_FRIGID_GV` and
  `CONST_VALUE_SNEZHNAYA_ENERGY_GV`) whenever the team entity's copy differs. Every team entity is spawned
  holding both values (the player's meter, else a new one), seeded without a notify before its
  abilities build, so they reach the client in its `team_ability_info`'s
  `sgv_dynamic_value_map` before it appears: the client's watchers then bind (UI above), on
  login and on every scene entry alike. A new meter starts at frigid 0
  and energy `CONST_VALUE_SNEZHNAYA_INIT_ENERGY` times `CONST_VALUE_SNEZHNAYA_ENERGY_LIMIT`
  (read as a share of the limit: 250 of 500); both clamp at 0 and their limit.
- `ChangeSnezhnayaFrigidVarMixin` (`speed`, `priority`, cost type 7.2 `MEMACNMBBDG`), on
  invoke, on the meter of the ticking entity's player: a team entity's owner, an avatar's player,
  else the player whose avatar or team applied the site's modifier (`apply_entity_id`), else the
  sender. Every 7.2 site sits on a team ability or is applied to `Team` (the camping stove's
  `CostEnergy_Once`), so the sender fallback is reached only by an unknown holder; a scene
  gadget's invokes come from its authority, so there it can charge the host in co-op.
  - Priority: only the highest-priority site acts in a tick window. A tick opens a 1 s window
    (the send interval); within it a lower priority is dropped, an equal one acts on the meter
    as it stands, and a higher one replaces what acted before, acting on the meter as the window
    opened. The client already enables one site at a time (Recovered above) and
    `CONST_VALUE_SNEZHNAYA_FRIGID_PRIORITY_GV` names a current-priority global value, so this
    changes nothing while the client sends one site; a switch to a lower site can lose one tick.
    Who writes `GV_SnezhnayaFrigid_CurPriority` is not recovered, so the server keeps the
    window's priority itself, runtime only.
  - `Cost` (the default) with a positive `speed` drains `speed` of energy while energy is above
    0, else raises frigid by `speed` times the resist factor; a negative `speed` lowers frigid by
    it, resists aside; `Add` adds `speed` to energy; `Set` sets energy to `speed` (the `Add` and
    `Set` sites are the crystal buff, `ClearSnezhnayaEnergy`, `EnergyChallenge_ClearEnergy` and
    `SetElectric_ToServer`).
  - Energy costs: a `Cost` site in a modifier named `*CostEnergy*` (the camping stove's
    `CostEnergy_Once`, `SmallNerve_TryCostEnergy_Active`, `NervePlant_TryCostEnergy_Active`)
    only drains energy, down to 0, and never raises the bar: their names say they spend energy,
    and the stove's 50 would otherwise chill a player with no energy by half the bar. Whether
    official `Cost` ever acts on energy only is server data (079 "Snezhnaya frigid").
  - A tick moves `speed`, not `speed * interval`: the interval is 1.0 on every site that has
    one. The 7.2 `DIGOOGMLKFG` flag (send once on enabling) is not read.
- `ResistSnezhnayaFrigidMixin` (`ratio`, evaluated when added): held on an avatar or a team
  entity, listed on its player until removed or killed. The resist factor is 1 plus the ratios
  held by the current avatar and the team entity, floored at 0 (3.4's climate rule, which the
  wiki's -99900% warmth fits). Counting only the current avatar keeps a food buff given to the
  whole team at one share.
- `SnezhnayaFrigidMixin`: added (the frigid ability reaching the team), the meter is shown at
  once; removed (leaving), the bar drops to 0 and the energy stays, as the client's own
  `SnezhnayaFrigid_Basic_ClearOnRemoved` (a -999 tick) does.
- Resists of a holder despawned without its removal hook (a team entity respawned by a scene
  change, a removed avatar) are dropped from the player's list on the next resist added.
- Not built, kept in 079: `SnezhnayaFrigidDisableResistMixin` (on the camping stove gadget) and
  `SnezhnayaFrigidMuteMixin` (its energy floor), whose server effect no reference names; both
  change nothing. Whether energy is saved across a relog: runtime only, so a relog starts at the
  initial energy.
- `LoseHP` at a full bar is the client's `SnezhnayaFrigid_LoseHp` modifier invoking the built S1
  action; nothing server-side beyond the value.

Tests: the CMB-116 catalogue entry lists them (world-ability `exec/mixins/frigid.rs`, resources
`binout/ability/action.rs`); in-game, CMB-116's checks.

### World area ability groups

Official 3.4's `WorldAreaConfig` carries no ability group lists, so 3.4 attaches nothing by area.
The 7.2 `WorldAreaConfigData` rows carry `teamAbilityGroupList` and an avatar group list (7.2
`JFJEALIKFLN`, `avatarAbilityList` in AstaPS-Resource's copy of the table). Level 1 rows of
Fontaine (33 to 39, 42), the Chenyu Vale (40, 41, 47), Natlan (43 to 46, 48, 49, 51 to 54),
Snezhnaya (55 to 61), Nod-Krai (70 to 77) and scenes 11 and 101 name groups; so do a few level 2
rows (Natlan's and Nod-Krai's map widget bans, areas 4201 and 7203, scenes 102 and 103).

Built in `area.rs` (world-ability), on 3.4's `PlayerAbilityGroupComp` team and none-filter
group adds and removes (044's `attach_ability_groups` and `detach_ability_groups`), the calls
3.4's quests and galleries make with their own lists:

- A react system, ordered before `CombatSet::Recalc` and `ResonanceResend`, follows the
  player's level 1 `CurrentArea` (world-scene, from `EnterWorldAreaReq` and the login polygon).
  On a change it removes the names only the old area named and adds those only the new one
  names, so a move between two areas naming the same groups keeps their instances.
- `HeldArea` on the player records the names its own adds put on. 3.4 refuses an add of a held
  name (`is_allow_duplicate` false at every 3.4 caller), so a name another system held first is
  not recorded and stays that system's when the player leaves; a name the area added first
  leaves with the area, though another system asked for it later.
- A joining hook (world-scene's `InfoHooks::joining`) drops the held groups on a scene change
  before the new scene's team entity and avatars are built, so a dungeon or the realm never
  starts with the old area's groups; the scene entry then clears `CurrentArea`.
- A refused level 1 report clears the area first, as official `PlayerSceneComp::enterArea`
  does, so the groups leave until the next accepted report. With `area_polygon_check` on (off by
  default, no official counterpart) that holds for a report from outside the polygon too: left
  as is.
- Not built: the level 2 rows' groups. Official 3.4 has no rule for them, and whether the 7.2
  server holds them per level 2 area or with their level 1 area is not known.
- The pack defines every group the level 1 rows name but areas 60 and 61's
  `DynamicAbility_IceCreature_V7_2_Team` (`079#world-area-ability-groups`), which is warned
  about once per world and skipped until a pack carries it.

Tests: the WLD-409 catalogue entry lists them (world-ability `area.rs`, resources
`excel/scene.rs` and `tests/load.rs`); in-game, WLD-409's checks, one per region.

### Scene ability groups

Only the world area rows of scenes 3, 11, 101, 102 and 103 name ability groups, so a dungeon or a
room got none: in Natlan's dungeons nobody could turn into a saurian. No client table says which scene
lends what: neither the dungeon's city, its type, its level config nor its scene row splits the
Natlan dungeons with phlogiston from those without (scenes 20239, 20263, 20269, 20381 and 51171 of
city 6 have none, 20403 of city 8 has it). It is a server group's region
(`team_ability_group_list`), which most of these scenes' scripts lack, so the pack says it by scene
in `Server/SceneAbilityGroup.json` (018).

- Resources, `server/world/scene_ability_group.rs`: `SceneAbilityGroups::of_scene` lists a scene's
  rows, `SceneAbilityGroup::holds(pos)` checks a row's outline, on x and z between `bottom` and
  `top`; a row without one holds everywhere.
- World-ability, `area.rs`: `HeldArea` keeps the `Ground` a player stands on, its scene, its level 1
  area if that is the scene's own, and the scene rows holding its position. The sync runs on a
  changed `ScenePresence`, `PlayerLocation` or `CurrentArea` and swaps groups by the rules of the
  world areas above, so both share the drop on a scene change, and a group both name stays.
- A mirrored big world's client may report the areas of scene 3. Those lent their groups before;
  now only an area of the player's scene does, and the mirror has its own rows.
- Phlogiston, its bar and the saurian transfer have no gate by scene, so the groups are all a
  dungeon was missing.
- Scenes whose level config carries the groups (the Nod-Krai dungeons' magnet skills) need no row.
  Where both name an ability (scene 51327), `team.rs` keeps the first of the two, so the team entity
  holds it once.
- A row that lends the frigid cold needs `_WarmArea` zones wherever the player must not freeze: a
  scene warm throughout has one zone over all of it, scenes 20383 and 51331 only a small one.
- Known limit: groups are held by name, whoever attached them. When a challenge, a gallery or a
  script takes back a group a row also lends, it is gone until the player's ground changes, in a
  whole-scene row until the next entry. No script, challenge or gallery of the pack names one.
- The rows give a group for the whole visit, though some scenes take it back at a step or lend it
  only sometimes (079 "World area ability groups").

Tests: the WLD-473 catalogue entry lists them; in-game, WLD-473's checks.

### Team ability zones

That the frigid levels (`_Lv2`, `_Lv3`, the `_HighPriority_*`), `_WarmArea`, `_SnezBookAvailable`
and `V7_2_DynamicAbility_IceCreature_SkillDisable_Team` reach the team entity by where the player
stands is an agent assumption (built: by position); no client file names zones (079 "Snezhnaya
frigid"). `V7_2_DynamicAbility_IceCreature_SkillDisable_Team` is also reached through
`DynamicAbility_IceCreature_V7_2_Team`, the group areas 60 and 61 name; `_SnezBookAvailable`'s
attach is still missing in 079; `_HighPriority_TPS` comes from the gallery rows of scenes 51300
and 51301. The optional pack file `Server/TeamAbilityZone.json` (018) carries the zones as
outlines:
`[{"abilityName", "sceneId", "bottom", "top", "points": [{"x", "y"}]}]`, `y` the world's z.

- Resources, `server/team_ability_zone.rs`: `TeamAbilityZones::from_rows`, read strictly
  (`deny_unknown_fields`), a blank name or a
  `bottom` above `top` fails the load. `abilities_at(scene, pos)` lists the names whose outline
  holds `pos` on x and z (`AreaPolygon::contains`) between `bottom` and `top`, each once, in file
  order. An outline under three points holds nothing. `SceneTables::team_ability_zones`, empty
  without the file.
- World-ability, `zone.rs`: `HeldZones` on the player, runtime only, the names it stands in. A
  react system on a changed `PlayerLocation` or `ScenePresence` recomputes them before the area
  sync, and a second one after it rebuilds the player's team entities (044's team refresh), so a
  one-pass hand-off between an area group and a zone keeps the instance. A team entity's wanted list ends with
  the held zone names, each as an embryo of origin `Zone`, skipping a name the list already holds
  (an area group's `_Basic`), so a zone never doubles an ability and leaving it keeps one another
  source gives. The scene joining hook drops `HeldZones`, as the area hold does.
- A zone holds nothing while the player stands in a level 1 area of its scene whose team ability
  groups give none of the abilities that scene's zones place (`TeamAbilityZones::places`), a row
  the pack lacks included: some of the pack's scene 3 outlines reach far into Mondstadt, Liyue,
  Fontaine and Natlan, which showed the frigid bar all over scene 3 (12-03). Snezhnaya's areas 55
  to 61 give the frigid basic through `DynamicAbility_IceCreature_V7_0_Team`, so their zones
  still hold; outside every area (no `CurrentArea`) and in scenes without level 1 rows nothing
  changes. A changed `CurrentArea` also recomputes the zones.
- Tests: resources (the lookup, the height band, a short outline, the strict load);
  world-ability (attach on entering, removal on leaving, the height band, another scene, no
  double with an area group, a one-pass hand-off each way, the scene change drop, no zone in an
  area whose groups give no zone ability, an area change alone re-checking). In-game: WLD-417's
  checks.

### Snezhnaya trains

Post-3.4, so official 3.4 has nothing; this follows the 7.2 pack and client (009 12-02 r93 for
the state's fields) and assumed answers where only the server knows (079 "Snezhnaya train
calls").

- Resources, `excel/snezhnaya_train.rs`, `GadgetTables::snezhnaya_trains`, each table optional:
  `SnezhnayaTrainOverallExcelConfigData`'s player train gadget (`BGMHJLBLCMI`, 73094085, the
  only column read), `SnezhnayaTrainTrackExcelConfigData` (a station train's `gadgetId`,
  `sceneId`, `speed` and curve ids `BPGBCFOKNJA`) and `SnezhnayaTrackToCurveConfigData` (a
  curve's route ids, the comma list `FOBELMAOAFE`; a bad id fails the load). `player_train()`,
  `track_of(scene, gadget)` and `route_lines(track)`: one line per curve in the track's order,
  none when a curve is missing. Two readings are assumed, not recovered: `FOBELMAOAFE` as one
  route line of the state (a line could equally be the whole track chain, or take in the single
  route columns `BDHCHLGODGH` and `HLIFGDIHGPG`), and `BGMHJLBLCMI` (73094085,
  `PlayerTrain_01`) as the called train over `LDONOBINDEA` (73144055, `PlayerTrain_02`, which a
  quest group places).
- World-gadget, `snezhnaya_train.rs`: `SnezhnayaTrain { state, caller }` on a train gadget, sent
  whole in `SceneGadgetInfo.snezhnaya_train_state`. State fields 8 to 10 stay unmapped and 0.
  - With `[game.world] station_train_state` on (`SnezhnayaTrainRules`, off by default), a
    `CurveMoveGadget` whose id is a track's, in that track's scene, spawns with the track's
    state: its route lines, the first route of the first line at point 0, progress 0, the
    track's speed, stopped, `start_time` the spawn. Off, it spawns with no state at its Lua
    position. The pack places 73094006 at six stations and 73144074 at two, and the 7.2 client
    places a train by its state (client recovery below), so with the switch on every copy would
    stand on its track's first curve point; CMB-173's station check shows it. Which columns
    give a station train's start is also unrecovered (`MAHAAOCELOE` and `BMAGONPJENE` stay
    unread).
  - A call is world-ability's `PlayerTrainCalled` with a state: the ability action's body, or
    world-gadget's handler of `SnezhnayaTrainCallReq` (24039), which emits it for the sender only
    when the call passes the checks below, so the quest's train call (059) moves on either
    (assumed) but not on a refused request. The GM `train call` carries no state and moves no
    train.
  - A call keeps the client's route, point, progress (capped at 1), speed and lines, with
    `start_time` the scene's clock in ms (the scene time `SceneTimeNotify` carries, which the
    7.2 train apply counts it on) and `is_started` false: the train stands at the call point
    (assumed). A station train's `start_time` is the same clock. Lines past one per curve of
    the caller's scene's tracks are cut. Refused with a
    debug line: a caller in no scene, a scene with no track in the pack (a domain), a speed or
    progress that is not finite or is negative, a route on none of the kept lines.
  - The call place is on the curve the route id names, as the 7.2 client places it (client
    recovery below): the point, toward the next by the progress clamped to 0..1. The curves are
    `BinOutput/LevelDesign/SnezhnayaTrainCurves.json`, optional, one row per curve: its `id`
    (the `_groupID`), `sceneId` and `points`, each a position (`x`, `y`, `z`). An unknown field,
    in a row or a point, fails the gadget area; a repeated id warns and keeps the first row. A
    curve of another scene does not count. With no curve the train stands at the caller's current
    avatar, never on a scene route of that id (below); no pack carries the curves yet, so a call
    stands the train at the caller. The caller's own train in the scene goes and the overall row's
    gadget spawns at the new place, its appear carrying the state, as the 7.3 client leaves a train
    it already shows where it is. A call without route lines, as the station button sends it, gets
    one line of its own curve. One train per caller
    and scene, not saved; it despawns when its caller leaves the scene (a scene change, a logout or
    leaving co-op), as a client gadget does.
  - The server moves the train on a call, and while it runs by the moves its client sends ("Quest
    trains").
- Client recovery (static read of the 7.2 client, 12-02):
  - A state's `route_id` is a curve id: the train apply (0x14C807870) loads the
    `MoleMole.Config.ConfigCurve` of that id (0x150A5AC40, the curve containers' id map at
    0x153563070), takes `point_index` as its point and `route_progress`, clamped to 0..1, as the
    way to the next, and places the train there (0x153593A70). So the client does place a train
    by its state.
  - The curves sit in the client's LevelDesign curve files, several per scene: a `sceneId` and a
    list of `ConfigCurve`, each with its id in `_groupID` (block number times 100000 plus an
    index, the shape of the ids `FOBELMAOAFE`, `HLIFGDIHGPG` and `BDHCHLGODGH` name) and its
    `_points`, each a `pos`, three more vectors (likely the curve handles and a normal) and a
    float. The pack's source has no curve of blocks 3712, 3713 and 3721, so the train curves
    still have to be extracted from the 7.2 client's assets; a converter then writes each
    curve's id, scene and point positions to `BinOutput/LevelDesign/SnezhnayaTrainCurves.json`,
    which the server reads (12-02). Scene routes share the numbering without being curves
    (AstaPS's Routes hold an unrelated three-point route 371200008), so they are no substitute.
  - `start_time` counts on the scene time: the apply takes the client's clock (0x14E6A16D0), which
    the `SceneTimeNotify` handler (0x1507E0AB0) sets from `scene_time`, in ms, not unix ms.
  - A route line holds curve ids in run order ("Quest trains"). Unrecovered: which overall
    column is the called train.
- Not built: the train's server global values (`SGV_SnezhnayaTrain_PlayerCallingStop` and the
  rest) and the other overall columns.
- Tests: resources (the row shapes, a bad route id, the lookups, the curves absent, written,
  repeated or with an unknown field in a row or a point); world-ability (the action's body);
  world-gadget (the call state, its refusals and line cap, the station state and its switch, the
  place on a leg, the call on a curve and on a scene route with no curve, the spawn, the move
  with its position and viewers, a move out of sight, one train per caller, the despawn on leaving,
  the 24039 handler and its refusal, no train in a domain, a station train's appear); game (the
  switch in the preset). In-game: CMB-173's checks.

### Quest trains

A quest's train is a group gadget of its own id with a station train's model (74058007 in main
77689's group 133712209). It has to stand on the rails with a train state, leave when the group
script says so and stay in its rider's view. Static read of the 7.3 client:

- The train runs its route lines in order, and the curves of a line in order, each from its first
  point to its last. A line that ends leaves the train standing until
  `SnezhnayaTrainChangeToNextGraph` puts it on the first point of the next one; on the last line
  that does nothing. The curves carry the speed at each point: about 1 m/s where a leg starts,
  16 between stations. So the server picks the way by the lines it sends, and no leg runs
  backwards by itself (one ability mixin can turn a gadget round, no train ability has it).
- A state is applied as it stands: the train jumps to the route, point and progress it names. Only
  a `start_time` less than a second old moves it on. So a state sent late has to name the place the
  train is at.
- Every 301 ms the client with authority over the train sends its position, rotation and state in
  the combat invoke `SYNC_TRANSFORM` (`EvtSyncTransform`). World-scene's `on_sync_transform` already
  moves the entity by it, so the server follows a ride without running one of its own.

Design:

- Resources, `Server/SnezhnayaTrainRide.json` (optional): `{"groupId", "configId", "legs"}`, `legs`
  being `SnezhnayaTrackToCurveConfigData` ids in run order. It names where a quest's train goes,
  which nothing in the client's data does. A train listed twice fails the load.
- World-gadget, `snezhnaya_train/ride.rs`:
  - At spawn, a group's `CurveMoveGadget` gets a state when its row's legs, or without a row the leg
    under it, pass within 5 m: one line from the curve under it on, so it runs through without a stop
    between. As in the client's own lines, the curves in the middle are the full speed twins the
    leg rows name (`HLIFGDIHGPG` for a leg's first curve, `BDHCHLGODGH` for its last). It has the nearest point and progress, the speed of the scene's tracks, stopped. A track's
    own station train without a row stays under `station_train_state`.
  - A `ServerUpdateGlobalValueNotify` that raises `SnezhnayaTrain_Running_State` on a standing train
    starts it: `is_started`, `start_time` now, and `SnezhnayaTrainStateNotify` to its viewers.
    World-ability raises `GlobalValueUpdated` for each such notify.
  - The appear of a running train names the place on its line nearest to its server position, from
    now, so a player who comes late or reloads sees it where it is.
- Tests: the ride rows; the nearest place on a curve, across curves and past its ends; the state
  with a row, without one, off the rails and on a station train; the start and what doesn't start
  one; a running train's appear after a move. A real client has to show the ride itself.
- A co-op guest's client follows the train by the state in those same invokes, forwarded whole.

### Train travel

The train map's "Travel to Target Station" sends the player's own train to a station
(`SnezhnayaTrainSetDestinationReq`, 7.3 7096, answered on 4128). Static read of the 7.3 client:

- The client finds the path itself: one route line per stop picked, the first one opening with the
  curve the train is on, the stations it passes on their full speed curves.
- The reply echoes the request. On success the client only waits for the train's state; on a retcode
  it says the train cannot travel now, or with `ban_quest_id` that a quest occupies the tracks.
- After a stop, `SGV_MoveToNextGraph` at 1 puts the player train on its next line.

Design, world-gadget `snezhnaya_train/travel.rs`: the caller's train in their scene takes the lines,
`is_started`, and the place on the first line nearest to it, within 30 m because the straight
stretches between curve points cut a bend by up to 25 m. Viewers get `SnezhnayaTrainStateNotify`.
`FAIL` for no train, no line, more than 500 curves, a curve the pack lacks in that scene or a train
off the first line; the train then stays as it was.

The map knows the player's train only from `SnezhnayaTrainTravelNotify` (7.3 6819, 7.2 26355), never
from the train's state; without it the start station is 0 and every station is refused as on
unconnected tracks. `snezhnaya_train/station.rs` sends it to the caller: `STOPPED` with the station
whose arrival curve (`SnezhnayaTrainStationMapConfigData`) the call ends with, `RUNNING` with the
stations of the request once the train leaves, the one it leaves first and as passed, each station
it comes within 30 m of, `STOPPED` at the target, and the last one again after `SceneInitFinished`,
since the client drops it with the scene. A call to a station with a siding (1, 5 and 9) puts the
train at the siding's end, without lines. Official puts it on the second point and lets it roll in,
but the client reports no place while it rolls there, so it would roll in again after each load.

Where a called train stops. Static read of the 7.3 client, whose request names the place itself:

- It takes the curve nearest to the player and the place 30 m back from them on it, never past that
  curve's start, and sends one line of the curve before it and this one. The train runs to the end of
  the last curve of its line.
- So at the rear of a platform it asks for the arrival curve and the train stops at its end, the
  platform. Past the platform's front the curve that leaves the station is the nearer one, and the train
  stands at its start only to run on to its end, 25 to 275 m further (155 m seen at Snezhnograd).
- `station::at_stop` puts such a call back on the arrival curve, at rest at its end: when the curve
  before the called one is a station's arrival curve and the place lies within 30 m of its end. This
  holds for the 17 stations a leg starts at (1, 2, 3, 5, 6, 7, 9 to 16, 26, 27, 28). 19's arrival curve is the
  first of its own leg, so a call past its stop is on that leg's second curve and stops there too. The
  leg out of 18 starts 56 m from its stop. The other nine have no platform.
- Where two curves meet, the notify names the curve of the train's state. It named the one before,
  so the map searched from the leg behind the train and its first line missed the train
  (`NotOnFirstLine`).
- A refused call or ride is not silent: any retcode shows "Cannot call train here" or "The train cannot
  travel to the target station for now", and `ban_quest_id` the quest from
  `SnezhnayaTrainBanTipsExcelConfigData`. The only retcode of its own is
  `SNEZHNAYA_TRAIN_TRACK_OCCUPIED` (14995).
- Not built: a call further from a station than that. Official stops the train near the player,
  about 30 m on; ours runs to the end of its curve. `SGV_SnezhnayaTrain_PlayerCallingStop` belongs to it:
  1 brakes the train outside a station, 2 parks it, 0 lets it run. When official sets 1 is unknown.

- Tests: the departure and its reply, a turn while under way, each refusal, a guest without a train.
- Not built: going on after a stop between (when official raises `SGV_MoveToNextGraph` is unknown),
  so a train with several stops picked waits at the first; the quest ban, which the client checks
  before it sends the request.

### Human-dragon phlogiston ball pick

Post-3.4: 7.2's `HumanDragonCollabPickPhlogistonBallMixin`, held by the saurian's
`Vehicle_Natsaurus_Common_HumanDragonCollaboration` modifier `_Human_Dragon_Collaboration_1` with
the ball gadget 70331081 (items 2030 and 2031) and attach point `ElementAbsorb` (ACC-306).

- Client recovery (static read of the 7.2 client, 12-02): the mixin's tick (0x14C2EE0E0) draws a
  ball of its gadget toward the attach point and, once drawn in, sends ability invoke argument
  136 (0x14C2EDCB0) with `AbilityMixinHumanDragonCollabPickPhlogistonBall` (HJBFNLFEGOL), whose
  one field, the uint32 at 12, is the ball's entity id (the entity's runtime id at 0x3D4). Other
  balls in reach go to the player's current avatar instead. The client changes no phlogiston
  value on the pick.
- The 7.2 bar shows one of three values (0x14D380410's owner kinds: the team, a ridden saurian,
  an operated saurian); an operated saurian's is its own (0x14A9E41A0 reads the saurian entity's
  phlogiston), and the saurian's ability starts it with an `Add` of 50, the 7.2 const
  `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`.
- The server's answer refills a value the client does not choose (079 "Human-dragon phlogiston
  ball pick"), so it is built on the assumed answer: the ball item's `ITEM_USE_ADD_PHLOGISTON`
  param 0 (20 in the pack) times the trifle's count onto the saurian's own value, clamped to
  `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`, and the ball despawned as a picked trifle. A pick at the
  limit still takes the ball.
- Design: resources gains `MixinKind::HumanDragonCollabPickPhlogistonBall` with
  `PickPhlogistonBallParams` (the ball gadget, 7.2 key `PHPBJNLNFGJ`; a site without it is
  `Invalid`); world-gadget registers its `on_invoke`, `phlogiston_ball::pick_ball`. The saurian is
  the vehicle the sender drives (`riding`, driver seat) and must hold its own phlogiston (ACC-305's
  `Vehicle::cur_phlogiston`); the ball is `ball_entity_id` in that vehicle's scene and must be a
  `Trifle` of the mixin's ball gadget the sender owns (`Visibility::OwnerOnly`) whose material's
  first use is `ITEM_USE_ADD_PHLOGISTON`, so a forged pick cannot take a dropped 120961. Anything
  else is refused with a debug line and changes nothing. The refill goes through ACC-305's
  `on_phlogiston_changed`, so the driver is told in `VehiclePhlogistonNotify` as for a spend.
- The saurian is operated, not ridden (`OperateEntityMixin` on the modifier): the pick is
  accepted from its driver or its operator ("Operated entities" below).
- Tests (world-gadget `phlogiston_ball.rs`): a pick refills by the item param, tells the driver
  and despawns the ball; a pick stops at the limit; a second pick of the same ball is refused; a
  pick naming no phlogiston ball (unknown id, another kind of trifle, a phlogiston item of another
  gadget, another player's ball) changes nothing; a pick from a player driving no phlogiston
  saurian changes nothing. Resources: the mixin reads its ball gadget, and a site without it is
  `Invalid`. The answer
  itself is an in-game check (ACC-306).

### Operated entities

Post-3.4: 7.2's `OperateEntityMixin`, held by modifiers of the human-dragon collaboration's
saurians (`_Human_Dragon_Collaboration_1`), the 6.1 activity saurians (`6_1_Activity_CONTROL`), a
quest camera holder and a snowball. Its one field, `PBOCIBCKJAJ`, lists the UI widgets the client
hides while operating. Official 3.4 has no operated entity, so the 7.2 client is the only source.

- Client recovery (static read of the 7.2 client, 12-02):
  - No request or notify starts or stops operating. The mixin's add (0x14F10DA20, its runtime
    mixin holding the config) sets the client's one operated entity id to the mixin's owner
    entity (0x1507C0200, the id at 0x244 of its holder), and its remove (0x14F10E0F0) sets it to
    0; both only raise local events. So operating starts when the modifier carrying the mixin is
    added, which the client reports as an ability invoke `AbilityMetaModifierChange` (`ADDED`) on
    the operated entity, and stops on its `REMOVED`. The collaboration's modifier follows the
    saurian's global value `_Human_Dragon_Collaboration` (`AttachModifierToGlobalValueMixin`, 1
    attaches it, 0 swaps it for `_Human_Dragon_Collaboration_0`).
  - Operating takes no seat: the client tracks it apart from any vehicle, and the phlogiston bar
    has a separate owner kind for it (0x14D380410's `Team`, `RidingVehicle`, `OperatingVehicle`;
    the operating bar's class returns 2).
  - While operating, the bar reads the operated entity's own phlogiston (0x14D380950: the
    operated id's entity, read by 0x14A9E41A0 with kind `Self`).
  - The mixin's own add checks no authority and no player (12-02 r99): it (slot 45 of the
    runtime mixin base, run once the owner entity's sync state is `HasSynced`) sets the operated
    id whenever it runs; the MP ability plugin decides on which client it runs (next bullet).
  - Only the saurian's authority client operates (12-02 r100). `OperateEntityMixin`'s config
    (0x14EE4DA30, slot 8 of the config mixin base) declares `MixinMPBehavior` `AuthorityOnly`.
    The MP ability plugin builds every mixin through the config's `MPCreateInstancedMixin`
    (0x1534CFF80 calls slot 11, 0x14C840820): `Verbatim` builds the real mixin, `Mute` none, and
    `AuthorityOnly` the real one only when the modifier's owner entity passes the client's
    authority check (0x14C8408E0, the entity getter at vtable 0x508), else a pooled stand-in.
    A forwarded `ADDED` (0x1534B9860) creates the modifier through the same create (0x14A5CED20)
    and runs the same mixin add loop (0x14A5D2C20), so peers get the stand-in and never set
    their operated id. A non-authority client that adds the modifier itself applies it the same
    way and sends no invoke (0x14A5D2880); only the authority client's add (0x1534D1AC0) is
    reported. So the client that reports `AbilityMetaModifierChange` `ADDED` is always the one
    operating, and `added_by` is the operator. Only the client holding a saurian's authority
    when the modifier is added operates it.
- Design: world-ability's `AppliedModifier` gains `added_by: Option<Uid>`, the player whose
  `AbilityMetaModifierChange` added it. Resources gains `MixinKind::OperateEntity` (no params).
  World-gadget `operate.rs` registers its hooks:
  - `on_added`: the modifier's `added_by` becomes the entity's `Operator(Uid)`, and any other
    entity that player operated loses its `Operator` (the client holds one operated entity). A
    vehicle holding its own phlogiston tells the new operator its value in
    `VehiclePhlogistonNotify`, as boarding tells a driver. A modifier with no `added_by` names no
    operator.
  - `on_removed`: the entity loses its `Operator`.
  - The operator's `player_leaving` hook (a scene change, a logout, leaving co-op) clears it; a
    despawned entity takes its `Operator` with it.
  - Authority: the operator holds the entity's authority, locked while it operates, as official
    3.4 gives a vehicle's driver seat (`enterVehicle`'s `onAuthorityChangedToPlayer`,
    `canChangeAuthority` false while seated). Only the authority client runs the mixin, so a
    re-pick moving it elsewhere would leave nobody operating. The lock is derived, as official's
    `canChangeAuthority` reads the seat: a seated driver holds it (the driver seat outranks the
    operator), else the operator, else it is unlocked. Each boarding, exit, start and end of the
    operating re-derives it, and only a move `force_authority` accepts is locked.
  - `operating(world, uid)` finds the entity a player operates.
- ACC-305's `VehiclePhlogistonNotify` goes to the driver and to the operator, once each. ACC-306's
  pick refills the vehicle the sender drives, else the one it operates.
- Tests: resources (the kind reads with no params); world-ability (a client's modifier records
  its sender); world-gadget `operate.rs` (an add names the operator and tells it the phlogiston,
  a second operated entity clears the first, a remove clears it, leaving clears it, a modifier
  with no sender names none), `vehicle.rs` (a change tells the driver and the operator),
  `phlogiston_ball.rs` (the operator's pick refills the operated saurian). In-game: ACC-305 and
  ACC-306.

### Skill cooldowns

Official 3.4 `Skill` and `SkillComp` (hk4e-sources `gameserver/src/skill/`), with the 7.2 pack's
columns. Plan 045 owns the tracking (orchestrator ruling, M8 sweep B6). It refuses nothing, as
official only logs a start inside a cooldown, so it runs with `recompute_damage` off too (agent
pick: the S4 switch guards a client value the server would replace; here nothing is replaced).

State, a seam component on the avatar (open-shen-ecs `seam.rs`), world-ability its writer during
play, player-core its saver:

```rust
/// One skill's queued charges, official `Skill`: each use's full cooldown, the oldest first.
pub struct SkillCooldown { pub start_ms: u64, pub full_cd_ms: VecDeque<u32> }
#[derive(Component)]
pub struct SkillCooldowns(pub BTreeMap<SkillId, SkillCooldown>);
impl SkillCooldown {
    pub fn settle(&mut self, now_ms: u64);       // official `updateCdTime`
    pub fn passed_ms(&self, now_ms: u64) -> u32; // official `pass_cd_time_ms_` after a settle
    pub fn left_ms(&self, now_ms: u64) -> u32;   // official `getLeftCdTime`
}
```

`start_ms` is the player's `PausableClock` time the oldest queued charge started. `settle`
reads the clock plus 200 ms, as official, and pops every charge whose full cooldown has passed,
moving `start_ms` past it.

The avatar's skills are its current depot (`AvatarSceneInfo.skill_depot_id`) through 017's
`AvatarSkillDepotRow::skill_slots`, official `initSkillDepot`: the energy skill at slot 5,
`skills[i]` at slot `i + 1`, every sub skill at slot 0, zero ids skipped. A skill outside it
starts no cooldown (official `findSkill` fails); the energy and stamina costs `AvatarSkillStart`
already charges stay as built. Depot changes do not clear the map (official `clearSkill` does);
an old depot's entries run out on their own.

`cooldown.rs` (world-ability):

- `start_skill_cd(world, avatar, skill, cd_ratio)`, official `Skill::onSkillStart`'s cooldown
  half, from `AvatarSkillStart` (its `cdRatio`, default 1): settle; with the row's `cdTime` above
  0, more than 100 queued charges logs and stops; `minus` is the avatar's
  `SKILL_CD_MINUS_RATIO` (with ability) clamped into `Actor_SkillCDMinusRatio`'s
  `overallMin..overallMax` (0 to 1 without the row), 0 under `ignoreCDMinusRatio`; the charge is
  `(int) max(0, 1000 * (((1 + ratio) * (cdTime + delta)) * ((1 - minus) * cdRatio)))` ms, in
  f32, with `delta` and `ratio` the skill's talent change (next item); an empty queue starts at
  the player clock (no 200 ms); the charge is queued. Then more queued charges than
  `maxChargeNum` plus the talents' `ModifySkillPoint` deltas (044's `GrantedTalents` through
  017's open configs) logs a throttled `warn!` (official `ANTI_CHEAT_SKILL_CD_WRONG`), cdTime 0
  included. The row's `cdTime` above 0 gates the charge, not the changed time, as official.
- The `ModifySkillCD` talent mixin, official `TalentModifySkillCDMixin`: `enable` adds the
  mixin's `cdDelta` to the depot skill's `cd_time_delta_` and its `cdRatio` to `cd_time_ratio_`
  (`Skill::modifyCdTime`), `disable` takes them off, and a skill outside the depot is skipped
  (`findSkill` fails). Both are plain floats in 3.4 and in 7.2: nine entries in eight 7.2 talent
  configs (Amber, Barbara, Bennett, Kazuha twice, Razor, Tartaglia, Yun Jin, the Geo traveler),
  `skillID`, `cdDelta` and `cdRatio` all named. Nothing is stored: `start_skill_cd` sums the
  `ModifySkillCD` entries naming the skill over every granted talent, as `max_charge_count` sums
  `ModifySkillPoint`, and already returns for a skill outside the depot. Agent pick: read at the
  start, not kept from `enable`; `GrantedTalents` is rebuilt for the current depot and official
  rebuilds its skills and their talent changes on a depot change, so both agree. 017's
  `TalentMixin` gains `ModifySkillCd { skill_id: SkillId, cd_delta: f32, cd_ratio: f32 }`
  (`$type` `ModifySkillCD`); `cooldown.rs` gains `talent_cd_change(world, avatar, skill) ->
  TalentCdChange { delta_s, ratio }`. Tests: resources
  `modify_skill_cd_reads_its_skill_and_both_changes`; `actions/cooldown.rs`
  `a_granted_modify_skill_cd_talent_scales_and_shortens_the_skills_cooldown`,
  `a_modify_skill_cd_talent_for_another_skill_changes_nothing`; the real-pack avatar test reads
  Bennett's passive. In-game: Yun Jin's constellation 1 across a relog, on world-ability's
  cooldown entry.
- `change_skill_cd(world, avatar, skill, delta_s, ratio)`, official `changeCurrentSkillCdTime`:
  settle, take the oldest charge, put back `(int) max(0, (ratio + 1) * (1000 * delta_s +
  charge))` unless it is 0.
- `ModifyAvatarSkillCD` (`actions/cooldown.rs`), official `modifyAvatarSkillCDHandler` on an
  avatar target: the skills are, with `skillID` set, official `getSkillsOnSameSlot` (every depot
  skill whose row shares the skill's non-zero `cdSlot`, else the skill itself while in the depot),
  then for each `skillSlot` entry the first depot skill in id order at that slot; each gets
  `change_skill_cd` with the evaluated `cdDelta` and `cdRatio` (both 0 by default), once per
  listing. 7.2's `LJGDCEHKPDC` (a dynamic float: 6.0, 15.0 or a timer key) and `NHNGMHMKHFE` (a
  bool) have no 3.4 field and no recovered meaning; they are not read, so their 12 sites change
  nothing on the server.
- `AvatarShareCDSkillStart` (`actions/cooldown.rs`), official `avatarShareCDSkillStartHandler`: an
  avatar target with a player; the skill row's `shareCDID` (7.2 `MGHCOOIHKFA`, read through an
  alias until 018's name map carries it); 043's `check_share_cd`, refused: `debug!`, nothing
  else; else `update_share_cd(.., shareCDType)` and `AvatarSkillStarted`. It starts no skill
  cooldown.
- `ClearShareCD` (`actions/cooldown.rs`), post-3.4 (two 7.2 abilities: the Pitch Pot activity,
  the 4.8 toy brick gadget), no official handler: 043's new `clear_share_cd` drops `shareCDID`'s
  charges from the player owning the invoke entity's top owner (agent pick: the player whose
  share cooldown the site's entity plays for).
- `ModifySkillCDByModifierCountMixin` (`actions/cooldown.rs`, registered in `mixins/mod.rs` as
  invoke only), official `AbilityModifySkillCDByModifierCountMixin::handleMixinInvokeEntry`, not
  behind `recompute_damage` (orchestrator ruling, as the rest of this section): the mixin's actor
  (`ctx.entity`) must be an avatar, `skillID` non-zero and in its depot (official `findSkill`),
  else a `debug!` and nothing; then `change_skill_cd(.., evaluate(cdDelta), 0)`. 3 sites in 2 7.2
  abilities (Xingqiu's and Noelle's), `skillID`, `cdDelta`, `modifierName` and `targetType`
  named; official reads neither `modifierName` nor `targetType`, so neither is parsed. 017:
  `MixinKind::ModifySkillCdByModifierCount` and `MixinParams::ModifySkillCdByModifierCount(
  ModifySkillCdByModifierCountParams { skill_id: u32, cd_delta: DynamicFloat })`. Tests:
  resources `modify_skill_cd_by_modifier_count_reads_its_skill_and_delta`; `actions/cooldown.rs`
  `a_modifier_count_invoke_changes_the_skills_oldest_charge_by_its_delta`,
  `a_modifier_count_invoke_for_a_skill_outside_the_depot_changes_nothing`. In-game: Noelle's
  passive on world-ability's cooldown entry.

Saved by player-core in `AvatarBin.skill_cds` (22), official `AvatarBin.skill_map`:
`map<uint32, SkillCdBin>`, `SkillCdBin { fixed64 cd_start_ms = 1; repeated uint32
full_cd_time_list = 2; }`. Official keeps `pass_cd_time` and rebuilds the start at login; the
player clock is saved and stops offline here (054), so a start in player time restores the same
left time without reading the clock at load. Only a skill with at least
`CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME` seconds left (5 in 7.2) is saved, settled at the save
(official `SkillComp::toBin`), so the avatars part is re-encoded while a cooldown runs. A login
gives every saved cooldown back; with `[game.player] official_cooldown_restore` on, only to a
skill whose row sets `needStore` (official `SkillComp::init`; 056, 12-01-2026).

Sync, both player-core: `AvatarInfo.skill_map` (official `SkillComp::toClient`) lists every skill
with a cooldown left or a charge delta, with `pass_cd_time` and `full_cd_time_list` of the settled
cooldown and `max_charge_count`; read from the seam component, not through `WorldAvatarView`.
`AvatarSkillInfoNotify` (7.2 cmd 23069) goes out where official `notifySkillInfo` sends it: the
avatar's guid and the same map, only when non-empty, to the avatar's player (`Avatar::sendMessage`,
so a co-op player never gets another's). Official sends it after a successful
`AvatarChangeCostumeReq`, and for each avatar joining its player's scene team: every one on a
scene entry, relogin or new scene (`Scene::notifySceneAndHostData`), only the new ones on a
same-scene entry (`Scene::playerEnter`'s old team check) or a team change
(`setSceneTeamAndAddToScene`). The 7.2 client showed no cooldown after a relog although the login
`AvatarDataNotify` carried it, and no notify was sent then. player-core's `notify_skill_info` is
the send. On a full entry or relogin it sits where official puts it: world-scene's
`InfoHooks::entry_avatar_rows`, asked for each field avatar right after `PlayerGameTimeNotify`
in the scene init rows (sent at the avatar's add instead, a relog still lost it on the 7.2
client while a scene change kept it). The rows still reach a relogging 7.2 client before its
avatar's `SceneEntityAppearNotify` and the cooldown was lost again, so the seam also sends it on
world-scene's `EnteredScene` (`PostEnterScene` of a full entry), once the avatar exists (not
official). Human, 11-24-2026, on the add-time send: "follow official exactly (after
PlayerGameTimeNotify)"; the rows already sit there, and whether the `PostEnterScene` repeat goes
too, which brings the relog loss back, is open (Open questions). For a team change or same-scene entry the game seam runs
it from `InfoHooks::avatar_entered`, which fires for exactly the avatars that join a field (an
avatar kept across a same-scene entry keeps its `InScene`) and skips a full entry. Tests: the
seam, an avatar with a cooling skill joining a field sends its own player the notify, one without
sends nothing, a full entry leaves it to the rows; world-scene, the rows sit between the game
time and `PlayerEnterSceneInfoNotify`, one per field avatar, none on a same-scene entry; the
game, a relogin sends the rows' notify, the avatar's appear, the notify again, then
`PostEnterSceneRsp`.
In-game: the relog and domain checks on world-ability's cooldown entry and the seam's.

The costume change follows official `onAvatarChangeCostumeReq` order: `avatarChangeCostume` (whose
`AvatarChangeCostumeNotify` world-scene's look sync sends), the response, then `notifySkillInfo`.
The 7.2 client drops the cooldown when the notify comes first (the costume notify rebuilds the
avatar). player-core's handler raises `PlayerEventKind::CostumeChanged { guid }` on success
instead of sending; the game seam defers `notify_skill_info` past the flush that carries the
response. Test: the seam, through a game, a costume change with a cooling skill answers the costume
notify, the response, then the skill info notify.

Not built: the share cooldown's client sync (`AllShareCDDataNotify`, which official
`updateShareCD` sends; 7.2 keeps no field of it recovered, 043's);
`ReviveDeadAvatar`'s `skillID`
gate and cooldown start (the decompile hides whose top owner holds the skill).

## Persistence

None of its own. `InCombat`, `FeatureTags`, `EntityTags` and shield mirrors are runtime state;
skill cooldowns and the `AffixCooldowns` seam component are saved by player-core ("Skill
cooldowns", 056's `AvatarBin.equip_affix_cds`).

## Events and intents

- Intents pushed (executed by the plans named): `SpawnTrifles { scene, item: ItemId, count,
  pos, rot, owner_uids: Vec<Uid> }` (048), `UseItemFromAbility { uid, item: ItemId, count }`
  (defined here, `exec/actions/item.rs`; seam to 055), `AbilityLuaCall` (defined here, 053).
- Events defined here: `AbilityCookRequested { uid, avatar: AvatarId }` (`exec/actions/cook.rs`),
  `PlayerTrainCalled { uid, state }` (`exec/actions/train.rs`; the game seam raises the quest
  trigger, world-gadget brings the train when `state` is set; world-gadget's 24039 handler emits
  it too),
  `AvatarCaptureRequested { uid, avatar: AvatarId, target, capture_tags }`
  (`exec/actions/capture.rs`; 072's seam settles the catch).
- Events emitted: world-gadget's `WatcherProgressAdded { uid, watcher_id }` (this plan's
  `ServerFinishWatcherMixin`, registered there), 043's `ShieldAbsorbed`,
  `AbilityCookRequested { uid, avatar: AvatarId }` (`RequestEscoffierFood`; not routed by 032,
  068 Open question 4);
  `EvtBeingHealedNotify` is a packet, not an event.

## Packets

Sent by executors: `EvtBeingHealedNotify` (`HealHP` on a non-avatar, to the target's viewers;
an avatar heal follows 043's debt order), `ServerGlobalValueChangeNotify` (`GetFightProperty`),
`ServerUpdateGlobalValueNotify` (`SetGlobalValueV2`),
`EntityTagChangeNotify` (`ChangeTag`, to every player in the target's scene), plus whatever 042
and 043 send for the changes (fight prop, life state, buff notifies). Skill cooldowns reach the
client through player-core's `AvatarInfo.skill_map` and `AvatarSkillInfoNotify` ("Skill
cooldowns"). Handled: none directly; 044's handlers call in.

## Data

`BinOutput/Ability` in 7.2: 1,420 files, 30,359 abilities, **1,997 distinct `$type` values**.
Classified by where they occur (under `abilityMixins` or `modifierMixins`, under predicate lists,
under action lists, or in the smaller config families):

| Family | Distinct | Named | Obfuscated | Server-executed |
|---|---|---|---|---|
| Actions | 679 | 610 | 69 | 56: 49 of the official 54, 4 from Starlight (kitkat-multiverse), `RequestEscoffierFood` (068), `CallPlayerSnezhnayaTrain` and `CaptureAnimalByAvatar` (072) |
| Mixins | 855 | 830 | 25 | 33: 31 of the official 32, plus the 2 debt mixins |
| Predicates | 230 | 111 | 119 | all 21 |
| Born, direction, target selection, attack shape, misc | 233 | 135 | 98 | none |

`BinOutput/Talent` (146 files) holds 7 talent `$type` values (counts in 044). Everything outside
the server-executed tables is relayed, which is the official behaviour; the full list follows so a
later plan can promote a kind with its usage in view. Counts are abilities using the kind. Names
that are still 11-letter obfuscated keys wait for 018's name map; a kind that must be executed
and has no name is blocked until then.

Blocked data for S1: only `GenerateElemBall`'s `LevelControl` check, which reads the level
entity config and waits for 018's 7.2 `LevelEntity` rename table (until then nothing is
skipped), and one debt config: in 7.2 `LimitHpDebtsByTagMixin`'s ratio and tag list are
obfuscated (`LEKFLPFPKLC`, `GLMIOJMEJMA`), so until 018's name map names them the cap stays at
the default. `SwitchHealToHPDebtsMixin`'s heal tag predicate, the obfuscated `EKFEGIIACOL`, is
read from the 7.2 client (11-20-2026 entry). S2 needs 048's gadget configs and 046's Lua (019 notes the 7.2
scripts are 7.1-era). S4 needs the attack configs that `AttackResult` refers to, which are inside
the ability files already.

### Type inventory (7.2)

#### Actions, relay only (622)

Used by 100 or more abilities, with the count (83):

```text
ApplyModifier:12151 AttachModifier:10453 AttachEffect:9739 FireEffect:9274 Predicated:7908
SetGlobalValue:6767 TriggerAttackEvent:4362 RemoveModifier:4289 AddGlobalValue:3170
TriggerBullet:2572 SetAnimatorTrigger:2428 RemoveUniqueModifier:2062
TriggerAbility:1862 SendEffectTrigger:1798 SetGlobalPos:1636 SetAnimatorInt:1555
SetAnimatorBool:1474 DamageByAttackValue:1109 EnableSceneTransformByName:1083 SetPoseBool:914
EnablePushColliderName:909 EnableHitBoxByName:708 SetTargetToTargetKey:630
TriggerThinkInterval:615 SetSelfAttackTarget:543 ActCameraShake:513 ShowReminder:499
SetAnimatorFloat:478 AddGlobalValueV2:462 SetEffectFollowPath:420 HideUIBillBoard:415 Randomed:413
SetPoseInt:406 SetMaterialParamFloatByTransform:405 SetGlobalDir:396 TriggerAudioV2:364
FixedMonsterRushMove:361 AddElementDurability:356 KillGadget:346 TurnDirectionToPos:343
DoWatcherSystemAction:335 TriggerSetVisible:318 ResetAnimatorTrigger:302 AvatarExitCameraShot:281
ReTriggerAISkillInitialCD:270 FireSubEmitterEffect:245 TryFindBlinkPointByBorn:244
AvatarCameraParam:242 RemoveVelocityForce:242 ClearGlobalValue:240 KillGadgetV2:237
FireHitEffect:230 DoBlink:228 TriggerSetRenderersEnableV2:225 ActCameraRadialBlur:224
TriggerHideWeapon:222 AddAvatarSkillInfo:218 TriggerAudio:218 ConfigAudioEventOp:211
SetAISkillCDAvailableNow:206 RemoveAvatarSkillInfo:191 PredicatedBySelectTarget:181
UseSkillEliteSet:181 TriggerSetRenderersEnable:179 CameraScreenEffect:172
AvatarExitFocus:170 AvatarEnterFocus:169 EnablePartControl:168 EnableGadgetIntee:166
DungeonFogEffects:163 EnableGadgetInteeMp:140 DoBlinkByGlobalPos:138 NotifyUI:137
SetPartControlTarget:135 TriggerSetPassThrough:127 AddChargeBarValue:118 FireAISoundEvent:112
EnableColliderByName:108 SetGlobalValueListV2:108 EnableHeadControl:107 SetAISkillGCD:107
ClearEndura:102 EnableHDMesh:100
```

Used by 10 to 99 abilities (143):

```text
AvatarEnterCameraShot EnableBulletCollisionPluginTrigger ShowExtraAbility ChangePlayMode
StartDither SetLockingV3Config SetPartScaleByTransform ChangePhlogiston KillMultiBullet
TriggerTaunt ControlEmotion AttachUIEffect EnableGadgetExtraButton FixedAvatarRushMove
SetExtraAbilityState TryFindBlinkPoint CopyGlobalPos RemoveEffect AttachModifierToParent
ClearLockTarget TriggerSkillEvent ResetAIAttackTarget SetExtraAbilityEnable SetVelocityIgnoreAirGY
TriggerCrystalLinkAbility ApplyCrystalModifier FireUIEffect ResetAIThreatBroadcastRange
AddVelocityForce DoActionsLocal EnableAIStealthy SetAIHitFeeling
TriggerNewElementReactionAttackEvent TriggerSetCastShadow CreateTile AddNyxValue ClearGlobalPos
SetArkheGrade SetChargeBarValue SetSkillAnchor SetBulletTrackTarget PushInterActionByConfigPath
SetCollisionPointToGlobalPos ChangeGadgetUIInteractHint EntityDoSkill
SetCurveProgressInfoToGlobalValue DoDiffActionToTargets SetAiCommandThreatTarget
SetTimeTrackEventNoteParamToGlobalValue Repeated SetEffectShaderStateMachineState
ApplyLevelModifier EnableAfterImage ShowUICombatBar RogueBallDamageByAttackValue ChangePlayModeV2
ForceUseSkillSuccess SetSpecialCamera EnableGadgetSpecialCamera RandomAction TriggerVehicleOff
TurnDirection ClearLocalGadgets RefreshUICombatBarLayout SendCameraScreenEffectTrigger
SetCameraEntityDampRatio VehicleSkillStart EnableRocketJump ReviveSpecialEnergy
DoActionByRayCastTarget SendDungeonFogEffectTrigger SetWeaponAttachPointRealName CallLuaTask
HideReminder ReportBuriedPoint SetGlobalValueList SetPosDistanceToGlobalValue
SetTargetNumToGlobalValue MPFireUIEffect RushMove SetCameraLockTime SetLightColorIntensity
SetNyxValue DummyAction TriggerAISkillCD DoActionByGlobalValue DoActionBySelectTargetsInShape
SetElementDurabilityToGlobalValue AttachModifierToAbility CopyGlobalValueList SetFollowMove
SetFollowMoveTargetType TPSToggleAimInput SetCanDieImmediately ActivitySkillShareCDStart
MPAttachUIEffect RemoveModifierByAbilityStateResistanceID SetEmissionScaler TPSFinishReload
AvatarSwitchStrafe DungeonFogSpecialEffectsV2 FireLineEffect FixedAvatarFlashMove RestartLCTrigger
SetAISkillCDMultiplier AvatarExitCurveMove SetAvatarHitBuckets
SumTargetWeightToSelfGlobalValue TriggerFaceAnimation GadgetRushMove MonsterChessTriggerSkill
ResetCamera SetNeuronEnable SightObstructDetect EnableEntityTouchHand SetSurroundAnchor
ForceTriggerJump GrapplingHookRushMove ModifyCurveBaseVelocity SectorCityManeuver ShowScoreText
IssueCommand SetEntityScale SetInheritVelocity SetNewElementReactionBaseDamageRatioParam
ShowClimateInfoDialog TriggerAttackTargetMapEvent AddFrequencyShieldCount FirmamentDeformSetLength
IgnoreMoveColToRockCol MPTriggerAttackEvent
NewElementReactionDamageByAttackValue SetCommandPos SetUICombatBarAsh TPSStartReload
PostStoryboardEvent ResetAIResistTauntLevel SetMaterialParamVector4ByTransform SetNeuronMute
SetNyxBarAnimatorTrigger ShowProgressBarAction TPSAvatarWeaponAimRaycast TriggerAISkillGroupCD
```

Used by 2 to 9 abilities (209):

```text
AddAISpecialAlertTemperature AddGlobalValueToTarget AttachBulletAimPoint AvatarQuickTransmit
ChangeShieldValue ChangeUGCRayTag EnableCrashDamage ForceUpdateEffect PlayerTransmitProtectAction
RogueBallHealHP SetPostProcessEffectParam SetSquadMemberCategory SetTargetAngleToGlobalValue
ShowCustomDamageText ShowDamageText SyncEntityPositionByNormalizedTime TriggerPlatformCurveMove
AttachLineEffect AvatarEnterCameraShotByDistance BroadcastNeuronStimulate ClearTile
DoWatcherSystemStageAction DungeonFogSpecialEffects ModifyVehicleSkillCD PhysicsAddForce
ResetBornPoint SendEffectTriggerToLineEffect SetGlobalValueByTargetConfigID
TriggerGadgetInteractive TryEndPluginMove VehicleParamMoveEnterDrop ActionsQueueOnMultiBorn
DestroyTile DisableAffectedByWorld GetHealAmountToGlobalValue
SetAnimatorParamToGlobalValue SetLunarisLevel SetSameElementCountToGlobalValue ShowTextMap
TriggerGadgetInteract TryTriggerTrampolineJump ActivityBreakoutClearSpawnedBricks
ActivityBreakoutSpawnBrickSuite ActivityBreakoutTeleport ChangeMoonOvergrowValue
ConfigAudioPositionedEventOp EnableImitationPushColliderName EnablePositionSynchronization
FireFishingEvent ForceAirStateFly GetDamage MonsterChessChangeLevel
PlayCutscene RegisterAIActionPoint ReleaseAIActionPoint RogueBallSplitBall
SetEffectPluginPlacementDetectValidLayer SetEffectPosCheckerArgument SetMPBParamFloat
SetUICombatBarSpark SetValueToTargetKey TriggerPhlogistonBarFocus TriggerVehicleOn
UpdateReactionDamage AddFavorabilityValue AvatarForceToSprintDashBS ChangeAvatarByQuest
DoActionByTargetElementType DrawPlaySetColor GetInteractIdToGlobalValue HideGadgetBubble
KillOldestGadget PhysicsAddTorque PlayEmoSync RogueBallAttack SetCameraForwardType
SetHitElementDurabilityToGlobalValue SetPartControlParam SetPoseFloat SetTargetCurveByBuffer
ShowGadgetBubble SpecialChangeAvatar StartAbsorb TPSMonsterRefreshAim TriggerTPSMonsterShootAudio
TriggerVoxelRockAttack TryDestoryIceCreature UnlockSkill UpdateWeatherWizardEnergy
ActivityDigV2ShowScoreJumpWord AddDamageShieldValue ChangeMagnetPower DrawPlayClearBrush
DrawPlayTriggerSave EnterLevelCurveMove FireGainCrystalSeedEvent ForceTriggerSprintBS HitAir
ModifyExtraSkillCD NotifyMagnetOccupiedTarget NotifyUIQte
ReflectBulletByCollisionPlugin SetAiCommandTarget SetGlobalValueByExtraInfo SetWeaponBindState
ShowMainPageCoverEffect TPSSupplyAmmo TriggerSetShadowRamp TriggerUGCGadgetMove
TryTriggerPlatformStartMove VehicleExitCurveMove ActivityBreakoutChangeWallLevel
ActivityBreakoutStop AvatarForceStopSprint CalcDvalinS04RebornPoint ChangeFollowDampTime
ChangeTargetGroupCameraTarget EnableAvatarMoveOnWater EnterCameraLock FireAfterImage
FireCustomMoveEffect FlushCurveMoveByStepInterval GetHorInputDirToTarget GetMaterialParamVector
MPFireEffect MPTurnDirection MonsterChessTryActiveArtifact MultiplyGlobalValue RogueBallKillGrid
SendEvtElectricCoreMoveEnterP1 SendEvtElectricCoreMoveInterrupt SetAvatarCanShakeOff
SetNearestPosIndexToGlobalValue SetShaderKeyword ShiftTransPlayerToCurve
SnezhnayaTrainChangeToNextGraph StartThrowInPlace TPSReportTempWeapon TriggerAbilityOnEntityReady
TriggerAuxWeaponTrans TriggerCountCheckEvent TriggerSpecialLevelEffect TryTriggerArcLightSpeedup
UpdateNewElementReactionOwner WidgetSkillStart ActTimeSlow ActivityDigV2GridDropEntity
ActivityFilmfestBallGameCreateColorAOE ApplyOrRefreshSameApplierModifier AvatarDoBlink
AvatarExitClimb AvatarExitViewBias BroadcastAttractNeuronStimulate ChangeColliderSurface
ClearAIRoute ClearPos ClearShareCD DoActionsByAbilityStartTriggerEvent DoTileAction
DoWidgetSystemAction EnableHitAutoRedirect FireEffectForStorm FireEventOnEntityReady FireMvMEvent
FirmamentCarEat FirmamentCarSpitOut ForceCancelAbsorbThrowGadget GetPos
GetStrafeStaminaToGlobalValue GuidePaimonDisappearEnd HideAimingUI MPFixedAvatarRushMove
ManipulateDiveStamina ManipulateStrafeStamina ModifySkiffPhysicsParam
MoonCrystallizeWaterResonance NeferScanNpcEvent PaimonAction PushDvalinS01Process PushPos
RefreshCycleDropSubfield RefreshEnviroTransitionRatios RemoveOldestUniqueModifier
RogueBallCollectExpBall SendDungeonFogSpecialEffectTrigger SendWeaponTrigger SetAimAngle
SetCombatFixedMovePoint SetCurrentScanMagnetIDToGV SetFlowerFieldRollerShaderValueByGV
SetGalleryInfoToGlobalValue SetGlobalPosByOffsetToTarget SetHitImpulseToGlobalValue
SetTeamIndexToTargetKey ShowAimingUI SpectacleBuildRecreateGadget StartGuideV2 SwitchLastTPSEquip
TPSAmmoBoxDispatch TPSCalcShotgunSpread TPSSetCoverPointAnimParam TeasureHuntMarkShow
TriggerGatherCollect TriggerInputActionCD TriggerLackPhlogistonAnim
TriggerMoonCrystallizeWaterResonanceBullet TriggerNyxInstant TryBuildIceCreature
TryFindMotionChangePosByBorn
```

Used by 1 ability (114):

```text
ActivityBreakoutChangeMirrorGroupPhaseIndex ActivityBreakoutLaunchBall
ActivityDigV2GridReplaceEntity ActivityFilmfestBallGameSpawnWave
ActivityFilmfestBallGameTriggerTeamBuff AddCurDamageLoan AddGlobalPos AttachEffectFirework
AttachIceCreatureEffectByGV AvatarEnterViewBias BYDSummon BrickMatrixSendHitEvent
CaptureAnimal ChangeResourceGlobalValue
CinePlayMixologyGadgetCustom ClearElementReactionInfo ClearMovingPlatformRef
ClearParamMoveVelocity CostAvatarSkillChargeCount DoActionBySelectTargetsInShapeV2
DoMonsterFixedJump DrawPlayTriggerLoad ElementAttachForActivityGacha ElementCubeEmitterFire
EnableAvatarFlyStateTrail EnableBodyControl EnableEntityTouchUIAction EnableHitAutoRedirectSpacial
EnableMainInterface EndLookAtCamera EnterMaglevCurveMove EnterZipLineCurveMove FireChargeBarEffect
FireEarlyWarningEffectForStorm FireEffectFirework FireMonsterBeingHitAfterImage
FireTeamButtonEffect FlushUnionPacket ForceCancelTeamAbsorbThrow ForceEnableShakeOffButton
ForceSyncAvatarAnimation GetDamageShieldRemainValue GetHPHealedToGlobalValue GridSetTargetByOffset
IceExcavationVoxelRockDestory IgnoreNextAnimSyncCompensation MPBlink MPDamageByAttackValue
MPTriggerBYDBullet MPTriggerBullet MoleMole.Config.ActCameraRadialBlur
MoleMole.Config.AttachAbilityStateResistance MoleMole.Config.AttachEffect
MoleMole.Config.AttachModifier MoleMole.Config.Predicated MoleMole.Config.SetGlobalValue
MoleMole.Config.TriggerAttackEvent MultiTargetGlobalValueCount NotifyNahidaTrigger
RecordElementReactionInfo RecordGlobalValue RefreshRainOccluder RegistToStageScript
RemoveOldestModifier ResetEnviroEular RunGM
SendDungeonFogSpecialEffectTriggerV2 SendIceCreatureEffectTriggerByGV SendUIEffectAnimator
SetAIRouteId SetAbilityPropertyToGlobalValue SetActivityMapMark SetAudioRTPC
SetAvatarElementTypeToGlobalValue SetAvatarSkillLevelToGlobalValue SetAvatarUncrouch
SetBoxColliderSizeToGV SetCalamityCrystalManagerState SetDvalinS01FlyState
SetEffectPluginPlacementDetectRange SetEntityCurveFollowInfo SetFirstPersonV2CameraForwardDampTime
SetFriendshipToGlobalValue SetGPUParticleSystemState SetKeepInAirVelocityForce
SetLayerAdditiveBaseLayerIndex SetMaglevScanPointToGV SetMaxMoonOvergrowPoint
SetMoonMirrorRTSclaeType SetMoonOvergrowBarAnimatorTrigger SetOrbitEntityCameraTarget
SetPaimonLookAtAvatar SetPaimonLookAtCamera SetPaimonTempOffset SetShaderGlobalParamVector4
SetSquadManagerFormationID ShowPenumbraGiveDialog ShowScreenEffect ShowSupportSkillReminderAction
SnezhnayaPlayerTrainSetSGV StartLookAtCamera StartPluginThrowMove StartThrowToTarget
SwitchPivotInMultiPivotCamera SyncToStageScript TPSGadgetShoot TPSTriggerSelectCoverPointAction
ToNearstAnchorPoint TriggerBoxColliderCutHole TriggerPlayerDie TriggerRemusCatReminder
TriggerSingleMagnet TriggerWidget WidgetHitTree
```

Obfuscated names, waiting for 018's name map (69):

```text
ACAJCCHJEDG ACPEIOBJLKD AELJBEHKFGP AFOGCJPEAGL AHBHONNBMPG AHHAGLJGKDD ANEGGLOPIGK ANFIEDNFIHO
APGFEGFJLBP BEBFCMEPOBN BHILLHFMPHG BHKHMEDGJGH CKOMHBJACLL CMIECJOHOKI DBGFNDFDIBF DFKBABGIPEH
DIADBHNCPGO DIAIPAGFECN DLLELNELENL DOGDPAOAJDI EHPLOGLPPAC EKEOKGEKGOG ENDHKAOAKJH ENJGNHAPPGP
FBADPIEFIBB FCLDMCPOCEG FEKAMHHBLLF FFDKGBFBFJM FKNNJLHBIOD FLPJCANGBNE FOKPKPIIFCG GAHLGCADCKO
GDNCKMCNDFA GNDGFLDIONL GNLJNLOMNGD HCPCNNBJEMK HDCGKAJPLBH HDEJPILECLE HIEDJBCNLJE HLHAODOBHPK
ICFEEMGMHCG IEHMBIICEJA IJMCEELGGIH INPLALHENKA IPCEGAOJJJC JACFKHFCKAL JDFKJFKCBNG JEEHAPJPNKK
JICGOIOFCNJ JJGLLDNNPMF JJJCOKPGFCC KEBEIINPIOE KFOCHCLOOPB KFPPDGEJMDG KHDEMEKNJOE KIBGAKKBNCL
KPDNPCOELPP LGEEAIEMKPK LGLMGMKLKEC LMFHAOAPGKG LNNMEHKICEK NEOKFIAIKPI OGEHDGGBAOJ OHICAGJPLED
OIDAEPDOMEP PDGILBJBOOA PICDKHFOLFE PILIKPJOGFP PJILCPCMPMG
```

#### Mixins, relay only (822)

Used by 100 or more abilities, with the count (52):

```text
AttachToGadgetStateMixin:4055 AttachToStateIDMixin:2885 AttachModifierToSelfGlobalValueMixin:2697
AttachModifierToGlobalValueMixin:2207 AttachToNormalizedTimeMixin:1409
AttachModifierToSelfGlobalValueNoInitMixin:1341 AttachToAnimatorStateIDMixin:1252
DoActionOnGlobalValueChangeMixin:888 CurLocalAvatarMixinV2:832 AttachActionToModifierMixin:736
AttachToPoseIDMixin:730 SteerAttackMixin:690 ShaderStateMachineSwitchMixin:689
AttachToMultiNormalizedTimeMixin:623 LocalAvatarsMixin:481 WidgetMpSupportMixin:458
AttachToAIAlertnessMixin:440 DoActionByElementReactionMixin:437 ServerUpdateGlobalValueMixin:405
ButtonHoldChargeMixin:327 WindZoneMixin:285 SwitchSkillIDMixin:283
DoActionByAnimatorStateIDMixin:272 AttachToGadgetStateMutexMixin:258 EntityInVisibleMixin:255
HideActionSlotMixin:231 OnAvatarUseSkillMixin:228 TriggerPostProcessEffectMixin:206
DoActionByStateIDMixin:199 StageReadyMixin:197 CurLocalAvatarMixin:184
AttachToAbilityStateMixin:182 AttachModifierToHPPercentMixin:181 ReplaceEventPatternMixin:176
SubTagScanEntityMixin:168 SpawnCameraStateMixin:166 AvatarChangeSkillMixin:162
RigidBodyFreezeMixin:153 CameraModifierMixin:150 TriggerWeatherMixin:150
AttachModifierToPredicateMixin:146 VelocityForceMixin:140 PlatformMoveMixin:133
SteerAttackTraceToPosMixin:133 ApplyInertiaVelocityMixin:130 ThinkIntervalMixin:127
CameraBlurMixin:120 BillboardV2Mixin:119 DoActionByEventMixin:115
AttachModifierToHPPercentMixinV2:112 DoActionByPoseIDMixin:111 ChargeBarMixin:104
```

Used by 10 to 99 abilities (189):

```text
EffectChangeAlphaMixin DoActionByTeamStatusMixin EntityDitherMixinV2 SkillButtonHoldChargeMixin
ShaderLerpMixin DoActionByKillingMixin CheckSubTagScanEntityMixin FollowMoveParamOverrideMixin
EntityDitherMixin OverrideCurveSpeedMixin FollowAttachPointEffectMixin ActivitySkillMixin
DisableMotionBlurMixin TriggerAudioMixin HomeworldEnterEditorMixin DiePatternSwitchMixin
LevelCurveMixin RejectAttackMixin ForbidSkillByIDMixin AttachSubEmitterEffectMixin
TileComplexMixin TimeTrackEventReceiverMixin LocalTeamTriggerMixin WidgetDisableMixin
PartMoveMixin SingleMagnetMixin SteerAttackTraceMixin AttachModifierToElementDurabilityMixin
RocketJumpMixin DoActionBySkillEventMixin TPSAttachModifierToCurWeaponMixin RejectAttackMixinV2
OverrideMassCapMixin ChangeLockTypeMixin DoActionByCreateGadgetMixin
OverrideCameraModuleParamMixin SetEntityScaleMixin DoActionByGainCrystalSeedMixin
SendPostionToShaderCutMixin ChangeControlledBulletMoveTypeMixin LevelCurveMoveGVMixin
ModifyCameraMaxDistanceMixin UIInteractMixin MapGVToAnimationClipTimeMixin SpacialSteerAttackMixin
DisableMainPageMixin EnableCharacterMoveOnWaterMixin HideTeamEnergyBtnMixin
AttachToElementTypeMixin DynamicCollisionMixin TimeTrackPlayerMixin ElementOuterGlowEffectMixin
ForbidAvatarIdleMixin DoActionByEnergyChangeMixin TalkStartMixin UseShootingConfigMixin
AttachModifierToGVListMixin LocalAttachToGlobalValueMixin RotationFollowCameraMixin
SyncGVToAudioMixin VehicleButtonHoldChargeMixin DisableChangeAvatarMixin DoActionByNyxInstantMixin
EntityNoPauseMixin TailListenerToMainCameraMixin ChangeColliderTagMixin
DoActionBySelfElementReactionMixin HideAvatarSkillMixin BillboardFixedMarkMixin
CollisionHelperMixin DoActionOnEquipOwnerAndEquipsReadyMixin LaserMixin
SetAnimatorLayerWeightMixin TDPlayMixinV2 ApplyModifierWithSharedDurabilityMixin
AttackHittingSceneMixin CustomSkillFieldMixin DoActionBySelfArkheReactionMixin
ElementConvertToChargeBarValueMixin InvisibleInTalkAndCSMixin SkillCanUseByLTMixin
ThrowGrapplingHookMixin ApplyCollisionMixin ChangeBillboardMixin ExcludeGravityMixin
ModifyNewElementReactionDamageMixin SetTrampolineAbilityMixin SwitchTargetFollowMoveMixin
TriggerResistDamageTextMixin WidgetUseableMixin AttachModifierToPhlogistonMixin
AttachToContextMixin AttachToDayNightMixin DoActionOnVehicleInteractPostMixin ShowMapBackMixin
ChangePhlogistonMixin FrequencyShieldBarMixin TriggerWitchTimeMixin
AttachToAvatarLogicMoveStateMixin AvatarCustomSkillAddMixin BulletMoveParamOverrideMixin
CameraShakeMixin HPDebtsMixin KeepAvatarBattleStateMixin OverrideBillboardAttachPointMixin
RaycastSelectTargetMixin RoundTripEffectMixin SimulateSteerInputMixin StreamingModifierMixin
SwitchVehicleSkillIDMixin AttachModifierToOpenStateMixin AttachToStateGroupNormalizedTimeMixin
AvatarSpecialMoveMixin EnergyCrystalTargetMixin GrapplingHookMoveStayInPlaceMixin
InfinitePhlogistonMixin MultiElementShieldUIMixin AbnormalClimateMarkMixin
AnimatorRotationCompensateMixin DoActionByAimMixinV2 ForbidAvatarFlyMixin
ModifyElementDecrateMixin PlayerChildGadgetHelperMixin SightObstructDetectMixin DoActionByAimMixin
AttachToEntityTouchPartMinxin AvatarColliderDisableMixin DoReviveMixin
EntityTouchHeadFollowMouseMixin InputActionHoldChargeMixin OverrideMonsterMoveSpeedRatioMixin
RemoveStaminaBasicCostMixin StarSuperconductorCheckFieldMixin UnitDurationMixin
VehicleSteerByCameraMixin AnimSpeedMultiplierMixin ChangeSnezhnayaFrigidVarMixin DisableUIMixin
GraffitiAnimatorMixin GrapplingHookMoveMixin PauseEffectMixin SIOHandlerMixin
SendFocusUINotifyMixin TriggerWidgetMusicGameMixin ActionPanelControllerMixin
CameraScreenEffectMixin CrossHairMixin NyxValueMonitorMixin SetVehicleStateToGlobalValueMixin
ShaderSetGlobalValueMixin TPSFireInputMixin TPSFireTriggerMixin TileAttackManagerMixin
WaterSurfaceEffectMixin ChairPointWatcherMixin ConnectLineMixin DisableRadarHintMixin
DrawPlayBulletHitMixin EnableNyxSwitchAvatarMixin EntityTriggerMixin
HittingOtherMixin IgnoreBulletAimPointMixin LaserReceiveMixin OverrideAvatarMoveSpeedRatioMixin
SelectedPointsMaskMixin ShootFromCameraMixin SwitchPlayModeMixin SwitchSkillIconMixin
TailListenerToContextEntityMixin AvatarForbidClimbMixin BroadcastGVMixin CameraLockingV3Mixin
ClampVehicleMoveVelocityMixin DisableNyxBarMixin DisableStaminaAutoRecoverMixin
DoActionByDamageReceivedMixin EnviroLerpMixin LocalAttachToTriggerCountMixin
OverrideAttachPointMixin PartFollowMixin PhlogistonAreaMixin ReceiveGVMixin
ScanEntitySubTagFilterMixin SetPlatfromAvatarNumToGlobalValueMixin SetSkillCanUseInStateMixin
TPSCombatBaseMixin TpsActivateCrosshairMixin VehicleRestrictMixin
```

Used by 2 to 9 abilities (321):

```text
AIPerceptionMixin AttachModifierToSelfSurfaceTypeMixin AvatarCountsMixin BlockTpsUIMixin
CameraCollisionMixin ChangeNyxValueMixin DoActionOnGlobalValueListChangeMixin
ForceCanDoActivitySkillMixin GadgetSpeechBubbleMixin MagnetEnergyFlowMixin
MapGVToEffectParticleSystemTimeMixin MapGVToRotationMixin MonsterLandMixin NyxStateMonitorMixin
OccupyChairMixin PlacementDetectEffectMixin PreloadAbilityMixin ResistSnezhnayaFrigidMixin
SetAvatarSkillTypeMixin SetPositionToShaderMixin TDPlayMixinV3 TimeTrackValueReceiverMixin
WatcherSystemMixin AirFlowMixin AttachModifierByNeuronMixin AttachModifierToSurfaceTypeMixin
AvatarLevitateMixin AvatarSkillReadyMixin AvatarSpecialMoveSubTypeMixin AvatarStrafeMixin
CanChangeAvatarAfterSkillMixin CloseForceFieldMixin DoActionByEntityKillMixin
ForbidAvatarJumpMixin ForbidAvatarSprintMixin ForceFieldPredicatesMixin GVPriorityMixin
GadgetUpgradeChainMixin OperateEntityMixin OverrideVoiceItemAttrMixin SetAnimStateMoveParamMixin
SitcomGripMixin SprayGunDriveMoverMixin VehicleFocusMixin VelocityDetectMixin
AvatarDummyPushColliderDisableMixin ClampAvatarMoveVelocityMixin DamageShieldBarMixin
EnableEnterLevelCurveMoveMixin EnergyCrystalSourceMixin IceFloorMixin IgnoreCollisionMixin
ListenMultiPlayerMixin MultiAvatarCountsMixin ScanEntityMixin ShaderLerpOverrideDurationMixin
ShowPriorityUIMixin StateLayersOverrideMixin TDPlayMixin TPSMonsterAimModifyMixin
UINotifyAttachToGlobalValueMixin AITargetChangeMixin ActivityBreakoutBossMixin
AttachModifierToFightPropMixin AttachModifierToUIMixin AttackCostElementMixin
CustomOuterGlowEffectMixin ElfViewListenerMixin EntityInCombatMixin EraseBrickActivitySubMixin
FlyGroundDistCheckMixin ForceShowNyxBarMixin GadgetUIInteractHintTextMixin
LevelTimeScaleControlMixin ListenCurveProgressMixin LunarisLevelLockMixin MuteElementViewMixin
OnAttackReceivedMixin OverrideCombatLockMixin OverrideRigibodyParamMixin PlayerUidNotifyMixin
RepeatedAttackEventMixin RocketJumpLimitMixin ScanEntityTagFilterMixin SectorCityManeuverMixin
SetGVToShaderParamMixin ShamanViewOwnerMixin SyncInputToAnimatorParamMixin
TPSGadgetCanBeLockByElectricGunMixin ActivityFungusV3Mixin AttachModifierToTargetDistanceMixin
AttachToWidgetStateMixin AvatarDiveMixin AvatarFollowRouteStateChangeMixin
AxisRotAgentOverrideSourceMixin BillboardMarkMixin BlockAvatarTurnMixin ChangeFieldMixin
ChangePickRangeMixin CheckScanEntityMixin DeathZoneMixin DoActionByCreateShieldMixin
ExtraClimbTagMixin FixedGrapnelMoveMixin ForceCloseToGroundMixin FreeHexenzirkelMixin
GadgetPhysicsControlMixin IgnoreExtraSurfaceMixin InLevelQTEMixin InterTriggerExtendMixin
ListenFallOnGroundMixin MonsterFixedWarpingMixin MonsterReadyMixin OverrideActionPanelStateMixin
OverrideHitImpulseMixin OverrideStickElemUIMixin OverrideTriggerParamMixin
SetAnimationPauseByAbilityStateMixin ShamanViewTargetMixin SkillDepotIdChangedMixin
StateAlwaysAnimateMixin SupportSkillMixin TPSBlockCoverMixin TemperatureGrowRateMixin
ActivityFilmfestBallBoxMixin AlignGlobalValueMixin AnimatorSpeedSyncMixin
ApplyOverrideAnimeGroupMixin AttachModifierToMultiHPStageMixin BlockAvatarSwimMixin
BulletSphereCastReflectColliderMixin BuoyantForceMixin CalamityCrystalHitMixin
ChangeMoonOvergrowMixin CheckVehicleVelocityChangeMixin DisableCombatMoveDropProtectionMixin
DisableVehicleTurnMixin DoActionByTargetsCountMixin EnablePluginMoveMixin
EnableSprintOnSurfaceTypeMixin EnableVehicleClimbMixin EnbreakStatisticMixin EnterSneakModeMixin
EntityDisplacementMixin GrapnelMoveMixin HitBoxFollowAttachPointMixin HitBoxOptimizationMixin
MultiplyMaterialsWithSequentialSubMeshMixin OceanCurrentOverrideParamMixin
OverrideGadgetMoveSpeedRatioMixin OverrideVehicleBodyTypeMixin PenumbraInteractMixin
PluginMoveAbsorberGadgetMixin RecordMovementToGlobalValueMixin ResetEntityPitchMixin
RetargetScanEntityIconMixin RogueBallShieldGVMixin ScaleVehicleMoveYawSpeedMixin
SetAnimatorParamByTargetMixin SetRendererParamMixin ShowMoonOvergrowBarMixin
SphericalWheelRadiusOverrideMixin SprayGunDriveWheelMixin StarSuperconductorFieldMixin
TPSEntityCanBeAimAssistMixin TpsAimButtonTriggerMixin TransparentSourceMixin
VehicleChangeSkillMixin VehicleStrafeMixin ActivityFilmfestBallGameMixin
AttachModifierToClimateMeterMixin AttachModifierToItemCountMixin AttachModifierToSquadNumberMixin
AttachModifierToTivatTimeMixin AvatarCustomSkillRegistMixin BlockActivitySkillFadeInMixin
CarpJumpSecondMoveMixin ChangeAvatarDitherCheckTransMixin ControllerTriggerEffectMixin
CustomBarMixin DamageStatisticsWithPredicatesMixin DisableForceEnterDiveMixin
DisableMonsterPickedUpMixin DisablePhlogistonBarMixin DisableSwitchRunAndWalkMixin
DoActionByRayTagMixin DoActionByShieldChangeMixin DrawPlayActivityEliminateMixin
ElectricCoreLineMixin ElectricCoreMoveMixin EmoSyncKeepDefaultMixin FindValidPointsByPointMixin
HPMapToShieldMixin IndicatorTargetMixin InputActionUseableMixin InteractTriggerAbilityMixin
LevelCurveOffsetMoveMixin ModifierApplierRecordMixin ModifyCameraAircraftParamMixin
ModifyHealMixin MoonOvergrowMonitorMixin NyxValueEndlessMixin OverrideEffectMeshMixin
OverrideVehicleTurnConfigMixin PeittaaScenePropInteractMixin PerformOperationMixin
ReplaceFaceAnimationMixin ServerFinishStageWatcherMixin SetForceWalkMixin SkillTypeDisableMixin
StreamingFollowCameraMixin SurfaceMoveEffectMixin TPSElectricGunAimMixin
TailListenerToContextEntitySphereDistanceMixin TpsUIMixin TriggerElementSupportMixin
VehicleSkillDepotChangeMixin WidgetCDSyncMixin WidgetPaintSeelieFakeBtnMixin AbsorbThrowMixin
ActivityDigV2BombSequenceMixin ActivityDigV2RegionListenMixin ActivitySkillVFXMixin
AddAvatarTalentMixin AddGlobalValueByAvatarHPChangeMixin ApplyLevelSettingMixin
AttachModifierToSelfGlobalValueAndTalkStateMixin AttachModifierToWeatherMixin
AttachToMonsterAirStateMixin AttackChainReceiverMixin AvatarClimbStaminaCostMixin
AvatarEnableFootIKStateMixin AvatarInDivableWaterMixin AvatarSpecialClimbMixin
AvatarSteerHorizontalMixin BeyondModifyVehicleMotionParameterMixin
BeyondPrivateHallEnterTrialMixin CalculateAIRouteLeftDistanceMixin CameraSetReflectionMixin
ChainKeepFollowMoveMixin CircleBarrageMixin CountCheckEventMixin CustomSkillAnimatorManagerMixin
CustomizeProgressBarMixin DamageShareMixin DisableCheckJamedOverMonsterMixin
DisableCineMachineMixin DisableShadowCacheMixin DisableTeamMoonOvergrowBarMixin
DitherByNormalBetweenCameraMixin DoActionOnTriggerStarSuperconductorFieldMixin
DrawPlayBoardUpdateMixin DvalinS01PathEffsMixin ElfViewControllerMixin EmptyActionSlotMixin
EnergyBarMixin EntityOverrideLodMixin FirmamentCarMixin FreeMoonPhaseMixin
GoldCarpDisperseFogMixin HPBarOverrideMixin HPCorrosionMixin HideTeamAvatarBtnMixin
HomeworldServerEventMixin HumanDragonCollabPickPhlogistonBallMixin
LocalAttachToNormalizedTimeMixin LunarisMixin ModifyNewElementReactionDamageCountMixin
MonopoleTrackObjectMixin MonsterAirMoveFollowAnimatorMixin MonsterDrownIgnoreLimboMixin
MoonCrystallizeWaterResonanceBulletMixin MuteHitEffectMixin NormalTrackAddForceMixin
NormalTrackObjectMixin NutcrackerPositionModifyMixin OnParentAbilityStartMixin
OverrideMoveCullingLevelMixin OverrideMoveEffectMixin OverrideScanEntityScoreConfigMixin
OverrideSelfScanEntityIconMixin OverrideShaderDataMixin OverrideTPSNormalCameraMixin
QuestDiscoverMixin RadarHintEffMixin RainOccluderThresholdMixin RecordElementReactionInfoMixin
ReverseInputMixin RollerCoasterGVMixin RollerCoasterStationMixin RoundTripSingleMagnetMixin
ScanEntityAnchorMixin SelectedPointRadiusOverrideMixin SelfAddDurabilityMixin
SetAnimatorAvatarIKMixin SetAvatarVehicleStateToGlobalValueMixin
SetEntityToEffectAnimatorParamMixin SetOverrideLocalBoundsMixin ShaderCutPlaneMixin
SkillHighLightMixin SkillLeftOverrideMixin SnezhnayaFrigidDisableResistMixin
SnezhnayaFrigidMuteMixin SpacialFloatMixin SpecialStateTimerMixin SpoutForceMixin SpringJointMixin
SquadManagerMoveMixin SteerAttackMoveMixin TPSInfiniteMagazineAmmoMixin
TPSSelectCoverPointMixin TPSTrackingDataMixin TornadoMixin TpsHideCombatBarMixin
TpsMonsterSniperAimMixin TreasureHuntMarkShowMixin TryEnterVehicleMixin TumbleweedMoveMixin
VehicleFlySpeedRatioMixin WallMagnetMixin ZipLineMixin
```

A listed mixin has no server code of its own, but the actions inside it still run on the server when
its client invokes them. `ChairPointWatcherMixin` lists one for sitting down and one for standing up:
the moon ship, gadget 73112062, goes to state 901 and back to 201 that way.

Used by 1 ability (235):

```text
AbsorbThrowGadgetMixin ActivityButtonHoldChargeMixin ActivityDigV2GridReplaceMixin
ActivityDigV2LevelManagerMixin ActivityFilmfestBallGateMixin ActivityFungusMixin
ActivityLanV3ShadowGameScreenMixin ActivityShowMarkMixin AddAvatarInCDMixin
AddSubTagScanEntityInAreaMixin AddTemporaryTpsWeaponMixin AirSpecialMoveSpeedRatioMixin
ApepFlatControlMixin ArcLightTrackDetectMixin AreaLevelOverrideMixin
AttachModifierByActivityGachaStageMixin AttachModifierToCostumeTypeMixin
AttachModifierToCurCutSceneMixin AttachModifierToDiveVolumeMixin
AttachModifierToFavorabilityValueMixin AttachModifierToFlyCloakTypeMixin
AttachModifierToOpenStateValueMixin AttachModifierToOrnamentMixin
AttachModifierToSelfGlobalValueAndTalkStateNoInitMixin AttachToPlayStageMixin
AttachToVehicleParamMoveStateMixin AttachToWeaponOverrideMixin AttackChainMixin
AttackReviveEnergyMixin AutoDefenceMixin AvatarAutoEnterSprintMixin AvatarCanNyxSwitchMixin
AvatarCloseFootPrintMixin AvatarCombatMoveSlipToAirMixin AvatarDieTeleportReviveMixin
AvatarFluidAgitatorMixin AvatarFocusParamOverrideMixin AvatarForbidClimbJumpMixin
AvatarInsideCabinEnvironmentMixin AvatarLockForwardFlyMixin AvatarOnSnezhnayaTrainMixin
AvatarSkillCanUseInAimMixin AvatarStrafeFuelMixin AvatarStrafeSetAirAimParamMixin
AvatarStruggleInteractionMixin AvatarZeroGravityMixin AxisRotSourceMixin BYDAISetMoveBackwardMixin
BYDElementOverrideMixin BYDOverrideAirflowFieldMixin BeyondForbidAIMoveMixin BlockVehicleSwimMixin
BoxClampWindZoneMixin BrickMatrixMixin CalSingleMagnetMixin CalamityCrystalGrowManagerMixin
CameraAdjustRadiusMixin CameraAdjustSphericalMixin CarContinuousPushMixin
CarVelocityDirectionChangeMixin CastScreenSpaceSphereMixin ChangeAttackModeBtnMixin
ChangeBillboardV2ShowStateMixin ChangeRendererMotionVectorMixin ChangeStaminaTypeMixin
CheckAvatarOnSingleMagnetMixin CheckGrapplingHookMixin CircularArrayEffectMixin
ClearSpecialEnergyOnRemoveMixin CollisionMixin CombatBillboardHPColorMixin DamageLoanLendMixin
DamageLoanPayMixin DamageSourceMixin DamageStatisticsByCustomRulesMixin
DamseletteMoonPhaseAreaMixin DeathReplaceEventPatternMixin DenyElementStickMixin
DigAttachModifierToTargetDistanceMixin DisableAllColliderMixin DisableAudioMixin
DisableMoveColliderInTalkAndCSMixin DisablePaimonMixin DisableSpecialChangeAvatarMixin
DisableTrampolineMixin DoActionByHourPassMixin DoActionByMultiAimMixin DoTileActionManagerMixin
DoodleMixin DummyMixin DvalinS01BoxMoxeMixin DynamicChangeToNextCostumeMixin
ElementCubeEmitterMixin ElementReactionShockMixin ElementViewExtraRendererMixin EmoSyncBanMixin
EnableCollisionCheckerMixin EnableManualOcclusionMixin EnableSprintInBlackMudMixin
EnableSyncFromTransformWithVelocityMixin EnterSceneLookMixin EntityAreaMixin EntityNoSteerMixin
EnviroFollowRotateMixin EscenarioMixin EscoffierFoodListenMixin ExtendLifetimeByPickedGadgetMixin
FirmamentCarPullMixin FirmamentDeformMixin FirmamentPaintMixin FishingAimParabolaMixin
FixDvalinS04MoveMixin FixedRushMoveDetectDynamicMixin FollowMoveForceAlwaysSwitchMixin
ForbidVehicleJumpMixin ForceBornByTargetToLargeScaleMonsterPointMixin
ForceBornByTargetToSelectedPointMixin ForceSetDiveCameraMixin ForceShowEntityBillBoardLevel
FreezeModifierIceApplierRecordMixin GadgetChargeMixin GrappleCannonMixin GrapplingHookPointMixin
GuaranteeAvatarLodMixin HomeworldTemporaryBgmMixin HpDownCountMixin IgnoreCollisionLayerMixin
IgnoreResetCameraToNormalMixin KeepAvatarRootSpeedMixin LaserNamedTransformColliderReceiverMixin
LerpPostProcessEffectParamMixin ListenWindZoneMixin
LocalActionAttachToTriggerMixin LockTransformOnKilledMixin LunarisLinkManagerMixin
LunarisLinkSubMixin MaglevScanPointMixin MagnetCarrierMixin MapGVToCurvePosRotMixin
MixedMagnetMixin ModifyBeHealByFriendshipMixin ModifyBeHitDamageCountMixin
ModifyBeHitNewElementReactionDamageCountMixin ModifyBeHitNewElementReactionDamageMixin
ModifyDamageCountAfterAmplifyReactionMixin MoleMole.Config.AttachModifierToSelfGlobalValueMixin
MoleMole.Config.AttachToStateIDMixin MoleMole.Config.InvisibleInTalkAndCSMixin
MoleMole.Config.ModifyCameraAircraftParamMixin MoleMole.Config.TriggerPostProcessEffectMixin
MonitorAITargetMixin MonopoleTrackManagerMixin MonsterCustomSkillAddMixin
MonsterCustomSkillRegistMixin MonsterLaunchMixin MonsterWeaknessBarMixin
MoonCrystallizeWaterResonanceMixin MoonMirrorEffectLayerMixin MoonMirrorGadgetMixin
MoonMirrorLayerMixin MoonShockDamageDelayMixin MovePlatformCameraCorrectionMixin
MultiBadmintonShootMixin MultiBadmintonShootMixinV2 NPCAliveListenerMixin NahidaAimNpcGatherMixin
NahidaHollowFlowerMixin NicoleClearMarkMixin NormalTrackManagerMixin NyxSwitchCDOverrideMixin
OnLevelTagChangeMixin OnNotifyAttachEffectMixin OnToggleElementViewMixin
OverrideCameraDitherAngleMixin OverrideChangeAvatarHeightLimitMixin OverrideDynamicResolutionMixin
OverrideEnviroParamMixin OverrideEquipElementBladeDataMixin OverrideFallSpeedLevelMixin
OverrideMoveTargetRelativeAngleMixin OverrideRigidbodyMoveAnimatorVelocityMixin
OverrideScanEntityIconMixin OverrideSpeedupFieldMixin OverrideSurfaceTypeMixin
OverrideTrampolineForceFieldMixin PlacementDetectTargetMixin PreloadPrefabMixin
RankedMatchTrainOverrideCurveSpeedMixin RedirectAttachPointMixin RejectArkheHitMixin
RelyOnElementMixin ReverseGadgetCurveMoveMixin ReviveDialogOverrideMixin RogueBallEmitterMixin
ScreenSpaceSphereOverlapMixin SetCachedShadowCascadeLevelMixin SetColorGradingCenterMixin
SetEntityToEffectAnimatorStateMixin SlimeBallShooterMixin SnezhnayaFrigidMixin
SpecialEnergyMonitorMixin SprayGunDriveSliderMixin StandbyShowcaseMixin
StarSuperconductorAddHurtDeltaMixin StarSuperconductorListenHitEventMixin StayInBornPlaceMixin
SteerAttackClothoidMixin SwitchAvatarArkheTypeMixin SwitchEffectByIDOnSelfGlobalValueMixin
SwitchRagdollMixin SwitchVehicleSkillIconMixin SyncRotationToAnimatorMixin
TPSCostPreparedAmmoMixin TPSGadgetShootMixin TPSSelectCoverPointByActionMixin
TPSSelectNormalPointMixin TPSSteerByCoverPointMixin TailListenerToStaticTransformMixin
TeamAvatarEatMixin TileAttackMixin TileComplexManagerMixin TpsActiveTempWeaponMixin
TpsShowHiddenCombatBarMixin TpsUIExpandMixin TpsWeaponElementUIOverrideMixin
TriggerBeHitSupportMixin TriggerEffectByOffsetRangeMixin TriggerSkillRadialBlurMixin
UIInteractOverrideMixin VehicleSpecialClimbMixin
WandererUnlimitedStrafeStaminaMixin WeaponAttachMixin WeightDetectRegionMixin
WidgetLightUpControlMixin
```

Obfuscated names, waiting for 018's name map (25):

```text
ALANFIMKEMJ BCBOFODIFIN BCJDIOHHNHP BIDLBKGPCFM BLNNJBFCLOO BPPJCCMJONH CKJHGFBPGCF DHFEOAKMPOO
EIEPEOEFDNN FEOKPPCNNDN GBFNENNJIBL GEHHPGLKECC GHFKNABJGLL IAJLMHAGKBO ILLIFONEJGN JHNDMJNEHHH
JJOOFMFOGOA KIJJBJEKELN LIFBJIECEDK MCEDBFOPFMO NADEKDMFFKG OCADMDHFOAI PFGMIELMENC PGGDOIHBPFA
POJNHNINLDH
```

#### Predicates, relay only (209)

Used by 100 or more abilities, with the count (19):

```text
ByTargetPositionToSelfPosition:967 ByHasModifier:914 ByTargetGadgetState:716 ByHitDamage:350
ByAnimatorFloat:329 ByHasTag:268 ByHasAttackTarget:251 ByEntityIsAlive:214 ByAnimatorInt:213
ByTargetType:192 ByTargetAltitude:185 ByIsLocalAvatar:148 ByAvatarIsHost:142 ByTargetWeight:141
ByLocalAvatarStamina:132 ByTargetPosToGlobalPosDistance:125 BySelfForwardAndTargetPosition:113
ByIsCombat:109 ByAttackNotHitScene:108
```

Used by 10 to 99 abilities (40):

```text
ByHitEnBreak ByTargetOverrideMapValue BySkillReady ByAnimatorBool ByHostOrGuest
ByAvatarInWaterDepth ByHitBoxName ByHitStrikeType BySceneSurfaceType ByAvatarWeaponType
ByHitImpulse ByAvatarInVehicleType BySceneLoaded ByEquipAffixReady ByCurrentSceneId
ByTargetIsGhostToEnemy ByHitElementDurability ByHasChildGadget ByGameTimeIsLocked ByIsInReconnect
ByAvatarElementType ByHitCritical ByGlobalPosToGlobalPosDistance ByBigTeamHasElementType
ByTargetHPValue ByCurrentSceneTypes ByIsTargetCamp ByEnergyRatio ByTargetInArea ByTargetElement
ByEnergy ByHasShieldV2 ByDieStateFlag ByStageIsReadyTemp ByFindBlinkPointSuccess
ByGlobalPosToGround ByDungeonSettled ByHitLevel ByAvatarBodyType ByTargetConfigID
```

Used by 2 to 9 abilities (16):

```text
ByScenePropState ByCurTeamHasFeatureTag ByInputDevice ByHasLevelTag BySummonTagValue
ByTargetRaycastVisiable ByCurTeamWeaponTypeSort ByGatherType ByItemNumber
ByLocalAvatarStaminaRatio ByBigTeamHasFeatureTag ByCurTeamElementTypeSort ByCurTeamHasElementType
ByBigTeamElementTypeSort ByCurTeamBodyTypeSort ByMonsterAirState
```

Used by 1 ability (15):

```text
ByBigTeamBodyTypeSort ByBigTeamHasBodyType ByBigTeamHasWeaponType ByBigTeamWeaponTypeSort
ByCurTeamHasBodyType ByCurTeamHasWeaponType ByElementReactionSourceType ByElementTriggerEntityType
ByEntityAppearVisionType ByHasShieldBar ByPlayerClimateType ByRaycast ByTargetInDefinedMonsterArea
ByTargetWeatherName ByTrampolineType
```

Obfuscated names, waiting for 018's name map (119):

```text
ACADJBPCJJI AEHBHLJCPJK AJHKNDFIBIC AKMCPNBGFFE ALBNFAKJEIG ALPEPLHMMNI ANHJOAIOEGF BANHPLJCJMF
BCDCMNPMGKA BKLPBDPNHDG BLIHHOCKMMK BLJMEICCEJN BMMPGDFFOKK BMNDABJGDHD BOLLGABFDOM CAGMLHEMKIP
CCAFPHLLIEO CCCBOFFALKI CFOBOLDCLGC CJJPEGMACNL DEKMHDDOFGB DHLLFMIOFPJ DJNEGBIPAOG DJOGOEOLECI
DKEPAFNOMHB DMEIHCLOHGE EDHCOKPBGCF EEEIGHPMHND EHDABODHNFL EIBKEGAFPIM EKDKHHNBIIE EKFEGIIACOL
EKHOKADNLPB EKNOCFCOBPB EKOBIHPGFLF FBNEAICGMBP FCFDDDOMDAB FEBCKFNGNOJ FHLDHHJENMG FKAGGFPDOFB
FNMBGHGADJK FPOPEIDMJFM GADFGAEINJP GDCNNLLNGJB GIAFMKCNGNB GICMKEIGKGN GJBODACBLKM GKDLBDGGAJP
GKFHHACDNGO GLADEGOCDKD GLPIGOJHCHJ HBBHADONLIE HCLIHGILBIE HHMFMANNBAO HIJNCJHBIGI HJMDIAKOPNP
HNAEJGGKBOM HOCMGDILALI IAEJDELADNO IAMKIOEEDMI ICIKPBJIDPA IFIOOADHOEF IFOKHKLJOBM IIBLGBPFELD
IKGHKOOFAKB IMAGOJACOBM IMGAGBKJMFO IOOMMCDALBB JANLMAIHOMH JCFEHPEIIDG JECPIKFHIKM JIBCHMGPKMN
JKHMGBKCMAA JMIBHAGJOGM KBCFANFBOJN KCEJFPMFNPF KJKCGJGKADI KKGAFDMCEPD KNBBENALOIB KOAODPGDAFO
KPCCADKEOCE LAFGMFOMHKK LAOGHDAIJLD LCAKNDDINIJ LEOGCOFLHFI LILEOFHCOJG LJMMPJLNJFJ LJPAPONOFIF
LJPMFDBMJMP LKBEMPGBDIG LMENPFMINMN LNMPHLBFHCE MAIFOIJIGLM MEDEDDBEHOG MGFFOFEPAKD MJMGHFJKAIG
MMIBOELBKMH MNJEOOIIIAP MOLJGOJFIBC MPAGICLJIHJ NHNEAKCPHAA NJNJHGLBHAO NONLKDFCOPP NPEONJCIOCA
NPGCHEENBFO OBIPGNCOKOK OBJKOLEBGKC OEPJMMFMBIA OIDCMBKHPHC OIHDPEEJLDB OLEJKJFOBPF PCBEHLKOHEP
PDIEBKDEADC PDLINJGOJJO PHNNEOGBDDK PIJINLPKMDC PJMJGCNGAAF PJPPEJJOPMO PKOLOJFCCIE
```

#### Other config families: born, direction, target selection, attack shape, misc (233)

Named (70):

```text
AvatarDisturberMove BornRandomFromCenter ConfigAbility ConfigAttackBox ConfigAttackCircle
ConfigAttackSphere ConfigAvatarStateIDInfo ConfigBornByActionPoint ConfigBornByAttachPoint
ConfigBornByCamera ConfigBornByCollisionPoint ConfigBornByElementPos
ConfigBornByFollowEffectOverPos ConfigBornByGlobalValue ConfigBornByHitPoint
ConfigBornByPredicatePoint ConfigBornByRushToPoint ConfigBornBySelectedPoint ConfigBornBySelf
ConfigBornBySelfOwner ConfigBornByStormLightning ConfigBornByTarget ConfigBornByTargetAimPoint
ConfigBornByTargetLinearPoint ConfigBornByTeleportToPoint ConfigBornByWorld
ConfigBulletMoveAngleByVelocity ConfigCombatBillboard ConfigDestroyByTargetSphere
ConfigDirectionByAttachPoint ConfigDirectionByAttackTarget ConfigDirectionByBackToHitBoxCenter
ConfigDirectionByCamera ConfigDirectionByDefault ConfigDirectionByEntity
ConfigDirectionByGlobalValue ConfigDirectionByGroundNormal ConfigDirectionByGroundNormalRange
ConfigDirectionByLookAtEntity ConfigDirectionByLookAtEntityFix ConfigDirectionByReflection
ConfigDirectionByRefraction ConfigDirectionByWorld ConfigGadgetIconBillboard ConfigLinerBulletMove
ConfigMonsterStateIDInfo ConfigNormalStateLayer ConfigProgressBillboard ForceCancelAbsorbThrow
GetHPPaidDebts MoleMole.Config.ConfigAbility SelectActionPointByAllAvatarsOrientation
SelectActionPointByAwayFromAvatar SelectActionPointByID SelectActionPointBySelfPos
SelectActionPointByTargetOrientation SelectActionPointByTargetPos SelectTargetsByChildren
SelectTargetsByChildrenEntityType SelectTargetsByEquipParts SelectTargetsByGrapplingHook
SelectTargetsByLCTrigger SelectTargetsByLCTriggerAll SelectTargetsBySelfGroup SelectTargetsByShape
SelectTargetsByTag SphereTileShapeInfo TriggerCurveCameraOffset TriggerCurveCustomCamera
TriggerOceanCurrentCameraOffset
```

Six of these sit in top-level action lists of the 7.2 pack: `AvatarDisturberMove`,
`ForceCancelAbsorbThrow`, `GetHPPaidDebts`, `TriggerCurveCameraOffset`, `TriggerCurveCustomCamera`
and `TriggerOceanCurrentCameraOffset`. `site.rs` numbers them as actions, so `NON_ACTION_TYPES`
leaves them out; adding them back shifts every later action id in the lists that hold them.

Obfuscated (163):

```text
ABLEKHNLCEE ADDLMMODHAA AHBFOPDDMPB AHFGHCHEPOI AHHALAIGBLH AHKGBOMGNKI AJDFHLJGBDB AJLDADKDJBN
AKGKDCFCPIG AKJGDLKLFHG AMKCKIGNCMA AOCMPAAIIEH BAFOBHDFFDB BAKGIANIDJH BCIKAHIJILD BDHJPDHHIDH
BEHPLDJAJND BIAPIALAPHF BJIDKLPGIJC BOGCCELKDGI CAADGNJLHKN CJDAECFKGGJ CJGGBFOPCHP CJLKIFAMOHE
CJNKDMFKAAE CNHEOEGIAPO DBKPPBCMECH DCEIJMHCPGH DCIDKNMJCLI DFBLPBGCNAE DJCKGHPFLIH DKNAJJDJPIB
DLJAPOOILJJ EAAKGBCMGIP ECIJFKLDIPB EDGIMCDNDKP EEFDEAPNDLL EFDAENKGHMM EIIDFNOJEFD EMOHNNNIDBL
EOCHDENDHJC EPIMDDFCJDB EPJMCOJBBMP FBHFMMJBBKJ FDKBECNBKKB FEEHLIMEOLD FEFBPNDLKND FFAECJLPHCG
FJJIOMELEMJ FMMFKMANAON FNCDMNFBGFE FNGLPHOJLLM FNLGOIJILPI FOAOIMBHGMD FPLBKICOFPE GBLKMJMIMDM
GCDGIMABJNM GEBALNBFLKI GFMNJNKIDFL GGFLLMBKNFC GNIAPFBHMIK GPCCHEEOOPO GPHCCDGFGDC GPHDOOBCIDJ
HAMCLHIEAAI HBCDHILLNDI HECELNJOHJM HHLBALHEGFB HIBEKJJAPBJ HIICFPFJAFE HMJJHHDAPMN ICECMPNJJOJ
ICODLMDKPBE IEABPHHEBPC IGNFIOGBHMN IHAEEBDNCEP IHJPKBKHGFA IIOCMFGOCIN IJIALHOBAAE IKCMFNABIIA
IMDNHDMNMBP IPBPFFNBEMC JADFABLHBEO JAKBLHFEKEE JDKGCDIMCDD JGDENBKBLLC JIEDALAELNI JJOPNHPBHIK
JLNICGPAKAA JMCHJCCNDFB JOICOMBLNLC KAFEDPAFMAK KBELLELIMPF KBMIIECNGKP KCANOOPEFND KGDLELFNJJI
KHBCMELAIKO KIAAJPGEOPL KJMDKGJEOLA KKCKIHBANAN KKGKIABNPKJ KKIBMLEMHCG KLAOAMGHEPE KMAIDAEOEPF
KMDLOLNMAGD KNMJKLKDBAN KOEEOIDIENB KOPAFIMFOBH KPJFLMMEFDM LACABJNHLJJ LBADNJMAMBF LBMBHHJPPBP
LCDNCEGFBHO LCIADDCGMPP LEJOJPPGINC LFLEGNGPOAL LGLPOIFPOAH LIEOMCOHHIC LIICLIAJCOB LJBLBMMBHPO
LLENILNLFAH LNHBJIOONDE LOGAPGJDCDA LOGMBLCLICK LPEJICOBGCF MFBGHKHFOPA MFHEBHIIHDH MGPHPBLNJJD
MIEJEDDBJAF MIMHFHCNIFC MJPKKJLCCPA MLNMEBCOGFL MLOBEDKHAGC MMOOLAGJPJK MPCJLJAIDAD MPLJGGJECEA
NALDPPKHEAI NBPNPCHACPC NCIEANHIKOL NEGJAGEADAO NFDNEDIPPEK NFEIICGLMAN NFLAOLGCFCE NKHCPMLKIPJ
NLIHHCFKEEB NOPKDFMNONK NPGLOKCAMNE OBGLCJFENKN OBHAOABGCGK OBHBPHLBGPI OBLCBFBDBBA OCCPIHMCOBG
OHIMLIBEACB OJKAGHOMALK OJNFPIDGPDO OLFDFCJLGNE OPBMGELHHAK PAHLHOFKGKI PBDBKANDGGI PDIGMOOFJED
PFPIFJDBHMP PJKMHJALMAE PNABDCCNCNF
```

## Tests

Unit tests:

- `dynamic.rs` (resources): `a_number_parses_as_a_constant`, `a_string_parses_as_a_key`,
  `an_array_parses_as_a_postfix_expression`,
  `an_unknown_operator_fails_the_parse_of_that_value_only`.
- `action.rs` (resources): `an_unknown_type_loads_as_other_with_its_name`,
  `an_unknown_type_keeps_its_raw_object`, `an_unknown_type_keeps_its_nested_action_lists`,
  `a_type_tag_after_other_fields_still_dispatches`, `heal_hp_params_accept_number_string_and_list`,
  `action_kind_from_type_round_trips_every_server_kind`.
- `exec/mod.rs`: `a_second_executor_for_one_kind_fails`,
  `an_action_without_executor_is_logged_once_per_world`,
  `an_invoke_triggered_action_skips_its_predicates`, `a_server_hook_action_checks_its_predicates`,
  `an_unimplemented_predicate_is_false`, `an_executor_error_becomes_a_fail_reason`.
- `values.rs` eval with these configs: `heal_amount_expression_multiplies_point_two_by_the_key`
  (`[0.2, "HealAmount", "MUL"]` with `HealAmount = 100` is 20), `a_malformed_expression_is_zero`.
- Special energy: `actions/skill.rs`
  `a_special_burst_start_spends_the_whole_gauge_unless_it_is_free`; `meta.rs`
  `a_special_energy_delta_moves_the_gauge_within_its_size`; resources
  `a_skill_row_reads_the_scrambled_special_energy_keys`,
  `skill_start_reads_the_scrambled_energy_ratio`; open-shen-types
  `special_energy_codes_match_starlight`; 042's and 056's tests named in their Progress.
- `actions/hp.rs`: `heal_hp_sums_every_amount_field`, `heal_hp_applies_heal_bonuses_unless_ignored`,
  `lose_hp_without_lethal_stops_at_one`, `kill_self_with_duration_waits_for_the_timer`,
  `heal_hp_does_nothing_under_lock_heal`, `attack_by_energy_skips_an_invincible_target`.
- S4 executors: `modify_damage_mixin_changes_the_recomputed_damage`,
  `a_modify_damage_mixin_skips_an_attack_tag_it_does_not_list`,
  `a_listed_damage_mixin_with_an_unread_key_keeps_the_client_damage`,
  `a_modify_damage_count_mixin_keeps_the_client_damage`,
  `a_7_2_damage_mixin_without_a_3_4_hook_keeps_the_client_damage`,
  `a_shielded_defender_keeps_the_client_damage`, `monster_defend_zeroes_a_hit_the_client_blocked`,
  `an_unknown_element_code_keeps_the_client_damage`,
  `an_attack_through_a_modifier_keeps_the_client_damage`,
  `modify_be_hit_damage_adds_to_the_attack`,
  `modify_be_hit_damage_reads_neither_damage_percentage_nor_true_damage`,
  `clamp_damage_received_caps_at_a_max_hp_ratio`, `the_attack_resolves_from_the_hit_ability_site`
  (`exec/damage.rs`); `by_attack_tags_matches_a_listed_hit_tag`,
  `by_attack_type_matches_the_hit_attack_type`, `by_hit_element_matches_the_hit_element_name`,
  `by_element_reaction_type_reads_the_reaction_of_the_hit_tag` (`exec/predicates.rs`);
  `mute_and_rock_ratio_properties_land_in_damage_props` (`props.rs`).
- `actions/elem_ball.rs`: `six_base_energy_makes_two_particles`,
  `twelve_base_energy_makes_four_particles`, `twenty_one_balls_spawn_nothing`,
  `all_energy_items_read_param_index_zero`,
  `big_world_only_balls_are_not_spawned_in_a_dungeon`, `an_invalid_rotation_spawns_nothing`;
  on the real pack, `the_logged_7_2_tap_invoke_starts_the_anemo_traveler_skill_on_the_pack` and
  `the_strike_drop_ball_modifier_drops_anemo_particles_on_the_pack`.
- `actions/skill.rs`: `an_energy_skill_start_clears_energy`,
  `skill_start_deducts_stamina_by_cost_and_ratio`.
- Skill cooldowns: `actions/cooldown.rs`
  `a_skill_start_queues_the_rows_cooldown_from_the_player_clock`,
  `a_start_inside_the_cooldown_queues_one_more_charge`,
  `the_cd_minus_ratio_shortens_within_its_row_unless_the_skill_ignores_it`,
  `a_skill_outside_the_depot_queues_no_cooldown`,
  `modify_avatar_skill_cd_changes_every_skill_sharing_the_cd_slot`,
  `modify_avatar_skill_cd_by_slot_scales_the_oldest_charge_and_drops_one_cut_to_zero`,
  `a_granted_modify_skill_cd_talent_scales_and_shortens_the_skills_cooldown`,
  `a_modify_skill_cd_talent_for_another_skill_changes_nothing`,
  `a_modifier_count_invoke_changes_the_skills_oldest_charge_by_its_delta`,
  `a_modifier_count_invoke_for_a_skill_outside_the_depot_changes_nothing`,
  `a_share_cd_skill_start_takes_the_skill_rows_share_cd_once_per_charge`,
  `clear_share_cd_frees_the_share_cd_of_the_entitys_player`; open-shen-ecs `seam.rs`
  `a_settle_drops_each_charge_already_over_and_moves_the_start_past_it`,
  `the_left_time_counts_every_queued_charge_from_the_clock_and_its_lead`; resources
  `a_skill_row_reads_its_cooldown_columns_and_the_scrambled_share_cd_id`,
  `depot_skill_slots_follow_the_init_order`,
  `the_skill_cd_actions_read_their_fields_and_the_scrambled_share_cd_id`,
  `modify_skill_cd_reads_its_skill_and_both_changes`,
  `modify_skill_cd_by_modifier_count_reads_its_skill_and_delta`; 043's
  `a_cleared_share_cd_passes_at_once_and_keeps_the_others`; player-core
  `skill_cooldowns_with_the_preserve_time_left_round_trip_and_shorter_ones_drop`,
  `a_cooling_skill_is_listed_with_its_passed_time_and_charges`,
  `a_costume_change_sends_the_avatars_cooling_skills`.
- `actions/values.rs`: `set_override_map_value_is_visible_in_the_sync_state`,
  `copy_global_value_copies_between_entities`,
  `a_random_override_value_outside_the_range_is_refused`,
  `get_fight_property_writes_global_override_and_sgv`.
- `actions/debt.rs`: `add_hp_debts_raises_the_debt_by_value`,
  `reduce_hp_debts_lowers_it`, `a_debt_action_on_a_monster_does_nothing`.
- `mixins/debt.rs`: `switch_heal_to_hp_debts_turns_a_heal_into_debt`,
  `a_non_matching_heal_tag_heals_normally`, `the_switch_payload_decodes_amount_and_tag`,
  `limit_hp_debts_by_tag_sets_and_clears_the_cap`.
- `mixins/stamina.rs`: `cost_stamina_mixin_deducts_on_each_invoke`.
- `actions/tag.rs`: `change_tag_adds_and_removes_entity_tags`.
- `actions/cook.rs`: `request_escoffier_food_emits_ability_cook_requested_for_the_avatar`,
  `request_escoffier_food_on_a_gadget_names_its_owner_avatar`,
  `request_escoffier_food_without_an_avatar_emits_nothing`.
- `actions/item.rs`: `use_item_requests_the_item_from_the_avatars_player`,
  `use_item_aimed_at_another_entity_requests_nothing`,
  `use_item_on_a_non_avatar_requests_nothing`.
- `mixins/shield.rs`: `a_dropping_avatar_shield_emits_shield_absorbed`.
- `predicates.rs`: one test per S1 predicate, named for its rule
  (`by_target_global_value_compares_with_the_compare_type`, `by_not_inverts_its_child`,
  `by_has_element_reads_the_aura`, ...).
- `talent.rs`: `modify_ability_adds_param_delta_from_the_row`,
  `modify_ability_ratio_multiplies_the_special`, `unlock_talent_param_sets_the_param`.
- `tests/inventory.rs` (ignored by default, needs a pack): `server_kind_counts_match_the_7_2_pack`
  (asserts the family counts in Data so a pack change is noticed),
  `every_typed_kind_in_the_7_2_pack_parses` (each typed struct against every use in the pack).

In-game checks live in `docs/CATALOGUE.md` (7.6 to 7.18, and 4.5 and 4.6 for the gadget
side) under the feature each proves:

- `exec/actions/hp.rs`: CMB-104.
- `exec/mixins/debt.rs`: CMB-67, CMB-69.
- `exec/actions/elem_ball.rs`: WLD-255, CMB-48.
- `exec/actions/skill.rs`: CMB-50.
- `exec/mixins/stamina.rs`: CMB-55, CMB-59, and CMB-44 for the drown at zero.
- `exec/mod.rs`: WLD-264, CMB-113 (the on-kill gadget, 048's executor).

## References

- hk4e-sources: `gameserver/src/ability/config_impl/ability_config_impl_mgr.cpp` (the
  registration of every server-executed kind), `gameserver/src/ability/ability_comp.cpp`
  (`commonInvokeEntryDispatch`: invoke sites run without predicates),
  `gameserver/src/ability/config_impl/config_ability_action_impl.cpp`
  (`*Impl::doAction` delegating to `AbilityComp::*Handler`),
  `gameserver/src/ability/config_impl/config_ability_mixin_impl.cpp`,
  `gameserver/src/ability/config_impl/config_ability_predicate_impl.cpp`,
  `gameserver/src/ability/config_impl/config_talent_mixin_impl.cpp`,
  `gameserver/src/ability/ability_comp.cpp` (`generateElemBallHandler`, `healHPHandler`,
  `calcHealHpAmount`, `notifyClientBeingHealed`, `evaluatePredicates`),
  `gameserver/src/ability/ability_mixin.cpp` (server mixin classes such as
  `AbilityCostStaminaMixin::handleMixinInvokeEntry`),
  `hk4e_data/src/json_data_auto/ComponentDefines/Ability/` (generated config classes).
- Grasscutter: `src/main/java/emu/grasscutter/game/ability/actions/` (18 action handlers, the
  annotation registry in `AbilityManager.registerHandlers`),
  `src/main/java/emu/grasscutter/data/binout/AbilityModifier.java` (action enum, the client-side
  view of the families), `src/main/java/emu/grasscutter/data/common/DynamicFloat.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/ability/actions/` (46 actions for 7.2),
  `src/main/java/emu/grasscutter/game/ability/mixins/`,
  `src/main/java/emu/grasscutter/game/ability/PredicateEvaluator.java` (and its per-character
  helper classes, the pattern this plan avoids).
- Starlight (kitkat-multiverse), 7.0 evidence: `Game/Starlight.Game.Ability/Handlers/Actions/`
  (`AddHPDebtsHandler.cs`, `ReduceHPDebtsHandler.cs`, `HpDebtActionHandler.cs`,
  `HealHPHandler.cs`, `GenerateElemBallHandler.cs`, `CreateGadgetHandler.cs`,
  `GadgetActionHelpers.cs`, `GetFightPropertyHandler.cs`, `SetGlobalValueV2Handler.cs`,
  `SetRandomOverrideMapValueHandler.cs`), `Game/Starlight.Game.Ability/Handlers/Mixins/`
  (`SwitchHealToHPDebtsMixinHandler.cs`, `LimitHpDebtsByTagMixinHandler.cs`).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_ability.proto` (`AbilityActionGenerateElemBall`,
  `AbilityMixinCostStamina`, the other action and mixin payloads), `cmd_fight.proto`
  (`EvtBeingHealedNotify`).
- animegamedata2: `BinOutput/Ability`, `BinOutput/Talent`,
  `ExcelBinOutput/MaterialExcelConfigData.json` (`ITEM_USE_ADD_ELEM_ENERGY` params: element, same,
  other).

## Tasks

- [x] Resources: `dynamic.rs` parse tests, then `DynamicFloat`.
- [x] Resources: `action.rs` typed params for the built server kinds, `Other` with its
  `ConfigTypeName` for the rest; `site.rs` numbers every 7.2 file's sites, pinned by the real-pack
  inventory test.
- [x] Resources: `predicate.rs` (the 16 S1 kinds). `talent.rs` is not built: `ModifyAbility` and
  `UnlockTalentParam` landed with the talent params (11:51:21 entry); `UnlockControllerConditions`
  stays `Other` (no official server effect, 044); `ModifySkillCD` is a 017 `TalentMixin` variant (11-24-2026).
- [x] Resources: time the 7.2 load and record it here; count gadget, monster and level configs
  for the five kinds absent from ability files. A debug test build loads the whole 7.2 pack in
  9.4 s and the ability area alone in 7.7 s; `AddServerBuff`, `ResetAbilitySpecial`,
  `ResetClimateMeter`, `SetLogicStateValue` and `AddLogicStateValue` appear in no 7.2
  `BinOutput` file, gadget, monster and level configs included (17:43:52 entry).
- [x] Resources: the `ActionKind` and `MixinKind` variants 048 and 049 wire executors to
  (`ServerLuaTriggerEvent`, `CreateGadget`, `CreateMovingPlatform`, `Summon`,
  `KillServerGadget`, the equip part triggers, `ServerCreateGadgetOnKillMixin` and the other
  gadget mixins), with `MixinHooks::on_owner_killed` and `owner_killed` for the death path.
- [x] `exec/mod.rs`: tests, then the tables, registration and `run_site`, wired to 044's
  `dispatch`.
- [x] The server trigger path as official 3.4 runs it: `ConfigAction.target` and `predicates`
  parsed, mixin add and remove hooks, `run_predicates`. `exec/target.rs` and
  `Trigger::ServerHook` are not built: official resolves no action target on the server
  (11:51:21 entry).
- [x] `predicates.rs`: S1 predicate tests, then implementations.
- [x] S1 actions built: `HealHP`, `LoseHP`, `AvatarSkillStart`, `ReviveElemEnergy`,
  `ReviveStamina`, `DeductStamina`, `SetOverrideMapValue`, `DebugLog`, `ServerMonsterLog`,
  `ReviveAvatar`, `ReviveDeadAvatar`, and `ChangeGadgetState` from world-gadget.
- [x] S1 actions: `AddServerBuff` on an avatar target. `KillSelf`, `GenerateElemBall`,
  `EquipAffixStart`, `AttackByEnergy`, `SetCrashDamage`, `GetFightProperty`, `SetGlobalValueV2`
  and the other value actions are built.
- [x] Skill cooldowns (design above): `SkillCooldowns` in the seam, the `AvatarSkillStart`
  cooldown start, `ModifyAvatarSkillCD`, `AvatarShareCDSkillStart`, `ClearShareCD`, the save in
  player-core's `AvatarBin` and the `skill_map` and `AvatarSkillInfoNotify` sync;
  `ModifySkillCDByModifierCountMixin`, unguarded (11-24-2026).
- [x] S1 actions left (`RemoveServerBuff` built, 11-23-2026 22:26:48 entry;
  `AvatarShareCDSkillStart` built, 11-24-2026 entry; `CopyGlobalValue` built, 11-24-2026
  13:38:50 entry): `SetSystemValueToOverrideMap`, `SetCrystalShieldHpToOverrideMap` and
  `SetOvergrowDamgeToGlobalValue`. Built: `crates/open-shen-world-gadget/src/system_value.rs`,
  registered in its `lib.rs`.
- [x] Special energy (design above): the fight props, the skill row keys, the gauge in `Base`,
  `add_special_energy` and `clear_special_energy`, the `AvatarSkillStart` spend, save and
  restore, the `energy` command (034).
- [x] Special energy: argument 25 and its payload in the protocol (base, and v72 at field 5),
  and the `ABILITY_META_ADD_SPECIAL_ENERGY_VALUE` arm in `meta.rs`.
- [x] S1 mixins: the `CostStaminaMixin` invoke.
- [x] S1 mixins: `ReviveElemEnergyMixin`, the five shield mixins, `AvatarCombatMixin` writing
  `InCombat`, `AvatarSteerByCameraMixin` (stamina hold only) and `DebugMixin`.
- [x] Talent mixins: tests, then implementations. `ModifyAbility` and `UnlockTalentParam` landed
  with the talent params (044's `grant.rs`); `UnlockControllerConditions` stays `Other` (no
  official server effect, 044); `ModifySkillCD` built in `actions/cooldown.rs` ("Skill cooldowns"), used by eight 7.2 talent configs
  (Amber, Barbara, Bennett, Kazuha, Razor, Tartaglia, Yun Jin, the Geo traveler) (11-24-2026).
- [x] HP debts: `actions/debt.rs` tests and executors through `HpDebtHooks`, and the `HealHP`
  hook for avatars.
- [x] HP debts: `mixins/debt.rs` tests, then `SwitchHealToHPDebtsMixin` ahead of the `HealHP`
  hook and `LimitHpDebtsByTagMixin`.
- [x] Record the in-game items in `crates/open-shen-world-ability/INDEX.md`; run the full gate.
- [x] S2: `exec/lua.rs` types, then `ServerLuaCall` (the `AbilityLuaCall` intent;
  `ExecuteGadgetLua` is 053's), and `ChangeTag` with `EntityTags`. The gadget, group and monster
  kinds are tasks of 046, 048 and 049, registered from their crates.
- [x] S2: `ServerFinishWatcherMixin` on `on_owner_killed`, as official
  `AbilityServerFinishWatcherMixin::onKill`: a monster only, not a `Disappear` kill, its
  predicates on the killer with the kill's attack tag, then `WatcherProgressAdded { uid,
  watcher_id }` per engaged player, which 032 routes to 061's `add_raw` (one step, as official
  `tryAddWatcherProgress`); `MixinKind::ServerFinishWatcher` with `FinishWatcherParams`, the
  executor in world-gadget's `monster/watcher.rs`.
- [x] `exec::owner_killed` runs on world-combat's `CreatureDied` through world-gadget's
  `ability::on_creature_died`, its sole subscriber, registered before world-gadget's death
  handlers (which despawn the actor). World-ability must not subscribe `owner_killed` itself, or
  every `on_owner_killed` hook runs twice per death and each on-kill gadget spawns twice.
- [x] S3 `RequestEscoffierFood` emitting `AbilityCookRequested` (`actions/cook.rs`) and `UseItem`
  requesting `UseItemFromAbility` (`actions/item.rs`). 053 has the Lua intent
  (`exec::lua::AbilityLuaCall`, no result type); 032 and 068 already name the
  `AbilityCookRequested` shape. The seam routes for both are 032's, built (`intents.rs`,
  `craft.rs`); `ability_cook` refuses until 068 recovers the 7.2 rule.
- [x] S3 `CallPlayerSnezhnayaTrain` emitting `PlayerTrainCalled` (`actions/train.rs`), raised by
  the game seam as the quest's train call (059's `CALL_PLAYER_TRAIN_IN_RANGE`).
- [x] The Snezhnaya train gadget ("Snezhnaya trains"): its state in the appear, the call request
  24039 and the action's body bringing the caller's train, the 27003 state notify
  (world-gadget `snezhnaya_train.rs`, resources `excel/snezhnaya_train.rs`).
- [x] S3 `CaptureAnimalByAvatar` emitting `AvatarCaptureRequested` (`actions/capture.rs`), which
  072's seam settles as Linnea's own catch (FEA-385, 059's `AVATAR_CAPTURE_ANIMAL`).
- [x] S3 `ChangePhlogiston` emitting `PhlogistonChanged` (`actions/phlogiston.rs`), which the
  game seam applies to `CurPhlogiston` (055, ACC-305).
- [x] S3 climate on 039's `ClimateMeter`: `AddClimateMeter`, `ResetClimateMeter` and
  `ResistClimateMixin` (the resist list and official `calcTotalClimateMeterResistRatio`, which
  039 reads as 1 until then); with them, 022's `climate_meter` can default on.
- [x] S3 `ChangeEnviroWeather`, blocked on a 039 climate setter on a scene's weather area (official
  `setAbilityClimateType` and `setTransDuration`, then the notify with `trans_duration`); the
  executor then resolves the area as its catalogue row says.
- [x] S4 in M3 behind `recompute_damage`: `ModifyDamageMixin`, `ModifyBeHitDamageMixin`,
  `ClampDamageReceivedMixin` and the hit predicates, tests first, with 043's `recompute.rs`.
- [x] S3 Snezhnaya frigid ("Snezhnaya cold"): `ChangeSnezhnayaFrigidVarMixin`'s argument 161
  tick, `ResistSnezhnayaFrigidMixin` and the world area attach (`area.rs`), built on the wiki's
  rates and fallbacks; the confirmed rules stay server data (079 "Snezhnaya frigid").
- [x] S4 left (`ModifyAvatarSkillCD` and skill cooldown tracking built, 11-24-2026): the
  shield damage side and `ShieldAbsorbed` (`ElementShieldMixin`'s side built in R7, the elite
  and global main shields in R8, the global sub shield, the heal by absorbed damage and
  `ShieldAbsorbed` on 11-30-2026). Not built, by design: the resistance actions change nothing
  until this server adds a modifier itself, and the damage mixins 7.2 hides a field of keep the
  client number until client recovery names their keys (CMB-32's in-game check).
- [x] M8 for 043's server-side reactions, tests first: `exec/damage.rs` fills
  `DamageHooks.hit_source` (official `fromClient`'s ability and modifier lookups, on every hit,
  not behind `recompute_damage`), and `LoseHP` and `AttackByEnergy` put their ability on
  `HpChange.ability`, as official `loseHPHandler` and `attackByEnergyHandler` fill
  `ChangeHpContext::ability_wtr`.

## Open questions

- Skill particles: no 7.2 gate trace has the client apply an avatar-sourced modifier
  (`DropBall_Base_1` of `Avatar_Player_UziExplode_Strike_01`) to a hit monster, so no
  `GenerateElemBall` invoke ever arrives. Both server-side candidates are fixed on
  `fix/world-combat-forward-raw-invokes`: the `EVT_BEING_HIT` echo keeps the `AttackResult` and
  hit-effect fields the 7.2 dump does not name (unknown fields kept, origin-tagged, carried
  through the gate hop), and 7.2 monsters get `Unique_AbilityCrash` and their config
  `Abilities` from the `nonHumanoidMoveAbilities` list (044). What remains is the in-game run
  after that branch lands. Answered (7.2 gate traces): the client
  sends `DropBall_Base_1` and `_2` and their `GenerateElemBall` on the caster avatar, not on the
  hit monster, and the server dropped the particles each time (Progress, 11-28-2026 15:20:00).
- Official `generateElemBallHandler` parses the body as `AbilityActionGenerateElemBall` whatever
  the argument, so a 7.2 ball payload sent under `ABILITY_NONE` (as the `AvatarSkillStart` at
  131603 is) would still spawn. Ours reads only the typed payload: a raw body is in the client's
  numbering (7.2 puts `pos` at 10, `rot` at 11), and reading it in the game server needs that
  version's codec, which 001 rules out ("the game server never sees a client version").
  Answered (human, 11-21-2026): it stays unread until a 7.2 session shows one.
- Does the 7.2 client's damage formula read the area level `AreaLevelOverrideMixin` overrides?
  Partly recovered (Progress, 11-27-2026 and 11-28-2026 16:55:00): the reaction level
  coefficients read it, and so does `SetSystemValueToOverrideMap` (`ElementLevelCo`, level -1),
  whose values the attack damage of 860 7.2 abilities reads; its other readers are not traced.
  Until answered, a hit whose actor's team entity holds it keeps the client's damage number. The
  override itself is modelled (CMB-33, 11-30-2026): `SetSystemValueToOverrideMap` and the
  overgrow level read it.
- `SwitchHealToHPDebtsMixin`'s invoke payload: the 7.2 dump has no message for it, and the
  layout read (field 1 float amount, field 2 string tag) is Starlight's 7.0 one. Is it the 7.2
  layout, and does the client send this invoke on top of the `HealHP` the server already
  converts (which would add the debt twice)? Until answered, a switch holding a heal tag check
  ignores its invoke and converts only through `HealHP`. Answered (human, 11-28-2026): "Static
  client recovery or client trace. Investigate which is proper behavior". Static result
  (Progress, 11-28-2026 17:20:00): the 7.2 invoke argument enum has no entry for this mixin, so
  no typed 7.2 payload exists; the conversion through `HealHP` stays the only path, and whether
  the client sends an untyped entry for it is left to the live trace written there. Settled by
  that trace (Progress, 11-28-2026 18:12:00): the built behaviour stands.

- Special energy: does the 7.2 client draw Skirk's and Mavuika's gauge from its own
  `ReviveSpecialEnergy` deltas, or from the server's `CUR_SPECIAL_ENERGY` after its
  `ABILITY_META_ADD_SPECIAL_ENERGY_VALUE` (sent `ONLY_SERVER`, which reads as a request)?
  Assumed meanwhile: the server applies each delta and sends the new value back, as it does
  for elemental energy; the in-game checks show whether the gauge then jitters.
  Answered (human, 11-28-2026): keep the echo, as built; CMB-52's in-game check verifies it.
- `AvatarSkillInfoNotify` on a full entry: the human ruled "follow official exactly (after
  PlayerGameTimeNotify)" (11-24-2026), asked about the send at each avatar's add, which the
  scene init rows already replaced. The seam's repeat at `PostEnterScene` is not official, but
  without it the 7.2 client lost the cooldown on a relog (L4-12, ticked with the repeat).
  Answered (human, 11-24-2026): keep the repeat.

## Progress

- [11-19-2026] (02:47:38) 043 knock-on: `DieReason` is not built. `kill(world, entity, HpReason,
  Option<Entity>) -> HpOutcome` takes 042's `HpReason` (`SubAbility` for an ability kill,
  `SubFall`, `SubDrawn`, and so on). The debt functions are `set_hp_debt_limit(world, avatar,
  ratio, tags)`, `clear_hp_debt_limit(world, avatar)` and `heal_paying_debts(world, avatar, amount,
  mute) -> DebtHeal`, with no heal tag or modifier id.
- `AbilityMetaModifierDurabilityChange` in 7.2 has two float fields, 5 and 9: which is
  `remain_durability` and which `reduce_durability`? Answered (7.2 gate traces, Progress
  11-28-2026): 5 is `reduce_durability`, 9 `remain_durability`.
- `AbilityMetaSpecialFloatArgument`: no 7.2 payload candidate was found in the dump; does it stay
  unmapped?
- The 018 rename of `ConfigGlobalCombat`'s `IJAKKGBINDD` to `defaultTeamAbilities` lives in the
  resources repository: whose change is it, and is the shared 7.2 pack rebuilt with it? Until
  then a site invoke on a team entity without the instance is treated as unseen.
- The 7.2 head field 15 is an enum (`NORMAL` 0, `SERVER_BUFF` 1, `SERVER` 2) mapped onto base's
  `bool is_serverbuff_modifier`, so `SERVER` reads as server buff and is forwarded as 1. The
  schema lock refuses a type change; a new base field, or leaving 15 unmapped, needs a decision.
  Answered (orchestrator assumption q277, 11-28-2026): base's field becomes the `ModifierSource`
  enum at a new number, mapped at 15, and a reader takes any source but `NORMAL` as the server
  buff space (044's 11-28 entry).
- 7.2 keeps some 3.4 mixin list keys obfuscated (`AvatarCombatMixin` `DALABPIBIAE`,
  `ListenWindZoneMixin` `HPCKEGNBAOA`, `VelocityDetectMixin` `CFFBCBJINHF`,
  `DoActionByEventMixin` `ABDEOINCMAJ`, `InputActionHoldChargeMixin` `NDAAKHHFBPJ` and others);
  `site.rs` numbers them after the 3.4 members, so their ids are right only if they are 7.2
  additions. Which are renamed 3.4 members waits for 018's name map. Evidence (044's 11-28
  19:40 entry): a 7.2 client invoke on Columbina's skill numbers `AvatarCombatMixin`'s
  `DALABPIBIAE` as config 1, the place of `onExitCombat`. Answered for `DALABPIBIAE` (live
  trace, 11-28-2026 20:15:38): the trace proves its config id, 1, and its payload (`IsInBattle`
  with no value) names it `onExitCombat`; `site.rs` reads it under that member (Progress,
  11-28-2026 20:45:00). The other candidates stay open (same entry).
- Do 7.2-only mixins number a base class's lists first, as official `foreachMember` does? Key
  order says no, and only Arlecchino's `HPDebtsMixin` is confirmed (044's 11-28 19:40 entry).
  Two families hint at a base class: `GrapplingHookMoveMixin` numbers `onArrived` then its 7.2
  `KLJAPKGLLNK`, while `GrapnelMoveMixin` and `FixedGrapnelMoveMixin` hold the same two keys and
  number them the other way round; and `CheckScanEntityMixin` holds `MPMGDFIOGEP` and
  `PODMPGMKMJK`, which `CheckSubTagScanEntityMixin` interleaves with its own `BKCGNBGCNOK` and
  `ODBALPEKHNK`, where parents first would keep them at configs 0 and 1. Not built: key order
  stays until a 7.2 trace of one of these types (CMB-166's in-game checks) settles it.
- Are the six named "other config" kinds the 7.2 pack runs in action lists (`AvatarDisturberMove`,
  `ForceCancelAbsorbThrow`, `GetHPPaidDebts` and the three `Trigger*Camera*` kinds) actions or
  configs? None is in 3.4. The build numbers them as actions.

Closed: stamina units. Official `buildHundredIntProp` keeps stamina in points and sends
hundredths, which is what the build does.

## Progress

[11-19-2026] (02:57:35) Stage 1, first slice (invoke-triggered actions and mixins only).

Design as built:

- Resources: `action.rs` holds both actions and mixins; `site.rs` numbers every action and mixin
  of a config into `Sites` keyed by the packed local id (official `ConfigAbilityImpl::onLoaded`
  list orders, 3.4 nested field orders, 7.2's `onBeingHealed` last, key order for types 3.4
  lacks). Predicates and talents are not typed yet.
- `exec/mod.rs`: `Executors` holds one `ActionFn` per `ActionKind` and one `MixinFn` per
  `MixinKind` (the `on_invoke` hook; the other hooks need server triggers). `ExecCtx` is one
  context for both: entry entity, caster (the owner of the ability, official
  `ActorAbility::getCaster`), target (`target_id`, else the entry entity), ability, modifier and
  payload. `run_site` is official `serverCommonInvokeHandler` plus `commonInvokeEntryDispatch`:
  a missing target, modifier, ability or site sends `AbilityInvocationFailNotify`, a kind with no
  executor is counted in `UnimplementedStats` and logged once. (Amended below: a modifier or
  team instance the server could not store is unseen.)
- `eval` reads a key as official `evaluateFloatSpecial`: the instance's override map, the config's
  `abilitySpecials`, the caster's `GlobalValues`, then the caster's fight prop of that name.
- Executors: `HealHP`, `LoseHP`, `ReviveElemEnergy`, `ReviveStamina`, `DeductStamina`,
  `AvatarSkillStart`, `SetOverrideMapValue`, `DebugLog`, `ServerMonsterLog`, the
  `CostStaminaMixin` invoke, and `ChangeGadgetState` registered from world-gadget. Stamina config
  values are points, sent as hundredths.
- Tests: numbering, `DynamicFloat` and params in resources; dispatch and every executor's
  arithmetic through the harness. In-game: skill element on a monster, burst energy, reactions.

Not built yet: predicates and server hooks, talents, buffs, HP debts (043 not on main), `KillSelf`
(043's `kill`), `GenerateElemBall`, the remaining S1 value actions, S2 to S4.

[11-19-2026] (03:35:59) Review fixes. `site.rs` gives every 3.4 member of a known action or mixin
class its config id whether present or not (single actions, lists of lists, state and batch
structs included, from the 3.4 `foreachMember` order), and skips lists holding an obfuscated
predicate or config kind; the 7.2 inventory is now 383,657 sites. A non-lethal `LoseHP` that would
kill loses nothing and a negative `amount` term counts as 0. A missing modifier after an unseen
add, or a missing instance on a team entity, sends no fail notify. A malformed `DynamicFloat` reads
0 with a throttled `debug!`. `SetOverrideMapValue` writes a server override map read first only
under `[game.ability] use_server_override_map`. `AddHPDebts`, `ReduceHPDebts` and the avatar
`HealHP` path go through `HpDebtHooks`, empty until 043 lands.

[11-19-2026] (03:47:47) Second review fixes. The plan's named config inventory now says which six kinds
`site.rs` numbers as actions, with an open question, and the `SetOverrideMapValue` row says the
switch covers only its own keys until talents seed the server map. Rejected: seeding every special
into that map, since official `initOverrideMapByOwnerAvatar` seeds only talent-changed specials.
- [11-19-2026] (04:21:35) Design for `GenerateElemBall` and the HP debt hooks (branch
  `feat/world-combat-energy-particles`), official 3.4 `generateElemBallHandler`:
  - 017: `ActionKind::GenerateElemBall`, `ElemBallParams { config_id, base_energy (default 10),
    ratio (default 1), drop_type }`, `DropElemBallType { LevelControl (default), BigWorldOnly,
    ForceDrop }`; `ItemUseOp::{AddElemEnergy, AddAllEnergy}`.
  - The executor lives in world-gadget (`elem_ball.rs`), registered from its init as
    `ChangeGadgetState` is, so no `SpawnTrifles` intent: it reads `exec::eval`, now public.
  - Steps: payload pos inside the scene and rot valid (world-scene `valid_pos`, `valid_rot`),
    `BigWorldOnly` outside the big world spawns nothing, `LevelControl` skips nothing (blocked on
    018), energy `baseEnergy * ratio` (nothing at 0 or less), the material's first item use
    gives the per-ball energy (`ADD_ELEM_ENERGY` index 1, `ADD_ALL_ENERGY` index 0, any other op
    spawns nothing, so `ITEM_USE_ADD_PHLOGISTON` is refused as official 3.4 does), count
    `ceil(energy / per_ball)`, more than 20 spawns nothing with `warn!`; then `count` owner-only
    trifles of one item per scene player at the payload's exact position and rotation, born
    `IN_AIR`, reason `ABILITY`, source id 0.
  - Tests: `elem_ball.rs` `six_base_energy_makes_two_particles`,
    `twelve_base_energy_makes_four_particles`, `twenty_one_balls_spawn_nothing`,
    `all_energy_items_read_param_index_zero`, `big_world_only_balls_are_not_spawned_in_a_dungeon`,
    `an_invalid_rotation_spawns_nothing`, `every_scene_player_gets_their_own_particles`.
  - HP debts: the plugin installs `HpDebtHooks::COMBAT` (world-combat's `change_hp_debts` and
    `heal_paying_debts`) at init. Tests: `add_hp_debts_reaches_world_combat_once_installed`,
    `a_heal_on_an_indebted_avatar_pays_the_debt_first`.
  - In-game (unticked): use a skill on a monster; particles drop, picking them fills the burst,
    and the burst can be used.

[11-19-2026] (04:25:05) `KillSelf` on `feat/world-ability-m3-blockers`, design step, official
`killSelfHandler`: `ActionKind::KillSelf` with `duration` and `killSelfType` (`None` 0, `Normal`
1, `Disappear` 2); 7.2 obfuscates `banDrop`, so it is not read. The executor lives in world-gadget
(registered as `ChangeGadgetState` is), since an HP-less gadget leaves through 046's member
removal. A `duration` above 0 that is at least 1 ms waits on a wall timer owned by the target;
then an alive target dies through `change_hp(SubKillSelf)` with the `kill_self_type`, which rides
`HpChange` and `CreatureDied` to `ANY_MONSTER_DIE` `param2`, and an HP-less target leaves with
`VISION_DIE` (official `leaveScene`). Tests `kill_self_kills_a_monster_through_its_hp`,
`kill_self_with_duration_waits_for_the_timer`, `kill_self_type_reaches_any_monster_die`,
`kill_self_removes_an_hp_less_gadget`.

[11-19-2026] (04:50:56) `KillSelf` built as designed above; `banDrop` is still unread.

[11-19-2026] (05:14:15) `KillSelf` review fixes, design step, official `killSelfHandler` and its
timer: after the HP step every target still in its scene leaves with `VISION_DIE`, a dead one
and one whose HP change was refused included. The leave is a `KillSelfLeave` event queued behind
`CreatureDied`, so the monster death pipeline (drops, `ANY_MONSTER_DIE`, challenge counts) runs
first and the leave finds the monster gone. A monster still there leaves as official
`Group::delEntity` (dead until a refresh, no event), a group gadget through 046's
`remove_member(Kill)`, anything else through `despawn_entities(DIE)`; an avatar is left to its
own death flow. `KillSelfParams` gains `config_id_array`; a non-empty one without the target's
gadget or monster id skips the action (open question above). Tests
`kill_self_reads_its_config_id_array`, `kill_self_removes_a_gadget_killed_through_its_hp`,
`kill_self_removes_a_dead_monster_without_a_second_death`,
`kill_self_removes_a_monster_whose_hp_change_is_refused`,
`kill_self_spares_a_target_missing_from_its_config_id_array`.

[11-19-2026] (05:38:42) `KillSelf` review fixes built as designed at 05:14:15, with one change
from a second review: only a target the HP step killed waits for `KillSelfLeave` behind
`CreatureDied`. A dead or HP-less target, or one whose HP change was refused, leaves inside the
action as official `leaveScene` does, so a later action or invoke entry no longer finds it in its
scene. Test `kill_self_removes_an_hp_less_gadget_before_the_next_action`.

[11-19-2026] (04:51:14) `ReviveAvatar` and `ReviveDeadAvatar` built on `feat/world-combat-revive` in
`actions/revive.rs`, both on the `HealHP` amount (`heal_amount`, pulled out of `heal_hp`):
`ReviveAvatar` marks 043's `ReviveAfterDie` on a dead target; `ReviveDeadAvatar` revives every dead
field avatar of the target's player with `ADD_REVIVE`. Not built: `skillID` with its CD and
`onSkillStart` (no skill CD yet), `range` and the other-player switch (7.2 field `KGHOMBBGBDI`, not
recovered), `EvtBeingHealedNotify` (no 7.2 mapping). Not run in-game.

[11-19-2026] (05:43:42) Revive review fix: both actions are in the built S1 list above.

[11-19-2026] (10:23:16) S1 value, energy and affix actions on `feat/world-ability-s1-actions`,
design step, official 3.4 handlers. Official `ActionParam::source_ptr` is the invoke's entity
(`ExecCtx::entity`) and `target_ptr` is `ExecCtx::target`; every key below goes to the server
override map (official `setServerFloatParam`, read first only under `use_server_override_map`)
unless it names `GlobalValues` (official `createOrSetDynamicValue`).

- Resources: `ActionKind` gains `AttackByEnergy`, `EquipAffixStart`, `GetFightProperty`,
  `GetTeamTotalMaxEnergyToOverridemap`, `ResetAbilitySpecial`, `SetCrashDamage`,
  `SetGlobalValueByTargetDistance`, `SetGlobalValueToOverrideMap`, `SetGlobalValueV2`,
  `SetRandomOverrideMapValue` and `SetTeamFightPropertyToOverrideMapKey`, each with typed params
  under its 3.4 field names (`EquipAffixStart` reads 7.2's `cd`, 3.4's `CD` as an alias). The
  real-pack test pins each kind's 7.2 site count.
- `SetGlobalValueToOverrideMap`: the target, or under `isFromOwner` its top owner (official
  `findTopOwner`, up to 10 gadget owner hops through 043's `KillHooks::gadget_owner`, none
  writes nothing); its global value under `globalValueKey` (`GlobalValues`, then
  `ServerGlobalValues`; absent writes nothing); `abilityFormula` `DummyThrowSpeed` maps `v` to
  `sqrt(30 v / (100 sin(0.94247776))) - 1`; into `overrideMapKey`.
- `SetRandomOverrideMapValue`: the payload's `random_value`, written only inside
  `valueRangeMin..=valueRangeMax`; no payload reads 0, as official's parse of an empty payload.
  No `WorldRng` fallback and `roundType` is not read: official uses neither.
- `SetGlobalValueByTargetDistance`: distance from the source to the target (ground plane under
  `isXZ`) into the source's `GlobalValues` under `key`.
- `GetTeamTotalMaxEnergyToOverridemap`: sum of max energy over `teamType` `CurTeam` (the player's
  field avatars) or `BigTeam` (every field avatar in the player's scene). `ExecCtx` has no
  sender, so the player is the owner of the invoke's entity (agent pick; official uses the
  sender, who owns the avatar these weapon abilities run on).
- `SetTeamFightPropertyToOverrideMapKey`: the largest (`type` `Max`, the default) or smallest
  (`Min`) `fightProperty` with the ability layer over the field avatars of every player viewing
  the source; no avatar writes nothing; clamped into `minValue..maxValue` under `useLimitRange`.
- `ResetAbilitySpecial`: the config's `abilitySpecials` `valueName` (0 when absent) into
  `keyName`.
- `SetCrashDamage`: the payload's `damage` into `key`, its `hit_pos` x, y and z into the target's
  `GlobalValues` under `key_0`, `key_1` and `key_2`. Official deals no damage here; the row above
  said otherwise and is corrected.
- `GetFightProperty` (Starlight (kitkat-multiverse), 7.0): the target's `fightProp` with the
  ability layer into its `GlobalValues`, the server override map and its `ServerGlobalValues`
  under `globalValueKey`, then `ServerGlobalValueChangeNotify` to every player in the target's
  scene. A name `FightProp` does not know is skipped with a throttled `warn!` (7.2's
  `FIGHT_PROP_CUR_SPECIAL_ENERGY` is known since the special energy design above); 7.2's
  `fightPropSourceTarget` is not read (corrected at 10:57:12).
- `SetGlobalValueV2` (Starlight (kitkat-multiverse), 7.0): the evaluated `value` into the
  target's `GlobalValues` under `key`, then `ServerUpdateGlobalValueNotify` `UPDATE_TYPE_SET` to
  every player in the target's scene. `useLimitRange`, `minValue`, `maxValue` and
  `randomInRange` are not read, as Starlight (corrected at 10:57:12).
- `AttackByEnergy` (`attackByEnergyHandler`, on the target): `cost = max(energy, 0)`, 0 does
  nothing; energy that covers the cost is spent; otherwise all of it is spent and the target
  loses `overDamageRatio * rest + overDamageMaxHPRatio * rest / cost * max HP` (capped at
  9,999,999) with `HpReason::AttackByEnergy`, `rest` being the uncovered cost, unless
  `HpGuards::blocks_damage`.
- `EquipAffixStart` (`equipAffixStartHandler`, `EquipComp::onAffixStart`): the source must be an
  avatar; `cd` in ms starts that affix's cooldown in `AffixCooldowns` (the ecs seam's, per
  avatar, its start in the owner's player time and its `cd`, saved by 056); a start inside a running cooldown logs a `warn!` (official anti-cheat log)
  and restarts it; `AvatarEquipAffixStartNotify { avatar_guid, equip_affix_info { equip_affix_id,
  left_cd_time } }` goes to the owner.
- Not built: `SetSystemValueToOverrideMap`, `SetCrystalShieldHpToOverrideMap` and
  `SetOvergrowDamgeToGlobalValue` need `ElementCoeffExcelConfigData` (not loaded), creature,
  area and dungeon revise levels, the elemental mastery formulas and, for the last, a server
  dynamic value map; their keys are read only under `use_server_override_map`, so they stay
  relayed. `CopyGlobalValue` is open (below).
- Tests: resources `the_value_actions_read_their_keys_and_ranges`,
  `attack_by_energy_reads_its_energy_and_over_damage_ratios`,
  `equip_affix_start_reads_its_affix_and_cd`; `actions/values.rs`
  `set_global_value_to_override_map_reads_the_target_global_value`,
  `from_owner_reads_the_top_owner_and_a_missing_value_writes_nothing`,
  `dummy_throw_speed_converts_the_global_value`,
  `a_random_override_value_outside_the_range_is_refused`,
  `set_global_value_by_target_distance_writes_the_distance_on_the_source`,
  `team_total_max_energy_sums_the_players_field_avatars`,
  `team_fight_property_takes_the_largest_field_avatar_value`,
  `reset_ability_special_copies_the_config_special`,
  `set_crash_damage_writes_damage_and_hit_position`,
  `get_fight_property_writes_global_override_and_sgv`,
  `set_global_value_v2_sets_and_notifies_the_scene`; `actions/hp.rs`
  `attack_by_energy_spends_energy_before_hp`, `attack_by_energy_skips_an_invincible_target`;
  `actions/affix.rs` `equip_affix_start_notifies_the_owner_with_the_cd`,
  `a_start_inside_the_cooldown_restarts_it`.
- In-game (unticked): an `EquipAffixStart` weapon passive (for example Favonius) procs and the
  weapon's cooldown icon counts down from its CD.

Answered (11-20-2026 brief): official `CopyGlobalValueImpl::doAction` copies only when
`security_config.is_use_server_dynamic_value` is on, only into the target's server dynamic value
map, and only for a `dstKey` ending in the reaction damage suffix from an `Applier` source; it
is built behind that switch, off by default, and not as the plan's
`copy_global_value_copies_between_entities`. Still blocked (17:25:00): `values.rs` has no
no-notify writer for the server dynamic value map, and `ElementDefine::SUFFIX_REACTION_DAMAGE`
is not recovered.

[11-19-2026] (10:40:11) Built on `feat/world-ability-s1-actions` as designed at 10:23:16: the
eleven kinds in resources with their 7.2 site counts pinned, their executors in `actions/hp.rs`,
`actions/values.rs` and `actions/affix.rs`, and 044's E24 notify. Not built: the four value
actions and the open question above. Not run in-game.

[11-19-2026] (10:57:12) Review fixes on `feat/world-ability-s1-actions`. `GetFightProperty` reads
`fightPropSourceTarget`: `Target` or absent is the target, `Caster` the caster, `CasterOriginOwner`
the caster's top owner; any other 7.2 source (`OriginOwner`, `SelfAttackTarget`,
`CurLocalAvatar`, `AllPlayerAvatars`), or a source without fight props, writes and sends nothing,
so it stays relayed. The value still goes under the target and into the server override map, so
the 7.2 sites whose `globalValueKey` is also an `abilitySpecials` key evaluate the config
special server-side until `use_server_override_map` is on (Starlight writes its single override
map instead). `SetGlobalValueV2` clamps into `minValue..maxValue` under `useLimitRange`, and a
`randomInRange` site writes and sends nothing: the client's roll never reaches the server. Tests
`get_fight_property_reads_a_caster_source_into_the_target`,
`get_fight_property_from_an_unresolved_source_writes_and_sends_nothing`,
`set_global_value_v2_clamps_a_limited_value_and_leaves_a_random_one_to_the_client`.
`EquipAffixStart` and `GetTeamTotalMaxEnergyToOverridemap` run only on weapon affix abilities,
which nothing grants until `AbilitySource::EquipAffix` grants land (056, 044), so their in-game
checks wait on that. Not run in-game.

[11-19-2026] (11:08:10) Second review fixes on `feat/world-ability-s1-actions`, correcting the
10:57:12 entry: an absent `fightPropSourceTarget` is official `Self` (the 3.4 `GetFightProperty`
constructor default; `getSelectedPredicateParam` reads `Self` as the source entity), so it reads
the invoke's own entity, not the head target; `Target` still reads the target. Tests
`get_fight_property_reads_its_own_entity_by_default` and
`get_fight_property_reads_the_caster_top_owner_into_the_target`. The co-op in-game check now
expects no `ServerUpdateGlobalValueNotify` for a `randomInRange` site. Not run in-game.
- [11-19-2026] (12:35:12) 039 knock-on from `feat/world-scene-weather-areas`: world-scene's
  `set_weather_area` is removed. Weather areas are per scene (`open_weather_area`,
  `close_weather_area`), so `ChangeEnviroWeather` needs a climate setter on the scene's weather
  area (039, not built) instead of the "Depends on" and catalogue rows naming `set_weather_area`.

[11-19-2026] (11:51:21) Server trigger path, S1 predicates and S1 mixins on
`feat/world-ability-trigger-path`, design step, against official 3.4. Where official disagrees with
the design above, official is built:

- Official never reads an action's `target` or `otherTargets` and evaluates action `predicates`
  on no server path: an invoke runs its site on the head target, and the only server hooks that
  evaluate predicates (`ModifyDamage`, `ServerFinishWatcher`) are S4 and S2. So
  `Trigger::ServerHook`, `resolve_targets` and running config actions from a hook are not built;
  `ConfigAction` gains `target` (`ActionTarget`, default `Self`) and `predicates`, parsed for the
  S2 and S4 hooks that will read them.
- Official mixins have no tick: `ReviveElemEnergyMixin` adds `baseEnergy * ratio` per client
  invoke (`handleMixinInvokeEntry`), `period` unread. No `on_tick`; `on_owner_killed` waits for
  048's `ServerCreateGadgetOnKillMixin` and this plan's `ServerFinishWatcherMixin`.
- Resources: `binout/ability/predicate.rs` with `PredicateKind` (the 16 S1 kinds, `Other`),
  `ConfigPredicate { kind, type_name, target, params }` and `PredicateParams`; `ActionTarget` is
  official `AbilityTargetting` (23 names, `Unknown` for 7.2's additions); `RelationalOperator`
  (`logic`, default `Greater`), `RelationType` (`compareType`, default `Equal`), `HasShieldType`.
  `ConfigMixin` gains `predicates`. `MixinKind` gains the S1 mixins with typed params where the
  server reads a field. `Sites` indexes each ability's and each modifier's mixin local ids.
  `ConfigModifier` gains `element` (`elementType` hash and `elementDurability`). Official reads
  feature tags from excel, not `ConfigEntity`: `AvatarRow` and `MonsterRow` gain
  `featureTagGroupID`, and `AbilityTables.feature_tags` holds
  `FeatureTagGroupExcelConfigData` (`groupID` to its non-zero `tagIDs`). `talent.rs` is
  superseded: talent mixins land through 044's `grant.rs` (talent params, merged), so no
  `TalentFn`.
- `exec/predicates.rs`, official `evaluatePredicates`: a list is an AND that stops at the first
  false (empty is true); each entry resolves its own `target` (`getSelectedPredicateParam`: `Self`
  the source, `OriginOwner` and `TargetOriginOwner` the top owner, `Team` and `TargetTeam` the
  player's team entity, `MPLevel` the scene's, any other name keeps the target), then checks. A
  kind with no executor is true, as official's base `check` (logged once), not false as above.
  `PredicateCtx { exec, target, attack_angle }`; `PredicateFn = fn(&World, &PredicateCtx,
  &ConfigPredicate) -> bool`, one per `PredicateKind` in `Executors`. A missing target is false.
  The 16, as official `config_ability_predicate_impl.cpp`:
  - `ByAnd` re-resolves each child; `ByAny` (empty false) and `ByNot` (false if any child is true)
    check children on the parent's target.
  - `ByTargetIsSelf` and `ByTargetIsCaster` compare with the source or the ability's caster.
  - `ByEntityTypes`: the target's client type name (`Avatar`, `Monster`, `NPC`, a gadget's excel
    `type` or `Gadget`, `Team`, `MPLevel`) in `entityTypes`, flipped by `reject`.
  - `ByTargetGlobalValue`: the target's (or under `forceByCaster` the caster's) global value of
    `key` (under `use_server_dynamic_value` the server value when held, else the client value)
    against `value` and `maxValue` by `compareType`; a key the entity lacks matches only
    `NoneOrEqual`. 7.2's `ratio` is not read.
  - `ByTargetHPRatio`: `cur / max` (0 at no max HP) against `hpRatio` (3.4 `HPRatio`) by `logic`;
    `Equal` is false, as official.
  - `ByHasAbilityState`: 044's `AbilityStates`.
  - `ByHasElement`: an applied modifier whose config `elementType` matches and that is not flagged
    durability-zero (official `hasElementTypeModifiers(element, true)` reads only that flag), not
    043's aura.
  - `ByHasFeatureTag`: `FeatureTags`, the excel tags of an avatar (inserted with its grants) or a
    monster (inserted by `init_monster_abilities`); anything else has none.
  - `ByHasShield`: a held `EliteShieldMixin`, `ElementShieldMixin` or `GlobalSubShieldMixin` by
    `type` (`All` any); 7.2's `FrequencyShield` and `DamageShield` are false.
  - `ByUnlockTalentParam`: 044's `TalentParams` of the caster, or its top owner, for the current
    ability's name.
  - `ByCompareWithTarget`: source (or its owner under `useOwner`) HP ratio against the target's
    by `logic`, `Equal` exact.
  - `ByTargetLayoutArea`: only a monster; climate areas are not loaded, so every monster reads
    official's `Normal` climate in area 0.
  - `ByTargetForwardAndSelfPosition`: the attack's hit angle against `value` by `logic`; false
    without an attack, which every S1 caller is.
- Mixin hooks: `MixinHooks { on_invoke, on_added, on_removed }` per `MixinKind`, each a `MixinFn =
  fn(&mut World, &ExecCtx, &ConfigMixin, MixinSlot)`. A modifier's mixins attach in
  `apply_modifier` and detach in `remove_modifier`; an ability's in every instance add and
  removal (official `addMixins`, `removeMixins`). The actor is the modifier's holder or the
  ability's holder; hooks get an `ExecCtx` with an empty payload. `MixinStates` on the actor keeps
  each stateful mixin by `MixinSlot` (ability id or modifier key, then local id). An invoke runs
  on the mixin in its modifier's own list, else in its ability's (official `getMixin`); any other
  local id fails the invoke. A kind with add or remove hooks and no invoke hook is server run, not
  counted as unimplemented.
- S1 mixins:
  - `ReviveElemEnergyMixin` invoke: `add_energy(Flat(baseEnergy * ratio))` on the actor.
  - `ElementShieldMixin` and `ShieldBarMixin` invoke: keep `player_num`; recover `[player_num]`.
  - `EliteShieldMixin` added: `max = actor MAX_HP * shieldHPRatio + shieldHP` (`f32::MAX` under
    `infiniteShield`), `cur = max`; recover `[10000 * cur / (max + 1e-6)]`. `GlobalMainShieldMixin`
    the same on the caster's MAX_HP; recover `[cur * 1000, max * 1000]`. Both clear
    `costShieldRatioName` from the parent's server override map on removal. Their damage side
    (`onBeingHit`, `ShieldAbsorbed`) is S4. `GlobalMainShieldMixin`'s invoke sets
    `cur` and `max` to its `max_shield`.
  - `GlobalSubShieldMixin`: held only, for `ByHasShield`.
  - `AvatarCombatMixin` invoke: `is_enter_combat`; recover `[flag]`; world-combat's `InCombat` is
    on the actor while any of its flags is set.
  - `AvatarSteerByCameraMixin` invoke: a direction outside -1..1 or not finite is refused;
    otherwise, unless `canReviveStamina`, stamina recovery waits one second. Its rotation and move
    are not built (official `setRotation(rotationToDirection(dir))` reads a direction as euler
    angles; the client's own move follows).
  - `DebugMixin`: `debug!` on add and remove.
  - `LimitHpDebtsByTagMixin` (Starlight (kitkat-multiverse), 7.0): added `set_hp_debt_limit
    (maxHpDebtRatio, hpDebtTags)`, removed `clear_hp_debt_limit`; 7.2 obfuscates both keys, so
    without `maxHpDebtRatio` nothing is set.
  - `SwitchHealToHPDebtsMixin` (Starlight): `HealHP` on an avatar at full HP without debt does
    nothing, as Starlight's guard order; otherwise it asks every held switch, and each whose
    predicates pass with the heal's tag adds `change_hp_debts(+heal * ratio)`; if any did, no HP
    is healed. Its invoke (hand-decoded: field 1 `heal_amount`, field 2 `heal_tag`) runs its own
    switch. A switch whose predicates hold a kind the server cannot read is inert: 7.2 hides
    `HealHP`'s tag (`AMAHJLOKEIE`) and both 7.2 switches wrap the unnamed tag check
    (`EKFEGIIACOL`) in `ByNot`, so on 7.2 no heal is switched (14:32:20 entry).
- 044 E20 is the hooks above with the debt pair; E35c fills `mixin_recover_infos` from
  `MixinStates` in official `foreachMixin` order (abilities, then server buff modifiers, then
  ability modifiers), as official `toClient`.
- Left for the next wave: 043 recompute and `LevelSuppress`, S4, `ShieldAbsorbed` and the shield
  damage side.
- Tests: resources `predicates_parse_their_fields_and_targets`,
  `an_action_reads_its_target_and_predicates`, `the_s1_mixins_read_their_params`,
  `sites_list_each_ability_and_modifier_mixin`, `a_modifier_reads_its_element`,
  `feature_tag_groups_load_without_zero_tags`; world-ability `exec/predicates.rs` one per kind
  plus `an_unimplemented_predicate_is_true`, `a_predicate_list_stops_at_the_first_false`
  and `a_predicate_target_resolves_from_its_name`; `exec/mod.rs`
  `an_invoke_triggered_action_skips_its_predicates`; `exec/mixins/` per mixin; `sync.rs`
  `mixin_recover_infos_follow_the_mixin_states`.
- In-game (unticked): Barbara's burst field refills energy (`ReviveElemEnergyMixin`); a co-op
  guest joining sees a host's shield bar and elite shield; Clorinde's or Arlecchino's debt.
- [11-19-2026] (12:34:30) Built as designed at 11:51:21 on `feat/world-ability-trigger-path`, with
  two changes. `SwitchHealToHPDebtsMixin`'s invoke reads its key as a varint and refuses an amount
  that is negative or not finite (a client heal is never either). The `sync.rs` test is
  `sync_state_recovers_ability_mixins_before_modifier_mixins`. Grant tests
  `a_monster_gets_its_excel_feature_tags_even_without_abilities` and
  `an_avatar_gets_its_excel_feature_tags_with_its_grants`. The in-game checks are recorded in
  `crates/open-shen-world-ability/INDEX.md`, none run. Still left for the next wave: 043
  recompute and `LevelSuppress`, S4, `ShieldAbsorbed` and the shield damage side.
- [11-19-2026] (14:32:20) Review fixes on `feat/world-ability-trigger-path`:
  - `SwitchHealToHPDebtsMixin` is inert on 7.2. The 7.2 pack holds six `EKFEGIIACOL` objects:
    five with one string-array field `IGECLMHPMKP` (the two switches under `ByNot`, plus one
    each under `AttachModifier`, `SetGlobalValue` and `Predicated`, the last tagged
    `Furina_GoddessStatue`) and one with no field (under `ModifyDamageCountMixin`). Not every
    instance has the tag-list shape, so it is not read as a heal tag check until 018 names it.
    Both switches name `ratio` (Clorinde `SwitchHealToHPDebtsRatio_Final`, Arlecchino 0); the
    extra numeric `CNJHPKGJDFF` (2.0, 0.0) is not read, as aliasing it is not settled either.
  - `HealHP` skips a full avatar without debt before the switches and runs every held switch.
  - A mixin invoke resolves its slot as official `getMixin`; a hooked kind without an invoke
    hook is no longer counted unimplemented.
  - `ByHasElement` reads only the durability-zero flag; `ByTargetGlobalValue` falls back to the
    client value under `use_server_dynamic_value`.
  - `mixin_recover_infos` puts server buff modifiers before ability modifiers.
  - The shield and debt in-game checks are reworded to what this slice delivers: shield values
    recover full until S4 and `ShieldAbsorbed`, and the debt checks wait on 018's names.
  - Tests `a_switch_with_an_unread_heal_tag_check_stays_inert`,
    `a_full_avatar_without_debt_skips_the_switch`, `every_held_switch_turns_the_heal_into_debt`,
    `a_mixin_invoke_runs_only_on_a_mixin_of_its_modifier_or_ability`,
    `a_server_run_mixin_without_an_invoke_hook_is_not_counted_unimplemented`,
    `by_has_element_reads_element_modifiers_not_flagged_durability_zero`,
    `by_target_global_value_reads_a_client_only_value_under_the_server_switch`,
    `sync_state_recovers_ability_then_server_buff_then_ability_modifier_mixins`, and resources
    `clorindes_7_2_heal_switch_reads_its_ratio_and_an_unnamed_tag_check`. Not run in-game.
- [11-19-2026] (14:51:26) Second review fixes: an ability mixin reached through a modifier invoke
  runs on the ability's caster with no modifier, as official `getMixin` falls back to the
  caster's mixin, so its state never lands on another holder (test
  `an_ability_mixin_reached_through_a_modifier_runs_on_the_caster`). `UnlockControllerConditions`
  is no longer listed as open S1 work. Not run in-game.
- [11-19-2026] (15:20:00) S4 design on `feat/world-combat-recompute`, official 3.4, with 043's
  `recompute.rs` (043's 15:08:08 entry):
  - Resources: `ActionKind` gains `DamageByAttackValue` and `TriggerAttackEvent` with
    `ActionParams::Attack(AttackInfo)` (`attackInfo`, under `attackEvent` for the second):
    `attackProperty` (`damagePercentage`, `damagePercentageRatio`, `damageExtra`,
    `bonusCritical`, `bonusCriticalHurt`, `trueDamage`, `ignoreAttackerProperty`,
    `ignoreLevelDiff`, `ignoreModifyDamage`, `attackType`, default `Default`), `attackTag`,
    `attenuationGroup`, `canHitHead`, `canBeModifiedBy`. Every 3.4 `ConfigAttackProperty` field
    is named in 7.2, so its unnamed keys are 7.2 additions and not read. They get no executor:
    official runs neither on an invoke. `MixinKind` gains `ModifyDamage`, `ModifyBeHitDamage`
    (`ModifyDamageParams`: `animEventNames`, `attackTags`, `attackType` default `None`,
    `ignoreEventInfo`, the optional `damagePercentage`, `damagePercentageRatio`, `damageExtra`,
    `bonusCritical`, `bonusCriticalHurt`, `defenseIgnoreRatio`, `defenseIgnoreDelta`,
    `trueDamage`) and `ClampDamageReceived` (`clampType` default `HPMaxPercent`, `minValue`,
    `maxValue`). 7.2 never names `ModifyDamageMixin`'s 3.4 `attackType`, `elementTypeModifier`,
    `trueDamage` or `defenseIgnoreDelta`, so a damage mixin carrying any unnamed key may hold a
    renamed one: its params mark it `unread` and it stays inert, as the trigger slice's rule.
    `PredicateKind` gains `AttackTags`, `AttackType`, `HitElement` and `ElementReactionType`.
  - `exec/damage.rs`: installs world-combat's `DamageHooks.attack` (044's site resolution by the
    hit's `ability_identifier`: the caster's instance, its site at `local_id`, the property's
    floats through `eval`; `None` for a missing caster, instance or site, another site kind, or a
    level element ability) and `DamageHooks.mixins`, which walks the actor's mixins in official
    `foreachMixin` order and runs the S4 hooks. World-combat calls both, with `recompute_damage` on
    or for a hit whose absorb a challenge counts (047).
    `onHittingOther` (owner, then attacker): `ModifyDamageMixin` checks official
    `checkConditionAndPredicates` (not under `ignoreModifyDamage`; `ignoreEventInfo`, the anim
    event, the attack tag or the attack type matches; then its predicates on the defender) and
    merges its modification as official `applyModifiedAttackPropertyByMixin`: `damagePercentage`
    replaces, the other floats add to the current value, `trueDamage` only sets.
    `onBeHittingOther` (defender): `ModifyBeHitDamageMixin` the same check with its predicates
    on the attacker, each set float added to the attack at once. `onBeingHit` (defender):
    `ClampDamageReceivedMixin` sets the clamp 043 applies.
  - Hit predicates on the hit in `PredicateCtx`: `ByAttackTags` (tag in the list), `ByAttackType`,
    `ByHitElement` (the hit's element name), `ByElementReactionType` (the reaction
    `attacktagToElementreactionDictionary` gives the tag); all false without a hit. A damage
    mixin whose predicates hold an unnamed kind, `ByHitBoxType` (7.2 does not map
    `hit_pos_type`) or `ByTargetForwardAndSelfPosition` (nor `attackee_hit_entity_angle`) stays
    inert. Other named kinds without a check pass, as official.
  - Not built, with reasons: `ModifyDamageCountMixin` (all 48 7.2 uses carry the unnamed
    `AHGOAJCMNDJ`), `DamageStatisticsMixin` (all 7 carry `EJNNJBCJOEC`), `MonsterDefendMixin` and
    `EntityDefenceMixin` (all carry `HLGPLGFCHND`), `DoActionBySelfModifierElementDurabilityRatioMixin`
    (all carry `GBNAMIOHFII`), `ElementHittingOtherPredicatedMixin` (no 3.4 server hook);
    the shield damage side and `ShieldAbsorbed` (official `onBeingHit` of the shield mixins
    compares `attackee_hit_force_angle`, which 7.2 does not map, and the global shield's max
    needs the unmapped `AbilityMixinGlobalShield.max_shield`), so `SHEILD_ABSORB_DAMAGE_COUNT`
    stays refused; `ModifyAvatarSkillCD`, `ModifySkillCDByModifierCountMixin` and skill cooldown
    tracking (official keeps cooldowns in the player avatar's `SkillComp`, saved in `AvatarBin`
    and sent in `AvatarSkillInfoNotify`; no plan holds that state and nothing here reads it);
    `AttachAbilityStateResistance` and `AttachElementTypeResistance` (their only reader is the
    duration of a server-added modifier in `addModifierOnIndex`, which this crate does not run).
  - Tests: resources `the_attack_actions_read_their_attack_info`,
    `damage_mixins_read_their_fields_and_mark_unnamed_keys`, `the_hit_predicates_read_their_fields`;
    world-ability `exec/damage.rs` `modify_damage_mixin_changes_the_recomputed_damage`,
    `a_modify_damage_mixin_skips_an_attack_tag_it_does_not_list`,
    `a_damage_mixin_with_an_unnamed_key_stays_inert`,
    `modify_be_hit_damage_adds_to_the_attack`, `clamp_damage_received_caps_at_a_max_hp_ratio`,
    `the_attack_resolves_from_the_hit_ability_site`; `exec/predicates.rs` one per hit predicate.
- [11-19-2026] (16:45:00) S4 built on `feat/world-combat-recompute`, as the 15:20:00 design:
  `exec/damage.rs` (`DamageHooks.attack` and `.mixins`, both returning at once with
  `recompute_damage` off), the four hit predicates on `PredicateCtx::hit`, and the mute and rock
  ratio props in world-combat's `DamageProps` (`props.rs`). Mixins walk abilities, then server
  buff and ability modifiers, each in list order. `ClampDamageReceivedMixin` is set without a
  predicate check, as official 3.4 `onBeingHit` evaluates none. `ByHitElementDurability`,
  `ByHitStrikeType` and `ByIsLocalAvatar` under damage mixins pass without a check: official 3.4
  has no implementation of them, so the base `ConfigAbilityPredicate::check` returns true. Not
  built: `ModifyDamageCountMixin`, `DamageStatisticsMixin`, `EntityDefenceMixin` (no 3.4 damage
  hook), `DoActionBySelfModifierElementDurabilityRatioMixin`, `ElementHittingOtherPredicatedMixin`,
  the shield damage side and `ShieldAbsorbed` (`SHEILD_ABSORB_DAMAGE_COUNT` stays refused),
  `ModifyAvatarSkillCD`, `ModifySkillCDByModifierCountMixin`, skill cooldown tracking and the
  resistance actions. The hit predicate tests were written with their checks, not against
  stubs. In-game checks on `exec/damage.rs` not run (this task may not start the client).
- [11-19-2026] (18:30:00) Review fixes on `feat/world-combat-recompute`, official 3.4: a hit
  keeps the client number (`HitCalc.unresolved`, logged at `debug!`) when the defender holds an
  `ElementShield`, `EliteShield`, `GlobalMainShield` or `GlobalSubShield` mixin (the shield damage
  side stays unbuilt), when an attacker holds `ModifyDamageCountMixin` (not modelled), or when a
  damage mixin that passes its listed check holds an unnamed key, an `actor*` delta or an unread
  predicate; `MixinKind` gains `ModifyDamageCount` and `MonsterDefend`. `MonsterDefendMixin` is
  built: its `onBeingHit` reads no config field, only zeroing the hit when the client's number is
  under 0.01, so its unnamed `HLGPLGFCHND` never blocked it. `ModifyBeHitDamageMixin` no longer
  applies `damagePercentage` or `trueDamage`, which official `onBeHittingOther` never reads; a
  BeHit mixin carrying the sub hurt or reaction critical deltas keeps the client number. A hit
  with `instanced_ability_id` 0 keeps the client number, as official `fromClient` finds no
  ability for it (the modifier parent fallback is gone). The predicate and clamp questions of
  16:45:00 are settled by hk4e-sources and the built behaviour matches official. Tests (resources
  `damage_mixins_read_their_fields_and_mark_unread_keys`, renamed, and the new `exec/damage.rs`
  ones in Tests) seen failing with each fix reverted, then passing.
- [11-19-2026] (16:14:00) Second review fixes on `feat/world-combat-recompute`: 7.2 damage mixins
  with no 3.4 hook keep the client number, by type name since `MixinKind` has no variant for them:
  `DamageLoanLendMixin`, `DamageLoanPayMixin`, `DamageShareMixin`, `HPMapToShieldMixin`,
  `ModifyBeHitDamageCountMixin`, `ModifyBeHitNewElementReactionDamageMixin` and
  `ModifyBeHitNewElementReactionDamageCountMixin` on the defender's `onBeingHit`;
  `ModifyNewElementReactionDamageMixin`, `ModifyNewElementReactionDamageCountMixin` and
  `ModifyDamageCountAfterAmplifyReactionMixin` on the attacker's `onHittingOther` (each seen in the
  7.2 pack). Every early return of `DamageHooks.attack` now logs its reason. Test
  `a_7_2_damage_mixin_without_a_3_4_hook_keeps_the_client_damage`, seen failing first.
- [11-19-2026] (17:44:45) Design, `fix/world-ability-7-2-damage-mixins`: audit of every mixin
  type name in the 7.2 pack against the hit damage hooks official 3.4 models (hk4e-sources
  `onBeingHit`, `onHittingOther`, `onBeHittingOther`: `ClampDamageReceived`, the four shield
  mixins, `ModifyBeHitDamage`, `ModifyDamage`, `ModifyDamageCount` and `MonsterDefend`). A 3.4
  kind without a hook stays out (official recomputes over it); a 7.2 kind that changes, absorbs,
  delays or rejects a hit joins `DEFENDER_7_2` or `ATTACKER_7_2` by the side that holds it.
  Additions: `DamageShieldBarMixin`, `FrequencyShieldBarMixin`, `MoonShockDamageDelayMixin` and
  `RejectArkheHitMixin` on the defender, `StarSuperconductorAddHurtDeltaMixin` on the attacker.
  Tests, one per side, each walking every name its list should hold:
  `every_7_2_defender_mixin_without_a_3_4_hook_keeps_the_client_damage`,
  `every_7_2_attacker_mixin_without_a_3_4_hook_keeps_the_client_damage`. No in-game check: the
  existing `exec/damage.rs` check covers the switch.
- [11-19-2026] (17:47:11) Built on `fix/world-ability-7-2-damage-mixins`, as the 17:44:45
  design. The 7.2 pack holds 823 mixin type names, 570 of them absent from the 3.4 server's
  `ConfigAbilityMixin`. Evidence for each addition, from its uses in the pack:
  - `DamageShieldBarMixin` (7, monster shields such as `UNIQUE_Lloigor_Primo_Shield`): the
    `ElementShieldMixin` fields (`shieldHP`, `shieldHPRatio`, `damageRatio`, `elementType`,
    `shieldAngle`) plus `onShieldBroken`, and an `AbilityMixinDamageShieldBar` invoke argument.
  - `FrequencyShieldBarMixin` (27, abyss shields such as `UNIQUE_TheAbyss_Shield_LV1`): a 30
    point shield bar that only listed attack tags (`NyxAttack`) wear down, `onShieldBroken`, and
    an `AbilityMixinFrequencyShieldBar` invoke argument.
  - `MoonShockDamageDelayMixin` (1): on `UNIQUE_Gadget_ElectricStorm_AttackOnMonster_Extra`,
    which the storm applies to the entity it hits; it deals that entity's Moon Shock damage
    (`NewElementReactionDamageByAttackValue`) after a 0.6 second delay.
  - `RejectArkheHitMixin` (1): `Pose_HasShield` of the Machina Iustitia pylon, rejecting Arkhe
    hits while the pose holds.
  - `StarSuperconductorAddHurtDeltaMixin` (1): `TeamAbility_StarSuperconductor_Buff_AddHurt`,
    attached to `CurTeamAvatars`; adds hurt by a team counter, so the attacker's side.
  Read and left out, as they read or count damage but do not change the hit:
  `OnAttackReceivedMixin` (its actions only `GetDamage` into global values),
  `DamageStatisticsByCustomRulesMixin`, `DamageStatisticsWithPredicatesMixin`, `HpDownCountMixin`,
  `StarSuperconductorListenHitEventMixin`, `HPDebtsMixin`, `DenyElementStickMixin`,
  `RepeatedAttackEventMixin`, `MonsterWeaknessBarMixin` and the UI kinds
  (`MultiElementShieldUIMixin`, `HPBarOverrideMixin`, `MuteHitEffectMixin`). 3.4 kinds with no
  server hook (`RejectAttackMixin`, `AutoDefenceMixin`, `EntityDefenceMixin`,
  `DoActionByDamageReceivedMixin`, `ElementHittingOtherPredicatedMixin`) stay out, as official
  recomputes over them. Open, not listed for want of evidence that they touch the hit:
  `HPCorrosionMixin` (Wild Hunt; only `initialValue`, its HP loss runs as separate `LoseHP`
  actions), `CalamityCrystalHitMixin` (crystal gadgets; unnamed 1.5 and 1.0 floats beside a
  `WeakPointNode` name), `RogueBallShieldGVMixin` (activity cubes; per-side shield global values)
  and `DamageSourceMixin` (one unnamed flag on the TPS avatars).
  Tests seen failing first on the missing names. In-game check on `exec/damage.rs` not run.
- [11-19-2026] (19:57:10) First review fixes on `fix/world-ability-7-2-damage-mixins`:
  `MoonShockDamageDelayMixin` leaves `DEFENDER_7_2`, since its only use fires a separate Electric
  `NewElementReactionDamageByAttackValue` after 0.6 seconds and changes no hit landing on its
  holder (that Electric attack keeps the client number anyway); the 7.2 control in
  `a_7_2_damage_mixin_without_a_3_4_hook_keeps_the_client_damage`, seen failing first, pins it.
  Both list tests now also hold each name in a modifier, the slot the 7.2 pack uses. Two in-game
  checks join `exec/damage.rs` (a shield bar monster, the Star Superconductor hurt delta), not run.
  Also audited: the obfuscated mixin type names (vehicle Skiff, Sorush and Flightgear files and
  one Shamansaurus gadget) were read and none is listed: `LIFBJIECEDK` has `ShieldBarMixin`'s
  fields (a 3.4 kind with no hit hook), `GHFKNABJGLL` runs vehicle auto-heal actions on an
  `HPDown` event, the rest are movement, camera or UI kinds. Open: `AreaLevelOverrideMixin` (level
  20 on `UNIQUE_TheGrey_AreaLevelOverride`, a team ability of a TPS gallery) may override the
  avatars' level, but the team entity holds it and neither list sees it, as `run_mixins` walks
  only the attacker and the defender. Gate with `OPEN_SHEN_TEST_PACK` set: fmt, clippy and
  `cargo test --workspace` (5464 passed) passed.
- [11-19-2026] (21:30:00) Second review fixes on `fix/world-ability-7-2-damage-mixins`: the 7.2
  mixin test gained a control, an unlisted name held in a modifier on either side still
  recomputes. Correction to the entry above: `run_mixins` runs on the attacker, its
  `canBeModifiedBy` gadget owners and the defender, none of which reaches the team entity; the
  override sits in gallery 89305 (`GALLERY_TYPE_THE_GREY_LEVEL3`), whose
  `AbilityGroup_TheGrey_AreaLevelOverride_Team` the pack does not define, so the team-entity
  holder is inferred from the name.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#gadget-and-monster-controllers`.
- [11-20-2026] (02:31:16) The `AvatarSkillStart` action emits `AvatarSkillStarted { avatar, skill_id }`
  (official `AbilityAvatarSkillStartEvent`), which the game seam routes to the quest `SKILL`
  content of the avatar's owner.
- [11-20-2026] (03:30:41) Skill particles, Anemo Traveler on a hilichurl: the invoke read as the
  drop-ball action (`ABILITY_NONE`, `local_id` 131603 on `Avatar_Player_UziExplode`) is
  `Cooldown_Count`'s `onRemoved` fail-branch `AvatarSkillStart` for skill 10067, the tap
  cooldown, and runs as built. The balls come from `Avatar_Player_UziExplode_Strike_01`, whose
  `GenerateElemBall_UziExplode` `onAttackLanded` applies `DropBall_Base_1` or `_2` to the hit
  monster; their `onAdded` `GenerateElemBall` is what the client would invoke. The client never
  sent either (Open questions). Test
  `the_anemo_traveler_skill_sites_match_the_7_2_client_invokes` pins both sites.
- [11-20-2026] (06:11:40) Skill particle review fixes. The real-pack test now pins `cd_ratio` 1.0
  at 131603, the fail branch (the success branch is 1.6). Runtime tests on the real pack in
  `elem_ball.rs` drive the logged invoke (`ABILITY_NONE`, head modifier 22, ability 21) to
  `AvatarSkillStarted` for 10067, and `DropBall_Base_1` applied to a monster through a modifier
  change, then its `GenerateElemBall` invoke, to two Anemo particles. The skill particle open
  question no longer calls the cause client-side and points at the echo fix's branch; decoding a
  raw ball body is not built, as it needs a client codec in the game server (Open questions).
- [11-20-2026] (06:22:05) Second review fix: the skill particle open question now credits
  `fix/world-combat-forward-raw-invokes` with both server-side candidates, the hit echo and the
  7.2 monster `Abilities`, leaving only the in-game run.
- [11-20-2026] (05:40:20) `fix/world-combat-forward-raw-invokes`: on the 7.2 client an avatar skill's hit never made
  the client apply `DropBall_Base_1` to the monster, so no `GenerateElemBall` invoke reached the
  server. Two server causes are fixed: forwarded invokes lost the client's unknown hit effect
  fields (007's entry), and 7.2 monsters held no ability instances (044's entry). The particle
  drop itself is an in-game check on world-scene `src/invoke.rs`, not run.
- [11-20-2026] (09:12:40) Design for five client-read questions on
  `feat/world-ability-72-client-reads`, each read from the 7.2 client's config class first.
  - `ReviveDeadAvatar` other-player switch: the 7.2 client's config (a `ReviveAvatar` subclass,
    itself a `HealHP` subclass) adds a dynamic float, a float, a uint and one bool beyond `HealHP`,
    which is official's `skillID`, `cdRatio`, `range` and `isReviveOtherPlayerAvatar`; the 7.2
    pack names the bool `isReviveOtherPlayerAvatar` (one use, `range` 40). `KGHOMBBGBDI` was a 7.1
    client token. Resources: `ActionParams::ReviveDead(Box<ReviveDeadParams>)` with the `HealHP`
    fields flattened, `is_revive_other_player_avatar` and `range` (official default 50).
    Executor as official `reviveDeadAvatarHandler`: the switch picks every player's field avatars
    in the target player's scene (`foreachAvatarInSceneTeam`) or the target player's own
    (`foreachMyAvatarInSceneTeam`); a dead avatar revives only when its player's location is
    within `range` of the target player's (official `getPlayerLocation` on both; no location for
    the target player revives nobody). Unit tests, in-game check for the co-op revive.
  - `KillSelf` 7.2 fields: the 7.2 client's `KillSelf` class fills `configIdArray` when it
    loads and copies it, and none of its run paths reads it, so it is no filter; 3.4 has no such
    field. The filter is removed and the field no longer read (test: a `KillSelf` carrying
    `configIdArray`, `hideEntity` and `doOffStage` parses to its official fields only).
    `hideEntity` is 3.4 `KillSelf::hide_entity` and `doOffStage` 3.4's base action
    `do_off_stage`; official `killSelfHandler` reads neither, and the client reads one `KillSelf`
    bool in its own kill path to call an entity display method. Nothing else changes.
  - Heal tag: the 7.2 client's `EKFEGIIACOL` check passes only for a heal event context whose
    tag field (token `AMAHJLOKEIE`, the same token as `HealHP`'s) is in its string list
    (`IGECLMHPMKP`), ordinal compare, and fails outside a heal. The pack's `HealHP` tags are
    exactly the listed names (`Clorinde_ElementalArt_Heal`, `Arlecchino_ElementalBurst_Heal`,
    `Charlotte_ElementalBurst_Heal`, `Furina_GoddessStatue`). Starlight names them `ByHealTag`,
    `healTags` and `healTag`. Resources: `HealHpParams::heal_tag` (`healTag`, 7.2
    `AMAHJLOKEIE`), `PredicateKind::HealTag` (`EKFEGIIACOL`) with `Names` from `healTags` (7.2
    `IGECLMHPMKP`). World-ability: `PredicateCtx::heal_tag: Option<&str>`, set by
    `SwitchHealToHPDebtsMixin`'s check from the `HealHP` tag or the invoke payload's tag. Unit
    tests for the parse, the check and both switches; a real-pack test.
  - The four uncertain 7.2 mixins, all client-only, no server code: `HPCorrosionMixin` writes
    `initialValue` into a float of an entity display component on add and -1 on remove;
    `CalamityCrystalHitMixin` runs its `onBeingHit` actions after its predicates on up to four
    hits and plays a particle at the hit position; `RogueBallShieldGVMixin` sets the four side
    global values on its holder, rotating them every `PCIFCKKEDFA` seconds;
    `DamageSourceMixin` registers its holder's entity id with two client managers by its two
    flags. None changes, absorbs or rejects a hit.
  - `AreaLevelOverrideMixin`: the 7.2 client pushes it into its level manager's override list
    (flag `IAMCMEKCMII`) and the last override's uint (`DIBHNMPHEKA`, 20) replaces the area level
    its entity level lookup returns; whether its damage reads that level is not recovered. Built
    as official `AbilityGlobalSubShieldMixin::onBeingHit` walks the avatar's player's team entity:
    `run_mixins` on `HittingOther` and `BeingHit` also walks the actor's team entity, and a held
    `AreaLevelOverrideMixin` keeps the client number. Unit test with a team entity; in-game check
    stays on `exec/damage.rs`.
- [11-20-2026] (10:45:37) Built as the 09:12:40 design on `feat/world-ability-72-client-reads`.
  Every new test was seen failing on a `todo!()` stub first.
  - `ReviveDeadAvatar` reads `isReviveOtherPlayerAvatar` and `range` (`ReviveDeadParams`); tests
    `revive_dead_avatar_revives_every_dead_avatar_of_the_targets_player` (the guest stays dead
    without the switch), `revive_dead_avatar_reaches_other_players_in_range_behind_its_switch`
    and `revive_dead_avatar_revives_nobody_without_the_target_players_location`.
  - `KillSelf` no longer reads `configIdArray` and spares nobody; test
    `kill_self_reads_none_of_its_7_2_display_and_preload_fields`. This corrects the open
    question's premise: `hideEntity` and `doOffStage` are 3.4 fields official never reads.
  - The heal tag is read: `HealHP`'s tag reaches `switch_heal`, the invoke's tag reaches its own
    switch, and Clorinde's and Arlecchino's switches spare only their own heal. Tests
    `heal_hp_reads_its_7_2_heal_tag`, `the_7_2_heal_tag_check_reads_its_tag_list`,
    `the_heal_tag_check_passes_only_a_listed_heal_tag`,
    `a_switch_spares_the_heal_its_tag_check_lists`,
    `a_switch_invoke_checks_the_tag_its_payload_carries` and the real-pack
    `the_real_pack_heal_tags_and_revive_switch_match_the_7_2_data` (four tag checks, every listed
    tag a real `HealHP` tag, one other-player revive at range 40).
  - The four uncertain mixins are recorded client-only above; none is listed.
  - `AreaLevelOverrideMixin` on the actor's team entity keeps the client number; test
    `a_team_area_level_override_keeps_the_client_damage`.
  - In-game checks (all unticked) in `crates/open-shen-world-ability/INDEX.md`: the co-op
    other-player revive on `exec/actions/`, Clorinde's switch on `exec/mixins/`, the area level
    override on `exec/damage.rs`. The pack defines no ability group granting the override to a
    team entity, so that check may never fire until one does.
- [11-20-2026] (11:30:29) Review fixes on `feat/world-ability-72-client-reads`.
  `SwitchHealToHPDebtsMixin`'s invoke no longer runs when the switch holds a heal tag check, and
  a payload without a tag no longer decodes (tests
  `a_switch_invoke_under_a_heal_tag_check_stays_inert`,
  `the_switch_payload_decodes_amount_and_tag`); the heal tag check also parses under Starlight's
  `ByHealTag`, the name 018 may rename `EKFEGIIACOL` to (test
  `the_heal_tag_check_also_parses_under_starlights_type_name`). Two Open questions added: the
  overridden area level in the 7.2 damage formula, and the switch invoke's layout and timing.
- [11-20-2026] (12:05:00) Second review fixes: a switch payload without a tag decodes again with
  an empty tag (proto3 leaves an empty string off the wire), so a switch with no heal tag check
  keeps its tagless heals; the 11:30:29 "a payload without a tag no longer decodes" is withdrawn.
  The invoke half of the 09:12:40 design is withdrawn for switches holding a heal tag check (see
  11:30:29); `a_switch_invoke_checks_the_tag_its_payload_carries` was replaced by
  `a_switch_invoke_under_a_heal_tag_check_stays_inert`.
- [11-20-2026] (12:17:05) Design for phlogiston balls, branch
  `feat/world-ability-ore-and-phlogiston` (human: "BUILD 7.x behaviour (spawn per the 7.0
  reference)"). Starlight (kitkat-multiverse), 7.0, `GenerateElemBallHandler` reads the per-ball
  amount of `ITEM_USE_ADD_PHLOGISTON` at param index 0, as for `ITEM_USE_ADD_ALL_ENERGY`; count,
  the 20-ball limit and the spawn are unchanged. This replaces the 04:21:35 "refused as official
  3.4 does" for that op.
  - 017: `ItemUseOp::AddPhlogiston` (`ITEM_USE_ADD_PHLOGISTON`); the 7.2 rows 2030 to 2032 hold 20.
  - `elem_ball.rs` `ball_count`: that op's index 0 is the per-ball amount.
  - Tests, seen failing first: resources `energy_item_uses_read_their_ops_and_keep_their_params`
    reads the op; `elem_ball.rs` `all_energy_items_read_param_index_zero` (one phlogiston ball
    for 6) and `forty_base_energy_makes_two_phlogiston_balls`.
  - 7.2 sources (16 ability files): mostly scene gadgets
    (`SceneObj_Area_Nt_Property_Ani_Stone_FireStonePile_01`, `PhlogistonParticle_01`), one monster
    ability, `Monster_Natsaurus_Hookwalker_Primo_FireBall_01`; no avatar ability makes them.
  - Not built: what a picked ball fills. Its material is `useOnGain`, which reaches world-combat's
    `use_energy_item`, and that applies no phlogiston op.
  - In-game (unticked, on world-gadget's `elem_ball.rs`): as Kachina in Natlan, drill a glowing
    phlogiston rock pile (`FireStonePile_01`) with her skill until it breaks; two red phlogiston
    balls (item 2030) drop where it stood and can be picked up.
- [11-20-2026] (12:17:05) `DropSubfield` (S2) is designed in 049 (ore subfields): world-gadget
  registers its executor; `drop_subfield` there is the official `dropSubfieldHandler`.
- [11-20-2026] (12:29:21) Phlogiston balls built as the 12:17:05 design, both tests seen failing
  first; the in-game check is recorded unticked on world-gadget's `src/elem_ball.rs`, not run.
  The `DropSubfield` executor is registered from world-gadget (049).
- [11-20-2026] (12:52:25) Review fixes: a second unticked in-game check on world-gadget's
  `src/elem_ball.rs` covers the monster source: fought as Kachina, a Hookwalker Primo's
  exploding fireball (`baseEnergy` 20, material 2030) drops one red phlogiston ball. Not run.
- [11-20-2026] (15:40:59) 043 knock-on: `DeductStamina`, `CostStaminaMixin` and the `AvatarSkillStart` cost
  go through 043's `change_avatar_stamina` (`is_swim` as `force_zero_die`, false for the skill
  start); a deduction or cost whose payload does not decode changes nothing, as official.
- [11-20-2026] (17:04:33) 043 knock-on from `feat/world-combat-element-share-cd`: there is no
  `try_start_share_cd`. `AvatarShareCDSkillStart` calls `check_share_cd(world, player,
  ShareCdId(skill.shareCDId))`, then `update_share_cd(.., shareCDType)` with that skill's index.
- [11-20-2026] (17:25:00) Design for the remaining S1, S2 and S4 actions on
  `feat/world-ability-actions-rest`, against official 3.4. No `doAction` returns a status, so a
  handler's -1 is a log, never an `AbilityInvocationFailNotify`.
  - Resources (`action.rs`): `ActionKind` gains, with typed params under their 3.4 names,
    `AddServerBuff` and `RemoveServerBuff` (`sBuffId`, `time`, `isTeamBuff`),
    `AvatarShareCDSkillStart` (`skillID`, `shareCDType`), `ChangeTag` (`tag`, `isAdd`),
    `ServerLuaCall` and `ServerLuaTriggerEvent` (`funcName` or `sourceName`, `luaCallType`
    default `Gadget` with 3.4's `OwnerGadegt` spelling and `Other` for 7.2's additions,
    `isTarget`, `param1` to `param3`, `paramNum`, `callParamList`), and for 048 and 049's
    executors `CreateGadget` and `CreateMovingPlatform` (`gadgetID`, `campID`,
    `campTargetType`, `byServer`, `ownerIsTarget`, `lifeByOwnerIsAlive`, `lifeByOwnerV2`,
    `sightGroupWithOwner`, `enableRotationOffset`; the born position is the payload's),
    `Summon` (`monsterID`, `summonTag`, `bornSlotIndex`, `sightGroupWithOwner`, and 3.4's
    `aliveByOwner`, `hasDrop`, `isElite`, `levelDelta`, `affixList`, which 7.2 hides; 7.2's
    `PJEGBFJJDOB` is read as `aliveByOwner`, client-checked 2026-11-26, and `DBHGLFOFDIE` and
    `PGPKECLLGBH` as `affixList` and `levelDelta` by class shape (the `Summon` class's only uint
    array and only `DynamicInt`; no 7.2 row sets `PGPKECLLGBH`). `levelDelta` reads like official's
    `DynamicInt`: a key, a non-number or null counts as 0 without invalidating the action, and an
    affix list skips null or negative entries),
    `KillServerGadget` (`gadgetInfo.configID`), `TriggerDropEquipParts` (`dropAll`,
    `equipParts`), `TriggerThrowEquipPart` (`equipPart`) and `TriggerCreateGadgetToEquipPart`
    (`equipPart`, `gadgetID`). `MixinKind` gains `ServerCreateGadgetOnKillMixin` (`campID`,
    `campTargetType`, `gadgetIDList`, `randomCreate`), `FieldEntityCountChangeMixin`,
    `ScenePropSyncMixin`, `MoveStateMixin` and `WindSeedSpawnerMixin` (official reads only their
    invoke payloads). The real-pack test pins each new kind's 7.2 site count.
  - `exec/mod.rs`: `MixinHooks::on_owner_killed`, official `onKill`, which `Creature::onDie` runs
    on every mixin of the dying creature in `foreachMixin` order; `owner_killed(world, entity)`
    walks them, for 048's death path to call. The walk (`mixin_slots`, `slot_ctx`) moves from
    `damage.rs` to `mixins/mod.rs` unchanged.
  - `actions/buff.rs`: `AddServerBuff` as official `addServerBuffHandler`: on an avatar target,
    world-combat's `add_avatar_buff(sBuffId, (int)(1000 * time))`; on a monster or gadget,
    `add_creature_buff` (043's creature buffs, off unless `[game.combat] creature_buffs`); any
    other target or a refused add logs at `debug!`.
  - `actions/tag.rs`: `EntityTags(BTreeSet<String>)` (official `tag_set_`, strings since the
    notify and `SceneEntityInfo.tag_list` carry them), `ChangeTag` as official
    `Creature::changeTag` on the target: insert or erase, then `EntityTagChangeNotify` to every
    player in its scene, sent even when the set did not change; an entity info hook fills
    `tag_list` in set order.
  - `exec/lua.rs`: intent `AbilityLuaCall { call_type, src, source, target, function, params,
    param_num, call_param_list, uid }`, 053's to execute as official `handleAbilityLuaCall`
    from `getLuaCallScriptAndCtxVec` on. The `ServerLuaCall` executor does the half before it:
    `src` is the target under `isTarget`, else the invoke's entity; the three params are
    evaluated only when `paramNum` is non-zero (else 0); a `paramNum` above 3 logs and pushes
    nothing. `ExecCtx` names no sender, so `uid` is the player owning the invoke's entity (agent
    pick, as `GetTeamTotalMaxEnergyToOverridemap`; superseded by the review fixes below: `uid`
    is the sender, through `ExecCtx::sender`). `AbilityLuaReturned` is not built: official
    only logs a non-zero return.
  - Not built, with reasons: `RemoveServerBuff`'s executor (world-combat keeps its buff removal
    private); `AvatarShareCDSkillStart`'s (017's `AvatarSkillRow` has no `shareCDID`, which 7.2
    hides as `MGHCOOIHKFA`: every value is a `ShareCDExcelConfigData` id); `ModifySkillCD`,
    `ModifyAvatarSkillCD`, `ModifySkillCDByModifierCountMixin` and skill cooldown tracking
    (official `Skill` keeps `full_cd_time_list` in `AvatarBin`, sends it in
    `AvatarSkillInfoNotify` and on a start inside it only logs `ANTI_CHEAT_SKILL_CD_WRONG`; the
    row lacks `cdTime` and `ignoreCDMinusRatio`, and no plan holds the saved state);
    `AttachAbilityStateResistance` and `AttachElementTypeResistance` (official reads them only
    in `addModifierOnIndex` for a modifier the server adds itself, which this server never
    does); `SetSystemValueToOverrideMap` and `SetCrystalShieldHpToOverrideMap`
    (`ElementCoeffExcelConfigData` is not loaded, and 931 of the 933 7.2 sites are
    `ElementLevelCo`, which reads the area or dungeon revise level nothing models);
    `CopyGlobalValue` and `SetOvergrowDamgeToGlobalValue` (they write official
    `server_dynamic_value_map_` without a notify, which `values.rs` has no writer for, and
    `ElementDefine::SUFFIX_REACTION_DAMAGE` is not recovered); the shield damage side and
    `ShieldAbsorbed` (7.2 still maps neither `attackee_hit_force_angle` nor the shields'
    `max_shield`); `ChangeEnviroWeather` and `RequestEscoffierFood` stay stubbed.
  - Tests: resources `the_buff_share_cd_and_tag_actions_read_their_fields`,
    `the_lua_actions_read_their_call_type_and_params`,
    `the_gadget_and_equip_part_actions_read_their_fields`,
    `the_gadget_mixins_read_their_fields`; world-ability `actions/buff.rs`
    `add_server_buff_adds_the_buff_to_the_avatar_target`,
    `add_server_buff_on_a_monster_does_nothing`; `actions/tag.rs`
    `change_tag_adds_and_removes_entity_tags`, `change_tag_notifies_every_player_in_the_scene`,
    `entity_info_carries_the_entity_tags`; `exec/lua.rs`
    `server_lua_call_requests_the_lua_call_with_evaluated_params`,
    `server_lua_call_without_a_param_num_passes_zeros`,
    `server_lua_call_under_is_target_calls_on_the_target`,
    `server_lua_call_with_more_than_three_params_requests_nothing`; `exec/mixins/mod.rs`
    `owner_killed_runs_every_held_mixin_hook_in_foreach_order`.
  - In-game (unticked, on `src/exec/actions/`): use Columbina's elemental burst, whose field
    adds the `Columbina_ElementalBurst_MoonField` tag, then have a co-op guest join while it is
    up; the field plays on both clients with no `AbilityInvocationFailNotify`. 053's
    `ServerLuaCall` run is its own check.
- [11-20-2026] (17:43:52) Built on `feat/world-ability-actions-rest` as the 17:25:00 design says:
  the resources variants and params, `MixinHooks::on_owner_killed` with `owner_killed` (nothing
  calls it yet; 048's death path is to), `AddServerBuff` (`actions/buff.rs`), `ChangeTag` with
  `EntityTags` and the `tag_list` info hook (`actions/tag.rs`), and `ServerLuaCall` into the
  `AbilityLuaCall` intent (`exec/lua.rs`). Until 053 registers an executor for that intent, each
  call is dropped with the throttled "no executor" warning instead of the unimplemented count.
  Agent picks: `uid` is the player owning the invoke's entity (since replaced by the sender's),
  and `EntityTags` holds strings, not hashes. `EntityTags` starts empty: the config's
  `entityTags.initTags`, which official `Gadget` and `Monster` init insert without a notify, are
  left to 048 and 049. The load is timed in a debug test build (whole 7.2 pack 9.4 s, ability
  area 7.7 s); the five kinds absent from ability files appear nowhere in the 7.2 `BinOutput`.
- [11-20-2026] (18:33:55) Review fixes on `feat/world-ability-actions-rest`.
  `ExecCtx` carries the invoke's `sender` (none in server hooks), and `AbilityLuaCall` is
  resolved when the action runs, as the Lua intents section now shows: `uid` is the sender, as
  official `context.uid`, and no creature handle survives into the intent, since a `KillSelf`
  later in the same action list may despawn `src` first. `LuaCallType` reads 3.4's
  `AbilityGroupSourceGroup`. `ChangeTag` keeps the tag on an entity off any scene and skips only
  the notify. `owner_killed` takes the `CreatureDied` and hands it to each `KillFn` hook; nothing
  subscribes it yet (open task, `lib.rs` is outside this branch). `ServerFinishWatcherMixin` is an
  open task, the `CopyGlobalValue` question is answered, the design blocks match what was built,
  and the in-game `ChangeTag` check now watches `tag_list` and the notifies. Tests
  `a_monster_server_lua_call_requests_the_call_with_the_sender_uid` (through the invoke stream
  and `exec::init`), `server_lua_call_resolves_a_group_src_and_its_owner_player`,
  `server_lua_call_from_an_avatar_names_its_player`,
  `server_lua_call_under_an_owner_type_without_an_owner_has_no_src`,
  `change_tag_off_any_scene_keeps_the_tag_and_sends_nothing` and
  `add_server_buff_on_a_player_owned_gadget_does_nothing`, each seen failing first (the last
  with the avatar guard removed, since the guard already existed). Not run in-game.
- [11-20-2026] (19:29:42) Second review fixes on `feat/world-ability-actions-rest`.
  `LuaCallSrc` takes its group and config id and its new `gadget_id` from `LuaCallHooks`, which
  world-group and world-gadget install at init, since no entity carries world-scene's `ConfigRef`
  and world-ability cannot read `FromGroup` or `Gadget`; both are captured when the action runs,
  so a `Gadget`-type call keeps its controller key after a later `KillSelf` (41 of the 96 such
  sites in the 7.2 pack). The Lua intents section, the `ServerLuaCall` row and 053's gadget half
  say so. Tests `server_lua_call_resolves_a_group_src_through_the_installed_hooks` (replacing the
  hand-inserted `ConfigRef` test) and world-gadget's
  `a_group_gadget_resolves_its_lua_call_group_and_gadget_id_through_the_hooks`, both seen failing
  first; `server_lua_call_under_an_owner_type_resolves_the_gadget_owner` was seen failing with the
  owner swap moved to the `Gadget` type, since the swap already existed. The `ChangeTag` in-game
  check expects the add notify on the host only. Not run in-game.
- [11-20-2026] (22:26:41) 048 knock-on from `feat/world-gadget-monster-gaps`: the `owner_killed`
  subscription task is done by world-gadget's `ability::on_creature_died`, the only subscriber;
  the task now says world-ability must not subscribe it too.
- [11-22-2026] (16:51:48) S3 on `feat/world-ability-s3-actions`, design and code, not yet
  compiled. `UseItem` follows official `useItemHandler`: the invoke's entity must be its target
  and an avatar with a player, then the intent `UseItemFromAbility { uid, item, count }`
  (`actions/item.rs`); taking the smaller of `count` and the bag's count, nothing at 0, with
  `ACTION_REASON_ABILITY` is the seam executor's (032, not built). `RequestEscoffierFood` has no
  official handler: it emits `AbilityCookRequested` for the target, or the target's top owner
  when the target is no avatar, since 7.2 runs it from the `CookFood_Gadget_Handler` modifier
  of the `SkillObj_Escoffier_CookFood` gadget (agent pick); whether the client sends that site
  invoke at all stays 068's client recovery. `ChangeEnviroWeather` is not built: 039's weather
  areas hold no ability climate or transition time, and mapping it onto `SetWeatherArea`, which
  opens and closes areas, would not be official, so its row is blocked. Resources:
  `ActionKind::UseItem` with `UseItemParams`, and `RequestEscoffierFood` with no params; the
  real-pack inventory pins 4 and 1 sites, counted by a grep of the 7.2 pack. Not run in-game.
- [11-23-2026] (03:56:27) M8 batch B8 on `feat/game-ability-item-cook-routes`. Design, against
  official 3.4: `AbilityServerFinishWatcherMixin::onKill` does not finish the watcher; for each
  player `Monster::getEngagedPlayerOnScene` names (alerted players, players it killed, the
  killer's player, all in its scene) it calls `tryAddWatcherProgress(watcher_id, 1)`, one step.
  So the plan's `WatcherFinished` to `finish_raw` is replaced by `WatcherProgressAdded { uid,
  watcher_id }`, routed by 032 to 061's new `add_raw(world, player, id, 1)` (agent pick: official
  wins over the plan text). The hook lives in world-gadget's `monster/watcher.rs`, registered
  beside 048's on-kill gadget, since the monster check and the engaged players (`hated_by`) are
  that crate's, and runs from `owner_killed` before the monster leaves. Its predicates see the
  monster as source, the killer as target and a hit carrying only the kill's attack tag, as
  official's `PredicateParam` with a fresh `AttackResult`. Resources:
  `MixinKind::ServerFinishWatcher` and `FinishWatcherParams { watcher_id }` (`watcherId`); the
  real-pack inventory pins 115 sites. Client recovery: 7.2 adds `predicatesForeach` to 14 sites,
  an obfuscated predicate naming the previous watcher id; it is not read, so it gates nothing.
  Tests: the three hook tests and player-watcher's `add_raw` test, each seen failing on a
  `todo!()` stub; the parse test was written with the variant. The seam routes for
  `UseItemFromAbility` and `AbilityCookRequested` are built (032's entry of this date).
  `ChangeEnviroWeather` is not built (optional in this batch, still blocked as above). Not run
  in-game.
- [11-23-2026] (08:09:04) Integration M review fix: 032 no longer routes `AbilityCookRequested`
  (068 Open question 4, taken as an assumption), so `RequestEscoffierFood` still emits it but
  nothing cooks on it; the `cook.rs` doc and the in-game check on `INDEX.md` say so.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: 039's `ClimateMeter`
  exists; `AddClimateMeter`, `ResetClimateMeter` and `ResistClimateMixin` stay unbuilt (S3 task).
- [11-23-2026] (18:05:15) on `feat/world-ability-special-energy`: special energy (design under
  "Special energy (7.2, post-3.4)"). `FightProp` gains 77, 78 and 1007; 017's `AvatarSkillRow`
  reads the scrambled type, size and start cost, `SkillStartParams` the scrambled energy ratio;
  056 puts size and start into `Base`; 042's `FightProps` gains the gauge (`special_energy`,
  `burst_pool` for the recalc clamp, save and restore) and `energy.rs` `add_special_energy` and
  `clear_special_energy`; `AvatarSkillStart` clears it for a burst with a start cost; 034's
  `energy` fills it. Recovered from the 7.2 client's own invokes: argument 25 carries the delta as
  a fixed32 float at field 5, `ONLY_SERVER`; the protocol gains argument 25 and
  `AbilityMetaAddSpecialEnergyValue` (base, v72 at 5) and `meta.rs` applies the delta. In-game
  checks on `crates/open-shen-world-ability/INDEX.md`, not run.
- [11-23-2026] (22:26:48) M8 W6 on `feat/world-ability-climate-and-lua-calls`, design against
  official 3.4 (`AbilityComp` handlers, `AbilityResistClimateMixin`, `PlayerBasicComp`).
  Resources: `ActionKind` gains `AddClimateMeter` (`ClimateMeterParams { climate_type, value }`,
  type default `Normal`), `ResetClimateMeter` (no params) and `ChangeEnviroWeather`
  (`EnviroWeatherParams { area_id, climate_type, trans_duration_s }`); `MixinKind` gains
  `ResistClimate` (`ResistClimateParams { climate_types, source, trend, ratio, stage }`, the 3.4
  defaults `All`, `All`, `Both`, with `ClimateSourceType`, `ClimateTrendType` and
  `AvatarStageType`). `actions/buff.rs` `remove_server_buff`, official `removeServerBuffHandler`:
  an avatar target only; `isTeamBuff` removes the player's team buff through world-combat's
  `del_team_buff_id` only while the player holds it, else the avatar's own through
  `del_avatar_buff`, now public. `actions/climate.rs`: `AddClimateMeter` evaluates `value` and
  calls 039's `change_climate_meter` on the target's player with the named type's code;
  `ResetClimateMeter` calls `reset_climate_meter`; `ChangeEnviroWeather` resolves its area as the
  catalogue row says and calls `set_ability_climate`, a refused area only logging.
  `mixins/climate.rs`: `ClimateResists` on the player, `ClimateResist::counts(on_stage, query)`
  and `climate_resist_ratio`, installed as 039's `ClimateResistHook`. Agent pick, literal 3.4: the
  decompiled `calcTotalClimateMeterResistRatio` checks `climate_type_vec` only for an `OffStage`
  entry, so a `Current` or `Both` resist counts for every climate type that passes its source and
  trend. Tests (world-ability): `remove_server_buff_takes_the_buff_off_the_avatar_target`,
  `a_team_remove_takes_the_buff_off_the_player_and_its_copies`,
  `a_resist_counts_for_its_stage_source_and_trend`,
  `only_an_off_stage_resist_checks_the_climate_type_as_3_4_does`,
  `an_avatar_resist_mixin_sums_into_the_players_ratio_until_removed`,
  `a_resist_mixin_off_an_avatar_is_not_listed`, `a_resist_of_an_avatar_off_the_team_does_not_count`,
  the three climate action tests and the area resolution test; resources
  `the_climate_actions_read_their_type_value_area_and_duration` and
  `the_resist_climate_mixin_reads_its_filters_with_the_data_defaults`. In-game checks on
  `crates/open-shen-world-ability/INDEX.md`.
- [11-24-2026] (01:04:13) On `feat/world-ability-snezhnaya-cold`: "Snezhnaya cold" written from the 7.2 pack,
  the 7.2 dump and the 7.0 client. Built only the settled part: `ColdHideAndSeek` is
  `JsonClimateType` 14 (resources `climate_area.rs`, world-scene `climate_rates.rs`), so
  `AddClimateMeter` and `ResistClimateMixin` with it now act (test
  `the_hide_and_seek_cold_moves_the_meter_under_its_client_code`, seen failing first; the unknown
  name test now uses `Lukewarm`). The frigid attach and meter are not built: their rules are
  server data (`079#snezhnaya-frigid`). Three in-game checks on
  `crates/open-shen-world-ability/INDEX.md` (`src/exec/mixins/`), not run.
- [11-24-2026] (05:08:26) `fix/world-ability-coop-invoke-sites`: in co-op a guest's Skirk drew
  `AbilityInvocationFailNotify` at local id 6326308 of `Avatar_Attack_ReviveEnergy`. That id is
  modifier 4 (`Avatar_Sword_ReviveEnergy_Handler`), mixin 4 (the fifth `AttackReviveEnergyMixin`
  across the five handlers), config 1, action 3: the 7.2 client numbers the mixin's
  `fireEffectActions` map (element to `FireEffect`) as config 1 after `reviveAction`, on the same
  counter. Official 3.4's `getAllSubActions` keeps no map member, so 3.4 and the build had no site
  there. The client sends the effect only when another player needs it (forward
  `TO_ALL_EXCEPT_CUR`), so solo has the same gap but never reaches it. `site.rs` gains a `Dict`
  member, used only for `fireEffectActions`, numbered in key order; the 7.2 client's own entry
  order is not recovered, and every 7.2 entry is a plain `FireEffect` the server relays, so the
  order changes nothing the server runs. Not a co-op ability table gap: the instance and modifier
  resolved, only the site was missing. Test
  `a_revive_energy_fire_effect_dict_is_one_list_after_the_revive_action` (seen failing first).
  In-game check on `crates/open-shen-resources/src/INDEX.md` (`binout/ability/site.rs`), not run.
- [11-24-2026] (06:30:00) Skill cooldown recovery (`feat/m8-recovery-r3`):
  - `shareCDID` is `MGHCOOIHKFA`: the same identifier is the skill row's and `ClearShareCD`'s
    field (one source name is one identifier in the 7.2 client), and every value is a
    `ShareCDExcelConfigData` id. `cdTime` and `ignoreCDMinusRatio` are named in the 7.2 pack (641
    and 324 rows); only 017's `AvatarSkillRow` lacks them.
  - `ModifySkillCD` has no use in the 7.2 pack. `ModifyAvatarSkillCD` (145 uses) names `cdDelta`,
    `cdRatio`, `skillID`, `skillSlot`, `doOffStage`, `target` and `predicates`, plus 7.2's
    `LJGDCEHKPDC` (a dynamic float, 12 uses) and `NHNGMHMKHFE` (a bool, 6); neither is a 3.4
    field.
  - The shields' `max_shield` and shield are recovered into the v72 protocol (the global shield,
    element shield and shield bar invokes); `attackee_hit_force_angle` is not, so the shield
    damage side and `ShieldAbsorbed` stay refused.
  - The damage mixin's hidden `elementTypeModifier` is `BHKOMONNCEE` on shape only (the one
    field of its own class type, at the 3.4 field's place among the floats); unconfirmed, so the
    mixins carrying it stay inert.
  - Nothing built: skill cooldown tracking still has no plan holding its saved state, so
    `AvatarShareCDSkillStart`, `ModifySkillCD` and `ModifyAvatarSkillCD` stay unbuilt.

[11-24-2026] (07:39:58) Skill cooldowns on `feat/world-ability-skill-cooldowns`, built as the
"Skill cooldowns" design says, official 3.4 `Skill` and `SkillComp`. `SkillCooldowns` sits in the
seam; world-ability's `actions/cooldown.rs` starts a cooldown from `AvatarSkillStart` and runs
`ModifyAvatarSkillCD`, `AvatarShareCDSkillStart` and `ClearShareCD`; player-core saves it in
`AvatarBin.skill_cds` (22) and sends it in `AvatarInfo.skill_map` and, after a costume change,
`AvatarSkillInfoNotify`. 017's `AvatarSkillRow` reads `cdTime`, `ignoreCDMinusRatio`, `cdSlot`
and `shareCDID` (7.2 `MGHCOOIHKFA`, through an alias). Tests seen failing on `todo!()` stubs,
then passing. Agent picks: the tracking is not behind `recompute_damage` (it refuses nothing);
the save keeps the start in player time, not official `pass_cd_time`; `ClearShareCD` clears the
share cooldown of the player owning the invoke entity's top owner; a depot change keeps the map;
`Actor_SkillCDMinusRatio` is the clamp row. Not built: the share cooldown client sync
(`AllShareCDDataNotify` fields not recovered in 7.2), `ModifySkillCD` (unused in 7.2),
`ModifySkillCDByModifierCountMixin`, `ReviveDeadAvatar`'s `skillID` gate, and 7.2's
`LJGDCEHKPDC` and `NHNGMHMKHFE` on `ModifyAvatarSkillCD` (no recovered meaning, ignored). The
damage mixins carrying `BHKOMONNCEE` stay inert. In-game checks recorded unticked in world-ability's
and player-core's indexes; none run.

[11-24-2026] (09:18:29) On `fix/player-core-skill-info-on-enter`: a skill cooldown was lost on a
relog and on a scene change although `AvatarInfo.skill_map` carried it. Official 3.4 sends
`AvatarSkillInfoNotify` for each avatar joining its player's scene team (`Scene::playerEnter` via
`notifySceneAndHostData` or its same-scene old team check, `setSceneTeamAndAddToScene`); Open
Shen sent it only after a costume change. Now sent from world-scene's `avatar_entered` hook, to
the avatar's own player ("Skill cooldowns", Sync). The v72 mapping (guid 1, skill_map 15) is
complete. Test seen failing on a `todo!()` first. In-game checks on the seam's `avatar.rs`, unticked.

- [11-24-2026] (10:52:00) M8 on `feat/world-combat-server-reactions`: `exec/damage.rs` fills
  `DamageHooks.hit_source` on every hit (the caster's applied ability, the modifier's applier or
  owner, ability scope only as 7.2 maps no `is_serverbuff_modifier`); a parented `LoseHP` and
  `AttackByEnergy` name their ability on `HpChange`. Tests seen failing on `todo!()` first.

[11-24-2026] (11:12:26) Sweep E check of the talent mixins box: it stays open. `ModifySkillCD` is
not unused in 7.2 as the box said: nine entries in eight talent configs (Amber 211, Barbara C2,
Bennett and Razor passives, Kazuha C1, Tartaglia C1, Yun Jin C1, the Geo traveler's passive) set
`cdRatio` or `cdDelta`. The box and the skill cooldown text now say so.

[11-24-2026] (10:22:11) On `fix/player-core-skill-charges-and-costume`: the costume change sends
the skill info after the costume notify and the response (official order; the 7.2 client lost
the cooldown when it came first), through player-core's new `CostumeChanged` event and a deferred
send in the game seam. A full entry or relogin sends it in the scene init rows after
`PlayerGameTimeNotify`, its official place (a relog still lost the cooldown when it came at the
avatar's add). Sucrose's second charge (L4-14): the server's values match official
`Skill::toClient` and `modifyMaxChargeCount`; the off-team constellation unlock left the client
with one charge because nothing was sent when she joined the team, which `avatar_entered` now
covers; to be re-run. Tests seen failing on stubs first. In-game checks unticked.

[11-24-2026] (13:38:50) M8 recovery batch R6 (`feat/m8-recovery-r6`), `CopyGlobalValue`:
`ElementDefine::SUFFIX_REACTION_DAMAGE` is `_BaseReactionDamage`. Official 3.4
`JsonConfigMgr` appends the suffix to every `ElementAbility_*` ability name, and every 7.2 key
ending in it but `Freeze_BaseReactionDamage` is such a name
(`ElementAbility_Electric_BaseReactionDamage`, `ElementAbility_OverGrow_BaseReactionDamage` and
13 more); the only two 7.2 copies into such a
key are the electro-charged modifiers in `ConfigAbility_Element`, from `Applier`, exactly the
copy official runs. The suffix is a literal the 7.2 client's encrypted metadata keeps, so the
data, not the binary, settles it. Built: resources `ActionKind::CopyGlobalValue` with
`CopyGlobalValueParams` (`srcTarget` default `Caster`, `srcKey`, `dstKey`) and
`REACTION_DAMAGE_SUFFIX` (2,093 7.2 sites, the 2 reaction damage copies from `Applier` pinned);
world-ability `ServerDynamicValues` (official `server_dynamic_value_map_`, never synced, written
without a notify by `set_server_dynamic_value`), `read_dynamic_float` (official
`getDynamicValue<float>`: under the switch the server copy, else 0 for an unset reaction damage
key, else the client value), and the executor as official `CopyGlobalValueImpl::doAction`: only
under `use_server_dynamic_value` (off, as official), only into a reaction damage key, only from
the modifier's applier, found by its apply entity id in the target's scene. `eval` reads a held
server copy first under the switch; it cannot apply the unset-key rule, since it sees key hashes
only. Tests `copy_global_value_reads_its_keys_and_defaults_its_source_to_the_caster`, the real
pack ability test, `an_unset_reaction_damage_value_reads_zero_only_under_the_server_switch`,
`a_server_dynamic_value_sends_nothing_and_stays_out_of_the_client_maps`,
`copy_global_value_copies_the_applier_reaction_damage_into_the_server_map`,
`copy_global_value_copies_nothing_off_the_switch_or_its_one_rule` and
`a_server_dynamic_value_overrides_the_client_value_only_under_the_switch`, each seen failing
first. No in-game check: `AbilitySwitches` has no config key, so the switch cannot be turned on
in a running server. Still blocked: `SetOvergrowDamgeToGlobalValue` (the server reaction damage
formulas this copy reads from), `SetSystemValueToOverrideMap` and
`SetCrystalShieldHpToOverrideMap` (official `Scene::getAreaLevel` and `getDungeonReviseLevel`,
which no plan models, and `ElementCoeffExcelConfigData`, unloaded); the shield damage side
(`attackee_hit_force_angle`) and 043's `amplify_reaction_type` were not reached in this batch.

[11-24-2026] (13:06:20) `ModifySkillCD` on `feat/world-ability-modify-skill-cd`, as official 3.4
`TalentModifySkillCDMixin` and `Skill::onSkillStart` ("Skill cooldowns"): 017's `TalentMixin`
reads it (all three 7.2 fields named); `start_skill_cd` sums the granted talents' `cdDelta` and
`cdRatio` for the skill into the charge, `(1 + ratio) * (cdTime + delta)` before the minus ratio
and the site's `cdRatio`. Tests seen failing on a `todo!()` stub and an unnamed `$type` first.
Agent pick: the change is read at each start from `GrantedTalents`, not kept from an enable. Not
built: `ModifySkillCDByModifierCountMixin` (official design now under "Skill cooldowns"; whether
it sits behind `recompute_damage` is open). In-game check on world-ability's cooldown entry,
unticked.

[11-24-2026] (13:52:00) `ModifySkillCDByModifierCountMixin` on the same branch, as official
`AbilityModifySkillCDByModifierCountMixin::handleMixinInvokeEntry` ("Skill cooldowns"): on a
client invoke, an avatar actor's depot skill `skillID` has its oldest charge changed by the
evaluated `cdDelta`. Orchestrator ruling (banked for the human): not behind `recompute_damage`,
like the rest of the skill cooldowns; the S4 mixin table row is corrected and the mixin has its
own S1 row. 017 gains `MixinKind::ModifySkillCdByModifierCount` and its params. Tests seen failing
on a `todo!()` stub and an unparsed kind first. In-game check (Noelle's passive) on
world-ability's cooldown entry, unticked.

[11-24-2026] (19:33:52) On `fix/game-midsession-abilities` (L4-12): the relog cooldown was still
lost with the notify in the scene init rows, which reach the 7.2 client before its avatar's
`SceneEntityAppearNotify`. The game seam now sends each field avatar's notify again on
`EnteredScene` (`PostEnterScene` of a full entry); the rows' copy stays. Test seen failing first.
The domain check on the seam's `avatar.rs` is unticked again.

[11-24-2026] (15:05:00) M8 recovery batch R7 (`feat/m8-recovery-r7`), the shield damage side:
7.2 maps `HitCollision.attackee_hit_force_angle` at 7 and `attackee_hit_entity_angle` at 14. The
7.2 client's hit to proto copy writes the collision's three floats as 14 from its collision
struct's second float, 7 from the first, then 2 from a new third; the 5.8 client's copy writes
`attackee_hit_entity_angle` then `attackee_hit_force_angle` from the same second and first
floats, which the 2.8 dump names `attackeeHitForceAngle` then `attackeeHitEntityAngle`. Design
and build, as official `AbilityElementShieldMixin::onBeingHit`: resources
`MixinParams::ElementShield(ElementShieldParams { shield_angle })` (`shieldAngle`, named on all
249 7.2 uses), world-combat `HitCalc.force_angle` (0 without a hit collision, as official's
default), and in `run_mixins` a hit whose force angle is at most the evaluated `shieldAngle`
has its server damage set to `min(damage, 0)`. An element shield whose params fail to parse
still keeps the client number. Tests `element_shield_mixin_reads_its_shield_angle`,
`an_element_shield_takes_a_hit_inside_its_angle_to_no_damage` and
`an_element_shield_leaves_a_hit_outside_its_angle_to_the_formula`, the last two seen failing
first. Not built: the elite, global main and global sub shield sides and `ShieldAbsorbed` (their
absorb bookkeeping is a separate slice; they no longer wait on a client value), and
`ByTargetForwardAndSelfPosition`, whose `attackee_hit_entity_angle` is now mapped. In-game check
on `exec/damage.rs` (Abyss Mage shield), unticked.

[11-24-2026] (23:40:00) M8 recovery batch R8 (`feat/m8-recovery-r8`), the shield damage side and
the forward check, as official 3.4 `AbilityEliteShieldMixin::onBeingHit`,
`AbilityGlobalMainShieldMixin::onBeingHit` and `ByTargetForwardAndSelfPositionImpl::check`:
- A hit whose force angle is at most the evaluated `shieldAngle` is absorbed by official
  `tryCostEliteShield`: the cost ratio `1 / (1 + ShieldCostMinusRatio)` (the minus ratio floored
  at -0.999) times the `ConfigGlobalCombat.eliteShield` damage ratio of the mixin's `shieldType`
  at the hit element's row, the suffer ratio (1 unless listed) times the damage before the
  shields; a shield too small absorbs what it holds. The hit's damage becomes
  `min(damage before the shields - absorbed, damage)`, the shield's `MixinState::Shield` value
  drops, clamped at 0, and `costShieldRatioName` takes `(max - cur) / max` in the shield
  ability's server overrides. All behind `recompute_damage`, as the rest of S4.
- Resources: `ShieldParams` reads `shieldAngle`, `shieldType` and `amountByGetDamage` (all named
  in 7.2); `AbilityTables.elite_shield` reads `ConfigGlobalCombat.eliteShield`.
- Not built, each keeping the client number: a shield whose `amountByGetDamage` is not 0 (the
  heal by absorbed damage, official `FIGHT_PROP_HEAL_ADD`, `HEALED_ADD` and the caster's or local
  creature's max HP limit), and `GlobalSubShieldMixin` (its hit goes to the team's main shield).
  `ShieldAbsorbed` and 047's `SHEILD_ABSORB_DAMAGE_COUNT` (official
  `ChallengeComp::onShieldAbsorbDamage` on the attacking monster's group) stay unbuilt.
- `ByTargetForwardAndSelfPosition` in a damage mixin reads the hit's `attackee_hit_entity_angle`
  and is no longer an unread predicate; no 7.2 damage mixin carries it, so no in-game check.
- Tests seen failing first: `the_shield_cost_follows_the_elite_shield_table`,
  `an_elite_or_global_main_shield_absorbs_until_it_breaks`,
  `an_absorbing_shield_writes_its_cost_ratio_to_the_server_overrides`,
  `a_shield_leaves_a_hit_outside_its_angle_alone`, `a_forward_predicate_reads_the_hit_entity_angle`.
  In-game check (Noelle's Breastplate) on `exec/damage.rs`, unticked.

[11-24-2026] (19:59:15) On `fix/round3-answers`, human, 11-24-2026: "AvatarSkillInfoNotify
position: follow official exactly (after PlayerGameTimeNotify)". The full entry's notify already
sits in the scene init rows right after `PlayerGameTimeNotify` (`entry_avatar_rows`), and
`avatar_entered` skips a full entry, so nothing goes out at the avatar's add. No code changed: the
`PostEnterScene` repeat the L4-12 fix added is not official, and dropping it would bring back the
relog cooldown loss the ticked check confirmed gone, so it waits on the human (Open questions).

[11-24-2026] (19:59:15) On `fix/round3-answers`, human, 11-24-2026: "BHKOMONNCEE as
elementTypeModifier: ENABLE now the damage mixins that carry it". 017's damage mixin params no
longer count `BHKOMONNCEE` as an unread key. Official 3.4 parses `elementTypeModifier` into
`ModifyDamageMixin`, and its gameserver source names the field nowhere else, so nothing else
changes. The 7.2 pack holds
six such mixins, all `{ "elementType": .. }` on the `TowerDefenceV4` towers' element levels
(`damagePercentageRatio` 0), none with another unnamed key; they now take part in the recompute.
Test `the_element_type_modifier_alone_leaves_a_damage_mixin_read`, seen failing first. In-game
check on `exec/damage.rs`, not run; the runtime trace confirming the field stays a follow-up.
- [11-25-2026] (21:12:44) On `feat/world-weather-forecast-refresh`: `AffixCooldowns` moved to
  the ecs seam as `AffixCooldowns(BTreeMap<u32, AffixCooldown { start_ms, cd_ms }>)`, official
  `EquipComp`'s start time and cd maps, so player-core saves it (056); `equip_affix_list` reads
  `end_ms`. The three affix tests cover it unchanged in behaviour.
- [11-26-2026] (00:02:40) On `fix/world-ability-affix-cd-after-login` (L12-4): after a relog the
  7.2 client let Aquila Favonia's passive trigger inside the cooldown the login's
  `AvatarDataNotify` carried. Static trace of the 7.2 client (the 7.0 build, whose names survive,
  matched function for function): the avatar data item keeps `equip_affix_list` as affix id to
  left time, but the avatar entity's combat component, when created, copies only the ids and sets
  each to 0 (ready); the `AvatarEquipAffixStartNotify` handler alone writes `left_cd_time / 1000`
  into the entity's map, and only when the avatar's entity already exists. So the login burst
  order cannot help: any cooldown sent before the avatar appears is dropped. Official 3.4 sends
  only `AvatarInfo.equip_affix_list` at login (`EquipComp::toClient`, `cd - pass_cd`) and on an
  early start only logs `ANTI_CHEAT_ACTION_EQUIP_AFFIX_CD_WRONG` and restarts the cooldown
  (`EquipComp::onAffixStart`), so the server keeps restarting it and refuses no effect (the heal
  is client-simulated). Fix, not official: world-ability's `notify_affix_cooldowns` sends each
  cooling affix's start notify with its left time, and the game seam calls it for every field
  avatar on `EnteredScene` (`PostEnterScene` of a full entry), next to the skill info repeat.
  Tests seen failing first: world-ability
  `the_cooling_affixes_are_notified_again_with_their_left_time`, game
  `a_relogin_rearms_the_cooling_affixes_after_the_avatar_appears`. In-game: CMB-153's relog check
  (rerun) and a new domain entry check, unticked. Not built: a team change or same-scene entry
  creates new avatar entities too, which the same reset would hit; whether a start notify sent at
  the join reaches the new entity is unverified.
- [11-26-2026] (00:31:02) 048 knock-on from `feat/world-gadget-init-tags-and-distance-consts`:
  gadget spawn inserts the config's `entityTags.initTags` into `EntityTags` without a notify;
  monster spawn (049) does not yet.
- [11-26-2026] (01:26:34) `FieldEntityCountChangeMixin` and `ScenePropSyncMixin` run in
  world-ability (`exec/mixins/recover.rs`), not 048, since they only keep their invoke for
  `fillRecoverInfo` (agent): `MixinState::FieldEntityCount` (0 from the add, as official
  `isNeedRecover` is always true) and `MixinState::MassiveProps` (by `MassivePropSyncInfo.id`, each
  prop by type kept only for a higher `sync_flag`; clear-all, then deletes, then the merge; past
  6000 ids cleared; recovered in `massive_prop_list` while not empty). `MixinState` is no longer
  `Copy`. 048 registers `Summon` (`monster/summon.rs`).
- [11-26-2026] (02:08:55) `SummonParams.alive_by_owner` takes 7.2's `ODMJLJOHHCN` as an alias
  (orchestrator assumption q162, pending the human): the key is set on the 7.2 Summon rows whose
  official 3.4 rows set `aliveByOwner`. Test `a_7_2_summon_reads_its_alive_by_owner_key`.
- [11-26-2026] (16:10:00) `exec/damage.rs` `hit_source` searches the server buff scope when the
  hit's `AbilityIdentifier.is_serverbuff_modifier` is set, now that 7.2 maps it at 1 (009's batch
  4 entry); test `a_server_buff_hit_finds_its_modifier_in_the_server_buff_scope`.
- [11-26-2026] (13:42:32) On `fix/world-ability-entity-tag-removal` (L17-2): Columbina's burst
  field sent no `EntityTagChangeNotify` `is_add` false when it ended. Official 3.4 matches the
  build: `Creature::changeTag` is called only from `AbilityComp::changeTag` (the `ChangeTag`
  action, notify on) and the gadget and monster init tags (notify off); no death, destroy or
  modifier removal path erases `tag_set_`. The 7.2 field ability
  (`Avatar_Columbina_ElementalBurst_MoonField`) runs `ChangeTag` only with `isAdd` true, and its
  life timer ends in `KillSelf`, so official sends no removal either. No behaviour change; the
  `EntityTags` doc names the trap and CMB-110's check is reworded to expect none.
- [11-26-2026] (19:29:43) `SummonParams.alive_by_owner` takes 7.2's `PJEGBFJJDOB` instead of
  `ODMJLJOHHCN` (human answer 2026-11-26, client-checked against the 23 `Summon` rows paired with
  official 3.4; see 044's Progress). Tests `a_7_2_summon_reads_its_alive_by_owner_key` (a fail
  branch row without the key is not alive by its owner), the gadget and equip part fixture, and the
  real-pack `the_real_pack_keeps_the_cryo_mages_fail_branch_cicins_apart_from_her`, each seen
  failing first.
- [11-27-2026] (15:08:29) Client recovery for CMB-33 on
  `fix/proto-v72-combat-avatar-activity-fields`. The 7.2 client's level getter that the override
  feeds is `GAPLHHHOFAE.FJDJEICKNNA` (0x14D646260). Its callers `PCOFEJKHCDB` (0x14D654830) and
  `OOPJHKEJMOA` (0x14D658000) take an `ElementReactionType`, give `Overdose` (33 to 35) its own
  mastery bonus, and return the per-level coefficient row at that level (one column for the
  player side, one for monsters). So the reaction damage reads the overridden level. The
  attack and defense part of the formula was not traced, so CMB-33 stays open on that, and a hit
  whose team holds the override still keeps the client's number. Official 3.4 has no such mixin,
  so nothing was built.
- [11-28-2026 (09:20:15)] Coverage sweep of the 9 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP built, so no code changed.
  - STALE, the 6 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under CMB-44, CMB-48, CMB-50, CMB-55, CMB-59, CMB-67, CMB-69, CMB-104, CMB-113, WLD-255
    and WLD-264, where their state lives (the co-op heal, particles, burst, swim and on-kill
    gadget checks are ticked there; the HP debt ones are not; none was run in this task). The list
    now names the catalogue features per file.
  - BLOCKED, kept open: the S1 actions left, on client recovery of the level area config official
    `Scene::getAreaLevel` reads (not in the 7.2 pack) and the dungeon revise level for
    `SetSystemValueToOverrideMap` and `SetCrystalShieldHpToOverrideMap`, and on 043's server
    reaction damage formulas for `SetOvergrowDamgeToGlobalValue`.
  - BLOCKED, kept open, server data: Snezhnaya frigid (079 "Snezhnaya frigid").
  - S4 left, kept open and split: the hidden field damage mixins are BLOCKED on client recovery of
    their unnamed keys; the resistance actions are STALE in effect until this server adds a
    modifier itself (their only official reader). GAP, not built: the global sub shield (medium,
    its hit goes to the team's main shield), the heal by absorbed damage (medium, needs the heal
    props and the max HP limit) and `ShieldAbsorbed` with 047's `SHEILD_ABSORB_DAMAGE_COUNT`
    (medium, crosses into 047). All three sit behind `recompute_damage`, off by default, so no
    player meets them; none is small enough for this sweep.
- [11-28-2026] (15:20:00) CMB-53 and CMB-54, from the 7.2 gate traces, no server change.
  - CMB-53: five Anemo Traveler hold explosions (11-22 17:15, 11-23 00:44 to 00:47) each made
    the client send, on the caster avatar under `ONLY_SERVER`, a modifier add of `DropBall_Base_1`
    or `_2` on its `Avatar_Player_UziExplode_Strike_01` instance (an unnamed 7.2 field 13 set to
    1), then that modifier's `GenerateElemBall` (local ids 32771 and 32779) placed by the hit
    monster. The server answered each with 2 (`_1`, base energy 6) or 3 (`_2`, base energy 9)
    owner-only 2021 particles, as official `generateElemBallHandler` counts them. Nothing was
    missing server-side, so only a test is added:
    `elem_ball.rs` `the_logged_7_2_hold_explosion_drop_balls_make_anemo_particles_on_the_pack`
    replays the logged heads (ability 22, modifiers 26 and 27) on the pack, seen failing on a
    `todo!()` in `generate_elem_ball` first. The in-game check (particles reach the Traveler)
    stays unticked: a server log is not a client run.
  - CMB-54: every `GenerateElemBall` invoke in the traced logs carried the typed argument,
    and no `ABILITY_NONE` invoke carried a body. Per the human answer above, a raw body stays
    unread.
- [11-28-2026] (16:30:00) Durability change on `feat/world-ability-client-recovery`, from the
  7.2 gate traces: the logged 7.2 argument 16 invokes (`ONLY_SERVER`) carry
  floats at 5 and 9 only: 9 starts at 50 or 100 and falls tick by tick (9.979, 9.938, 9.917, 9.896
  on one modifier) beside a 5 that stays fixed (1.25), and 5 is absent while a modifier does not
  decay. So 5 is `reduce_durability` and 9 `remain_durability`, the order of the 3.4 message (6
  and 15 there), which official `metaHandleModifierDurabilityChange` stores as the modifier's
  reduce ratio and remaining durability. The 7.2 bool at 4 never appeared and has no base field.
  The protocol maps both (009, PRO-314); `meta.rs` needed no change, and the empty change rule
  (both 0 keeps the stored durability) stays for a change that names neither.
- [11-28-2026] (16:35:00) CMB-33 on the same branch, static reads of the 7.2 client: the
  overridden level getter (0x14D646260) has four code callers: the reaction coefficient readers
  0x14D654830 and 0x14D658000 (the 11-27 entry), a third one, 0x14D658300 (reaction types 6, 36
  and 37, the same player and monster coefficient columns), and a public wrapper (0x14D646B70)
  that only the method table references. No attack, defense or level suppression path calls it, so
  the 7.2 client reads the override only for reaction level coefficients, which the recompute
  never models (an overdose or reaction tag hit keeps the client number already). Built:
  `run_mixins` no longer keeps the client number for a team holding `AreaLevelOverrideMixin`,
  which official 3.4 lacks; test
  `a_team_area_level_override_leaves_the_server_damage_to_the_formula`, seen failing first.
  In-game check on CMB-133, unticked (the pack still grants the mixin to no team entity).
- [11-28-2026] (16:40:00) CMB-109 and CMB-32 on the same branch, static only.
  - CMB-109: `SetSystemValueToOverrideMap` is the 7.2 class `GEGLFFDMGIJ`: 3.4's `key` and
    `type` plus a new `DynamicFloat` at 0x68 (`KKFCNNHEPEL`), -1.0 on all 932 7.2 uses, which no
    3.4 field matches; its run method (0x1507024C0) only hands off to the shared action runner,
    so what -1 means is not recovered. Official `setSystemValueToOverrideMapHandler` takes the
    area level from `Scene::getAreaLevel`, which walks the scene level layout's blocks for the
    area holding the position (`JsonConfigMgr::findLevelAreaConfig`); the 7.2 pack carries no
    level layout, which is client data the pack lacks, not server data. Still blocked on both.
    Live trace wanted: hook `GEGLFFDMGIJ`'s `LIPEDAFGEIB` (0x1507024C0) while a Spiral Abyss or
    arena challenge ability runs it (`ConfigAbility_Activity_ArenaChallengeV4_0`), and read the
    `DynamicFloat` at +0x68 and the value it writes under `key`, once at a known area level.
  - CMB-32: the hidden fields of the 7.2 damage mixins were not reached in this batch; the
    global sub shield, heal by absorb and `ShieldAbsorbed` are server work, not recovery.
- [11-28-2026] (17:20:00) CMB-71, `SwitchHealToHPDebtsMixin`'s invoke, on
  `feat/world-ability-client-recovery` (human answer quoted under Open questions), static only.
  - The 7.2 config class is `ABOINDEIMHC`: three `DynamicFloat`s (0x30, 0x40 `CNJHPKGJDFF`,
    0x48) and the predicate array (0x38); 3.4 has no such mixin. Its runtime mixin comes from a
    generic factory (`OINIDOLDLHI`, 0x15381ECB0, into 0x1545901C0 with a method data pointer the
    dump does not resolve), so the runtime class and any invoke writer are not reachable from
    the dump.
  - The 7.2 `AbilityInvokeArgument` enum (129 values, the maintainer-supplied 7.2 version dump)
    names no heal, debt or switch mixin argument, and no 7.2 message has the float and string
    pair Starlight decodes (its own handler marks the layout as missing from its dump). The
    7.2 gate traces with Arlecchino in the team hold no logged unknown invoke field
    carrying either heal tag. So the 7.2 client sends no typed invoke for this mixin, and the
    proper behaviour on what is known is the built one: `HealHP` runs the switch server-side and
    a switch holding a heal tag check ignores any invoke routed to it, so no debt is added twice.
  - Live trace wanted (to settle an untyped entry): with Arlecchino in the team and Bond of Life
    on her, use her burst so `Arlecchino_ElementalBurst_Heal` heals her, with the gate trace on;
    list every `AbilityInvocationsNotify` and `ClientAbilityChangeNotify` entry whose head names
    the modifier holding the switch (`modifierMixins` of her burst modifier) or whose argument
    is `ABILITY_NONE` in the same frame, and dump their raw bodies. On the client, hook
    `ABOINDEIMHC.OINIDOLDLHI` (0x15381ECB0) to get the runtime mixin object, then trace that
    object's class methods during the heal to see whether any of them builds an invoke entry. No
    entry means the build is final; an entry with a body gives its 7.2 layout.
  - No code changed.
- [11-28-2026] (16:55:00) CMB-33 and CMB-109 corrected on the same branch, static reads of the
  7.2 client. The 16:35 entry is wrong: the override reaches ordinary hits.
  - `GEGLFFDMGIJ`'s run method (0x1507024C0) calls the action body 0x14A5F9170, not a shared
    runner. It evaluates the `DynamicFloat` at 0x68 (`KKFCNNHEPEL`) as a level and branches on
    `type` (0x70). `ElementLevelCo` (1) with a level below 0 calls 0x14D654830 with no entity,
    which calls the level getter 0x14D646260 with no entity, which outside its dungeon case
    returns 0x14D625FF0: the scene's area level, taken from the last entry of the override list
    (+0x118, its value at +0x34), which is `AreaLevelOverrideMixin`'s level. A level of 0 or
    more is used as given (0x14D6577D0). The player level types (2 to 4) with a level below 0
    take the entity's own level. The result is written under `key` (0x60) into the override
    map. So -1 means "use the area level", as official `setSystemValueToOverrideMapHandler`
    (`Scene::getAreaLevel`) does, and the 16:40 entry's "what -1 means is not recovered" is
    settled.
  - Pack 7.2.0-wave54: 933 uses in 860 abilities, 931 `ElementLevelCo` and 2
    `PlayerShieldLevelCo`, `KKFCNNHEPEL` -1 on 932. Their keys (`DamageSystemValue` 467,
    `ElementLevelCo` 152, `LevelEntity_AvatarDot_SystemValue` 120, ...) feed attack
    `damageExtra`, and none of the 860 is a level element ability, so the overridden level
    reaches non-reaction damage.
  - Not traced: 0x14D625FF0's other callers (0x148A44820 and the refresh 0x14D625E90, whose
    level change event listeners were not followed), and four callers of 0x14D654830
    (0x14E925280, 0x14D658A10, 0x153C0C300, 0x14B0CB870). Each of these functions has a patch
    redirect flag, so a shipped client patch can add readers.
  - Built: c64cfa9cc reverted, so a hit whose team holds `AreaLevelOverrideMixin` keeps the
    client's number again (`a_team_area_level_override_keeps_the_client_damage`). CMB-33 reopened,
    blocked on CMB-109 and the untraced readers; CMB-109's only client blocker left is the scene
    level layout areas the pack lacks.
- [11-28-2026] (18:12:00) Live trace result, CMB-71 (a runtime trace of the 7.2 client on
  MAIN101-OPT): Arlecchino on field with Bond of Life 2040.1, burst cast with
  `ABOINDEIMHC.OINIDOLDLHI` hooked and the gate trace on. The factory is not called during the burst
  (the runtime mixin is built with the ability, not per heal). The server paid the debt itself
  (`EntityFightPropChangeReasonNotify` 2004, `ADD_ABILITY`, `PAY_FINISH`, 2040.1 paid). For the heal
  the client sent only two `ONLY_SERVER` entries with no argument and no body on
  `Avatar_Arlecchino_HealToHpDebts` (hash 3704414032, instanced ability 8), local ids 34306 and
  165378, event id 60, which the server refuses with `AbilityInvocationFailNotify` ("no invoke
  site"); the other unknown fields in the frame were `ABILITY_META_MODIFIER_CHANGE` field 4,
  unrelated. Conclusion: the client sends no payload for the switch, so the built behaviour stands;
  the two empty entries carry nothing to decode, and their missing invoke site is a server local id
  gap. Log and shot: cmb71-log.txt, c1-39.png.
- [11-28-2026] (20:15:38) Live trace result, `AvatarCombatMixin`'s `DALABPIBIAE` (open question on
  obfuscated mixin list keys; a runtime trace of the 7.2 client on MAIN104-OPT): uid 12 with
  Columbina in the team cast her elemental skill, which puts
  `Avatar_Columbina_ElementalArt_MoonTimer_OnTeam` (modifier 7 of `Avatar_Columbina_ElementalArt`:
  `AttachModifierToSelfGlobalValueMixin`, then `AvatarCombatMixin` with `onEnterCombat` and
  `DALABPIBIAE`) on the team entity, then two spawned hilichurls started and ended combat. The
  gate trace shows the mixin's own invoke, `ABILITY_MIXIN_AVATAR_COMBAT` at local id 1084 (tag 4,
  modifier 7, mixin field 2, list 0, action 0), with `is_enter_combat` true at 01:14:23Z and
  with an empty message at 01:14:26.995Z when combat ended; the server raised no fail for 1084.
  The lead18b log (11-26, MAIN44) holds the failed id 4228156 (tag 4, modifier 7, mixin field 2,
  list 1, action field 2, `ABILITY_NONE`, `TO_ALL_EXCEPT_CUR`) in the same frame as that run's
  combat exit invoke on 1084, and never with an enter. `DALABPIBIAE`'s only action sets the
  effect's `IsInBattle` with no value, where `onEnterCombat`'s sets it to 1. Conclusion:
  `DALABPIBIAE` is 3.4's `onExitCombat` renamed, not a 7.2 addition; the client numbers it as list
  1, the 3.4 slot, so numbering it after the 3.4 members is what leaves 4228156 without a site.
  This run sent no 4228156 (solo; its forward type is to the other peers). Log (session scratch
  `agents/trace665/`): cmb-columbina-invokes.txt; shot c1-c10.png (the skill cast).
- [11-28-2026] (20:45:00) `AvatarCombatMixin`'s `DALABPIBIAE` read as `onExitCombat`, on
  `fix/resources-combat-mixin-exit-key`, from the 20:15:38 live trace. `site.rs` gains
  `OBFUSCATED_MEMBERS`, 3.4 members the 7.2 pack still spells obfuscated: a member is read under its
  3.4 key or that key, and the obfuscated key is no longer gathered as a 7.2 list, so a config stays
  `Final`. All 39 pack uses sit in `AvatarCombatMixin`, none beside `onExitCombat`. Columbina's
  4228156 (`Avatar_Columbina_ElementalArt`, `SendEffectTrigger` at config 1, action 2) now has its
  site (`the_columbina_moon_timer_combat_exit_site_matches_the_7_2_client_invoke`, failing before).
  The pack's `names/binout/7.2.0/Ability.json` should carry `"DALABPIBIAE": "onExitCombat"` with a
  `names/SOURCES.md` row citing the trace; the server reads both spellings, so the pack row can land
  on its own.
  - Candidates, open and not built: obfuscated action list keys of a 3.4 mixin (pack 7.2.0-wave57)
    whose 3.4 member is never present beside them. Each stays numbered after the 3.4 members until
    traced. To trace one: carry an ability holding it, trigger the event the candidate member
    names, and read the local id of the client's invoke for that list (or the `no invoke site`
    line at `open_shen_world_ability=debug`); its config id against the 3.4 member order settles it.
    - `ListenWindZoneMixin` `HPCKEGNBAOA` (1 use, `ConfigAbility_Scene_Desert`; `onWindZone`
      never present): enter the desert wind zone that gadget holds.
    - `VelocityDetectMixin` `CFFBCBJINHF` (5 uses, `ConfigAbility_Activity_V7_1_RogueBall` among
      them; beside `onNegedge`, `onPoseedge` never present): push the ball past its `maxSpeed`.
    - `InputActionHoldChargeMixin` `NDAAKHHFBPJ` (4 uses, `ConfigAbility_Animal_Electrohercules`
      among them; `onBeginSecondCharged` never present): hold the charge past `secondChargeTime`.
    - `DoActionByEventMixin` `ABDEOINCMAJ` (11 uses: `ConfigAbility_Scene_Environment_*Material`,
      `ConfigAbility_Scene_Event`, `ConfigAbility_Scene_Quest`, `ConfigAbility_Scene_Test_WhiteBox`,
      `ConfigAbility_Monster_Effigy_Grass` and `ConfigAbility_Avatar_Quest`; a state struct list,
      beside `onAbilityStateAdded` in 9 of them, `onAbilityStateRemoved` never present): set the
      state (`ElementBurning` on the grass material) and let it end. A struct list outside the
      3.4 table is not numbered at all, so this one has no site either way until it is named.
    - `AttachToWidgetStateMixin` `DHKHIFJGOCA` (5 uses, `ConfigAbility_Activity_CatchAnimal`
      among them; beside `onActive`, `onDisable` and `onRemoved` never present): use the widget,
      then put it away.
    - `TumbleweedMoveMixin` `OLGLINPGCAD` (2 uses, `ConfigAbility_Scene_Desert` and
      `ConfigAbility_Scene_V7_0`; beside `onStartMove`, `onDirectionChanged` and `onStopMove`
      never present): let a tumbleweed turn and stop.
    - `ModifyDamageCountMixin` `NEHFOLEBPGM` (22 uses; `maxCountActions` never present): use up
      the count, `maxModifyCount` hits.
    - `DoActionByEnergyChangeMixin` `FAFLEGNHBPD` (1 use, `Avatar_Flins`, no 3.4 member
      present): gain energy until full, then by a particle.
    - `OnAvatarUseSkillMixin` `DKCLDLLGDMK` and `KCJFDINOJLA` (1 use,
      `ConfigAbility_Scene_UnderSea`, no 3.4 member present): normal attack, then skill,
      inside that gadget's area.
    - `ElectricCoreMoveMixin` `FJOBAHLOFGI` and `KLJAPKGLLNK` (3 uses, `ConfigAbility_Activity`;
      beside `onStartSuccess`): start, interrupt and fail a core move. `KLJAPKGLLNK` is also a
      7.2 key of `GrapplingHookMoveMixin` beside its only 3.4 member, so if one source name is one
      identifier it is a 7.2 addition there and likely here.
    - `AttachModifierToGlobalValueMixin` `MKKFKDOEBCN` and `PCDJBKIAAGB` (9 uses each, never
      beside `actionQueues`): step the global value across `valueSteps`. Both are flat action
      lists where `actionQueues` is a list of lists, so they are likely 7.2 additions.
    - Not candidates: `GrapplingHookMoveMixin` `KLJAPKGLLNK` sits beside every 3.4 member of its
      class, so it is a 7.2 addition. `AttackChainReceiverMixin` `GGIJMEJCCLI`, `ElementShieldMixin`
      `APMCCEAIGHC` and `ModifyDamageCountMixin` `LPMJOPLDCKM` are predicate lists, never numbered.
  - In-game check: CMB-166 (Columbina's combat exit). Not run.
- [11-29-2026] (00:15:07) Review fixes on `fix/resources-combat-mixin-exit-key`.
  `OBFUSCATED_MEMBERS` is keyed by class and member, so an alias reads only in the class it was
  traced in (`an_obfuscated_member_key_belongs_to_its_own_class_only`). A config holding both
  spellings counts both, as `site.rs` counts every other unexpected key rather than failing the
  load: the 3.4 key is the member, the obfuscated one a 7.2 list after the members, and a config
  reading the alias as its member leaves that 7.2 list empty
  (`a_config_holding_both_spellings_numbers_the_obfuscated_list_after_the_members`; the pack has
  none). The Columbina pack test pins modifier 7, mixin 2 and the enter action at config 0; both
  actions load as a `SendEffectTrigger` with no parsed params, so telling enter from exit rests
  on the unit test's member order. The candidate list drops three predicate lists.
- [11-30-2026] (04:20:00) CMB-109 design, `feat/ability-runtime-gaps`, build-first sprint, from
  official 3.4 `setSystemValueToOverrideMapHandler` and `setCrystalShieldHpToOverrideMapHandler`
  and the 11-28-2026 16:55:00 entry's 7.2 reading.
  - Resources: `ElementCoeffRow` (`level`, `elementLevelCo`, `playerElementLevelCo`,
    `playerShieldLevelCo`; `crashCo` unread) in `ElementCoeffs` by level, on `AbilityTables`;
    `ElementCoeffRow::system_value(type, mastery_add_hurt)` gives official's value per
    `SystemValueType` (`None` 0, `ElementLevelCo`, `PlayerElementLevelCo`, `PlayerShieldLevelCo`,
    `PlayerElementLevelCoWithMastery` as `(add_hurt + 1) * playerElementLevelCo`). Action kinds
    `SetSystemValueToOverrideMap` (`key`, `type`, 7.2's `KKFCNNHEPEL` read as `level`, default -1
    as 3.4 has none) and `SetCrystalShieldHpToOverrideMap` (`overrideMapKey`).
  - World-combat: `MasteryCurve` (`AddHurt` reads the mastery const's slots 2 and 3, as
    `calcElemMasteryAddHurt`; `CrystalShieldHp` slots 4 and 5, as `calcCrystalShieldHpDelta`)
    and `mastery_bonus` on an entity's elemental mastery.
  - World-gadget `system_value.rs`, beside the dungeon revise level it reads: a `level` at or above
    0 is used as given (7.2); below it, `ElementLevelCo` takes the dungeon revise level in a
    dungeon, nothing off any scene, and elsewhere the area level, which the pack lacks (its level
    layout areas are client recovery): the target's own level stands in, a documented guess, as
    an open-world monster's level is its area's lifted by the same world level; the player types
    take the target's own level. The value goes into the running ability's server override map
    (world-ability's `set_server_override`, now public). The crystal shield writes
    `(crystal_delta + 1) * playerShieldLevelCo` at the target's level. A level without a row
    writes nothing, as official.
  - Tests: resources `element_coeff_rows_load_by_level`,
    `a_system_value_reads_its_coeff_column_by_type`, `the_system_value_actions_read_their_keys`;
    world-combat `the_crystal_shield_curve_reads_mastery_slots_four_and_five`; world-gadget
    `a_level_at_or_above_zero_is_used_as_given`,
    `an_element_level_co_takes_the_dungeon_revise_level_in_a_dungeon`,
    `an_element_level_co_elsewhere_takes_the_targets_level`,
    `an_element_level_co_off_any_scene_has_no_level`,
    `a_player_type_takes_the_targets_level`. Writing into the map is wiring: in-game check
    under CMB-109.
  - Not built: `SetOvergrowDamgeToGlobalValue`, which needs 043's server reaction damage
    formulas (`getElementLevelCoForOvergrow`'s reaction add hurt and criticals); a Bloom core's
    attack keeps the client number anyway (CMB-165), so nothing reads its values yet.
- [11-30-2026] (05:16:00) CMB-109 review fixes on `feat/ability-runtime-overrides`, replacing the
  04:20 entry's open-world guess.
  - An open-world `ElementLevelCo` with a level below 0 takes the target's own level only for a
    monster, whose level sits near its area's; any other target (a gadget, which most 7.2 uses
    aim at, or an avatar) writes nothing, so the client's value stands, as official's area level
    is missing from the pack. Tests
    `an_open_world_element_level_co_falls_back_to_a_monsters_own_level` and
    `an_open_world_element_level_co_on_another_target_writes_nothing`, the second seen failing
    first, replace `an_element_level_co_elsewhere_takes_the_targets_level`.
  - A `level` that is a lone key nothing holds (the tower activity's
    `SGV_ActivityTowerChallenge_MonsterLevel` before it is set) writes nothing instead of the
    level 0 row: world-ability's `try_eval` reads `None` for it, which `eval` reads as 0. Tests
    `try_eval_reads_none_only_for_a_lone_key_nothing_holds` (world-ability) and
    `an_unset_level_writes_nothing`, seen failing first. A key held but read as 0 (a server global
    value with `use_server_dynamic_value` off) still counts as set.
  - A pack without `CONST_VALUE_ELEMENT_MASTERY_PARAM` logs it once at debug; both actions then
    leave the mastery term out. Every 7.2 pack carries the row, so this is a guard only.
- [11-30-2026] (10:00:00) Design for CMB-32's shield side on `feat/combat-damage-shields-zones`,
  official 3.4 `AbilityEliteShieldMixin`, `AbilityGlobalMainShieldMixin` and
  `AbilityGlobalSubShieldMixin::onBeingHit`, all behind `recompute_damage` as the rest of S4.
  - Resources: `ShieldParams` reads `childShieldModifierName`, `healLimitedByCasterMaxHPRatio`
    and `healLimitedByLocalCreatureMaxHPRatio` (the first and last named on every 7.2 use; no
    7.2 shield sets the caster limit, so it reads 0).
  - `damage.rs`: a `GlobalSubShieldMixin` on an avatar's `onBeingHit` hands the hit to the first
    `GlobalMainShieldMixin` on the player's team entity whose `childShieldModifierName` is the
    name of the modifier holding the sub shield (none: nothing happens, as official); that main
    shield absorbs with its own state and context, the hit avatar as the defender. A sub shield
    off an avatar or outside a modifier does nothing and no longer keeps the client number.
  - Heal by absorbed damage, after the absorb: `absorbed * amountByGetDamage`, capped by the
    caster's max HP times `healLimitedByCasterMaxHPRatio` and, for a main shield only, the
    defender's max HP times `healLimitedByLocalCreatureMaxHPRatio` (a 0 ratio caps nothing),
    times `1 + caster HEAL_ADD + defender HEALED_ADD`, floored at 0, healing a living defender
    whose heal is not locked under `AddAbility` (an avatar through the debt hook, as `HealHP`).
    A heal of 0 sends nothing; official still calls `changeCurHp(0)`. Official's
    `EvtBeingHealedNotify` for a main shield is not sent, as `HealHP` sends none either.
  - `ShieldAbsorbed { defender, attacker, amount }` (043's event, reshaped: official routes it by
    the attacker's top owner) after every absorb inside the angle, `attacker` the hit attacker's
    top owner or itself. 047 (DUN-79) counts it.
  - Not built: the resistance actions (no reader: official reads them only when the server adds
    a modifier itself, which this server never does) and the damage mixins whose 7.2 fields stay
    hidden (they keep the client number, the neutral fallback; client recovery).
  - Tests (`damage.rs`): `a_global_sub_shield_hit_costs_the_team_main_shield_of_its_modifier`,
    `a_shield_heals_its_holder_by_the_absorbed_damage`,
    `the_absorb_heal_is_capped_by_the_caster_and_the_hit_creature_max_hp`,
    `an_absorbing_shield_emits_shield_absorbed_naming_the_attacker`; resources
    `the_s1_mixins_read_their_params` extended.
- [11-30-2026] (11:10:00) Build-first sprint, CMB-52 and CMB-71, no code changed. Both are built
  on the assumed answer of their open question and closed as features; the human decision rides
  on one in-game check each. CMB-52: the server applies each `ReviveSpecialEnergy` delta and
  echoes `CUR_SPECIAL_ENERGY`. CMB-71: `HealHP` converts alone and a switch holding a heal tag
  check ignores its invoke; the 11-28 18:12 live trace (no payload for the switch) settles the
  client recovery half, so CMB-71 keeps no client recovery blocker.
- [11-30-2026] (11:35:00) Build-first sprint, CMB-33 and CMB-116 on
  `feat/combat-damage-shields-zones`, not built, no code changed.
  - CMB-33: its one modelled reader is CMB-109's `SetSystemValueToOverrideMap`, outside this
    batch and still blocked on the scene level layout areas; holding the override level with no
    reader would be dead state. The hit whose team holds `AreaLevelOverrideMixin` keeps the
    client's number (CMB-133).
  - CMB-116: every frigid piece (the tick, the resists, the HUD values) is reached only through
    the zone attach, and the zone shape and its owner (039's or 046's region side) are undecided,
    beside the meter rules 079 still lacks. A tick executor on guessed rules would never run.
- [11-30-2026] (14:00:00) Review fixes for CMB-32 on `feat/combat-damage-shields-zones`.
  - `run_mixins` holds each absorb's `ShieldAbsorbed` and heal (`PendingAbsorb`) until the
    defender's `onBeingHit` mixins end and lands them only if none left the hit unresolved; a
    team area level override stops the run at once. The drain and `costShieldRatioName` still
    land at the absorb (043's entry of this time names the gaps).
  - The absorb heal on an avatar is offered to `SwitchHealToHPDebtsMixin` first, with no heal
    tag, then pays debts as before: the same order as `HealHP`. 3.4 has no such mixin, and the
    7.2 shield heal's path is unknown, so this follows `HealHP` for consistency.
  - Tests: `a_hit_left_unresolved_before_the_defender_runs_leaves_its_shield_alone`,
    `an_absorb_on_a_hit_a_later_mixin_leaves_unresolved_neither_heals_nor_emits`,
    `a_team_area_level_override_leaves_the_defender_shield_alone`,
    `an_absorb_heal_on_an_avatar_holding_a_heal_switch_turns_into_debt` (each seen failing
    first); `a_team_main_shield_heals_the_hit_avatar_capped_by_the_caster_and_the_avatar_max_hp`,
    `the_absorb_heal_adds_the_caster_heal_bonus_and_the_healed_bonus`,
    `a_dead_or_heal_locked_defender_takes_no_absorb_heal`,
    `an_absorb_heal_on_an_avatar_in_debt_pays_the_debt_first`,
    `shield_absorbed_names_the_top_owner_of_a_gadget_attacker` and
    `a_sub_shield_off_an_avatar_or_outside_a_modifier_does_nothing` cover what the build left
    untested and passed on the built code. CMB-32's third check moved to CMB-131 with a named
    weapon.
- [11-30-2026] Build-first sprint, CMB-116 on `feat/world-ability-frigid`, built on
  the wiki's rates and documented fallbacks (no assumed answer of an open question was needed).
  - The zone attach is the 7.2 client's own `WorldAreaConfigData` level 1 group lists, held by a
    react system on `CurrentArea` (`area.rs`), so 039's and 046's region side needed nothing;
    the 11-30 11:35 entry's undecided zone shape is settled by the table. It holds every
    region's area groups, not only Snezhnaya's; with the 7.2 pack lacking the group definitions
    it attaches nothing yet (079 "World area ability groups" on CMB-116's and WLD-409's checks).
  - The meter (`exec/mixins/frigid.rs`) follows "Snezhnaya cold"'s server part; what stays open
    is in 079 "Snezhnaya frigid".
- [11-30-2026] Review fixes on `feat/world-ability-frigid` ("Snezhnaya cold", "World area ability
  groups").
  - The area hold is its own section and catalogue feature (WLD-409, one check per region), and
    its blocker is the pack's missing group definitions (079 "World area ability groups"), not
    client recovery. It records the names it added and removes only those, drops its groups in
    the scene joining hook before the new scene's entities build, and runs before the fight prop
    recalc. Level 2 rows' groups stay unbuilt: no official rule.
  - The frigid tick lets only the highest-priority site act per 1 s window, keeps the
    `*CostEnergy*` sites on energy alone, charges a playerless holder's tick to its modifier's
    applier, and reads the two shown keys from their const rows. CMB-116 is unticked with a
    partial line until a pack carries the groups.
- [11-30-2026] (13:04:56) CMB-109 `SetOvergrowDamgeToGlobalValue`,
  `feat/player-core-limits-and-vehicles`, build-first sprint, from official 3.4
  `setOvergrowDamgeToGlobalValueHandler` and `getElementLevelCoForOvergrow`.
  - Resources: action kind `SetOvergrowDamgeToGlobalValue` with `reactionTriggerType`
    (`OvergrowTrigger`: none for Bloom, `Fire` Burgeon, `Electric` Hyperbloom,
    `MushroomVariation`).
  - World-combat: `MasteryCurve::ReactionAddHurt` reads the mastery const's slots 0 and 1, as
    `calcElemMasteryReactionAddHurt`; the two overgrow variation delta properties pile as damage
    props; `reaction_add_hurt_prop` is public.
  - World-gadget `system_value.rs`: only on a gadget and from a player's invoke, as official. The
    caster is the core's prop owner, or for Burgeon the running modifier's
    applier; an avatar, or a caster whose top owner is one, is the avatar side and reads its own
    level and `playerElementLevelCo`, any other caster the place's level as `ElementLevelCo` (the
    dungeon revise level, an open-world monster's own level, else none) and `elementLevelCo`.
    B1 is the reaction's add hurt property plus the mastery curve, and a variation core adds
    both variation deltas; `(B1 + 1) * level co` goes to the core's server dynamic value
    `ElementAbility_OverGrow[_Mushroom_Fire|_Mushroom_Electric]_BaseReactionDamage`
    (world-ability's `set_server_dynamic_value` and `modifier_applier`, now public).
  - Not built: the critical values; official reads `FIGHT_PROP_ELEM_REACT_*_CRITICAL` and
    `_HURT` (3025 to 3044 in 3.4), which no 7.2 ability property names and nothing here sets,
    so they are 0 and official writes nothing at 0.
  - Tests seen failing on `todo!()` stubs first: resources
    `the_overgrow_damage_action_reads_its_trigger_and_none_when_absent`; world-combat
    `each_mastery_curve_reads_its_slot_pair` (renamed from the crystal shield one); world-gadget
    `each_trigger_names_its_reaction_and_a_variation_core_bloom`,
    `an_avatar_side_caster_reads_its_own_level_wherever_it_stands`,
    `another_caster_reads_the_place_s_level_as_an_element_level_co`,
    `the_bonus_is_the_reaction_s_add_hurt_and_mastery_and_a_variation_core_adds_its_deltas`,
    `the_damage_is_one_plus_the_bonus_times_the_side_s_level_co`. The value is read only under
    the code switch `use_server_dynamic_value`, so no in-game check.
- [11-30-2026] Review fixes to CMB-109 on `feat/player-core-limits-and-vehicles`: the overgrow
  caster is the core's prop owner only, never its owner, and the action needs the sender's
  current avatar, as official `getPropOwner` and `setOvergrowDamgeToGlobalValueHandler`. Tests
  world-gadget `a_core_s_caster_is_its_prop_owner_and_none_without_one_whoever_owns_it`, seen
  failing on the owner fallback first, and
  `an_avatar_or_what_an_avatar_tops_is_the_avatar_side_and_any_other_caster_itself`, which
  guards the top-owner swap.
- [11-30-2026] CMB-54 on `feat/client-recovery-gameplay-readers`, build-first sprint, not built.
  The argument a 7.2 `GenerateElemBall` invoke rides under is chosen in the client's invoke code,
  which this static pass could not read, and the 7.2 config data does not show it. The human
  answer (11-21-2026) keeps a raw body unread until a 7.2 session shows one, so no code
  changed and the prerequisite stays on the feature.
- [11-30-2026] CMB-33 on `feat/client-recovery-gameplay-readers`, build-first sprint, built on the
  11-20 and 11-28 16:55 client reads, the remaining readers a documented guess.
  - resources: `MixinKind::AreaLevelOverride` with `AreaLevelOverrideParams` (`DIBHNMPHEKA` the
    level, `IAMCMEKCMII` the flag the client lists it under; `JJGNJAJMCOL` unread).
  - world-ability `exec/mixins/area_level.rs`: on add, a listed override joins its holder's
    scene's `AreaLevelOverrides`; on remove it leaves; `area_level_override(scene)` answers the
    last entry whose holder still stands in that scene, as the client's getter reads the last
    entry of its list. Guess: the list is per scene, since the client's level manager is the
    current scene's and every client runs the team entities' abilities.
  - world-gadget `system_value.rs`: `Place::Overridden` sits after the dungeon revise level and
    before the monster's own level, the client getter's order, so `SetSystemValueToOverrideMap`'s
    `ElementLevelCo` at level -1 and a non-avatar overgrow core's level read the override. The
    player level types still take the target's own level.
  - Unchanged: a hit whose team holds the override keeps the client's number (CMB-133), since the
    level getter's other readers are not traced; the pack grants the mixin to no team entity
    (`AbilityGroup_TheGrey_AreaLevelOverride_Team` is not in it), so nothing reaches it on this
    pack.
  - Tests `the_area_level_override_mixin_reads_its_7_2_level_and_list_flag`, the four
    `area_level.rs` tests and `an_element_level_co_reads_the_scene_s_area_level_override`, each
    seen failing on a `todo!()` first; `a_player_level_type_ignores_the_area_level_override`
    guards the player arm and passed before the change.
- [11-30-2026] CMB-33 review fix on `feat/client-recovery-gameplay-readers`: `AreaLevelOverrides`
  is one world resource instead of a list per scene, and `area_level_override(scene)` reads the
  last entry whose holder now stands in that scene, so a holder that changes scene takes its
  override along. Each add first drops the entries of despawned holders, so a team entity
  respawned per scene entry without its remove hook no longer grows the list. Tests
  `a_holder_despawned_without_its_remove_hook_is_dropped_on_the_next_add` and
  `an_override_follows_its_holder_into_another_scene`, seen failing on a `todo!()` first. Still a
  documented guess: one player's team override sets the level for every target in that scene,
  co-op partners' monsters included.

- [12-01-2026] (19:42:49) Unread ability tables on `feat/world-ability-state-resistance`
  (CMB-168, CMB-169, CMB-95). Design, as built:
  - `AttachAbilityStateResistance` (official `AttachAbilityStateResistanceImpl::doAction`, in the
    official `AbilityConfigImplMgr::init` list, so a `ActionKind` of its own): the action's
    `resistanceBuffDebuffs`, then each state of the `AbilityStateResistanceByIDExcelConfigData`
    row of `resistanceListID` not already listed (no row: the action's own list alone),
    `durationRatio` 1 when absent. It hangs on the target (`StateResistances`) under the context
    that ran it, the invoke's modifier or else its ability instance, and leaves when that
    modifier is removed or that instance detaches (official `detachFromOwner`); a resistance
    whose holder is despawned stops counting. The excel loader drops `None` entries, as
    official keeps only the filled `AbilityState<n>` columns.
  - The reader: official `addModifierOnIndex`, reached from `metaHandlerModifierChange`, so the
    client's modifier changes too (the S4 notes above that call it server-added only were wrong).
    A modifier with a `state` and a positive `duration` keeps `1 - durationRatio` of it per
    resistance on its holder naming that state. The duration feeds only `expire_modifiers`
    (off); official's other uses (the freeze shorten prop, petrification's 0, the debuff
    ratio property, `AttachElementTypeResistance`'s ratio and the element durability decay
    `addModifierElementDurability`) are not built here.
  - `MonsterExcelConfigData.securityLevel`: official `onClientAbilityInitFinishNotify` lets a
    monster whose row is `BOSS` send 200 invokes; `init.rs` does so through `MonsterConfigId`.
    It is official's only server reader of the column.
  - `AbilityOverrideExcelConfigData`: official `rewriteConfig` builds an (ability, special)
    to value map from `paramNameList` and `paramValueList` (an empty name skipped, two list
    lengths failing the load), and `getAbilitySpecial` adds that value after the talent
    `ModifyAbility` change in `refreshServerTalentOverrideMap` and
    `initOverrideMapByOwnerAvatar`. `seed_talent_specials` now does the same for every entity it
    seeds, talents or not. 7.2 carries a truncated `abilitySpecialParamConfig` copy too; the
    full lists are read. Two rows naming one pair resolve in official hash order; the last row
    wins here (agent pick; the 7.2 pack's one repeat holds equal values).
  - Client recovery, settled statically 12-04-2026 (009), corrected the same day (14:30 below):
    the 7.2 client sends `AttachAbilityStateResistance` only while another player's avatar shares
    its scene. The action registry's static constructor (0x149A98990) puts its class in a type
    set (0x149A989F3) other than the one the run sends by, which holds `ChangePhlogiston`
    (0x149A997E1); the class runs locally and is not server-only. CMB-168's check needs co-op.
  - Tests: resources `the_state_resistance_action_reads_its_list_states_and_ratio`,
    `a_state_resistance_row_drops_its_none_padding`,
    `ability_overrides_key_each_named_param_by_ability_and_special`,
    `name_and_value_lists_of_two_lengths_fail_the_table`; world-ability `resistance.rs` (five),
    `a_resisted_state_shortens_the_modifier_duration_on_its_holder`,
    `a_boss_monster_s_init_finish_handles_200_invokes`,
    `an_ability_override_row_adds_after_the_talent_change`,
    `an_ability_override_row_seeds_an_entity_without_talents`, each seen failing first.
- [12-01-2026] (23:20:00) CMB-33's gallery prerequisite on `feat/world-play-gallery-team-abilities`:
  051's gallery start already attaches the row's `teamAbilityGroupList` to each scene player's
  team, as official `BaseGallery::addAbilityGroupToAllPlayer` (`gallery/ability.rs`,
  `add_start_groups`), and the team entity's abilities run their `onAdded`, so a listed
  `AreaLevelOverrideMixin` joins `AreaLevelOverrides`. What kept the check from running: no group
  script of the pack starts gallery 89305, so 034's new `gallery start|stop <gallery_id>` (official
  GM `GALLERY`) starts it by hand, and the live pack's ability groups lack
  `AbilityGroup_TheGrey_AreaLevelOverride_Team` (AstaPS-Resource's ability groups carry it, with
  `SceneObj_Area_Zd_Property_TheGrey_AreaLevelOverride_01` among its abilities), so the start
  skips it with a warning until a pack defines it. The check stays waiting on that pack build.
- [12-01-2026] (22:51:29) On `feat/world-ability-regional-play-vars` (FEA-204): built
  `AddRegionalPlayVarValue` and `SetRegionalPlayVarValue` as official 3.4's
  `addRegionalPlayVarValueHandler` and `setRegionalPlayVarValueHandler`: the target's player,
  `varType` and `varValue` (`addValue` for the add) into 069's `add_var` and `set_var` through
  `RegionalPlayVarHooks`, which the seam inserts with feature-exploration; without them the kinds
  are relayed only, and a var name 3.4 lacks changes nothing. Tests: world-ability
  `regional_play.rs` (four), resources `the_regional_play_var_actions_read_their_var_and_value`,
  each seen failing first. In-game checks under FEA-204, not run.

- [12-01-2026] (22:58:45) `CallPlayerSnezhnayaTrain` on `feat/world-ability-snezhnaya-train`
  (CMB-173, QST-59, QST-286). Design, as built:
  - Post-3.4, so official 3.4 has no handler. Read off the 7.2 pack and the maintainer-supplied
    7.2 version dump: the only site is the `CallingTrain` modifier of
    `SceneObj_Area_Zd_Property_Ani_Prop_CallPlayerTrainTrigger` (gadget 73154028), attached to
    `CurLocalAvatar` by its `WidgetMpSupportMixin` when the gadget's button is pressed, beside a
    `SafeReset` `ServerLuaTriggerEvent` to group 133721008. The 7.2 invoke argument is
    `ABILITY_ACTION_CALL_PLAYER_SNEZHNAYA_TRAIN` (78) and its body
    `AbilityActionCallPlayerSnezhnayaTrain` holds one train state message (the one 7.2's
    `SceneGadgetInfo` carries at 27), which the base schema lacks, so the body is not read.
  - New `ActionKind::CallPlayerSnezhnayaTrain`, no params. The executor emits
    `PlayerTrainCalled { uid }` for the target avatar's player when that player sent the invoke,
    and nothing for a target that is no avatar or a co-op peer's avatar; the game seam raises the
    quest's `PlayerTrainCalled` for that player, so `CALL_PLAYER_TRAIN_IN_RANGE` (059) moves. The
    call menu raises it too, so mains 7013 and 7016 need no trigger gadget (059). The GM twin `train call` (034) emits the same event.
  - Not built: moving or spawning the player train gadget (73094085 and its variants) and its
    state sync. The state rides on fields and commands the base schema lacks (7.2
    `SceneGadgetInfo` 27, cmd ids 24039 and 27003). Where the call trigger gadget comes from is
    unknown and no group the pack carries places a train: 079 "Server group, block and scene Lua".
  - Tests: resources `the_train_call_action_is_a_server_kind_with_no_fields`; world-ability
    `a_train_call_on_an_avatar_names_its_player`, `a_train_call_on_a_peers_avatar_names_nobody`,
    `a_train_call_on_no_avatar_names_nobody`, each seen failing first.
- [12-02-2026] Build-first sprint, WLD-417 on `feat/world-ability-team-ability-zones` ("Team
  ability zones"): the optional `Server/TeamAbilityZone.json` (018) loads strictly into
  `SceneTables::team_ability_zones`, and `zone.rs` gives the player's team entities the
  abilities of the zones its position is in, after its area groups and never doubling one. This
  attaches CMB-116's `_Lv2`, `_Lv3`, `_HighPriority_*` and `_WarmArea` once a pack carries the
  file; the official zone shapes stay in 079 "Snezhnaya frigid".
  - Tests: resources `a_zone_holds_a_point_inside_its_outline_and_height_band`,
    `overlapping_zones_give_each_name_once_in_file_order`,
    `an_outline_under_three_points_holds_nothing`,
    `a_blank_name_or_a_bottom_above_the_top_fails_the_load`, each seen failing first, and
    `a_misspelt_field_or_a_missing_band_is_refused`, which serde's derive passes from the start;
    world-ability's nine `zone.rs` tests, each seen failing first (the two one-pass hand-offs
    under a single system order).
- [12-02-2026] On `feat/feature-exploration-avatar-animal-capture`: `CaptureAnimalByAvatar` is a
  server kind (resources' `ActionKind` and `CaptureTagsParams` off the unnamed `IICNFAPHEGO`),
  run by `actions/capture.rs` into `AvatarCaptureRequested` for 072's seam (FEA-385). Whether the
  7.2 client sends it as an ability invoke is not recovered; the as-Linnea in-game checks wait on
  a runtime read. Tests: resources `the_avatar_capture_action_reads_its_capture_tags`,
  world-ability's four `capture.rs` tests, each seen failing first.
- [12-02-2026] `feat/proto-v72-batch-r93` (CMB-173), the Snezhnaya train state mapped from the 7.2
  client (009 12-02 r93): `SnezhnayaTrainState` rides `SceneGadgetInfo.snezhnaya_train_state`
  (27), `SnezhnayaTrainCallReq` (24039, client sent) and `SnezhnayaTrainStateNotify` (27003, the
  state and the train's `entity_id`). Nothing sends or handles them yet. What the gadget builder
  needs, from the client's train apply (0x14C807870):
  - `route_line_list`: the lines of route ids the train runs; `route_id` must be one of them, else
    the client starts at the first route of the first line.
  - `route_id`, `point_index` and `route_progress` (0..1 to the next point) place the train;
    `speed` is copied in; `start_time` is in client milliseconds, so the client advances the train
    by the time since it while `is_started` is set.
  - Unmapped and unread by the apply: the state's bool at 8 and uint32s at 9 and 10;
    `start_index` (11) is mapped but not read there either.
  - The appear (`SceneGadgetInfo` 27) must carry the state for a train gadget (73094085 and its
    variants); 27003 moves an existing one; what 24039 asks the server to do and how official
    answers it is server behaviour (079 "Server group, block and scene Lua").
  - `AbilityActionCallPlayerSnezhnayaTrain` carries the same state at 4; base has no message for
    it yet, so CMB-173 still reads no body.
- [12-02-2026] Build-first sprint, `feat/world-gadget-snezhnaya-train` (CMB-173 follow-up),
  "Snezhnaya trains", built on the assumed answers 079 "Snezhnaya train calls" lists: the call
  stops the train at the call point, 24039 also counts as the quest's train call, a station train
  stands at its track's start.
  - Protocol: base gains `ABILITY_ACTION_CALL_PLAYER_SNEZHNAYA_TRAIN` (78) with its body
    `AbilityActionCallPlayerSnezhnayaTrain` (the train state at 1); the 7.2 mapping puts the state
    at 4 (the dump's IHKOJINHLJG, read off the 7.2 dump's argument enum), so CMB-173 now reads it.
  - `PlayerTrainCalled` gains `state`; world-gadget answers it and handles 24039.
  - Tests: protocol `v72_call_player_snezhnaya_train_reads_the_train_state_at_4_on_78`;
    resources `the_rows_read_their_7_2_shapes`, `a_curve_with_a_bad_route_id_fails_to_read`,
    `the_player_train_is_the_overall_rows_gadget`,
    `a_track_is_found_by_its_gadget_in_its_own_scene_only`,
    `a_tracks_route_lines_follow_its_curve_order`,
    `a_track_naming_a_missing_curve_has_no_route_lines`; world-ability
    `a_train_call_carries_the_invokes_train_state`; world-gadget's thirteen `snezhnaya_train.rs`
    tests; each seen failing first.
- [12-02-2026] Snezhnaya train review fixes (`feat/world-gadget-snezhnaya-train`): the station
  state moves behind `[game.world] station_train_state`, off by default, until CMB-173's station
  check shows whether the client places a train by it; a moved train's server position follows
  the call, its 27003 goes to its viewers only, it despawns when its caller leaves the scene; a
  call with a negative speed or progress, in a scene with no track, or whose route falls on no
  line kept under the scene's curve count is refused, and a refused 24039 no longer counts as
  the quest's train call; `FOBELMAOAFE` as route lines and 73094085 as the called train are
  marked assumed.
  - Tests: world-gadget `a_call_past_the_end_of_its_leg_stands_at_the_end`,
    `a_call_with_a_negative_speed_or_progress_is_refused`,
    `a_call_keeps_no_more_route_lines_than_the_cap`,
    `a_call_in_a_scene_no_train_runs_in_brings_no_train`,
    `only_a_call_request_that_brings_a_train_counts_as_a_train_call`,
    `a_second_call_moves_the_same_train_and_tells_those_who_see_it`,
    `a_second_call_out_of_the_trains_sight_brings_it_into_the_callers`,
    `a_callers_train_leaves_the_scene_with_them_and_no_one_elses_does`,
    `a_station_train_spawns_with_no_state_unless_station_train_state_is_on`; game
    `a_preset_world_carries_the_station_train_switch`; each seen failing first but the game one.
- [12-02-2026] Snezhnaya train client recovery (`feat/proto-v72-batch-r95`, static read of the
  7.2 client): a state's route is a `ConfigCurve` id the client places the train on, from the
  client's LevelDesign curve files, which the pack's source lacks for blocks 3712, 3713 and 3721;
  `start_time` counts on the scene time, so calls and station trains now send the scene clock.
  - Tests: world-gadget `a_called_trains_start_time_is_the_scene_time`, seen failing first.
- [12-02-2026] Human-dragon phlogiston ball pick (`feat/proto-v72-batch-r95`, ACC-306): base gains
  `ABILITY_MIXIN_HUMAN_DRAGON_COLLAB_PICK_PHLOGISTON_BALL` (136) with its body's
  `ball_entity_id`, which the 7.2 mapping reads at 12 (static read of the 7.2 client). The answer
  stays unbuilt: main holds no saurian phlogiston and the refilled value is the server's
  (079 "Human-dragon phlogiston ball pick").
  - Tests: protocol `v72_pick_phlogiston_ball_reads_the_ball_entity_at_12_on_136`, seen failing
    first.
- [12-02-2026] Build-first sprint, `feat/world-gadget-phlogiston-ball` (ACC-306), "Human-dragon
  phlogiston ball pick", built on the assumed answer 079 "Human-dragon phlogiston ball pick"
  keeps: resources gains `MixinKind::HumanDragonCollabPickPhlogistonBall`; world-gadget answers
  argument 136 by taking the sender's phlogiston ball and refilling the saurian it drives by the
  ball item's param, up to `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`, told in
  `VehiclePhlogistonNotify`.
  - Tests: resources `the_gadget_mixins_read_their_fields`; world-gadget
    `a_pick_refills_the_driven_saurian_by_the_ball_items_param_and_takes_the_ball`,
    `a_pick_stops_at_the_vehicle_phlogiston_limit`,
    `a_pick_naming_no_phlogiston_ball_of_the_sender_changes_nothing`,
    `a_pick_from_a_player_driving_no_phlogiston_saurian_changes_nothing`; each seen failing first.
- [12-02-2026] Operated entities (`feat/world-gadget-operated-entities`, ACC-305, ACC-306), static
  read of the 7.2 client: `OperateEntityMixin` starts operating on its modifier's add and stops
  on its remove, with no request and no seat ("Operated entities"). Built: world-ability's
  `AppliedModifier::added_by`, resources' `MixinKind::OperateEntity`, world-gadget's `Operator`
  set from the adder and cleared on the remove of that same modifier, a second operated entity or
  the operator's leaving; the vehicle phlogiston notify goes to the operator too and a pick
  refills the operated saurian. Whether the reporting client is always the operator in co-op
  stays a client recovery item on ACC-305's and ACC-306's checks.
  - Tests: resources `the_gadget_mixins_read_their_fields`; world-ability
    `a_client_added_modifier_records_its_sender`; world-gadget
    `the_player_who_added_the_modifier_operates_its_entity_and_hears_its_phlogiston`,
    `operating_a_second_entity_stops_operating_the_first`,
    `removing_the_modifier_ends_the_operating`,
    `removing_an_earlier_operators_modifier_keeps_the_player_who_took_over`,
    `a_modifier_no_player_added_names_no_operator`,
    `the_operator_leaving_ends_its_operating_and_no_one_elses`,
    `a_phlogiston_change_tells_the_driver_and_the_operator_once_each`,
    `a_pick_from_the_operator_refills_the_saurian_it_operates`.
- [12-02-2026] Operated entities, co-op operator (r99, ACC-305, ACC-306), static read of the 7.2
  client: `OperateEntityMixin`'s add and remove check no authority and no player, only that the
  owner entity has synced; the operator is whichever client applies the modifier. No field or
  flag names another operator, so `operate.rs` keeps `added_by`. Whether other peers also run
  a remotely applied modifier's mixins stays a client recovery item on ACC-305's and ACC-306's
  checks.
- [12-02-2026] Operated entities, remote modifier mixins (r100, ACC-305, ACC-306), static read of
  the 7.2 client: `OperateEntityMixin` is `AuthorityOnly`, so only the client holding the
  modifier owner's authority builds the real mixin, and only that client reports the add; a
  forwarded add gives the other peers a stand-in ("Operated entities"). The reporting client is
  always the operator, so `operate.rs`'s `added_by` stands with no code change; the co-op check
  on ACC-305 loses its client recovery line.
- [12-02-2026] Snezhnaya train curves (`feat/world-gadget-snezhnaya-train-curves`, CMB-173): the
  server reads the 7.2 client's train curves from
  `BinOutput/LevelDesign/SnezhnayaTrainCurves.json` (`SnezhnayaTrainTables::paths`, `path_in`;
  empty when the pack lacks the file, the first row of a repeated id kept) and places a called
  train on its curve, else at the caller, never on a scene route of the same id. No pack
  carries the curves of blocks 3712, 3713 and 3721 yet: the extraction from the 7.2 client's
  assets is still open, so CMB-173's call check keeps its client recovery line.
  - Tests: resources `a_path_is_found_by_its_route_id_in_its_own_scene_only`,
    `a_pack_without_train_curves_loads_them_empty`,
    `train_curves_load_their_scene_and_points_by_route_id`,
    `a_train_curve_with_an_unknown_field_fails_the_load`,
    `a_train_curve_point_with_an_unknown_field_fails_the_load`,
    `a_repeated_train_curve_keeps_the_first_and_the_load_goes_on`; world-gadget
    `a_place_lies_between_its_point_and_the_next_by_the_clamped_progress` (was the route place
    test), `a_call_on_a_curve_of_the_pack_brings_the_train_onto_the_curve`,
    `a_call_brings_the_player_train_onto_its_curve_with_its_state_in_the_appear`,
    `a_call_on_a_scene_route_with_no_curve_brings_the_train_to_the_caller`; each seen failing
    first but the absent and unknown field loads, which the loader line passed from the start.
- [12-03-2026] (01:05:00) On `feat/world-combat-creature-buffs` (CMB-175): `AddServerBuff` and
  `RemoveServerBuff` on a monster or gadget target go to 043's `add_creature_buff` and
  `del_creature_buff` (`buff_holder` picks the holder by the target's kind), a no-op while
  `[game.combat] creature_buffs` is off, as official 3.4's handlers refuse every non-avatar. Tests
  `the_buff_holder_follows_the_targets_kind`,
  `add_server_buff_on_a_monster_holds_it_only_with_creature_buffs_on`,
  `remove_server_buff_takes_the_buff_off_a_gadget_even_as_a_team_buff`, each seen failing first.
- [12-03-2026] (02:10:00) Operated entity authority on `fix/world-play-seal-end-raise-now`
  (ACC-305, ACC-306): the operator now takes the entity's authority, locked while it operates, and
  every end of the operating unlocks it ("Operated entities"), as official 3.4's driver seat
  does. Before, nothing kept the authority on the operator, so a view or stale re-pick could move
  it to a client that never runs `OperateEntityMixin`. Tests
  `the_operator_holds_its_entitys_authority_locked_until_the_modifier_goes`,
  `a_player_taking_over_takes_the_locked_authority`,
  `operating_another_entity_unlocks_the_first`,
  `the_operator_leaving_unlocks_its_entitys_authority`, each seen failing first. Not run in game.
- [12-03-2026] (02:50:00) Driver and operator share the lock on `fix/world-play-seal-end-raise-now`
  (ACC-306): the authority lock is re-derived from the driver seat and the `Operator` after each
  boarding, exit, start and end of the operating ("Operated entities"), so neither side's end
  drops the other's lock, and a lock is only set when the move was accepted. Tests
  `a_driver_boarding_an_operated_vehicle_takes_the_lock_and_hands_it_back_on_exit`,
  `the_driver_keeps_the_lock_through_an_operators_start_and_end`,
  `the_driver_leaving_the_world_hands_the_lock_to_the_operator`,
  `the_operator_leaving_the_world_leaves_the_lock_on_the_driver`,
  `an_entity_whose_authority_cannot_move_is_operated_unlocked`, each seen failing first; the
  operator leaving test now goes through the real `player_leaving` hooks. Not run in game.
- [12-02-2026] (22:11:27) `KillSelf`'s hidden bools, a static read of the 7.2 client (WLD-422, on
  `docs/client-recovery-r103`). The 7.2 `KillSelf` config class (`BCDPLMJAAJD`) holds nine bools.
  Its two client kill handlers and their shared kill step read only `hideEntity`
  (`KHMMHPAGEAC`, the entity display call), the die state flag (`AACGHGJOGFD`) and `duration`
  (`OAAOLBMDDFL`), so the client never tells the bans apart in code. The client gives a field one
  obfuscated token per source name across all classes (`duration` is `OAAOLBMDDFL` in every
  class that has one). `FEFHBHCKEPE`, `HGOINIMHFCJ`, `IEBEJGAKPIA` and `KHMMHPAGEAC` sit on
  `KillSelf` alone, as 3.4's `banDrop`, `banExp`, `banHPPercentageDrop` and `hideEntity` do;
  `KKIEMHEJMHG`, `PAMDEOCFNAE`, `JMBLLNLAHDM`, `FIMOFAKHGBH` and `ENPKGCLACOK` are shared with
  `Summon` (`FIGPPIJKNCE`) and no other class. The 4.0 client's `KillSelf` has exactly the four
  3.4 bools, none shared; the 5.8 client already has all nine. So the shared five are fields added
  after 4.0, and `banDrop` and `banExp` are `FEFHBHCKEPE` and `HGOINIMHFCJ` (inferred from the
  names, not read in code). Of the pair, `FEFHBHCKEPE` is taken as `banDrop`: 7.2 sets it alone on
  gadget kills, where only a drop applies, and never sets `HGOINIMHFCJ` alone (agent reading).
  `KKIEMHEJMHG` and `PAMDEOCFNAE` are post-4.0 flags whose meaning is not recovered: 7.2 sets
  them on the creature kills (animal flees, monster flees, elite affixes) where 4.0 set `banDrop`
  and `banExp`, while event and gadget kills keep `FEFHBHCKEPE` and `HGOINIMHFCJ`, and post-4.0
  monsters set `FEFHBHCKEPE` with `KKIEMHEJMHG`. WLD-422 reads `KKIEMHEJMHG` as `banDrop`; this
  reading moves the key to `FEFHBHCKEPE` (a change for WLD-422's branch). `killSelfType`
  (`HHGOBDENFNJ`, enum `None`, `Normal`, `Disappear`) defaults to `Normal`: the class constructor
  sets it to 1, as official 3.4's does.

[12-03-2026] (02:39:06) `KillSelf` `banDrop` on `fix/world-gadget-entity-death-gaps` (WLD-422):
`KillSelfParams.ban_drop` reads official `banDrop`, 7.2's `FEFHBHCKEPE` (client recovery: the
`KillSelf`-only bools are `banDrop` `FEFHBHCKEPE`, `banExp` `HGOINIMHFCJ`, `banHPPercentageDrop`
`IEBEJGAKPIA` and `hideEntity`). `KKIEMHEJMHG` and `PAMDEOCFNAE` are post-4.0 fields shared with
`Summon`, meaning unknown; 7.2 sets them on the creature kills (animals and monsters fleeing,
elite affixes) where 3.4 set `banDrop` and `banExp`. Agent pick: `KillSelfParams.creature_ban_drop`
reads `KKIEMHEJMHG` and bans the drops as `banDrop` does, so those kills keep 3.4's no-drop
outcome; its meaning waits on client recovery (WLD-422). The executor passes either on
`HpChange.ban_drop`, through a timer's payload above the type's code when the action waits.
Test seen failing first: resources `kill_self_reads_its_delay_type_and_ban_drop`.

[12-03-2026] (03:37:20) `KillSelf` review fixes on `fix/world-gadget-entity-death-gaps` (WLD-266,
WLD-422): `killSelfType` defaults to `Normal` when absent (official data constructor sets 1; the
enum keeps `None` for deaths that are no kill-self), so `ANY_MONSTER_DIE` gets `param2` 1.
`banHPPercentageDrop` (alias `IEBEJGAKPIA`) rides `HpChange.ban_hp_percentage_drop` and
`HpRatioChanged` to 049's HP drops, which roll none on that change (official
`is_ban_hp_percetage_drop`). A waiting kill-self keeps both bans in its timer's payload. Tests
seen failing first: resources `kill_self_reads_its_delay_type_and_drop_bans`,
`kill_self_reads_the_7_2_creature_kill_bool_apart_from_ban_drop`,
`a_kill_self_without_a_type_is_normal_and_an_explicit_none_stays_none`; world-gadget
`a_timer_payload_keeps_the_type_and_both_bans`,
`a_creature_ban_drop_kill_self_names_no_drop_either`,
`a_ban_hp_percentage_drop_kill_self_rolls_no_hp_threshold_drop`.
- [12-03-2026] (02:08:07) Stale line on `docs/stale-plan-and-blocker-lines`, docs only: the three S1
  actions left are built in world-gadget `system_value.rs`; the task is ticked.
- [12-03-2026] (17:10:00) CMB-33 and ACC-305 on `fix/world-combat-client-recovery`, static read of
  the 7.2 client, docs only.
  - CMB-33, more readers traced. The level getter 0x14D646260 takes the entity's own level only
    when its caller asks; otherwise, outside a dungeon, it answers the scene's area level
    (0x14D625FF0, the override list's last entry), with a special case for client entity type
    42. The reaction level coefficient 0x14D654830 (attacker, defender) asks for the attacker's
    own level only when the attacker resolves to an owner (0x14D646810) and the defender is not
    of client entity type 10, 20, 48 or 78; otherwise it takes the area level. Its callers are
    the `SetSystemValueToOverrideMap` body (11-28), the Aggravate bonus 0x14D645440
    (`OverdoseElectric`, added to the hit's damage) and four config loaders. Still untraced: the
    owner rule of 0x14D646810, the refresh 0x14D625E90's listeners and 0x148A44820, so the hit
    keeps the client's number (CMB-133) and CMB-33 stays on a runtime read.
  - ACC-305: not settled. The 7.2 ability configs load from binary data whose class names are
    not in the 7.2 client's tables, and the version dump holds no string literals, so the
    `ChangePhlogistonMixin` and `ChangePhlogiston` classes cannot be found statically. Whether
    `Add` mode's tick runs on the server, and which bar a saurian's `Auto` spend lowers, stay on
    a runtime read.
- [12-03-2026] (22:50:00) GFX-HEAT on `fix/game-area-pushback-and-heat-bar` (WLD-417): every client
  in scene 3 showed the frigid bar. The team entity held `SceneObj_Area_Zd_SnezhnayaFrigid_*`
  `_Basic`, `_Lv3` and `_WarmArea` in Liyue (1857, 199, -1262), from pack outlines that reach into
  Mondstadt, Liyue, Fontaine and Natlan (079 "Snezhnaya frigid", 12-03). "Team ability zones" now
  holds no zone inside a level 1 area whose team groups give no zone ability. Tests seen failing
  first: resources `a_scene_places_only_the_abilities_its_own_zones_name`; world-ability
  `a_zone_holds_nothing_in_an_area_whose_groups_give_no_zone_ability`,
  `a_zone_holds_in_an_area_whose_groups_give_another_zone_ability`,
  `crossing_into_an_admitting_area_without_moving_gives_the_zone`.
- [12-04-2026] (16:55:00) CMB-168 on `fix/world-dungeon-die-killer`, docs only: an in-game run of
  Bennett's burst sent its `isGhost` modifier (added by `AttachToStateIDMixin`, arriving with
  `is_mute_remote`) only as a modifier change, with no invoke for its
  `AttachAbilityStateResistance`, so the 12-01 note that every run goes out does not hold here.
  The check now casts Noelle's burst, whose `Invincible` comes from `ApplyModifier`. Which runs
  the client skips is a runtime read.
- [12-04-2026] (14:30:00) CMB-168 (B-48) on `docs/client-dream-scene-and-resistance`, docs only:
  the 7.2 client sends `AttachAbilityStateResistance` only while another player's avatar shares
  its scene (009 14:30); alone, Bennett's and Noelle's bursts reach the server as modifier changes
  only, so no resistance is attached and `expire_modifiers` keeps the full duration. Official 3.4
  runs `AttachAbilityStateResistanceImpl::doAction` only from a client invoke
  (`serverCommonInvokeHandler`, `commonInvokeEntryDispatch`); no official path reads a modifier
  change's `onAdded` actions, so attaching it from the modifier would go past official and is not
  built. CMB-168's check now runs in co-op.
- [12-05-2026] (09:03:30) `KillSelf` on `fix/game-miracle-ring-reward` (B-55, WLD-266, FEA-372):
  since an HP death queues its `OnDie` and leave behind `GadgetDied` (`GadgetDying`,
  `MonsterDying`), the `KillSelfLeave` queued at the kill ran first and despawned the target, so
  the queued `OnDie` was dropped with it: a charged miracle ring died with no reward, and a
  monster's die hooks were skipped. The leave now skips a `Dying` target, leaving it to the
  pipeline's own leave, as world-gadget `lib.rs`'s group member removal (048) already does;
  official `killSelfHandler` runs `onDie` before `leaveScene`. A target already dead (a second
  `KillSelf` in one chain) gets the queued leave too, since its `CreatureDied` may still be
  queued. A group monster's `KillSelf` death is recorded as killed again, as before the leave
  went through `record_left`, so the last one raises `GroupMonstersCleared` once. Tests
  `kill_self_runs_a_loose_gadget_s_die_hooks_before_it_leaves`,
  `kill_self_runs_a_monster_s_die_hooks_before_it_leaves` and
  `a_second_kill_self_in_one_chain_leaves_the_target_to_its_death`, seen failing first;
  `the_last_group_monster_s_kill_self_clears_the_group_once` pins the group clear.
- [12-06-2026] (08:10:00) On `docs/client-recovery-12-06-4`, CMB-109, client recovery (the 7.2
  client's data, nothing for 079): the scene level layout official `Scene::getAreaLevel` reads is
  client data the pack's source holds and the pack drops. animegamedata2 carries
  `BinOutput/Scene/LevelLayout/scene<N>_levelLayout.json` for scenes 1, 3, 4, 5, 6, 7, 9, 10, 11
  and 100 (174 blocks, 343 level areas), official 3.4's `ConfigLevelLayout` shape with two keys
  misnamed by the dump's name map: a block's `min` and `max` read as `cityDeltaOffset` and
  `cityDeltaRotation` (scene 3's first block is official 3.4's, x 1024 to 2048, z -2048 to -1024).
  `levelAreas` keep `id`, `level`, `priority` (63 areas; absent reads 0) and `polygonData`
  (`minArea`, `maxArea`, `roadPoints`); `polygonAreaType` is absent, so every area reads as
  official's `POLYGON_AREA_TYPE_INSIDE`. Built next: the pack takes the folder with the two keys
  renamed, and resources and world-ability answer `Scene::getAreaLevel` (the blocks holding the
  position, then the highest-priority area whose polygon holds it, a tie to the higher level)
  for the override map's -1.
- [12-06-2026] (08:25:00) On `docs/client-recovery-12-06-4`, CMB-173, client recovery (runtime
  read of the 7.2 client, passive): the static curve lookup the train apply uses
  (`JONLALGLDBM.GJINCOGENAM`, rva 0x10A573A0, over the loaded curve containers'
  `Dictionary<uint, ConfigCurve>`) answers none of the 114 curve ids the track rows name while the
  client stands in scene 40508 or 9, so the curves load with their scene 3 blocks, not at start.
  `MoleMole.Config.ConfigCurve` keeps its real field names (`_groupID`, `_points`, `_isLoop`,
  `_type`); a point's vectors are three-float structs, the first at +0x34 taken as `pos`.
  The dump at a Snezhnaya station is queued for an in-game lane.
- [12-06-2026] (08:50:00) On `docs/client-recovery-12-06-4`, CMB-33, client recovery (static read
  of the 7.2 client with a passive runtime naming of its methods; nothing for 079):
  - The area level getter 0x14D625FF0 is a method of a client singleton that caches the level per
    key. It takes the level of the override list's last entry (+0x34), else the scene's default,
    and returns it through 0x14D6197F0 with the world module's world level (0x14AA57530: the last
    adjust entry, else the module's own level): a world level with no row, or 0, keeps the level,
    otherwise it scales it against the row's monster level and never goes below it. That is
    official 3.4's `Scene::getAreaLevel` ending in `PlayerWorld::getAdjustedLevel(world level,
    area level)`, so the client's overridden area level is world-level adjusted, which
    `area_level_override` does not do yet.
  - The refresh 0x14D625E90 recomputes the level and, when it changed, fires one client event
    (class at 0x1459F1160, also built by 0x14D617BA0). It runs on `WorldDataNotify`,
    `AdjustWorldLevelRsp` and a world level change (the world module), on
    `PlayerEnterSceneNotify` (two handlers) and on an entity's destroy (0x151707D10, 0x151707DE0).
    The event's listeners are still untraced.
  - The reaction level coefficient's owner rule (0x14D646810): an attacker of client entity type
    1 is its own owner; types 2, 9 and 11 have none; any other resolves through its owner getter,
    then its second owner getter, to the first entity of type 1, so a gadget or bullet of an
    avatar counts as that avatar and anything else takes the area level.
- [12-06-2026] (10:30:00) CMB-33 and CMB-109 on `feat/world-ability-area-level`: the area level as
  official 3.4's `Scene::getAreaLevel` and `PlayerWorld::getAdjustedLevel` give it.
  - Design. Resources `binout/level_layout.rs`: `LevelLayout`, official `ConfigLevelLayout` read
    from `BinOutput/Scene/LevelLayout/scene<N>_levelLayout.json` with 3.4's keys (`blocks`, a
    block's `min`, `max` and `levelAreas`, an area's `level`, `priority` and `polygonData` with
    `minArea`, `maxArea` and `roadPoints`; an absent key reads 0, `polygonAreaType` is not read,
    as `findLevelAreaConfig` never looks at it), in `SceneTables::level_layouts` by scene, empty
    when the pack has no such folder. `LevelLayout::area_level(pos)` is `findLevelAreaConfig`:
    the blocks whose `min`/`max` hold `pos` on x and z, their areas whose `minArea`/`maxArea` box
    and road point polygon hold it, the highest priority winning and a tie going to the higher
    level. Official keys its polygons by area id, the first kept; the 7.2 client data repeats an
    id only with the same polygon, so each area keeps its own.
  - Design. World-gadget `system_value.rs`: `area_level(data, world_level, overridden, laid_out)`
    follows the 7.2 client's getter for the override and official 3.4 for the layout: the last
    `AreaLevelOverrideMixin` level, else the layout's, then
    `adjust_monster_level` (official `getAdjustedLevel`) at the world owner's level, the one
    group monsters spawn at; none when neither has a level, as official's 0 has no coefficient
    row. `place` answers `Area` with it outside a dungeon. Without any layout in the pack, an
    open-world monster's own level still stands in; with layouts, a position outside every area
    writes nothing, as official. Official `getElementLevel` reads the overgrow core's scene and
    the sending player's current avatar's position, so a non-avatar overgrow caster now does too.
  - Tests first: resources `a_level_layout_reads_3_4_keys_and_defaults_absent_ones_to_0`,
    `the_area_level_is_the_top_priority_area_holding_the_position`,
    `a_priority_tie_goes_to_the_higher_level`,
    `a_position_outside_the_block_or_the_area_box_has_no_area_level`; world-gadget
    `the_area_level_is_the_override_else_the_layout_s`,
    `the_area_level_is_adjusted_by_the_world_level`,
    `an_open_world_target_reads_its_layout_area_at_the_world_level`,
    `with_layouts_a_monster_outside_every_area_gets_no_level`,
    `without_layouts_a_monster_still_stands_in_with_its_own_level`. Which level the 7.2 client
    then shows is an in-game check (CMB-33, CMB-109).
  - Not built: official `getElementLevel`'s branch for a caster of entity type 11 (the MP level),
    which clamps the world level by `ConfigGlobalCombat`'s `bigWorldEnvironmentDamageClamp`; the
    7.2 file holds that block only under unnamed keys, so its values are client recovery. Nothing
    for 079: the layout is client data.
- [12-06-2026] (11:05:00) On `docs/client-recovery-12-06-5`, CMB-33, client recovery (static read
  of the 7.2 client; nothing for 079):
  - The world level adjust list (the world module's +0x88, read by 0x14AA57530) holds
    `AreaLevelOverrideMixin` configs. Its writer is the mixin itself: 0x151707D10 and 0x151707DE0,
    read as an entity's destroy on 12-06, are the mixin's add and remove. On add, a config with
    `JJGNJAJMCOL` set goes on the world module's list and one with `IAMCMEKCMII` set on the area
    manager's override list, then the area level refreshes; on remove it leaves both.
  - The config's uint at +0x30 (`KKFOFBIAFKN`) is the world level the module reports while that
    entry is last, so a held override with `JJGNJAJMCOL` makes the client adjust by its own world
    level, not the player's. The only 7.x config (`ConfigAbility_Scene_V7_0_ShadowArea`, level
    20) sets both flags and no world level, so the client adjusts 20 by world level 0 and keeps
    20, which `area_level_override` already returns. The world level adjustment listed for
    CMB-33 is therefore not owed for the 7.2 data.
  - The getter's fallback (area manager +0x1B8) is the `levelAreas` entry of the scene's
    `LevelLayout` the local avatar stands in, looked up by position (0x14D617BA0); its +0x18 is
    that area's base level, also the key of the getter's adjusted level cache (+0xC8). A change of
    it against the cached level (+0x224) fires the same area level change event. That is
    official 3.4's `Scene::getAreaLevel`, which CMB-109 already names.
- [12-06-2026] (12:40:00) CMB-33 and CMB-109 on `feat/world-ability-area-level`, review fixes
  (static read of the 7.2 client; nothing for 079):
  - 0x14D6197F0, the 7.2 client's `getAdjustedLevel` (12 callers, the area level getter one of
    them), is official 3.4's formula with one change: a result below the base level returns the
    base level. `area_level` now keeps the larger of the two for the override and the layout
    alike, so the 7.2 pack's WL1 no longer drops a level 50 area to 48. Monster spawn levels keep
    official 3.4's unclamped formula; whether the 7.2 server clamps those too is unread.
  - 0x14AA57530, the world level the getter adjusts by, is the client's general world level (8
    callers): the last entry of a list on the world module, else its own level. The server's
    analogue is the world owner's `WorldLevel`. Client recovery: what writes that list.
  - The getter's fallback when no override is held is a value it also caches by (its object's
    field at +0x1B8, read at +24), refreshed on scene entry, world level changes and entity
    destroys, never on a move. Nothing read shows it is the layout's level at the avatar's
    position, so the layout fallback is official 3.4's server rule, not a client match. Client
    recovery: what that object is and who sets it.
  - A target with no `Transform` reads no layout area instead of the area at the origin.
  - Official `getElementLevel` clamps the world level of a caster of entity type 11 (the MP
    level) by `bigWorldEnvironmentDamageClamp` before `getAreaLevel`. Its values are unrecovered,
    so an overgrow core whose caster is the `MpLevelEntity` writes nothing outside a dungeon; a
    dungeon still gives the revise level, as official.
  - `SetSystemValueToOverrideMap` logs the level it writes at debug, so CMB-33's world level 8
    check can tell 20 from 85.
  - Tests first: world-gadget `the_adjusted_area_level_never_drops_below_its_base`,
    `a_world_level_without_a_row_keeps_the_area_level`,
    `a_target_without_a_position_reads_no_layout_area`,
    `an_mp_level_caster_gets_no_level_outside_a_dungeon`; resources
    `the_real_pack_level_layout_reads_its_area_levels` (a pack holding the layout only).
- [12-06-2026] (13:00:00) CMB-33 and CMB-109 on `docs/client-recovery-12-06-5`: the two 12-06
  reads reconciled and the server's area level matched to the 7.2 client's (static read of the
  7.2 client; nothing for 079):
  - Read again: the getter 0x14D625FF0 adjusts the last override list entry's level (+0x34),
    else the fallback area's (+0x1B8, its +0x18), through 0x14D6197F0 by 0x14AA57530's world
    level. 0x14AA57530 returns the last world module list entry's +0x30, else the module's own
    level (+0x100). The mixin's add 0x151707D10 puts its config on the world module's list
    (0x14AA5BC90, once per config) when +0x39 is set and on the area manager's when +0x38 is;
    the 7.2 config class lays out `KKFOFBIAFKN` +0x30, `DIBHNMPHEKA` +0x34, `IAMCMEKCMII` +0x38
    and `JJGNJAJMCOL` +0x39. 0x14D6197F0 returns the base level at world level 0, with no row,
    or at 10001 and over, else never below it. 0x14D617BA0 sets +0x1B8 to the layout area at
    the position of the client's own avatar and keeps the old one outside every area.
  - So the 12:40 entry's open points are settled by the 11:05 entry: the adjust list holds the
    mixin's own world level, and the fallback is the layout area the client's avatar stands in.
    The 10:30 design's "at the world owner's level" holds only while no override with
    `JJGNJAJMCOL` is held. The Grey's gallery override (level 20, both flags, no world level)
    stays 20 at any world level, not 85.
  - Built: `AreaLevelOverrideParams` reads `KKFOFBIAFKN` as `world_level` and `JJGNJAJMCOL` as
    `sets_world_level`. `AreaLevelOverrides` keeps an override that sets either flag, and
    `held_area_level(scene)` (renamed from `area_level_override`) answers the last listed level
    and the last flagged world level. World-gadget's `area_level` adjusts by that world level,
    else the world owner's, keeping the base floor. `SetSystemValueToOverrideMap` reads the
    layout area at the sending player's current avatar, as the overgrow core already did, and at
    its target only when no player sent it (official 3.4's rule).
  - Not built: the client keeping its last area while its avatar stands outside every area; the
    server writes nothing there. One config on the world module's list once however many hold it.
  - Tests first, each seen failing on a `todo!()` or a missing field: resources
    `the_area_level_override_mixin_reads_its_7_2_levels_and_flags`; world-ability
    `a_world_level_flagged_override_sets_its_scene_s_world_level_until_removed`,
    `the_last_world_level_flagged_override_wins`, `the_two_flags_feed_their_own_lists`;
    world-gadget `a_held_world_level_stands_in_for_the_owner_s`,
    `a_sent_system_value_reads_the_layout_area_its_sender_s_avatar_stands_in`.
- [12-06-2026] (17:50:44) CMB-169's client half on `feat/game-account-world-partials`. Official
  `ActorAbility::init` runs `refreshServerTalentOverrideMap` on every ability it builds, the
  client's `ABILITY_META_ADD_NEW_ABILITY` ones included, so the talent change and the
  `AbilityOverrideExcelConfigData` value reach them too. Design: `add_new_ability` (a new client
  instance, not the echo of an embryo) and `add_ability` (no caller outside tests yet, kept
  official for the next) run `seed_talent_specials` on the new id, as `reconcile` already does,
  and all three seed before `attach_ability`: official refreshes inside `init`, before
  `AbilityComp` runs the mixins' added callbacks. The talents are those of the holder's top owner
  or the holder itself (official `findTopOwnerOrSelf`), so a gadget an avatar owns takes that
  avatar's `ModifyAbility` changes. Tests first, each seen failing:
  `a_client_added_ability_gets_the_override_rows_values_before_its_added_hooks`,
  `the_added_hooks_see_the_seeded_server_overrides`,
  `an_ability_on_an_owned_gadget_takes_its_top_owners_talent_change`. Still read only under
  `[game.ability] use_server_override_map`.
- [12-07-2026] (19:50:51) On `feat/game-answered-gameplay-decisions-2`: the human kept the
  cooling affix resend after a full entry (answered 11-28-2026: keep it, cooldowns survive scene
  entry), though not official. No code change.
- [12-23-2026] Quest trains (`feat/quest-trains`, CMB-180), designed under "Quest trains" from a
  static read of the 7.3 client: the ride rows, the state at spawn, the send-off by the running
  state value and a running train's appear. The rides of main 77689: from Snezhnograd Central by
  legs 2, 10, 8 and 9 to Rankova, whose last curve passes 6 m from the step's goal. In-game checks
  not run.
- [12-23-2026] Train travel (`feat/train-travel`, CMB-181), designed under "Train travel": the
  player's called train rides to the station picked on the train map. Rides now pass their stations
  on the full speed curves. In-game checks not run.
- [12-24-2026] (00:57:00) Actions the 7.3 client only passes on (`feat/server-ability-actions`): their
  classes have an empty body, so the server does them. Built here: `ManipulateDiveStamina` (CMB-182)
  and `ChangeAvatarByQuest` and `SwitchTrialPlayerElement` (QST-328, in the game's quest seam, design
  in 059). `RecordGlobalValue` needs nothing: the 7.3 client's `StarSuperconductorAddHurtDeltaMixin`
  takes the stack count itself as it starts, and nothing reads the recorded names. In-game checks
  not run.
- [12-27-2026] (00:40:00) Curve rides (WLD-463) on `feat/server-0114`. A fire balloon that had landed took
  off again from its first dock for whoever saw it anew, and one in flight started over too.
  - `start_time` was right (scene time). The client doesn't advance a ride by it alone: it starts at
    `route_id`, `point_index` and `route_progress`, which stay at the first point unless the server knows
    the curve. The trains' curves are in the pack, the balloons' were not.
  - `Server/GadgetCurves.json`, optional, has them: `sceneId`, `curveId`, `points` (`x`, `y`, `z`) and
    `speeds`, metres a second at each point, which may be left out. Rows go by scene and curve id, since
    scenes use the same numbers. A file of its own leaves the trains of an older server alone.
  - `CurveRide` marks a script's ride. While nobody sees the gadget the server moves it along the curve
    (straight between points, so up to a seventh slower than the client, and at least 0.5 m/s, as a curve
    may start or wait at speed 0); seen, its client's moves count. Within 2 m of the last point it stands there (`is_started` false) and the group hears
    `EVENT_PLATFORM_REACH_POINT`. A curve that ends where it starts goes round for good.
  - The player's train, the quest trains and the maglev don't ride by `send_along_curve` and are unchanged.
  Tests seen failing first. Not run in the game.
- [12-30-2026] (00:50:00) Scene ability groups (WLD-473), designed under "Scene ability groups": rows
  by scene for the dungeons and rooms no world area covers. Tests seen failing first. Not run in the
  game.
