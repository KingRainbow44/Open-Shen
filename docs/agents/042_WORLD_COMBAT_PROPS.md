# Human - World Combat Props

"Official model"

"One entity, components from both sides"

"World / player / features"

"Own schema, modelled on official"

"M3 combat scope"

"Godmode"

---

# Agent - World Combat Props

## Scope

Builds the property half of `crates/open-shen-world-combat`: fight property storage per creature
(base and ability layers, derived values, current values), recalculation as a sum of
`PropSources` with change detection, HP and energy writes with their change reasons, the
in-scene stamina value, the HP debt values (stored here, changed by 043's debt rules), life state
with death and revive, initial props for avatars, monsters and
gadgets from the 017 curve formulas, the fight property notifies, HP guards (invincible, lock HP)
and the `AvatarCombatState` save tag.

Left to other plans: the damage intake path, kills, element bookkeeping, server buffs, satiation,
share CD and the invoke forwarding (043_WORLD_COMBAT_DAMAGE, same crate); ability instances and
the `PropSource::Ability` writer (044_WORLD_ABILITY_RUNTIME); which player-side numbers go into
`PropSource::Base/Equip/Talent/Extra/Team` (056_PLAYER_AVATAR, 055_PLAYER_ITEM,
057_PLAYER_TEAM_PROGRESS); the stamina limit (054_PLAYER_BASIC); when a
monster or gadget is spawned (048, 049); the appear info that embeds fight props (039).

## Depends on

- 020_ECS_CORE: prelude, `Plugin`, `Registrar`, `Phase`, `PlayerPhase`, `Outbox`, `Recipient`,
  `emit`, `GameData`, `WallClock`, `PausableClock`, `ObjectGuid`, `PlayerUid`, `Avatar`,
  `PropSources`, `PropSource`, `PropMap`, `ActiveTeam`, and the shared `Stamina` and
  `StaminaValue` of 020's seam table (this crate writes and saves `Stamina`).
- 054_PLAYER_BASIC: `PlayerEventKind::StaminaLimitChanged { limit }`, routed here by 032, sent
  on `Spawned` and on every change; it is the only source of the stamina limit.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `SaveCx`, `LoadCx`, `DirtyCx`, `changed_on_objects`,
  `PartError`. Tags are `crate/component` strings per the wave 1 ruling; 015 and 021 still show an
  enum in places, so the tag below is written as its string.
- 017_RESOURCES_TABLES: `formula::avatar_base_props`, `formula::monster_base_props`, `BaseProps`,
  `MonsterTables`, `AvatarTables`. Gadget curves (`GadgetCurveExcelConfigData`) and
  `ConstValueExcelConfigData` rows are added by this plan (Data).
- 003_TYPES (assumed names): `FightProp` (a `code_enum!` with `FightProp::from_code(u32) ->
  Option<Self>` and `code()`, values as the client's `FIGHT_PROP_*`, `Unknown` encoding as 0,
  including `CurHpDebts = 2004` and `CurHpPaidDebts = 2005`),
  `ElementType`, `LifeState { None = 0, Alive = 1, Dead = 2,
  Revive = 3 }`, `Guid`, `Uid`, `AvatarId`, `MonsterId`, `GadgetId`, `UnixMillis`.
- 039_WORLD_SCENE_CORE: `InScene { scene, id: EntityId }`, `Motion { state, .. }`,
  `players_in_scene`, `InfoHooks::entity` (this crate fills `fight_prop_list` and `life_state`),
  `CombatInvokeRoutes` (stamina and fall damage add `EntityMove` handlers after 039's).
- 040_WORLD_SCENE_AOI: `viewers_of(&World, Entity) -> Vec<Uid>` (viewers in peer order; the owner
  is a viewer of its own avatar, as the official `getViewingPlayers(entity, 0, true)`).
- 041_WORLD_SCENE_ENTER: `OnField { slot, weapon_id }`, `CurrentAvatar`, `TeamEntity`.
- 034_GAME_COMMANDS (caller): the godmode executor inserts and removes `GmInvincible` on the
  player entity.
- 048 and 049 (callers): `init_gadget_props` and `init_monster_props` with the signatures they
  assumed, and `MpScale`, which 049 named and this crate owns (world-combat sits below them).
- Crates: `thiserror`, `tracing`, `bevy_ecs` (direct, see 020).

## Design

### Module layout

```
crates/open-shen-world-combat/src/
  lib.rs            PLUGIN, CombatSet, InCombat, re-exports
  error.rs          CombatError
  props/mod.rs      FightProps, PropTable, Layer, DERIVED, CUR
  props/formula.rs  pure: max_hp, cur_attack, cur_defense, cur_speed, charge_efficiency, hp_ratio
  props/recalc.rs   recalc_fight_props (react system), refresh
  props/notify.rs   PropDiff, diff, send_diff, fight_prop_pairs
  props/init.rs     init_avatar_combat, init_monster_props, init_gadget_props, adjust_monster_level,
                    CreatureLevel, MpScale
  hp.rs             HpChange, HpReason, HealAmount, change_hp, heal, set_hp_ratio
  guard.rs          Pile, HpGuards
  life.rs           Life, DieInfo, set_life_state, revive, ReviveHp, events
  energy.rs         EnergyGain, add_energy, clear_energy, ball_energy, energy_element
  stamina.rs        StaminaRecovery, StaminaMotion, StaminaCosts, StaminaHooks, change_stamina,
                    set_limit, stamina_tick (200 ms timer), the ENTITY_MOVE and stamina step
                    handlers
  persist.rs        AVATAR_COMBAT_STATE, AvatarCombatStateCompBin, STAMINA, StaminaCompBin
                    (proto/save.proto)
  ...               043 adds invoke/, hit.rs, kill.rs, element.rs, buff.rs, satiation.rs,
                    share_cd.rs, item.rs
```

### Property storage

The official `FightPropComp` keeps three maps: current values (`CUR_HP`, `CUR_*_ENERGY`),
calculated values with a base part and an ability part, and the derived values computed from
them (hk4e-sources `creature/fight_prop_comp.h`). The same split here:

```rust
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropTable(BTreeMap<u32, f32>);   // keyed by FightProp::code(); FightProp has no Ord
impl PropTable {
    pub fn get(&self, prop: FightProp) -> f32;          // 0.0 when absent
    pub fn add(&mut self, prop: FightProp, delta: f32);
    pub fn iter(&self) -> impl Iterator<Item = (FightProp, f32)> + '_;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer { Base, WithAbility }

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct FightProps {
    base: PropTable,       // every PropSource except Ability, summed
    ability: PropTable,    // PropSource::Ability
    derived: PropTable,    // MAX_HP, CUR_ATTACK, CUR_DEFENSE, CUR_SPEED, CHARGE_EFFICIENCY
    cur: PropTable,        // CUR_HP, CUR_*_ENERGY
}

impl FightProps {
    /// Base or base plus ability; derived and current props are looked up in their own tables.
    pub fn get(&self, prop: FightProp, layer: Layer) -> f32;
    pub fn max_hp(&self) -> f32;
    pub fn cur_hp(&self) -> f32;
    pub fn energy(&self) -> Option<(ElementType, f32, f32)>;   // element, cur, max
    /// Every value the client sees, in ascending prop order: layered, derived, current.
    pub fn client_map(&self) -> BTreeMap<u32, f32>;
}

/// Props recomputed from the layers; never stored in a source.
pub const DERIVED: [FightProp; 5] = [MaxHp, CurAttack, CurDefense, CurSpeed, ChargeEfficiency];
/// Written only through hp.rs, energy.rs and 043's debt.rs; a source naming one is ignored.
pub const CUR: [FightProp; 10] = [CurHp, CurHpDebts, CurHpPaidDebts, CurFireEnergy,
    CurElecEnergy, CurWaterEnergy, CurGrassEnergy, CurWindEnergy, CurIceEnergy, CurRockEnergy];
```
 `FIGHT_PROP_NONEXTRA_*` (3000 and up) are not computed, as the 3.4 server never writes them; the
attributes in-game check confirms the 7.2 page does not need them. `CHARGE_EFFICIENCY` is both a
layered input and a derived output: the derived
entry is the clamped sum, as `calcChargeEfficiency`.

### Formulas (`props/formula.rs`)

Pure functions over a lookup closure, each mirroring one official `calc*`:

```rust
pub type Lookup<'a> = &'a dyn Fn(FightProp) -> f32;

/// (BASE_HP * max(0, 1 + HP_PERCENT) + HP) * max(0, 1 + HP_MP_PERCENT)
pub fn max_hp(p: Lookup) -> f32;
/// (BASE_ATTACK * max(0, 1 + ATTACK_PERCENT) + ATTACK) * max(0, 1 + ATTACK_MP_PERCENT)
pub fn cur_attack(p: Lookup) -> f32;
/// BASE_DEFENSE * max(0, 1 + DEFENSE_PERCENT) + DEFENSE; no MP multiplier.
pub fn cur_defense(p: Lookup) -> f32;
/// BASE_SPEED * max(0, 1 + SPEED_PERCENT / 100); speed percent is stored in whole percent.
pub fn cur_speed(p: Lookup) -> f32;
pub fn charge_efficiency(p: Lookup) -> f32;          // max(0, CHARGE_EFFICIENCY)
/// 0 when |max| <= f32::EPSILON, else min(1, cur / max).
pub fn hp_ratio(cur: f32, max: f32) -> f32;
/// HP below 0.01 is stored as 0, as `FightPropComp::setCurHp`.
pub fn normalise_hp(hp: f32) -> f32;
```

Golden values come from 7.2 data and hand arithmetic (Tests).

### Recalculation (`props/recalc.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub enum CombatSet { Recalc, Notify }   // in Phase::World, Recalc before Notify

/// On an avatar while world-ability's `AvatarCombatMixin` reports combat; world-ability writes it.
#[derive(Component, Clone, Copy, Debug)]
pub struct InCombat;

/// React system; runs on Changed<PropSources> or Added<FightProps>.
pub fn recalc_fight_props(
    mut changed: Query<(Entity, &PropSources, &mut FightProps, Option<&InScene>),
        Or<(Changed<PropSources>, Added<FightProps>)>>,
    ...
);

/// The pure core the system and the tests share.
pub fn refresh(props: &mut FightProps, sources: &PropSources) -> Refresh;

pub struct Refresh { pub before: BTreeMap<u32, f32>, pub after: BTreeMap<u32, f32> }
```

`refresh`, in this order (the official `refreshCalProp`):

1. `old_ratio = hp_ratio(cur_hp, max_hp)` from the current tables.
2. Clear `base` and `ability`. For each `(source, map)` in `PropSources` (BTreeMap order, so the
   sum is deterministic): `Ability` adds into `ability`, every other source into `base`. A `CUR`
   prop in a source is skipped with a throttled `warn!` naming the source (agent).
3. Recompute `derived` from `Layer::WithAbility`.
4. Energy: if the creature has a `MAX_<element>_ENERGY` above 0 and its current energy exceeds the
   new max, clamp it.
5. If `old_ratio != 0`, `cur_hp = normalise_hp(min(max(1, max_hp * old_ratio), max_hp))`, as
   official `setCurHp(std::max(1.0f, MaxHp * old_hp_ratio))`. A creature at 0 HP stays at 0;
   a creature being initialised (`Added<FightProps>`, no previous max) gets full HP instead
   (agent; `Avatar::init` sets full HP before restoring the saved value, see `init.rs`).
6. Return the client maps before and after.

`PropSources` is not persisted (020); writers rebuild it on `PlayerPhase::Spawned`, so the first
recalc after login runs with every source present. The system is `in_set(CombatSet::Recalc)`;
world-combat declares only `Recalc` before `Notify`. `CombatSet::Recalc` is public, and 044 and
048 order their systems `.before(CombatSet::Recalc)` (032 equip order).
Monsters and gadgets also carry `PropSources`: world-combat writes their `Base` source at spawn and
world-ability writes `Ability` (agent; 020's seam table lists them).

### Notify (`props/notify.rs`)

```rust
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropDiff(pub BTreeMap<u32, f32>);

/// Props whose value changed by more than f32::EPSILON, plus props that appeared or vanished.
pub fn diff(before: &BTreeMap<u32, f32>, after: &BTreeMap<u32, f32>) -> PropDiff;

/// Pushes the update notifies for one creature; nothing when the diff is empty.
pub fn send_diff(world: &mut World, entity: Entity, diff: PropDiff);

/// `SceneEntityInfo.fight_prop_list` and `AvatarInfo.fight_prop_map` for 039 and 056.
pub fn fight_prop_pairs(props: &FightProps) -> Vec<FightPropPair>;
pub fn send_full_avatar_props(world: &mut World, avatar: Entity);   // AvatarFightPropNotify
```

`send_diff` follows `notifyDiffProp`: `EntityFightPropUpdateNotify { entity_id, fight_prop_map }`
to `Recipient::Players(viewers_of(entity))` when the entity has `InScene`; for an avatar also
`AvatarFightPropUpdateNotify { avatar_guid, fight_prop_map }` to its owner, after the entity
notify. Viewers are resolved at push time because the recipient set changes with the AOI (020).
An avatar off the field (no `InScene`) gets only the avatar notify. Values leave the ability
layer out except `MAX_HP` and max energy: official `flushModifiedProps` diffs each prop
`is_include_ability = false` (only `MAX_HP` with it), and `notifyAllProp` sends
`getFightPropValueMap(false)`. The client applies the modifiers it holds itself, so a server buff's
ATK sent on top showed twice. `refresh` therefore reports `appear_map`, and
`send_full_avatar_props` sends it.

### HP (`hp.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HpReason {            // the client's ChangeHpReason, by value
    SubAvatar = 1, SubMonster = 2, SubGear = 3, SubEnvir = 4, SubFall = 5, SubDrawn = 6,
    SubAbyss = 7, SubAbility = 8, SubSummon = 9, SubScript = 10, SubGm = 11, SubKillSelf = 12,
    SubClimateCold = 13, SubStormLightning = 14, SubKillServerGadget = 15, SubReplace = 16,
    SubPlayerLeave = 17, AttackByEnergy = 18, ByLua = 51, AddAbility = 101, AddItem = 102,
    AddRevive = 103, AddUpgrade = 104, AddStatue = 105, AddBackground = 106, AddGm = 107,
}

#[derive(Clone, Debug)]
pub struct HpChange {
    pub delta: f32,                 // negative is damage
    pub reason: HpReason,
    pub source: Option<Entity>,     // attacker or healer
    pub attack_tag: Option<String>,
    pub die_type: PlayerDieType,    // used only when the change kills
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HpOutcome { Unchanged(Blocked), Changed { real_delta: f32 }, Killed { real_delta: f32 } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked { NotACreature, Dead, GmInvincible, ZeroDelta, NotFinite }

pub fn change_hp(world: &mut World, entity: Entity, change: HpChange) -> HpOutcome;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HealAmount { Flat(f32), MaxHpRatio(f32) }
pub fn heal(world: &mut World, entity: Entity, amount: HealAmount, reason: HpReason) -> HpOutcome;
pub fn set_hp_ratio(world: &mut World, entity: Entity, ratio: f32);   // statue, GM; alive, >= 1 HP
```

`change_hp` algorithm (official `Creature::changeCurHp` then `FightPropComp::changeCurHp`):

1. A NaN or infinite delta: `Unchanged(NotFinite)` (agent; NaN passes every `delta < 0` guard and
   would kill). No `FightProps` or `Life`: `Unchanged(NotACreature)`. `Life` not `Alive`:
   `Unchanged(Dead)`.
2. Damage (`delta < 0`) on an avatar whose player entity has `GmInvincible`:
   `Unchanged(GmInvincible)` (official `PlayerGmComp::getIsGlobalAvatarInvincible`, checked for
   every reason).
3. Limbo (official `Creature::isSubHpLimbo`): damage on a creature whose `HpGuards::limbo` is set
   is capped so HP stays at `floor = max(1, clamp(hp_threshold_ratio, 0, 1) * max_hp)`:
   `delta = max(delta, -max(0, cur_hp - floor))`. Reasons that ignore limbo: `SubKillSelf`,
   `SubSummon`, `SubScript`, and `SubAbyss` on a monster while `[game.combat]
   abyss_kill_limbo_monster` is true (the official `is_abyss_kill_limbo_monster`, default true).
   `invincible`, `lock_hp` and `lock_heal` are not read here; their callers check them (HP
   guards, below).
4. `new = normalise_hp(clamp(cur + delta, 0, max_hp))`; `real_delta = new - cur`. If
   `|real_delta| <= f32::EPSILON` and `new > 0`: `Unchanged(ZeroDelta)`. An alive creature at 0
   (a `Kept` revive) falls through and dies, as official, which kills when alive and below 0.01.
5. Write `CUR_HP`; `send_diff` with that one prop; then `EntityFightPropChangeReasonNotify
   { entity_id, prop_type: CUR_HP, prop_delta: real_delta, reason: PROP_CHANGE_REASON_ABILITY or
   NONE, change_hp_reason }` to the same viewers, for avatars and for any HP change with a reason
   other than none (official `notifyFightPropChangeReason` after `notifyProp`). Emit
   `AvatarHpChanged` for an avatar, else `HpRatioChanged { entity, ratio }` (049).
6. If `new == 0`: `life::set_life_state(world, entity, LifeState::Dead, DieInfo::from(&change))`,
   then 043's `kill::on_killed` (records, death events), and return `Killed`.

`heal` resolves `MaxHpRatio` against `max_hp()` and calls `change_hp`. Multiplying by
`HEAL_ADD` and `HEALED_ADD` belongs to the ability action that heals (045 `HealHP`); the seam's
item heal passes the final amount. Item and GM heals ignore `lock_heal`, as the official item path
does; only the ability heal checks it. An ability heal on an avatar goes through 043's
`heal_paying_debts`, which pays `CUR_HP_DEBTS` before HP rises (HP debts, M3).

### HP guards (`guard.rs`)

```rust
/// Counter that reads true while above zero, as the official `PileBoolValue(OnceTrue)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pile(u16);
impl Pile { pub fn push(&mut self); pub fn pop(&mut self); pub fn is_set(self) -> bool; }

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct HpGuards {
    pub invincible: Pile,
    pub lock_hp: Pile,
    pub lock_heal: Pile,
    pub limbo: Pile,
    pub hp_threshold_ratio: f32,    // the ability property `Actor_HpThresholdRatio`, default 0
}
impl HpGuards {
    /// Invincible or lock HP: the hit, fall and attack-by-energy paths deal no damage.
    pub fn blocks_damage(&self) -> bool;
}

/// On the player entity while godmode is on; every avatar of that player takes no HP loss.
#[derive(Component, Clone, Copy, Debug)]
pub struct GmInvincible;
```

The piles follow the official split: `invincible` and `lock_hp` are read by the callers that deal
damage, never by `change_hp`. 043's hit intake sets a hit's damage to 0 under `blocks_damage()`
(official `Creature::onBeingHit`), fall damage is skipped under it (`Avatar::setMotionState`) and
045's `AttackByEnergy` skips its target under it (`attackByEnergyHandler`). `lock_heal` is read by
the ability heal (045 `HealHP`, 043 `heal_paying_debts`; official `healHPHandler`). `limbo` and
`hp_threshold_ratio` are read by `change_hp` step 3.

World-ability writes them when a modifier carrying the `Invincible`, `LockHP`, `NoHeal` or `Limbo`
state is added or removed, and writes `hp_threshold_ratio` whenever the summed
`Actor_HpThresholdRatio` modifier property changes (044). A gadget or monster config's
`combat.property.isLockHP` and `isInvincible` push the piles at spawn (`init.rs`). A pop at zero
logs `warn!` and stays at zero. Godmode (034) is not a pile: the executor inserts `GmInvincible`
on the player entity and removes it on `godmode off`; it is runtime only, so a relog clears it.

### Life (`life.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Life { pub state: LifeState, pub die_type: PlayerDieType }

#[derive(Clone, Debug)]
pub struct DieInfo {
    pub killer: Option<Entity>,
    pub die_type: PlayerDieType,
    pub attack_tag: Option<String>,
    pub move_reliable_seq: u32,
}

pub fn set_life_state(world: &mut World, entity: Entity, to: LifeState, info: DieInfo)
    -> Result<(), CombatError>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReviveHp { Ratio(f32), Flat(f32), Kept }
pub fn revive(world: &mut World, entity: Entity, hp: ReviveHp, reason: HpReason)
    -> Result<(), CombatError>;
```

State machine, per creature:

```
            change_hp to 0 / kill_self / GM kill
  Alive  ------------------------------------------>  Dead
    ^                                                  |
    |   revive(hp): HP set first, then state Alive     |
    +--------------------------------------------------+
  None: entity spawned without combat (props not yet initialised); never notified.
```

`set_life_state`:

1. Same state: `Err(CombatError::SameLifeState)`, nothing sent.
2. Nothing to flush: hits are applied by 043's `apply_pending_hits` after 039 pushed the
   forwarded batch, and 044 pushes ability forwards before dispatching, so peers already have
   the combat entries before the death, as `Creature::changeLifeState`'s `forceFlushAll` ensures.
3. Write `Life`. Dead: `CUR_HP` set to 0 if not already.
4. `LifeStateChangeNotify { entity_id, life_state, source_entity_id, attack_tag, die_type,
   move_reliable_seq, server_buff_list }` to the viewers; for an avatar also
   `AvatarLifeStateChangeNotify { avatar_guid, .. }` to every player in the avatar's scene.
   `change_hp`'s death sets `move_reliable_seq` to the dying creature's
   `Motion.last_reliable_seq` plus 50 (wrapping), as official `changeLifeState`. A revive sends 0,
   as official's context-less revives. An ability revive (`revive_by`: `ReviveDeadAvatar`, and
   the die animation end of a `ReviveAvatar` mark) passes official's `ChangeHpContext`: the
   reviver as `source_entity_id` (the caster's top owner if an avatar, or the mark's source) and
   the revived creature's seq plus 50. `LifeStateChanged.killer` stays `None` on a revive.
5. Emit `LifeStateChanged { entity, from, to, killer }`.

`revive`: requires `Dead`; sets HP (`Ratio` of max or `Flat`, at least 1), then
`set_life_state(Alive)`. `Kept` writes no HP and sends no HP notify, so a dead avatar comes back
at 0: official `Avatar::setLifeAlive` (the revive dish's `ITEM_USE_RELIVE_AVATAR`) only calls
`changeLifeState(LIFE_ALIVE)`, and the dish's server buff heals it right after. The notify
carries `LifeState::Revive` (value 3) while `Life` stores `Alive` (agent, Grasscutter's choice;
in-game check). The die-invincible window (`CONST_VALUE_DIE_INVINCIBLE_CONFIG`, 5000 ms) is 043's,
since it guards hits.

Once `Life` exists, 048's `drop_origin` must give a monster whose `Life.state` is `Alive` the
`MONSTER_HIT` born type, as official `getBornTypeFromSourceEntity`; until then it gives every
monster `MONSTER_DIE`, and an HP-threshold drop sets `origin.born` itself.

### Energy (`energy.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EnergyGain {
    Flat(f32),                                              // ability ReviveElemEnergy
    Ball { element: ElementType, same: f32, other: f32 },   // ITEM_USE_ADD_ELEM_ENERGY
    All(f32),                                               // ITEM_USE_ADD_ALL_ENERGY
}
// Ball and All carry the use param already multiplied by the item count, as the official path.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPosition { OnField, OffField }

/// Element from whichever MAX_<element>_ENERGY prop is above zero.
pub fn energy_element(props: &FightProps) -> Option<ElementType>;

/// base(same or other) * ratio(team size, on field) * charge efficiency; pure.
pub fn ball_energy(gain_element: ElementType, avatar_element: ElementType, same: f32, other: f32,
    team_size: usize, field: FieldPosition, charge_efficiency: f32, ratios: &EnergyRatios) -> f32;

/// `CONST_VALUE_ENERGY_RECHANGE_RATIO`: (on field, off field) per team size 1 to 4.
pub struct EnergyRatios(pub [(f32, f32); 4]);

pub fn add_energy(world: &mut World, avatar: Entity, gain: EnergyGain, reason: PropChangeReason,
    params: &[u32]) -> f32;   // energy actually added after the clamp; params: the item id
pub fn clear_energy(world: &mut World, avatar: Entity);   // CHANGE_ENERGY_REASON_SKILL_START
```
 `add_energy` writes `CUR_<element>_ENERGY` clamped to `[0, max]`, sends the one-prop diff and an
`EntityFightPropChangeReasonNotify` with `reason` and `change_energy_reason`. `Ball` and `All`
follow the official item path (`PlayerItemComp::internalUseItem`): the targets are the player's own
avatars in the scene team, as the item's `ITEM_USE_TARGET_CUR_TEAM` says; dead avatars and avatars
with no max energy are skipped; an avatar already at max energy gets a zero change (its notify still
goes out). For each other avatar the amount is `same` when its element is the ball's, else `other`
(`All`: the one value), times `max(0, CHARGE_EFFICIENCY)`, times the `EnergyRatios` entry for (team
size, the avatar is the current one). Team size is the count of the player's avatars in the scene
team (041's `OnField`), the current one is 041's `CurrentAvatar`. Both item kinds use reason
`PROP_CHANGE_REASON_ENERGY_BALL` with the item id. Max energy comes from the player side in
`PropSource::Base` (the energy skill's `costElemVal`, 056). `clear_energy` is called by 045's
`AvatarSkillStart` action when the skill costs energy.

### Stamina (`stamina.rs`)

```rust
/// Runtime only, on the player entity beside 020's shared `Stamina`; `limit` is the last
/// `StaminaLimitChanged` received.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaminaRecovery { pub last_cost: UnixMillis, pub limit: StaminaValue }

pub struct StaminaCosts {            // from ConstValueExcelConfigData, built once per world
    pub dash_per_second: [f32; 2], pub dash_start: [f32; 2],   // in alert, out of it
    pub climb: [f32; 5], pub climb_jump: [f32; 4],             // the two slope formulas
    pub swim: f32, pub swim_dash: f32, pub swim_dash_per_second: f32, pub fly_per_second: f32,
    pub crouch_roll: f32, pub walk_to_swim: f32, pub recover_wait: Duration,
}

/// Filled by world-gadget (049); unset, no player is in alert.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StaminaHooks { pub in_monster_alert: Option<fn(&World, Entity) -> bool> }

/// Why stamina changed; logged at `trace!`, the client gets no reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaminaReason { Motion, Recover, Ability, ItemUse, Gm, Revive }

/// Changes `cur_persist`, clamped to `[0, StaminaRecovery::limit]`; returns the new value.
pub fn change_stamina(world: &mut World, player: Entity, delta: i32, reason: StaminaReason)
    -> StaminaValue;
/// 200 ms wall timer, official `procStaminaInTimer`: drains by the living current avatar's
/// MotionState, recovers after `recover_wait`; a dead current avatar neither drains nor recovers.
fn stamina_tick(world: &mut World, fired: Fired);
```

020's shared `Stamina { cur_persist, cur_temporary }` sits on the player entity; this crate is
its only writer and saves it (`world-combat/stamina`, Persistence). Drain and recovery act on
`cur_persist`; `cur_temporary` is written only by ability actions that name it. 032's item use
calls `change_stamina(.., StaminaReason::ItemUse)` for `StaminaGain::Current`; 055's
`StaminaGain::Temporary` has no writer here, since no traced rule says how an item fills or caps
`cur_temporary`, so it stays blocked and 032 logs it (agent). The cap is kept here: on
`PlayerEventKind::StaminaLimitChanged { limit }` (routed by 032, sent by 054 on `Spawned` and on
every change) `StaminaRecovery::limit` is set and `cur_persist` is clamped to it. No copy of
current stamina exists on the player side.
Client sync is `PlayerPropNotify` for `PROP_CUR_PERSIST_STAMINA` and
`PROP_CUR_TEMPORARY_STAMINA`, sent by this module. Costs come from the 7.2 constants
(`CONST_VALUE_DASH_COST_STAMINA` 18, `SWIM` 4, `FLY` 3, recover wait 1.5 s). The recover rate
is the current avatar's `AvatarExcelConfigData.staminaRecoverSpeed` (25 on every 7.2 row), as
official `procStaminaInTimer`, which runs every 200 ms and costs or recovers a fifth of each
per-second value: `FLY` (and the 7.2 client's glide states `FLY_IDLE`, `FLY_SLOW`, `FLY_FAST`,
ecs's `is_gliding`) and `SWIM_DASH` cost; dash, climb, swim and the other states official
lists hold; everything else recovers after the wait; the dash flag (official `setIsInDash`) costs
`DASH_COST_STAMINA` on top. 7.2's `VEHICLE_FALL_ON_GROUND` (84) keeps the flag as
`FALL_ON_GROUND` does, since 7.2 sends a vehicle landing as 84 where 3.4 sent 20 (039's
`landing_pos` reads it the same way). Climbing and swimming steps cost through `SceneAvatarStaminaStepReq`
(official `procStaminaStep`: the `CLIMB_COST_STAMINA_FORMULA` over the slope angle, or
`SWIM_COST_STAMINA`), and motion changes through an `ENTITY_MOVE` handler after 039's (official
`Avatar::setMotionState`: climb jump, swim dash, crouch roll, dash start, the walk-to-swim
bonus). The in-alert slot of each pair is used while the player's alert set (official
`alert_monster_set_`, `StaminaHooks`, filled by 049) holds a monster, else the out-of-alert one.
Ability-driven changes (`ReviveStamina`, `DeductStamina`, `CostStaminaMixin`) call `change_stamina`
from 045.

Disconnect and scene exit. Official `Scene::entityDisappear` runs `Avatar::stopTimer` and
`clearMotionState` (motion `STANDBY`, out of dash) on every avatar leaving a scene, and official
`PlayerAvatarComp::onDisconnect` takes the current avatar off the scene. 031's reconnect hold keeps
the avatar in the scene, so a disconnect does the same two steps without the disappear:

```rust
/// Runtime only, on an avatar: official `stopTimer` until the avatar enters a scene again.
#[derive(Component)]
pub(crate) struct TimerStopped;
/// 039's `avatar_left` hook: `StaminaMotion { state: STANDBY, in_dash: false, .. }`.
pub(crate) fn clear_motion_state(world: &mut World, avatar: Entity);
/// 039's `avatar_entered` hook: drops `TimerStopped`, official `initTimer`.
pub(crate) fn restart_timer(world: &mut World, avatar: Entity);
/// From 031's `doOnDisconnect` hooks: the current avatar's motion cleared and timer stopped.
pub fn on_disconnect(world: &mut World, uid: Uid);
```

So a sprint cut by a disconnect neither drains nor recovers during the hold, and the relogin's
scene entry restarts the timer standing, with recovery only until the client's first motion.
Tests: a disconnect stops the dash drain and recovery until the avatar enters again; an avatar
leaving the scene stands and stops dashing. In-game: the `stamina.rs` relog check.

### Initial props (`props/init.rs`)

```rust
/// React system on Added<Avatar>: inserts FightProps, Life(Alive), HpGuards if missing.
pub fn init_avatar_combat(...);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureLevel(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpScale { pub players: u8 }   // players counted for mp scaling, 1 to 4

pub fn init_monster_props(world: &mut World, monster: Entity, row: &MonsterRow, level: u32,
    mp: MpScale) -> Result<(), CombatError>;
/// M6. Official Monster::refreshMpProp; does nothing for a monster without an mp prop row.
pub fn refresh_mp_props(world: &mut World, monster: Entity, mp: MpScale);
/// Official PlayerWorld::getAdjustedLevel; pure, the base level when the result is not positive.
pub fn adjust_monster_level(pack: &ResourcePack, world_level: u32, base_level: u32) -> u32;

pub fn init_gadget_props(
    world: &mut World, gadget: Entity, row: &GadgetRow, level: u32, creator: Option<Entity>,
);
/// Pure: what official `Gadget::assignProp` gives the gadget at `level`.
pub fn gadget_combat(tables: &GadgetTables, row: &GadgetRow, level: u32) -> GadgetCombat;
pub struct GadgetCombat {
    pub base: Vec<(FightProp, f32)>, pub lock_hp: bool, pub invincible: bool, pub from_creator: bool,
}
```

- Avatar: the saved `AvatarCombatState` (below) restores `cur_hp`, energy and life after the first
  recalc: `cur_hp = min(saved, max_hp)`; an avatar saved dead stays dead with its saved HP (a
  drowned one keeps HP, as official `Avatar::fromBin`); an avatar with no saved HP starts full.
- Monster: `PropSource::Base` gets `BASE_HP`, `BASE_ATTACK`, `BASE_DEFENSE` from
  `monster_base_props(level)` plus the monster row's flat props (critical, element resistances,
  `*_SUB_HURT`) (agent: field list in the row struct added to 017 by this plan). HP starts full.
  The level is the caller's (049 picks it, using `adjust_monster_level` for world-level
  monsters: `L` = `WorldLevelExcelConfigData.monsterLevel`, `m`, `n`, `B` the
  `WorldLevelFormulaMax`, `Min` and `City` constants (`CONST_VALUE_WORLD_LEVEL_FORMULA` slots 1,
  0 and 2), `(m - n) / (min(L + m, B) - 1) * (base - 1) + L + n`, rounded half up as official
  adds 0.5 before truncating; the base level when the divisor is 0 or the result is not in
  1..=10000; Grasscutter's `max(base, L)` is not used). `CreatureLevel` is inserted.
- Co-op: when `mp.players > 1`, the monster row's `mpPropID` selects an
  `EntityMultiPlayerExcelConfigData` row (official `Monster::getPropMpPercent` reads only this
  table; `MonsterMultiPlayerExcelConfigData` is never read) whose `propValueVec[players - 2]` for
  `HP_MP_PERCENT` and `ATTACK_MP_PERCENT` goes into `PropSource::Extra` (the multiplicative factor
  in `max_hp` and `cur_attack`). When the world's player count changes, monsters already spawned
  rescale in M6 through `refresh_mp_props(world, entity, MpScale)`, which 049 calls for every living
  group monster in the world's big world scenes (official `Monster::refreshMpProp`, called from
  `PlayerWorld::onPlayerCountChange` through `Group::refreshMonsterMpProp`): it swaps the
  `PropSource::Extra` percents for the new count, recalculates, keeps the HP ratio
  (`cur_hp = max_hp * old_ratio`, 1 if that is below 1e-7) and sends `MAX_HP`, `CUR_ATTACK` and
  `CUR_HP` in `EntityFightPropUpdateNotify`.
- Gadget (official 3.4 `Gadget::assignProp`, corrected from this plan's first text, which read
  every gadget's HP from its config): a `GadgetPropExcelConfigData` row by gadget id gives each
  of `BASE_HP`, `BASE_ATTACK` and `BASE_DEFENSE` whose base is not 0 as the base times (or plus,
  for `ARITH_ADD`) its `GadgetCurveExcelConfigData` curve at `level`. A gadget with no such row
  reads its config's `combat.property` (the config named by the row's `jsonName` in
  `BinOutput/Gadget`): without `useCreatorProperty` the flat `hp`, `attack` and `defense`, none
  when all three are 0. Every gadget with a config takes `isLockHP` and `isInvincible` into its
  `HpGuards` piles. With `base` empty the gadget gets no `FightProps` and `change_hp` reports
  `NotACreature`; otherwise it gets `PropSource::Base`, `FightProps` at full HP, `CreatureLevel`
  and `HpGuards`, and `Life` alive only when its HP is at least 0.01 (official `Gadget::init`).
  The level is the caller's: a group gadget's script `level` lifted by the owner's world level
  through 049's `group_spawn_level` (official `Group::createGadget` passes the script level plus
  the group's and scene's revise levels to `getAdjustedLevel`, as for monsters; neither revise
  level is kept),
  a console spawn's level. A gadget with no prop row whose config has no `combat.property` or
  sets `useCreatorProperty` copies its creator's props (`GadgetCombat::from_creator`; the
  `creator` argument of `init_gadget_props`, official `getPropOwner`, else the owner): the
  creator's base layer as `PropSource::Base` at the creator's level (official unbuffed
  `getFightPropValueMap` and `is_use_owner_level` with `Creature::getLevel`: its `CreatureLevel`,
  else an avatar's level through `DamageHooks::avatar_level`), none when the creator is missing or has no
  `FightProps`. Under `[game.combat] recompute_damage` only (q336 assumed), the copy also takes
  the creator's ability layer at creation as `PropSource::Creator`, which `refresh` sums into the
  gadget's ability layer, so a recomputed hit counts the creator's buffs (the Pyro resonance's
  `Actor_AttackRatio`) as the 7.2 client does; official 3.4 leaves them out, and with the switch
  off so does the copy. Not built: the obfuscated `useCreatorPropertyPartly`, the creator's ability-layer
  `MAX_HP` and max energy that official's copy keeps (with `recompute_damage` they come with the
  rest of that layer), a client gadget's creator (048 passes none)
  and the Mechanicus attack and mastery dynamic values. A prop row whose curve has no row at
  `level` makes `gadget_combat` `None` (official `assignProp` fails); 048 refuses a script gadget
  then, as official `Gadget::init` (human, 2026-11-19), and any other spawn gets no props with a
  warning. With
  the world level adjustment that is in practice level 0: a level-less gadget (574 lines of the
  7.1-era scripts) at world level 0, in a dungeon or in a group that ignores the world level.

### Persistence of avatar combat state (`persist.rs`)

See Persistence.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum CombatError {
    #[error("{0:?} has no fight props")]
    NotACreature(Entity),
    #[error("{0:?} is already {1:?}")]
    SameLifeState(Entity, LifeState),
    #[error("{0:?} is not dead")]
    NotDead(Entity),
    #[error("monster {0} has no row or curve for level {1}")]
    UnknownMonster(MonsterId, u32),
}
```

## Persistence

One tag, scope `Player`, registered by this crate: `world-combat/avatar-combat-state`, schema 1.
Payload in `crates/open-shen-world-combat/proto/save.proto`:

```proto
message AvatarCombatStateCompBin {
  repeated AvatarCombatBin avatars = 1;    // ascending guid
  repeated ServerBuffBin team_buffs = 2;   // 043
  uint32 last_die_type = 3;                // 043, PlayerDieType
}
message AvatarCombatBin {
  uint64 guid = 1;
  float cur_hp = 2;
  float cur_energy = 3;
  uint32 life_state = 4;
  float satiation_val = 5;                 // 043
  float satiation_penalty_ms = 6;          // 043
  repeated ServerBuffBin server_buffs = 7; // 043
  float cur_hp_debts = 8;                  // 043
}
```

`changed` is `changed_on_objects::<FightProps>` or `Life`, `Satiation`, `ServerBuffs` (043).
`load` attaches to avatar entities with `LoadCx::object(guid)`; a guid the roster does not claim is
despawned by 021, so stale combat rows vanish with their avatar. An avatar with no saved state
and a max HP of 0 (never summed) gets no row, and a saved `Alive` row at 0 HP restores at full
HP, so neither comes back alive at 0 HP (agent). Monster and gadget HP is not
saved here; group persistence (046) decides what survives a block unload.

A second tag, scope `Player`: `world-combat/stamina`, schema 1, saving 020's shared `Stamina`.

```proto
message StaminaCompBin {
  uint32 cur_persist = 1;                  // hundredths, as StaminaValue
  uint32 cur_temporary = 2;
}
```

`changed` is `Stamina` changed on the player entity. `load` inserts `Stamina`; a missing part
is filled at the stamina limit by player-core's `Spawned` hook (054's `fill_missing_stamina`,
agent: official keeps current stamina in `PlayerBasicComp`). `StaminaRecovery` is runtime only.

## Events and intents

Published (mechanism 1; world-side subscribers register directly):

- `LifeStateChanged { entity: Entity, from: LifeState, to: LifeState, killer: Option<Entity> }`.
- `HpRatioChanged { entity: Entity, ratio: f32 }`: non-avatar creatures, for 049's HP thresholds.
- `AvatarHpChanged { avatar: Guid, uid: Uid, cur_hp: f32, max_hp: f32 }`: only for avatars, so
  player-side watchers and the party HUD logic have a cheap fact (agent; routed by the seam).

Consumed through 032's executors, which call this crate's functions: `HealAvatar` (`heal`),
`AddAvatarEnergy` (`add_energy`), `ReviveAvatar` (`revive`), item stamina (`change_stamina` with
`StaminaReason::ItemUse`). 054's `PlayerEventKind::StaminaLimitChanged { limit }` is routed by 032
to the clamp in `stamina.rs`; 032 has no stamina bridge. The godmode executor (034) inserts and
removes `GmInvincible`. Shared components written (mechanism 3): `Stamina`.

## Packets

Sent:

- `AvatarFightPropNotify` (full map) to the owner: an avatar's first recalc calls
  `send_full_avatar_props` after the saved state is restored, which covers a fresh login and
  avatar unlock. A reconnect to a held player re-runs the login burst with no recalc, so a login
  burst hook at the game's `RANK_COMBAT` (550, after `RANK_AVATAR`) sends it for every avatar
  that already has `FightProps`; on a fresh login none has them yet, so it sends nothing there.
- On every diff, as official `FightPropComp::notifyDiffProp`: `AvatarFightPropUpdateNotify` to
  the owner, then `EntityFightPropUpdateNotify` to viewers, then
  `EntityFightPropChangeReasonNotify` for HP and energy changes with a reason.
- `LifeStateChangeNotify` to viewers, then `AvatarLifeStateChangeNotify` to scene players. The
  combat and ability forwards of the same input already went out before either (life.rs step 2).
- `PlayerPropNotify` (`PROP_CUR_PERSIST_STAMINA`, `PROP_CUR_TEMPORARY_STAMINA`) to the owner.

Handled: `SceneAvatarStaminaStepReq` (stamina.rs) and the `ENTITY_MOVE` combat invoke after
039's handler (motion costs). Damage and the other invokes are 043 and 044.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `AvatarCurveExcelConfigData`, `AvatarPromoteExcelConfigData` | through 017 `avatar_base_props` | present |
| `MonsterExcelConfigData`, `MonsterCurveExcelConfigData` | `init_monster_props`; this plan adds the flat prop fields to `MonsterRow` | present |
| `GadgetCurveExcelConfigData` | gadget HP by level for combat gadgets | present (200 rows) |
| `ConstValueExcelConfigData` | energy ratios, stamina costs, die invincible | present (1,027 rows) |
| `GadgetPropExcelConfigData` | gadget base HP, attack, defense and their curves | present (327 rows) |
| `BinOutput/Gadget` combat block | `GadgetCombat` (flat props, lock HP, invincible) | present (15,805 configs) |
| `EntityMultiPlayerExcelConfigData` | co-op HP and ATK percents | present (15 rows: 1-5, 101-109, 201) |
| `WorldLevelExcelConfigData` | `adjust_monster_level` | present |

`ConstValueExcelConfigData` is not in 017's list; this plan adds `ConstValueRow { name, value:
Vec<String> }` and a typed accessor per constant it reads (`energy_ratios()`,
`stamina_costs()`). 017 already reads the rows; `EnergyRatios::from_consts` and
`StaminaCosts::from_consts` return `None` when a constant is missing, and the world logs an error
and uses the 7.2 values (agent: a missing constant does not stop the server).

## Tests

Unit tests:

- `props/formula.rs`: `max_hp_applies_percent_then_flat_then_mp_percent`,
  `max_hp_of_ayaka_90_with_flat_and_percent_hp_matches_hand_value` (base 12,858.2 from 017,
  HP% 0.466, flat 4,780: 23,630.12, tolerance 0.01), `a_percent_below_minus_one_clamps_to_zero`,
  `cur_attack_applies_the_mp_percent`, `cur_defense_has_no_mp_multiplier`,
  `cur_speed_reads_speed_percent_in_whole_percent`, `hp_ratio_is_zero_when_max_hp_is_zero`,
  `hp_ratio_never_exceeds_one`, `hp_below_one_hundredth_normalises_to_zero`.
- `props/recalc.rs`: `refresh_sums_sources_in_source_order`,
  `refresh_puts_only_the_ability_source_in_the_ability_layer`,
  `refresh_keeps_the_hp_ratio_when_max_hp_rises`, `refresh_leaves_a_dead_creature_at_zero_hp`,
  `refresh_clamps_energy_to_the_new_maximum`, `a_cur_prop_in_a_source_is_ignored`,
  `an_unchanged_source_write_runs_no_recalc` (with 020's equal-value `set`).
- `props/notify.rs`: `diff_contains_only_changed_props`, `diff_reports_a_removed_prop`,
  `an_empty_diff_sends_nothing`, `an_avatar_off_the_field_gets_only_the_avatar_notify`,
  `fight_prop_pairs_are_in_ascending_prop_order`.
- `hp.rs`: `damage_never_takes_hp_below_zero`, `heal_never_exceeds_max_hp`,
  `gm_invincible_blocks_avatar_damage_for_every_reason`, `gm_invincible_does_not_cover_monsters`,
  `limbo_keeps_hp_at_the_threshold_ratio`, `limbo_never_lets_hp_drop_below_one`,
  `kill_self_summon_and_script_damage_ignore_limbo`,
  `abyss_damage_ignores_limbo_on_a_monster_while_configured`,
  `change_hp_ignores_invincible_and_lock_hp_piles`, `an_item_heal_ignores_lock_heal`,
  `debt_props_are_never_taken_from_a_source`,
  `lethal_damage_sets_dead_and_returns_killed`, `a_dead_creature_takes_no_hp_change`.
- `guard.rs`: `a_pile_stays_set_until_every_push_is_popped`, `popping_an_empty_pile_stays_zero`,
  `blocks_damage_reads_invincible_or_lock_hp`.
- `life.rs`: `setting_the_same_life_state_fails_and_sends_nothing`,
  `revive_sets_hp_before_the_state_and_notifies_revive`, `a_revive_takes_at_least_one_hp`,
  `a_kept_revive_leaves_the_dead_hp_and_sends_no_hp_notify`, `revive_of_a_living_creature_fails`.
- `energy.rs`: `a_same_element_particle_gives_three_on_field_at_full_efficiency`,
  `an_off_field_avatar_in_a_full_team_gets_point_six`, `an_other_element_orb_gives_three`,
  `charge_efficiency_multiplies_ball_energy`, `energy_never_exceeds_max`,
  `an_all_energy_item_uses_charge_efficiency_and_the_field_ratio`,
  `an_item_amount_is_multiplied_by_the_used_count`, `a_full_energy_avatar_gets_a_zero_change`,
  `a_dead_avatar_gets_no_item_energy`,
  `energy_element_follows_the_max_energy_prop`, `energy_ratios_parse_from_the_7_2_constant`.
- `stamina.rs`: `stamina_does_not_recover_before_the_wait`, `stamina_never_exceeds_the_limit`,
  `stamina_never_goes_below_zero`, `a_lower_limit_clamps_cur_persist`,
  `stamina_costs_parse_from_the_7_2_constants`,
  `dashing_in_a_monsters_alert_costs_the_alert_rate`, `a_dash_start_costs_the_slot_of_the_alert`.
- `props/init.rs`: `a_monster_at_level_90_gets_curve_scaled_base_props`,
  `an_unknown_monster_fails_init`, `a_saved_hp_above_the_new_max_is_clamped`,
  `an_avatar_saved_dead_stays_dead_with_its_saved_hp`,
  `adjusted_level_follows_the_official_formula` (values computed by hand from the 7.2 world level
  rows in the task),
  `a_non_positive_adjusted_level_falls_back_to_the_base_level`,
  `a_two_player_monster_gets_the_first_mp_percent_column`,
  `refresh_mp_props_rescales_and_keeps_the_hp_ratio`,
  `refresh_mp_props_ignores_a_monster_without_an_mp_row`,
  `a_gadget_without_a_combat_block_gets_no_props`, `a_prop_row_scales_each_base_by_its_curve`,
  `a_config_property_gives_flat_props`, `a_creator_property_gadget_gets_no_props`,
  `a_prop_row_without_a_curve_at_the_level_fails_as_official_assign_prop`,
  `a_gadget_with_hp_starts_alive_at_full_hp_under_its_config_piles`.
- `persist.rs`: `avatar_combat_state_round_trips_hp_energy_and_life`,
  `avatars_are_saved_in_ascending_guid_order`, `stamina_round_trips_both_values`.

In-game checks live in `docs/CATALOGUE.md` (7, Combat and abilities) under the feature each
proves:

- `props/recalc.rs`: CMB-1, CMB-2, CMB-3.
- `hp.rs`: CMB-12, CMB-13.
- `guard.rs`: CMB-17, with the console's check under ACC-227.
- `life.rs`: CMB-34, CMB-38.
- `energy.rs`: CMB-48, CMB-49.
- `stamina.rs`: CMB-137, CMB-56.
- `persist.rs`: CMB-11.

## References

- hk4e-sources: `gameserver/src/creature/fight_prop_comp.cpp` (`refreshCalProp`, `calcMaxHp`,
  `calcCurAttack`, `calcCurDefense`, `calcCurSpeed`, `calcChargeEfficiency`, `calcCurHpRatio`,
  `setCurHp`, `changeCurHp`, `notifyDiffProp`, `notifyPropInternal`,
  `notifyFightPropChangeReason`), `gameserver/src/creature/fight_prop_comp.h` (`FightPropValue`
  base and ability values, `PileBoolValue` guards, `FightPropNtfParam`),
  `gameserver/src/creature/creature.cpp` (`Creature::changeCurHp`, `isSubHpLimbo`, the guard check
  at the top of `onBeingHit`, `changeLifeState`, `setCurHpFull`, `onDie`),
  `gameserver/src/config/config.cpp` (`is_abyss_kill_limbo_monster`),
  `gameserver/src/player/item/player_item_comp.cpp` (`internalUseItem`, the two energy item ops),
  `gameserver/src/player/gm/player_gm_comp.cpp` (`getIsGlobalAvatarInvincible`),
  `gameserver/src/player/avatar/avatar.cpp` (`Avatar::onChangeHp`,
  `getAvatarMaxEnergy`, `setLifeAlive`, the fall damage guard in `setMotionState`),
  `gameserver/src/ability/ability_comp.cpp` (`reviveStaminaHandler`, `deductStaminaHandler`,
  `addAbilityState` piles, the `healHPHandler` and `attackByEnergyHandler` guard checks),
  `gameserver/src/player/basic/player_basic_comp.cpp`
  (persisted stamina), `gameserver/src/monster/monster.cpp` (`Monster::refreshMpProp`),
  `gameserver/src/group/group.cpp` (`Group::refreshMonsterMpProp`).
- Grasscutter: `src/main/java/emu/grasscutter/game/props/FightProperty.java` (prop ids, compound
  props), `src/main/java/emu/grasscutter/game/entity/GameEntity.java`,
  `src/main/java/emu/grasscutter/game/entity/EntityAvatar.java` (revive notify with
  `LIFE_REVIVE`), `src/main/java/emu/grasscutter/game/managers/energy/EnergyManager.java`,
  `src/main/java/emu/grasscutter/game/managers/stamina/StaminaManager.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/props/FightProperty.java` (7.2 prop set).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_property.proto` (`EntityFightPropUpdateNotify`,
  `AvatarFightPropNotify`, `AvatarFightPropUpdateNotify`, `EntityFightPropChangeReasonNotify`,
  `LifeStateChangeNotify`, `AvatarLifeStateChangeNotify`, `ChangeHpReason`, `PropChangeReason`).
- animegamedata2: `ExcelBinOutput/ConstValueExcelConfigData.json`,
  `ExcelBinOutput/GadgetCurveExcelConfigData.json`, `ExcelBinOutput/MonsterExcelConfigData.json`.

## Tasks

- [x] Create `crates/open-shen-world-combat` (Cargo.toml, `src/lib.rs` with an empty `PLUGIN`),
  add it to the workspace and to `crates/INDEX.md`.
- [x] `props/formula.rs`: golden tests red, then the formulas.
- [x] `props/mod.rs` and `props/recalc.rs`: `refresh` tests, then storage and `refresh`, then the
  react system with its ordering.
- [x] `props/notify.rs`: diff tests, then `diff`, `send_diff`, `fight_prop_pairs`.
- [x] `guard.rs` and `hp.rs`: tests, then `change_hp`, `heal`, `set_hp_ratio`.
- [x] `life.rs`: tests, then the state machine.
- [x] 017 additions: `ConstValueRow`, `GadgetCurveRow`, monster flat props; accessor tests.
- [x] `energy.rs`: formula tests, then `add_energy`, `clear_energy`.
- [x] `stamina.rs`: tests, then `StaminaRecovery`, `change_stamina`, `drain_stamina`, the limit
  clamp; the `world-combat/stamina` part in `persist.rs`.
- [x] `props/init.rs`: tests, then the init functions (the gadget init lives in `props/gadget.rs`).
- [x] M6: `refresh_mp_props` tests, then the function; tell 049 it is ready.
- [x] `persist.rs` and `proto/save.proto`: round-trip tests, then the entry; register it.
- [x] Write `crates/open-shen-world-combat/INDEX.md` with the in-game items; run the full gate.

## Open questions

None. The creator-buff question (L27-2) is answered as q336 assumed: copy the creator's ability
layer too, under `recompute_damage` only (11-29 entry).

## Progress

- [11-18-2026] (14:19:57) Pulled forward by 032 on `feat/game-avatar-entity-props`: the game
  seam's `avatar.rs` registers an `InfoHooks::entity` hook that fills the field avatar's
  `SceneEntityInfo.prop_list` (`PROP_LEVEL` only) and `fight_prop_list` from 056's
  `fight_prop_map(PropSources)`, so the M1 avatar appears with HP, max HP and level. It is a
  read-only snapshot with `CUR_HP` at `MAX_HP`; this plan later owns live fight props. This
  plan's `InfoHooks::entity` hook takes over `fight_prop_list` (`fight_prop_pairs`), and the same
  change deletes the `fight_prop_list` half of the seam's `avatar_entity_props`, which keeps only
  the `PROP_LEVEL` pair. The seam's hooks run after world-combat's, so leaving both writers would
  overwrite the live `CUR_HP` with the full-HP snapshot.
- [11-18-2026] (20:59:36) Pulled forward by 054 on `fix/player-core-cur-stamina`: player-core's
  `Spawned` hook inserts the shared `Stamina` at the stamina limit when the player has none, which
  is this plan's rule for a missing `world-combat/stamina` part. This crate's `load` runs before
  `Spawned`, so a saved part still wins; the drain, recovery and limit clamp remain here. When
  `stamina.rs` and the `world-combat/stamina` part land, the missing-part fill moves here and
  `fill_missing_stamina` in player-core's `basic/mod.rs` is deleted.
- [11-18-2026] (22:22:37) Pulled forward by 048 on `fix/world-gadget-die-life-state`: world-gadget's
  `leave_dead` sends `LifeStateChangeNotify { entity_id, life_state: LIFE_DEAD }` to the viewers,
  with no die type, source or sequence (official `changeLifeState` with no `ChangeHpContext`),
  right before a gathered point or opened chest leaves with `VISION_DIE`. It stores no `Life`,
  since the gadget is gone in the same call. When `life.rs` lands, `leave_dead` may call
  `set_life_state(Dead)` in place of its own notify only if that still notifies an entity with
  no `Life` (official `changeLifeState` notifies `LIFE_NONE` to `LIFE_DEAD`); otherwise it keeps
  its own. `an_opened_chest_dies_for_its_viewers_before_it_disappears` and
  `a_gathered_point_dies_for_its_viewers_before_it_disappears` must stay green. When this
  crate's `InfoHooks::entity` fills `life_state`, an entity with no `Life` (an HP-less gadget)
  gets 0 (`LIFE_NONE`), since official `Gadget::init` sets `LIFE_ALIVE` only when cur HP >= 0.01.
- [11-19-2026] (00:54:29) Built on `feat/world-combat-props`: the crate with props, formulas,
  recalc, notify, guards, HP, life, energy, stamina, monster init, `refresh_mp_props`, both save
  parts and the info hook; `world-combat` joins the stock plugins before world-group. The seam's
  `avatar_entity_props` keeps only `PROP_LEVEL`, `StaminaLimitChanged` routes to `set_limit`,
  `[game.combat]` presets `CombatConfig`, and world-gadget's `spawn_monster` calls
  `init_monster_props` at the script level with the world's player count. Not built: gadget props
  (`init_gadget_props`, `GadgetCurveRow` and the `BinOutput/Gadget` combat block),
  `send_full_avatar_props` in the login burst (props exist only after the first react pass),
  world-level adjustment at monster spawn (049), and the move of `fill_missing_stamina` out of
  player-core: `set_limit` runs when the routed event settles, after the login burst has read
  `Stamina`, so player-core keeps the fill. Deviations: tables are keyed by `FightProp::code()`, a
  `derived_base` table holds the appear info's base-layer derived values, and a recalc whose
  previous max HP was 0 restores the saved state and sends nothing, since `PropSources` can land
  after `FightProps`.
- [11-19-2026] (01:23:06) Review fixes on `feat/world-combat-props`: `change_hp` refuses a
  non-finite delta (`Blocked::NotFinite`); `set_hp_ratio` skips a non-finite ratio and a dead
  creature and never leaves less than 1 HP; `max_hp` is floored at 0 (NaN included); recalc step 5
  keeps at least 1 HP as official; the stamina timer skips a dead current avatar, as official
  `procStaminaInTimer`; a saved `Alive` state at 0 HP restores at full HP and an avatar never
  summed is not saved; an avatar's first recalc sends `AvatarFightPropNotify`; the info hook
  sends `LIFE_NONE` for every entity without `Life` except avatars and monsters, so gadgets with
  HP show `LIFE_NONE` until gadget props land; world-gadget adds the `world-combat` plugin. Not
  built: a monster config's `combat.property.isLockHP` and `isInvincible` at spawn, since no
  loader reads the monster config combat block yet; until then 043's hit intake damages them.
- [11-19-2026] (01:40:07) Second review fixes on `feat/world-combat-props`: a login burst hook
  at the game's new `RANK_COMBAT` (550) sends `AvatarFightPropNotify` for every summed avatar, so
  a reconnect to a held player shows live HP on the party and attributes pages after
  player-core's full-HP `AvatarDataNotify`. `AvatarInfo.life_state` stays player-core's `Alive`
  on that path (056/031 follow-up); NPCs now appear as `LIFE_NONE`, with an in-game check.
- [11-19-2026] (02:12:00) Follow-ups on `fix/world-combat-login-props`. Login props were already
  in place: an avatar's first recalc after the burst sends `AvatarFightPropNotify`, and an
  obtained avatar is a new `Avatar` entity whose first recalc does the same; the game test
  `a_saved_player_logging_in_gets_its_saved_avatar_hp_after_the_burst` now pins the saved HP
  after a relog. `AvatarInfo.fight_prop_map` and `life_state` come from this crate through 056's
  `WorldAvatarView`, filled by the game seam: `client_map` once summed (official
  `Avatar::toClient` reads `getFightPropValueMap`, as `notifyAllProp` does) and `Life`, so a held
  player's `AvatarDataNotify` shows live HP. Life state checked against official 3.4: `Creature`
  starts at `LIFE_NONE`, `Npc` never sets one, `Monster::initWithParam` sets `LIFE_ALIVE` before
  its props and `Gadget::init` only with HP; the info hook already matches (NPCs and every
  non-creature 0, avatars and monsters without `Life` alive), so no change. world-gadget already
  adds this plugin and its harness gets it through `PLUGIN`. `fill_missing_stamina` stays in
  player-core (agent pick, kept: official keeps current stamina in `PlayerBasicComp`). Monster
  spawn level: 049's `monster/level.rs` calls `adjust_monster_level`. Not built: `PROP_LEVEL` in
  a monster's `prop_list` (official `Creature::toClient` sends it for every creature but a client
  gadget), so the name plate level is unchecked.
- [11-19-2026] (02:29:11) Review fixes on `fix/world-combat-login-props`: `saved_view` in `init.rs` gives the
  props and life state the first recalc will restore (`restore_saved`'s rules, shared through
  `apply_saved`), so the game seam fills a fresh login's `AvatarDataNotify` with the saved HP,
  energy and life state instead of player-core's full-HP snapshot; tests
  `the_saved_view_shows_what_the_first_recalc_restores`,
  `an_avatar_without_a_saved_state_has_no_saved_view` and the seam's
  `an_avatar_not_yet_summed_carries_its_saved_hp_and_life_state`, seen failing first.
- [11-19-2026] (04:21:35) Design for particle pickup energy (branch
  `feat/world-combat-energy-particles`), official 3.4 `internalUseItem`: `item_energy(&ItemUse,
  count) -> Option<EnergyGain>` (`ADD_ELEM_ENERGY` params element, same, other; `ADD_ALL_ENERGY`
  param 0; times `count`; an empty param reads as 0 as official `strVecToNum`; None for any
  other op or a param that is missing or does not parse) and
  `use_energy_item(world, player, &MaterialRow, count) -> bool`, which runs `add_energy` from the
  player's current avatar with `PROP_CHANGE_REASON_ENERGY_BALL` and the item id as param. The
  seam's trifle pickup calls it for every picked `useOnGain` line. Tests:
  `an_elem_energy_item_reads_element_same_and_other_times_count`,
  `an_all_energy_item_reads_param_zero`, `a_picked_particle_fills_the_pickers_team`.
- [11-19-2026] (05:04:00) Review fixes on `feat/world-combat-energy-particles`: `item_energy`
  reads an empty param as 0, so the 7.2 energy food rows parse (no `UseItemReq` path uses them yet),
  `GenerateElemBall` defaults `base_energy` to 10, and HP drops are always born `MONSTER_HIT`,
  the killing hit included.
- [11-19-2026] (04:25:05) M3 exit blockers on `feat/world-ability-m3-blockers`, design step:
  `init_monster_props` sets slot 0 of `invincible` and `lock_hp` from the monster config's
  `combat.property` `isInvincible` and `isLockHP`, as official `Monster::init`; the slots are
  044's 04:25:05 `PileSlot`. The `InfoHooks::entity` hook adds `PROP_LEVEL` (4001) from
  `CreatureLevel` to `prop_list`, as official `Creature::toClient`. Tests
  `a_monster_config_lock_and_invincible_set_the_base_slots` and
  `an_entity_with_a_creature_level_shows_it_as_prop_level`; the name plate is an in-game check.
- [11-19-2026] (04:50:56) The monster config guards and `PROP_LEVEL` are built as designed above.
- [11-19-2026] (04:44:35) Gadget props on `feat/world-combat-gadget-hp-drop-tags`: `props/gadget.rs`
  `gadget_combat` and `init_gadget_props` as designed above; 017 reads `GadgetPropExcelConfigData`,
  `GadgetCurveExcelConfigData` and the `BinOutput/Gadget` property blocks (12,396 configs) into
  `GadgetTables`. 048 calls the init from `spawn_gadget`, so gadgets with HP take damage and die
  through `kill`, and 047's `GuardHp` reads their HP. Tests seen failing on `todo!()` stubs first.
- [11-19-2026] (05:15:00) Review fixes on `feat/world-combat-gadget-hp-drop-tags`: 048 now passes a
  group gadget's world level adjusted level to `init_gadget_props` (Gadget above), so guarded
  gadgets get their official curve HP; the 017 additions and init tasks are ticked.
- [11-19-2026] (09:56:00) `DieInfo.move_reliable_seq` on `feat/game-godmode`: `change_hp`
  builds the death's `DieInfo` itself (the `From<&HpChange>` impl is gone) with the dying
  creature's `Motion.last_reliable_seq` plus 50, wrapping, or 50 with no `Motion`, as official
  `Creature::changeLifeState` reads `last_move_reliable_seq_ + 50`. Every death goes through
  `change_hp`, `kill` included, so no `HpChange` field and no `fall.rs` change was needed. One
  difference: official runs `Avatar::setMotionState` (fall damage) before storing the landing's
  seq, so a fall death there carries the previous move's seq; here world-scene's `ENTITY_MOVE`
  handler stores the landing first, so it carries the landing's own. Tests
  `a_death_carries_the_dead_creatures_last_move_seq_plus_fifty` and
  `a_creature_that_never_moved_dies_with_seq_fifty`, seen failing on a `todo!()` stub first. The
  034 `godmode` executor now inserts and removes `GmInvincible`, so `guard.rs`'s godmode in-game
  check can run.
- [11-19-2026] (10:30:00) Review fix on `feat/game-godmode`: step 4's revive note no longer calls
  a 0 seq official for every revive; official's ability revive carries its context and the seq.
- [11-19-2026] (11:44:10) Design for the stamina alert slot on `fix/world-combat-small-gaps`:
  official picks slot 0 of `CONST_VALUE_DASH_COST_STAMINA` (the 200 ms timer) and
  `CONST_VALUE_DASH_BS_COST_STAMINA` (`DASH_BEFORE_SHAKE`) while
  `PlayerAvatarComp::getMonsterAlertCount` is not 0, else slot 1. A new `StaminaHooks` resource
  holds `in_monster_alert`, which world-gadget fills: a monster in the player's scene has one of
  the player's avatars in its `MonsterAlert`. Unset, a player is never in alert. `motion_cost`
  takes the answer. The 7.2 pairs are equal, so nothing changes in game and no in-game check is
  added. Official's player set is filled by monster id from the notify, so a second avatar alerted
  by the same monster can clear it; here the monsters' sets are read, so it stays. Tests
  `dashing_in_a_monsters_alert_costs_the_alert_rate`, `a_dash_start_costs_the_slot_of_the_alert`,
  and world-gadget's `a_player_is_in_alert_while_a_monster_of_its_scene_is_alert_to_its_avatar`.
- [11-19-2026] (12:05:30) The stamina alert slot is built as designed above, tests seen failing
  first; the Stamina section says which slot is used.
- [11-19-2026] (12:23:24) Review fix design on `fix/world-combat-small-gaps`: the alert slot reads
  official's per-player `alert_monster_set_`, not the monsters' sets. World-gadget keeps
  `AlertMonsters(BTreeSet<Entity>)` on the player: `on_alert_change` inserts the monster for the
  avatar's owner on `is_alert` and removes it otherwise (any avatar's end clears it, as
  official), a `LeftScene` clears it (official `PlayerAvatarComp::onLeaveScene`), and an
  `on_discard` hook on `MonsterAlert` removes the despawning monster from its avatars' owners
  (official `Monster::clearAlertAvatar` at die and leave). `player_in_alert` is the set not
  being empty. Tests `a_player_is_in_alert_while_a_monster_is_alert_to_one_of_its_avatars`,
  `an_alert_end_for_any_avatar_of_the_player_ends_its_alert`,
  `leaving_the_scene_ends_the_players_alert`, `a_despawned_monster_ends_the_players_alert`.
- [11-19-2026] (12:40:00) The alert set fix is built as designed above, tests seen failing on
  `todo!()` stubs first; the Stamina section, module map and Tests list now name `StaminaHooks`
  and the two alert slot tests.
- [11-19-2026] (13:10:00) Review fix: the player's alert set is also cleared on a same-scene
  entry (official `disappearInCurScene`), at world-gadget's `SceneInitFinished`; 049 says how.
- [11-19-2026] (19:56:00) 049 M6 (`feat/world-gadget-mp-rescale`), edited in place in the Co-op
  item: `refresh_mp_props`'s caller, world-gadget's `rescale_monsters`, covers only living group
  monsters in big world scenes (official `PlayerWorld::onPlayerCountChange`), not every monster.
- [11-20-2026] (05:40:20) `fix/world-combat-forward-raw-invokes`: the elemental particle path (a hit echoed with its
  hit effects, `GenerateElemBall`, energy on pickup) depended on forwarded hits keeping the 7.2
  client's unknown fields, now kept (007's entry). In-game check, not run: the Anemo Traveler's
  skill on a hilichurl drops Anemo particles that each add 3 energy, and the burst becomes usable.
- [11-20-2026] (12:20:30) From 043's stamina drown: an avatar saved dead keeps its saved HP,
  clamped to max, as official `Avatar::fromBin`, so a drowned team that relogs gets the no-hurt
  revive; the test is now `an_avatar_saved_dead_stays_dead_with_its_saved_hp`. Not run in-game.
- [11-21-2026] (00:15:00) In-game on 7.2: Kaeya's skill on a hilichurl dropped three Cryo
  particles, each adding 3 energy to his on-field burst ring; the off-field Electro avatar got
  0.69 per particle in the server log. The particle check is split: the on-field part is ticked,
  the off-field comparison stays open with its ratio corrected to about a fifth.
- [11-22-2026] (12:00:00) `fix/game-relive-keeps-hp`: the revive dish left its avatar at 101 HP,
  `revive`'s floor of 1 plus the buff's 100. `ReviveHp::Kept` revives without writing HP, as
  official `setLifeAlive`; the item relive uses it, every other caller keeps the floor.
- [11-22-2026] (13:00:00) `fix/game-relive-keeps-hp` review: `change_hp` no longer returns
  `ZeroDelta` for an alive creature at 0 HP, so damage before the dish's heal kills it, as
  official `changeCurHp`.
- [11-22-2026] (21:28:09) `fix/world-gadget-dvalin-wall` builds the creator props above, from
  official 3.4 `Gadget::assignProp`. Cause: in dungeon 2002 Stormterror's climb collider
  (42901069) and seal (42901087), both `useCreatorProperty`, had no props and no `Life`, so the
  client's `KillSelf` on them left with a bare `VISION_DIE`; the 7.2 client kept both (it went on
  naming them as children for minutes), leaving an invisible wall where he had lain. Official's
  copy makes them alive, so `subCurHpToZero` sends `LifeStateChangeNotify` before the disappear,
  the order the gather and chest fix showed the client needs. World-gadget's ability gadgets pass
  their owner, group spawns pass `GadgetSpawn::owner`, client gadgets pass none. Gate: fmt and
  clippy clean; tests green except `the_real_pack_vision_rows_match_the_seed` and world-dungeon's
  `a_report_during_a_transfer_is_refused_and_kills_nobody`, both failing on the base too.
- [11-23-2026] (18:05:15) on `feat/world-ability-special-energy` (045's special energy design):
  `CUR` gains `CUR_SPECIAL_ENERGY`; `FightProps::special_energy` reads the gauge
  (`MAX_SPECIAL_ENERGY` above 0) and `burst_pool` picks the element's energy, else the gauge, for
  the recalc clamp, `apply_saved` and the saved `cur_energy`; `energy.rs` gains
  `add_special_energy` (a delta clamped into the gauge) and `clear_special_energy`
  (`SKILL_START`), while particles, items and `ReviveElemEnergy` stay on the element's pool.
  Tests added beside the code (`a_special_gauge_*`, `element_energy_never_reaches_a_special_gauge`,
  `refresh_clamps_a_special_gauge_to_its_new_size`,
  `a_saved_energy_refills_a_special_gauge_up_to_its_size`,
  `a_special_gauge_is_saved_as_the_avatar_energy`), not yet compiled.
- [11-24-2026] (10:54:34) On `fix/feature-gcg-duel-prepare`: an eaten ATK dish showed its bonus
  twice on the 7.2 attributes page until the next scene load, since `AvatarFightPropUpdateNotify` carried
  the ability layer the client also applies. Diffs and `AvatarFightPropNotify` now send
  `appear_map` (official `getFightPropValueMap(false)` and `flushModifiedProps`); tests
  `an_ability_bonus_moves_only_max_hp_in_the_reported_maps` and
  `the_full_avatar_notify_leaves_the_ability_layer_out_but_max_hp`, seen failing first. The
  attributes checks on `recalc.rs` were unticked for a re-run.
- [11-24-2026] (15:10:39) On `fix/world-combat-relog-motion`: a sprint cut by a relog kept
  draining through the reconnect hold and the new login, since the avatar kept its dash flag until
  the client's first motion. Per official `entityDisappear` (`stopTimer`, `clearMotionState`) and
  `PlayerAvatarComp::onDisconnect`: an avatar leaving a scene now stands and stops dashing, and a
  disconnect does that to the current avatar and stops its stamina timer until its next scene
  entry (031's disconnect hooks call `stamina::on_disconnect`). Tests seen failing on `todo!()`
  first. The relog check on `stamina.rs` is reworded and unticked; not run in-game.
- [11-24-2026] (22:45:00) Glide states on `fix/world-glide-and-detector`: the 7.2 client glides
  in `FLY_IDLE`, `FLY_SLOW` and `FLY_FAST` and never sends `FLY` (seen in-game). Official 3.4 tests
  only `MOTION_FLY` in `setIsInFly`, `procStaminaInTimer` and `checkMoveSpeed`, so the three 7.2
  states count as `FLY` through one classifier, `open_shen_ecs::motion::is_gliding`, used by
  player-watcher's `MotionTimes`, world-combat's `tick_kind` and world-scene's `speed_step`. Unit
  tests on the classifier and each caller, written failing first; in-game: a 10 s glide raises
  81020/81021 and drains stamina (player-watcher's `stats.rs`, world-combat's `stamina.rs`), not
  run.
- [11-26-2026] (06:20:55) On `feat/feature-craft-unlocks-and-env-animal-codex` (056's ACC-132):
  a level-up's diff reaches the owner as `AvatarFightPropUpdateNotify` before `AvatarUpgradeRsp`,
  as official. Not changed here: official `notifyDiffProp` sends the avatar notify before the
  entity notify, while `send_diff` (and its tests in `notify.rs`, `hp.rs`, `debt.rs`) sends the
  entity notify first, as this plan's text says; left for this plan's owner.
- [11-26-2026] (06:58:00) On `feat/feature-craft-formula-unlock-method`: `send_diff` sends
  `AvatarFightPropUpdateNotify` to the owner before `EntityFightPropUpdateNotify` to the viewers,
  as official `notifyDiffProp` (`notifySelf`, then `notifyViewingPlayers` when on a scene). The
  order tests in `notify.rs`, `hp.rs` and `debt.rs` were flipped first and seen failing. Revive's
  own HP notify (`revive.rs`) is not `send_diff` and is unchanged. In-game check under CMB-120
  reworded, not run.
- [11-28-2026] (09:04:30) Coverage sweep of the 14 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under CMB-1 to CMB-137 and ACC-227, where their state lives (most are ticked there, none
    here, as none was run in this task). The list now names the catalogue features per file.
- [11-29-2026] On `fix/world-combat-gadget-owner-modifiers` (L27-2, CMB-152): Zhongli's normal
  attack gadget (41030001, `useCreatorProperty`) recomputed at 1/1.2802 of the client's number.
  Two causes. The gadget took level 1 because `creator_bases` read only `CreatureLevel`, which
  avatars lack; official `is_use_owner_level` takes `Creature::getLevel`, so the copy (and a
  client gadget's `LevelOption::Creator`) now reads the shared `creature_level`, an avatar's
  through `DamageHooks::avatar_level`. Lv6 against Lv1 on a 505-defense hilichurl is the 1.0242
  part. The other 1.25 is the Pyro resonance's `Actor_AttackRatio`, an ability-layer prop of the
  avatar. Official 3.4 copies the creator unbuffed (`useCreatorBuffedProperty` unset for this
  config, in 3.4 too) and reads the gadget's own props at hit time, so official's own recompute
  leaves the resonance out as well, while the 7.2 client keeps it. Not built, open question
  below. Test seen failing on `todo!()` first: world-combat
  `a_creator_property_gadget_takes_an_avatar_creators_level`.
- [11-29-2026] On `fix/world-combat-gadget-creator-buffs` (L27-2, CMB-152, q336 assumed): under
  `[game.combat] recompute_damage`, a `useCreatorProperty` gadget's copy takes its creator's
  ability layer too, as the new `PropSource::Creator`, which `refresh` puts in the gadget's own
  ability layer (appear info keeps leaving it out, max HP and max energy aside) and which the
  gadget's own modifiers, writing `PropSource::Ability`, never overwrite. Copied at creation,
  not read at hit time: the fail's timeline has the resonance added (05:38:14) a minute before
  the gadget spawned (05:39:26) and hit (05:39:26-27), so a creation copy holds it; creation is
  also when official `assignProp` copies, and a hit-time read would need the creator still on
  the scene and the gadget's attack re-derived from two entities' layers. A buff the creator
  gains or loses while the gadget lives is not followed; nothing has shown the 7.2 client
  following it either. With the switch off nothing changes. Test seen failing on `todo!()`
  first: world-combat `a_recomputed_creator_property_gadget_hit_counts_its_creators_resonance`
  (Lv6 Zhongli under `Actor_AttackRatio` 0.25, one 10.75% hit of `Zhongli_Attack05` on a Lv1
  hilichurl recomputes to the client's 3.155224).
- [12-01-2026] On `fix/world-ability-entity-multiplayer-scaling` (CMB-6, WLD-303): co-op scaling
  read `MonsterMultiPlayerExcelConfigData` (ids 1-5), so every monster naming an `mpPropID` of
  101-109 found no row and never scaled. Official 3.4 resolves `mpPropID` only against
  `EntityMultiPlayerExcelConfigData` (`Monster::getPropMpPercent`, `refreshMpProp`, and
  `checkMonsterExcelConfig`, which refuses a monster naming an id the table lacks). Design: 017's
  `MonsterTables::multi_players` becomes `Table<EntityMultiPlayerRow>` read from that table in its
  7.2 shape (`id`, `propPerVec` of `propType` and `propValueVec`; unknown columns accepted as
  every client excel row does); `init_monster_props` and `refresh_mp_props` are unchanged.
  Official 3.4 gives row 1 the ATK percents 0.1, 0.25 and 0.4 (as rows 2-5); the 7.2 client
  table has 0 there and the pack carries the 3.4 values, so a row 1 monster keeps its co-op
  attack bonus (closed in `079#co-op-scaling-row-1-attack`); world-combat's row 1
  fixture keeps the 3.4 values, so `a_two_player_monster_gets_the_first_mp_percent_column` still
  pins the 1.1 attack factor. Gadget rows carry an `mpPropID` too, but the official game server
  never reads it, so gadgets stay unscaled. Tests:
  resources `the_real_pack_finds_every_monsters_mp_prop_among_the_entity_multi_player_rows`
  and `describe_affix_and_multi_player_rows_read_their_renamed_keys` (7.2 row shape), seen
  failing before the loader change; world-combat
  `a_monster_naming_a_10x_mp_row_scales_by_the_player_count` (hand-built rows, so it passed
  before the loader change too; it pins the 106 percents per player count). In-game: CMB-6 and WLD-303 checks
  unticked for a rerun, plus a CMB-6 check on a 10x monster.
- [12-03-2026] On `feat/world-scene-home-row-four` (CMB-38): an ability revive now sends its seq.
  Official `reviveDeadAvatarHandler` and `procAfterAvatarDie` call `setLifeAlive` with a
  `ChangeHpContext` whose attacker is the caster avatar (`findTopOwnerOrSelf` of the ability's
  caster) or the revive mark's source, so `changeLifeState` fills `source_entity_id` and
  `move_reliable_seq` (the revived creature's last seq plus 50) in both life notifies. Design:
  `revive_by(world, entity, hp, reason, reviver)` beside `revive`, sharing one body; `die_info`
  and `revive_by` read the seq through `context_move_seq`. Tests seen failing on `todo!()` first:
  world-combat `an_ability_revive_names_the_reviver_and_sends_the_last_move_seq_plus_fifty`,
  `the_die_animation_end_revive_names_its_source_in_the_life_notify`; world-ability
  `revive_dead_avatar_names_the_casting_avatar_in_the_life_notify` was written with them but
  first run after the code. In-game: one CMB-38 check, unticked.
