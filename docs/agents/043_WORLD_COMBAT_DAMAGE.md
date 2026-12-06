# Human - World Combat Damage

"Official model"

"Ticket + first-packet fallback, mixed worlds allowed"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"M3 combat scope"

"Note that a more up-to-date Starlight is at `https://github.com/kitkat-multiverse/Starlight`. I
cannot guarentee the same level of quality or design, but it's worth having a more up-to-date
implementation."

---

# Agent - World Combat Damage

## Scope

Builds the intake half of `crates/open-shen-world-combat`: the per-argument handlers it
registers on 039's `CombatInvocationsNotify` routes, `EvtBeingHitInfo` processing with the bounds
the server checks and the one function where validation tightens later, applying damage and the
kill pipeline (death records, kill events that trigger drops), element aura storage and reaction
records, server buffs (avatar, team and creature), satiation, share cooldowns, HP debts
(server-executed, M3), the forwarded `Evt*Notify` family, and the world-side checks the seam's
item use needs.

Left to other plans: fight props, HP writes, life state, energy and stamina (042, same crate);
ability invokes, modifiers and the server-executed actions that heal, kill or add buffs (044,
045); the combat invoke handler, forwarding, movement and authority (039); drops, monster death
handling and despawn (048, 049); `UseItemReq` itself and item effects (032 and 055); avatar switch
after death and team revive at a statue (041, 057 and the seam).

## Depends on

- 042_WORLD_COMBAT_PROPS: `FightProps`, `Life`, `HpChange`, `HpReason`, `HpOutcome`, `change_hp`,
  `set_life_state`, `DieInfo`, `CombatSet`, `HpGuards`, `CombatError`, `FieldPosition`, the
  `world-combat/avatar-combat-state` tag (this plan fills fields 2 and 5 to 7).
- 045_WORLD_ABILITY_ACTIONS (caller): `AddHPDebts`, `ReduceHPDebts`, `HealHP`,
  `SwitchHealToHPDebtsMixin` and `LimitHpDebtsByTagMixin` call `debt.rs`.
- 020_ECS_CORE: prelude, `Registrar::on_notify`, `HandlerCtx`, `Outbox`, `Recipient`, `emit`,
  `Timers`, `TimerSpec`, `Clock`, `PausableClock`, `WallClock`, `GameData`, `PlayerIndex`,
  `GuidIndex`, `ActiveTeam`, `Avatar`.
- 039_WORLD_SCENE_CORE: `CombatInvokeRoutes`, `InvokeHandler`, `InvokeCtx`, `InvokeVerdict`
  (the `CombatInvocationsNotify` handler and its forwarding are 039's), `InScene { scene, id }`,
  `entity_by_id`, `players_in_scene`, `PlayerOwned`, `Authority`, `peer_of`, `Transform`, and
  `invoke::recipients(&World, sender: Uid, about: Option<Entity>, ForwardType, peers: &[PeerId])
  -> Vec<Uid>` (the handler's rules, used by the standalone `Evt*Notify` forwards below).
- 040_WORLD_SCENE_AOI: `viewers_of(&World, Entity) -> Vec<Uid>`.
- 041_WORLD_SCENE_ENTER: `ScenePresence { scene, .. }`, `Entering` (present while a player
  transfers), `OnField`, `CurrentAvatar`, `TeamEntity`, `TeamDeath` (returned by `team_death`).
- 007_PROTOBUF_COMPILER: the typed `combat_invoke_entry::CombatData` (`EvtBeingHit(
  EvtBeingHitInfo)`, `Raw { argument, origin, bytes }`, `origin` naming the version the bytes are
  encoded in), decoded with the packet; a malformed inner payload fails the whole packet's
  decode. The gate transcodes embedded payloads to base encoding
  inbound and to the receiver's version outbound; a `Raw` entry reaches only receivers on the
  sender's client version and is left out for every other version (007).
- 026_GATE_SESSION: splits `UnionCmdNotify` at the gate; its inner messages arrive at the game as
  separate packets in order.
- 017_RESOURCES_TABLES: this plan adds `BuffRow`, `ShareCdRow`, `MaterialRow.satiation_params`.
- 003_TYPES: `Guid`, `Uid`, `PeerId`, `EntityId`, `ElementType`, `LifeState`, `PlayerDieType`,
  `UnixMillis`, `Retcode`.

## Design

### Module layout

```
crates/open-shen-world-combat/src/
  ids.rs              InstancedAbilityId, InstancedModifierId (shared with 044)
  invoke.rs           SkillAnchor, AttackTarget: the two routes official stores from
  evt.rs              EvtBeingHitNotify, EvtBeingHitsCombineNotify: hits taken, then forwarded
  forward.rs          the combat notifies official only forwards (trait Forwarded)
  chair.rs            SitOnChair: the co-op chair lock, sit-down and stand-up
  hit.rs              CombatLimits, HitVerdict, validate_hit, take_hit, PendingHits,
                      apply_pending_hits, CreatureDamaged, AvatarBeaten
  recompute.rs        server_damage: the official onBeingHit formula, behind recompute_damage
  kill.rs             kill, on_killed, DieRecords, DieInvincible, start_die_invincible,
                      LastDeath, team_death, CreatureDied, AvatarDied
  fall.rs             FallHurt, FallingDamageRatio, 042's fall damage on every LAND_SPEED entry
  element.rs          ElementAura, AuraEntry, ReactionType, ReactionReport, record_reaction,
                      ElementReactionTriggered
  buff.rs             BuffId, ServerBuffUid, ServerBuffs, TeamBuffs, add_avatar_buff, add_team_buff
  creature_buff.rs    CreatureBuff, CreatureBuffs, add_creature_buff, del_creature_buff
  satiation.rs        Satiation, SatiationParams, add_satiation, satiation_full, reset_satiation
  share_cd.rs         ShareCdId, ShareCharge, ShareCooldowns, check_share_cd, update_share_cd
  debt.rs             HpDebtLimit, HpDebtChange, split_heal, change_hp_debts, set_hp_debt_limit,
                      clear_hp_debt_limit, heal_paying_debts
  healed.rs           being_healed_entry, notify_being_healed: official notifyClientBeingHealed
  statistic.rs        DungeonFightStatistic: a scene's hit, kill and skill sums (050's design)
```

### Combat invoke routes (`invoke.rs`)

039 owns `CombatInvocationsNotify`: it decodes nothing itself, runs the handlers registered per
`CombatTypeArgument` in registration order, then forwards each surviving entry about the entity
the last handler named, grouped per receiver, pushed once after the whole packet. World-combat
registers in its `init_world`:

| # | CombatTypeArgument | Handler here | Verdict |
|---|---|---|---|
| 0 | `None` | none: 039 drops an unrouted `Never` argument | `Drop` |
| 1 | `EvtBeingHit` | `hit::on_being_hit` (below) | `Forward { about: defender }`, or `Drop` |
| 4 | `SetAttackTarget` | `invoke::on_set_attack_target`: `AttackTarget(EntityId)` on a monster (world-gadget does not send it yet) | `Forward { about: None }` |
| 16 | `BeingHealedNtf` | none: official's `default` (wrong type), which 039 already is; the server sends its own (`healed.rs`) | `Drop` |
| 17 | `SkillAnchorPositionNtf` | `invoke::on_skill_anchor`: a finite `SkillAnchor(Vec3)` on the entity | `Drop` (stored, never forwarded) |

Rows 4 and 17 follow official 3.4 `onCombatInvocationsNotify`. Row 4 caches `attack_target_id` on
the named entity when it is a monster (`Monster::cacheAttackTargetInfo`) whoever sent it, through
`cache_attack_target`, which the standalone `EvtSetAttackTargetNotify` also calls, and
leaves the forward to 039, which resolves the entity from the payload and checks authority as
official's `checkAuthority = true`. Official `Monster::toClient` sends the cached target as
`SceneMonsterInfo.attack_target_id`; world-gadget does not fill it yet. Row 17 stores the position
on any entity the sender's scene finds (`Entity::setSkillAnchorPosition`) and forwards nothing;
a non-finite position is not stored, since every viewer gets it back (as `forward.rs` drops them); the `InfoHooks::entity` hook
returns it as `EntityAuthorityInfo.client_extra_info.skill_anchor_position`, as official
`Entity::toClient`, so appear infos and authority changes carry it. Rows 0 and 16 get no handler:
039 already drops an unrouted argument official never forwards.

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SkillAnchor(pub Vec3);
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackTarget(pub EntityId);
pub(crate) fn on_set_attack_target(world: &mut World, ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry) -> InvokeVerdict;
pub(crate) fn cache_attack_target(world: &mut World, scene: Entity,
    info: &EvtSetAttackTargetInfo);
pub(crate) fn on_skill_anchor(world: &mut World, ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry) -> InvokeVerdict;
```

The other arguments are 039's (7 `EntityMove`, 10 `ForceSetPosInfo`, 14 `SyncTransform`) or
unrouted and forwarded about `None` by 039: 2, 3, 5, 6, 8, 9, 11, 12, 13, 15, 18 (animator
state, face to dir, rush move, animator params, sync position, steer motion, compensate pos,
monster blink, fixed rush, light core, grappling hook). Row 6 has an `is_server_cache` flag the
official server keeps for late joiners; no plan stores it yet, so it is forward-only (agent).
Stamina and fall damage add `EntityMove` handlers after 039's (042).

Ordering: 039 pushes the forwarded batch at the end of its handler. Hit damage must reach peers
after the hit itself (the official handler calls `doHurt` after `flushAll`), so `on_being_hit`
only queues the accepted hit in `PendingHits`; the react system `apply_pending_hits` (first in
`Phase::World`, `CombatSet::Recalc` runs after it) applies them in the same settle. Everything
042 sends for the damage therefore follows the forwarded `CombatInvocationsNotify` in the
outbox, and `set_life_state` needs no explicit flush.

039 forwards as the official 3.4 server does: `getForwardSendPlayerUidVec` sends `ToHost`,
`ToAllGuest` and `ToAllExistExceptCur` to nobody, and a generic entry from a player who is not the
creature's authority forwards to nobody (`checkAuthority = true`); hits pass `false`, so a hit is
forwarded whoever reports it.

### Forwarded `Evt*Notify` (`forward.rs`, `evt.rs`)

`forward.rs` holds the standalone notifies official `FightHandler` only forwards. Each needs the
sender in a scene, answers 201 and forwards nothing when a vector it checks is not finite
(`Vector3::isValid`), then is re-sent to `invoke::recipients(sender, about, forward_type,
peers)` (official `forwardSendPacket` with `should_be_authority` false) about the entity it names:
`AnimatorForceSetAirMoveNotify`, `EvtAnimatorParameterNotify`, `EvtAnimatorStateChangedNotify`
(pos), `EvtAvatarEnterFocusNotify` and `EvtAvatarUpdateFocusNotify` (focus forward),
`EvtAvatarExitFocusNotify` (finish forward), `EvtBulletDeactiveNotify` (disappear pos),
`EvtBulletHitNotify` (hit point and normal; `forward_peer` is the peer set),
`EvtBulletMoveNotify`, `EvtEntityRenderersChangedNotify`, `EvtEntityStartDieEndNotify`,
`EvtFaceToDirNotify` (face dir), `EvtFaceToEntityNotify`, `EvtRushMoveNotify` (velocity, pos,
attack target pos, rush to pos), `EvtSetAttackTargetNotify` (its target cached first, as
official `onEvtSetAttackTargetNotify`), and `EvtDoSkillSuccNotify` (forward
vector; about its caster only when the caster is an avatar). `EntityAiSyncNotify` goes to
every other player in the sender's scene (official `Scene::notifyAllPlayer` excluding the
sender), and `EvtAvatarSitDownNotify` and `EvtAvatarStandUpNotify`, through `chair.rs` (below),
to every player in it, sender included (`notifyAllPlayer` excluding nobody); the sit-down also
feeds 061's `SitDownInPoint` watcher (Chairs, below). `EvtAiSyncSkillCdNotify` is never
forwarded and only feeds the AI skill CD cache, so it is not handled. Not built, for want of a
reader: the `is_server_cache` animator parameter and renderer caches, `EvtDoSkillSuccNotify`'s `SkillEvent` and the AI sync's alert sets.

```rust
trait Forwarded: Command {
    fn forward_type(&self) -> ForwardType;
    fn entity_id(&self) -> u32;
    fn vectors(&self) -> Vec<Option<&Vector>>;
    fn forward_peer(&self) -> u32;
}
fn on_forwarded<M: Forwarded>(world: &mut World, ctx: &HandlerCtx, msg: M);
```

A forwarded copy carries only the fields both base and the receiving version map (007): a
field the sender's version maps but base or the receiver's version does not reaches the peer as
its default. The gaps:

- 7.2: `EvtAnimatorStateChangedInfo.handle_animator_state_immediately`; the 7.2-only
  `ref_pos`, `ref_id`, `sync_type` and unnamed animator fields and the unnamed `int32` and bool
  of `EvtAvatarEnterFocusNotify`; that notify's `fast_focus`, `can_move` and `show_cross_hair`,
  which the 7.2 client never sets.
- 6.5 to 7.0: both `AiSyncInfo` flags (`is_self_killing`, `has_path_to_target`), every
  `EvtAvatarEnterFocusNotify` flag, `EvtRushMoveInfo`'s `rush_attack_target_pos` and
  `rush_to_pos`, and `EvtAnimatorStateChangedInfo`'s `to_state_hash`, `layer`, `force_sync` and
  `handle_animator_state_immediately`. The finite checks on the two rush vectors never see a
  value from these clients.

`evt.rs` keeps `EvtBeingHitNotify` and `EvtBeingHitsCombineNotify`, whose hits go through
`hit::take_hit` before the notify is forwarded. As official `onEvtBeingHitsCombineNotify`,
the combined notify takes only its first 50 hits (`warn!` when longer) and is forwarded whole
`TO_ALL` whatever its `forward_type`. With `max_hit_damage` set or `check_hit_sender` on, the list
is cut to those 50 first, so no unchecked hit reaches the peers. A hit `take_hit` drops for
`NegativeDamage` or `OverLimit` is forwarded inside these notifies with its damage cleared; a
`NonFinite` one is forwarded as sent, as official.

`EvtCreateGadgetNotify`, `EvtDestroyGadgetNotify` and `EvtDestroyServerGadgetNotify` are 048's.

### Chairs (`chair.rs`)

Official 3.4 `FightHandler` and `Avatar::sit_on_chair_id_`. The chair id sits on the avatar as
`SitOnChair`; no component is chair 0. Official's three-second `unlock_chair_timer_ptr_` is kept
as a deadline on the wall clock (official `PlayerUnixTimer`), read when a lock checks the chair.

- `EvtAvatarLockChairReq` (official `onEvtAvatarLockChairReq`) answers `EvtAvatarLockChairRsp`
  with the request's chair id and position and the current avatar's entity id. No current
  avatar or no scene is `FAIL`. Outside co-op (official `Scene::isInMpMode`: the world in
  `WorldMode::Multi`, or a home, as `HomeWorld::isInMpMode` is always true; the matched dungeon
  team's mode is not built) it is `SUCC` and nothing is held. In co-op, a chair the current avatar
  of any player in the scene holds, the asker's own included, is `FAIL`; else the asker's current
  avatar holds it, locked for three seconds.
- `EvtAvatarSitDownNotify` (official `onEvtAvatarSitDownNotify`) seats the current avatar on its
  chair id with no deadline, in co-op or not, then goes to the whole scene. Its watcher
  `triggerSitDown` emits `AvatarSatDown` (`events.rs`), which the game seam feeds to 061's
  `SitDownInPoint` watcher (`src/open-shen-game/src/seam/watcher.rs`).
- `EvtAvatarStandUpNotify` (official `onEvtAvatarStandUpNotify`) clears the chair, then goes to
  the whole scene. Both notifies are dropped without a scene or a current avatar, as official.
- An avatar leaving the scene drops its chair (039's `InfoHooks::avatar_left`, official
  `clearMotionState` from `Scene::entityDisappear`).

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SitOnChair { chair_id: u64, unlock_at: Option<UnixMillis> }
const UNLOCK_CHAIR_AFTER: Duration = Duration::from_secs(3);
fn on_lock_chair(world: &mut World, ctx: &HandlerCtx, req: EvtAvatarLockChairReq)
    -> EvtAvatarLockChairRsp;
fn on_sit_down(world: &mut World, ctx: &HandlerCtx, msg: EvtAvatarSitDownNotify);
fn on_stand_up(world: &mut World, ctx: &HandlerCtx, msg: EvtAvatarStandUpNotify);
pub(crate) fn on_avatar_left(world: &mut World, avatar: Entity);
```

The 7.2 client's lock request carries a varint field 11 (seen as 1) that the 7.2 protocol and
its name translation leave unnamed; official 3.4's request has no such field, so the server
reads only the chair id and position.

### Hit processing (`hit.rs`)

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum HitVerdict { Apply(AcceptedHit), NoDamage(NoDamage), Drop(DropHit) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoDamage { DefenderMissing, InTransfer, UnknownAttacker, NotInvolved, DefenderDead,
    Guarded, DieInvincible }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropHit { NonFinite, NegativeDamage, OverLimit }

pub struct AcceptedHit { pub defender: Entity, pub attacker: Option<Entity>,
    pub attacker_uid: Option<Uid>, pub reason: HpReason, pub damage: f32,
    pub element: ElementType, pub critical: bool }

/// `[game.combat]`; both fields default to the official behaviour (off, no cap).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CombatLimits {
    pub check_hit_sender: bool,          // row 6
    pub max_hit_damage: Option<f32>,     // row 5; unset means no cap
}

/// The one place hit validation tightens; pure over &World.
pub fn validate_hit(world: &World, ctx: &InvokeCtx, attack: &AttackResult,
    limits: &CombatLimits) -> HitVerdict;

/// 039 route for EvtBeingHit: `take_hit` on the entry's payload.
pub(crate) fn on_being_hit(world: &mut World, ctx: &InvokeCtx, entry: &mut CombatInvokeEntry)
    -> InvokeVerdict;
/// Validates one hit, writes what the peers see into it, queues an accepted one; evt.rs too.
pub(crate) fn take_hit(world: &mut World, ctx: &InvokeCtx, info: &mut EvtBeingHitInfo)
    -> InvokeVerdict;

#[derive(Resource, Default)]
pub(crate) struct PendingHits(Vec<AcceptedHit>);
/// React system, before CombatSet::Recalc: applies queued hits in arrival order.
pub(crate) fn apply_pending_hits(world: &mut World);
```

`recompute_damage` is the third `CombatLimits` field, copied from `[game.combat]` (off).

`validate_hit`, in order. Rows marked (official) are the 3.4 behaviour; (switch) rows are
stricter than the official server and run only when their `CombatLimits` field turns them on.

1. (official) Every float in the attack result (`damage`, `damage_shield`, `endure_delta`,
   `element_amplify_rate`, `element_durability_attenuation`, the hit point, hit, resolved and
   retreat directions, the hit angles) is finite and below `f32::MAX`: else `Drop(NonFinite)`.
   The official server answers 201 (`RETCODE_FLOAT_ERROR`) and drops the entry.
2. (official) Defender missing: `NoDamage(DefenderMissing)`; the forwarded info gets
   `critical_rand = u32::MAX`.
3. (official) Defender's owning player is transferring (041's `Entering` present):
   `NoDamage(InTransfer)`.
4. (official) Attacker missing even in `DieRecords`: `NoDamage(UnknownAttacker)`.
5. `damage < 0`: `Drop(NegativeDamage)`, since a hit never raises HP. (switch) With
   `max_hit_damage` set, `damage` above it: `Drop(OverLimit)` with `warn!` naming the sender;
   unset (the default) means no cap.
6. (switch) With `check_hit_sender` on: the sender owns the attacker or the defender (its avatar
   through `ChildOf`, or `PlayerOwned`), or is the `Authority` of either (`peer_of` the sender);
   otherwise `NoDamage(NotInvolved)` with a `debug!`. Off by default: the official server lets any
   client in the scene report any hit.
7. Defender has no `FightProps` or is not `Alive`: `NoDamage(DefenderDead)`.
8. (official) Defender's `HpGuards::blocks_damage()` (invincible or lock HP): `NoDamage(Guarded)`,
   as `Creature::onBeingHit` sets the final damage to 0 (042).
9. Defender is an avatar of a player inside its die-invincible window: `NoDamage(DieInvincible)`.
10. `Apply(AcceptedHit)`: `damage` is `attack_result.damage`, the client's number. (switch,
    `recompute.rs` task) With `recompute_damage` on, `damage` is `recompute::server_damage`
    (below), and the forwarded info carries it.

The official 3.4 server computes the damage itself: `AttackResult::fromClient` finds the ability
and invoke site by `instanced_ability_id`, `instanced_modifier_id` and `local_id`, then
`Creature::onBeingHit` runs the formula and applies its `server_damage`, except for a weapon or
massive entity defender, which keeps the client number. `recompute.rs` ports that path in M3,
behind `recompute_damage`:

```rust
/// None keeps the client number (row 10), with a `debug!` naming the ability and the reason.
pub fn server_damage(
    world: &mut World,
    attack: &AttackResult,
    hit: &AcceptedHit,
) -> Option<Recomputed>; // Recomputed { damage, critical }

/// Filled by world-ability: the hit's attack site, its damage mixins per hook, avatar levels.
pub struct DamageHooks {
    pub attack: Option<fn(&mut World, &AttackResult, Entity) -> Option<AttackConfig>>,
    pub mixins: Option<fn(&mut World, Entity, MixinHook, &mut HitCalc)>,
    pub avatar_level: Option<fn(&World, Entity) -> Option<u32>>,
}
```

It needs 044's site resolution and 045's damage mixins (`ModifyDamageMixin` and the rest of S4),
which are built in M3 behind the same switch. The ported steps, each from `onBeingHit`: attacker and
owner mixin modifications, `calcElementRatio`, `calcDamageExtra`, the defense factor from the
defender's `CUR_DEFENSE` (less the attack's defense ignore ratio and delta), the attacker's level
and the `defense_resist_ratios` constant (A1, B1, C), level suppression
(`LevelSuppressExcelConfigData`), the critical roll from `genCriticHash` against
`server_critical_rand`, element reaction bonuses and `onAfterBeingHit`. A server number more than
0.01 from the client's logs `debug!` with both, as the official server logs the mismatch; the server
number wins.

`on_being_hit` matches `CombatData::EvtBeingHit(info)` on the entry (any other variant: `Drop`)
and calls `take_hit`, which calls `validate_hit`, writes the verdict into that `info` in place
(`NoDamage`: `info.attack_result.damage = 0`; `Drop(NegativeDamage | OverLimit)`: also damage 0,
for the standalone notifies that forward it anyway), and returns `Forward { about: defender }`,
or `Drop` for `Drop(_)`.
A missing defender forwards about `None` (039 then sends to the whole scene; the official server
uses the sender's current avatar's viewers, close enough for an entry every client ignores).
`Apply` also pushes an `AcceptedHit { defender, attacker, attacker_uid, reason, damage, element,
critical }` (`critical` is `attack_result.is_crit`, or the recomputed one when recomputing)
to `PendingHits`. `apply_pending_hits` skips a defender an earlier hit killed, emits
`CreatureDamaged { target, attacker, attacker_uid, amount, element, critical }`, and for an
avatar defender also `AvatarBeaten { uid, scene, avatar, attacker }`, then calls
`change_hp(defender, HpChange { delta: -damage, reason, source: attacker, .. })` per hit in
arrival order. `reason` follows `getAttackerChangeHpReason`: `SubAvatar` for an avatar,
`SubMonster` for a monster, `SubEnvir` for
a `Lightning` gadget, any other gadget its owner's (an avatar's or a monster's), else `SubGear`; a
dead attacker's comes from its die record. A killing hit reaches
`on_killed` through `change_hp` (042), as every other HP loss does.

Grasscutter's `Scene.handleAttack` applies `result.getDamage()` to the defender with no check of
any field; that is the mistake rows 1 to 9 exist to avoid.

### Kills (`kill.rs`)

```rust
/// HP to 0 under 042's `reason`, as official `subCurHpToZero`, regardless of HpGuards; limbo
/// and godmode still apply. Used by KillSelf, SET_KILLED_STATE, Lua and GM.
pub fn kill(world: &mut World, entity: Entity, reason: HpReason, killer: Option<Entity>)
    -> HpOutcome;
/// After `set_life_state(Dead)` in `change_hp`; `change` is the killing one.
pub(crate) fn on_killed(world: &mut World, entity: Entity, change: &HpChange);

#[derive(Resource, Default)]
pub struct DieRecords(VecDeque<DieRecord>);   // newest last, kept 1 s as official
pub struct DieRecord { pub scene: Entity, pub entity_id: EntityId, pub owner: Option<Uid>,
    pub hit_reason: HpReason, pub died_at: UnixMillis, pub modifiers: Vec<DeadModifier> }
/// A modifier the creature carried when it died, keyed as an `AbilityIdentifier` names it.
pub struct DeadModifier { pub server_buff: bool, pub instanced_modifier_id: u32, pub applier: EntityId }

#[derive(Component, Clone, Copy, Debug)]
pub struct DieInvincible { pub until_ms: u64 }   // on the player, in its PausableClock time
/// Official `dieInvincible`; 032's revive calls it at the scene entry after a whole-team death.
pub fn start_die_invincible(world: &mut World, player: Entity);
pub fn is_die_invincible(world: &World, player: Entity) -> bool;
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct LastDeath { pub die_type: PlayerDieType, pub murderer: Option<Entity> }  // on the player, die type saved
/// world-gadget fills the gadget fields from `Gadget`, the seam `monster_is_boss` from `Monster`.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct KillHooks { pub gadget_owner: Option<fn(&World, Entity) -> Option<Entity>>,
    pub gadget_type: Option<fn(&World, Entity) -> Option<u32>>,   // official `EntityType` code
    pub monster_is_boss: Option<fn(&World, Entity) -> bool>,      // `MONSTER_BOSS` or no excel row
    pub dead_modifiers: Option<fn(&World, Entity) -> Vec<DeadModifier>> }  // 045 fills it

/// 041's `TeamDeath` for the player, which 032's revive transaction passes to `revive_destination`.
pub fn team_death(world: &World, player: Entity) -> TeamDeath;
```

An avatar's die type follows official `Avatar::onDie`: `SUB_FALL`, `SUB_DRAWN`, `SUB_ABYSS` and
`SUB_GM` force `FALL`, `DRAWN`, `ABYSS` and `GM` with no murderer, whatever the preset or attacker.
For any other reason `getDieInfoFromAttacker` wins when it names a type: a monster attacker gives
`KILL_BY_MONSTER` and is the murderer, a gadget gives `KILL_BY_MONSTER` with its owner as murderer
or `KILL_BY_GEAR` with none. Otherwise the preset die type stands, and an unset one comes from
`SUB_MONSTER` or `SUB_GEAR`.

`team_death` reads `LastDeath`, written on every avatar death (the official
`PlayerAvatarComp::onAvatarDie` and `allAvatarDie` both set `die_type_`), and computes
`revivable_after_all_dead` as the official `PlayerAvatarComp::isRevivableAfterAllDead`: true when
any avatar of the player's scene team has `cur_hp - max_hp * p / 100 > 0.01`, with `p` from
`CONST_VALUE_NO_HURT_DIE_SUB_HP_PERCENT` (10 in 7.2).

`on_killed`, in order:

1. Push a `DieRecord` (the official `Scene::addDieCreatureRecord`), so late hits and invokes whose
   attacker or caster just died still resolve. It keeps the creature's modifier appliers, which
   official's record does not, for the reaction credit below.
2. Resolve the killer's original player (`Creature::findOriginalPlayer`): `PlayerOwned` gives
   the uid directly (client gadgets, summons); a weapon or avatar walks `ChildOf` to the player.
3. Emit `CreatureDied { entity, scene, killer: Option<Uid>, killer_entity: Option<Entity>,
   reason: HpReason, attack_tag: Option<String> }` (the shape 048 and 049 assumed, plus
   `scene`, `killer_entity` and an attack tag for 061). Only a kill whose `HpChange` passes a
   tag carries one; a hit kill has none until `recompute.rs` resolves the attack config.
   World-gadget subscribes: 049 for monsters (drops, `MonsterDied`, group records), 048 for
   gadgets. This crate rolls no drops.
4. Avatar: emit `AvatarDied { uid, avatar: Guid, die_type, scene, killer: Option<Entity> }` (046
   raises `AVATAR_DIE` from it; 047 counts `DownLess` from it, since the server cannot tell a
   downed avatar from a dead one), then zero its energy with a notify (official `Avatar::onDie`
   runs `setCurEnergy(0, notify)`). `DieInvincible` is not started here: official starts it
   only in `postEnterScene` after an entry with the whole team dead (`is_all_die_enter_scene`),
   through `start_die_invincible` (`CONST_VALUE_DIE_INVINCIBLE_CONFIG`, 5000 ms). The satiation
   reset waits on `satiation.rs`. `AllAvatarsDead` is not built: no official step emits it.
   Instead `AvatarDied::team_wiped` carries official `WorldAvatarDieEvent`'s `isAllAvatarDead`,
   taken right after this death (`all_avatars_dead`: no field avatar alive, any other life state
   counting as dead), so `all_avatar_die` marks only its last death.
   Switching to the next avatar is the client's `AvatarDieAnimationEndReq`, handled by the seam
   with 041 and 057.

### Team drowning (`kill.rs`, `stamina.rs`)

```rust
/// Official `allAvatarDie`: each living field avatar dead with its HP kept, `reason`'s die type.
pub fn all_avatar_die(world: &mut World, player: Entity, reason: HpReason) -> Result<(), Retcode>;
/// Official `Avatar::changeStamina`: at zero stamina, drowns the team if swimming or forced.
pub fn change_avatar_stamina(world: &mut World, player: Entity, avatar: Entity,
    delta: i32, reason: StaminaReason, force_zero_die: bool) -> StaminaValue;
```

Official 3.4 `Avatar::changeStamina` runs the player's `changeCurStamina` (our `change_stamina`),
then calls `allAvatarDie(PLAYER_DIE_DRAWN)` when the avatar's kept motion state (official
`Entity` motion state, our `StaminaMotion.state`) is `SWIM_MOVE`, `SWIM_IDLE`, `SWIM_DASH` or
`SWIM_JUMP`, or its `is_force_zero_die` is set (our `force_zero_die`), and the player's persist
plus temporary stamina is 0. `change_avatar_stamina` is that wrapper, exported for the callers
outside this crate. Its callers here are the ones official routes through `Avatar::changeStamina`:

- the motion change in `on_entity_move` (`Avatar::setMotionState`): every accepted state change
  calls it, a zero cost included, after the new state is kept, so swimming in at zero stamina
  drowns at once;
- the swim dash tick (`procStaminaInTimer`); the fly and dash ticks and recovery call
  `changeCurStamina` directly, so they never drown;
- `SceneAvatarStaminaStepReq` (`onSceneAvatarStaminaStepReq`).

Item use and the ability `reviveStaminaHandler` call `changeCurStamina` directly and stay on
`change_stamina`. The ability `deductStaminaHandler` and the `AbilityCostStaminaMixin` cost
(each with `is_force_zero_die` set to its payload's `is_swim`), the skill start cost
(`Skill::onSkillStart`) and the GM `changeStamina` also go through `Avatar::changeStamina`, the
last two with `false`: world-ability's `change_avatar_stamina` (points on an avatar target)
and the console's persist stamina set (on the current avatar; `change_stamina` without one) call
this one. A zero mixin or skill start cost still runs the check, as official; a deduction of 0 or
below is refused before it, as official `deductStaminaHandler` refuses it.

`all_avatar_die`, as official `allAvatarDie`: no current avatar, or one outside a scene, is
`FAIL` (official -1) and does nothing. `reason` is `SubDrawn` for the drowning here and
`SubAbyss` for the void-out (039's `AvatarOutOfBounds`, answered in `kill.rs`, and 050's
`DungeonPlayerDieReq`); its die type is `forced_die_type(reason)`. Below, `DRAWN` stands for that
die type. Each field avatar of the player is set `Dead` with a `ChangeHpContext` holding only the
die type `DRAWN`: HP left as it is (the no-hurt revive cut reads it), `DRAWN` in `Life` and both
life state notifies, no source, the move seq of `change_hp`'s deaths. Then `Avatar::onDie` runs with it (`on_killed`; `HpReason` has no
`NONE`, so the kill events carry `reason`), which also sets the avatar's motion state back to
`STANDBY`, so a revived team is not drowned by a stale swim state. Last, the player's die type
becomes `DRAWN` with no murderer (`LastDeath`). Agent pick: an avatar already dead is skipped,
where official runs `onDie` on it again and would emit `AvatarDied` twice, and a team with no
living field avatar is left as it is, `LastDeath` included.

`on_monster_out_of_bounds`, for 039's `MonsterOutOfBounds`, as official `Monster::checkPosition`:
a dead monster is left as it is; a `MONSTER_BOSS` or a monster with no excel row
(`KillHooks::monster_is_boss`, which the seam answers true for a monster without world-gadget's
`Monster`; official takes the boss branch when `getMonsterExcelConfig` finds nothing, in the
drown request too) is only logged (official `logAbnormalDie`); any other is `kill`ed under
`SubAbyss`, which passes a monster's limbo while `abyss_kill_limbo_monster` is on and gives die
type `ABYSS`. World-gadget's death pipeline on `CreatureDied` despawns it, as for any other death,
and names its `BornPos` as `MonsterDied::pos`, where the drops land (official
`buildDropParamForPlayer` drops a `PLAYER_DIE_ABYSS` entity's loot at its `born_pos`).

The rest is the existing all-dead flow: the client's `AvatarDieAnimationEndReq`, then
`after_die_animation`'s `AllDead`, then the seam's `all_dead`, which finds the team revivable
when an avatar is above the no-hurt cut, and `reborn_team` sends it to 041's
`revive_destination` for `DRAWN` (the last valid position), where the entry revive cuts 10% HP
and tops stamina up. A team with every avatar at or under the cut is not revivable (official
`procAfterAvatarDie` then `notifyAllAvatarDie`): the client gets `WorldPlayerDieNotify` with
`DRAWN`, its revive request skips the last valid position for the nearest unlocked point, and
the entry revive, with no avatar left alive by the cut, revives all at the hurt percent.

### Element bookkeeping (`element.rs`)

The server needs element state for predicates (`ByHasElement`, 045), shields (`ElementShieldMixin`)
and records (watchers, challenges), not to resolve reactions itself under the official model.

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ElementAura(Vec<AuraEntry>);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuraEntry { pub element: ElementType, pub durability: f32, pub modifier: u32 }

impl ElementAura {
    pub fn has(&self, element: ElementType) -> bool;
    pub fn attach(&mut self, element: ElementType, durability: f32, modifier: u32);
    pub fn set_durability(&mut self, modifier: u32, remaining: f32);
    pub fn detach(&mut self, modifier: u32);
}

/// The client's `ElementReactionType` code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionType(pub u32);

pub struct ReactionReport { pub target: Entity, pub trigger: EntityId, pub reaction: ReactionType }
/// Official `metaHandleUpdateElementReaction` past its decode.
pub fn record_reaction(world: &mut World, report: ReactionReport);

#[derive(Clone, Debug, PartialEq)]
pub struct ElementReactionTriggered { pub target: Entity, pub source: Entity,
    pub reaction: ReactionType, pub source_uid: Option<Uid>, pub by_avatar: bool }
```

An element on a creature is an applied modifier whose config names an `elementType`; 044 calls
`attach`, `set_durability` (`META_MODIFIER_DURABILITY_CHANGE`) and `detach` from its modifier
mirror, so `ElementAura` has one writer, world-ability (agent). `modifier` is the raw instanced
modifier id, as `AvatarBuff.modifier_id`: 044's `InstancedModifierId` lives in world-ability,
which this crate cannot depend on. Not wired here: 044's modifier mirror and the config
`elementType` (unread by resources) are outside this crate.

`record_reaction` follows official 3.4 `metaHandleUpdateElementReaction`: only a monster's
ability component handles it, the trigger is looked up in the monster's scene by
`trigger_entity_id`, and the reaction goes to the scene (`onMonsterTriggerElementReaction`, the
mist trial stats, 062) and the monster's group challenge (`ChallengeComp::
onTriggerElementReaction`). Here it emits `ElementReactionTriggered` for those consumers, with
`source_uid` from `original_player` and `by_avatar` (the trigger's top owner, official
`findTopOwnerOrSelf`, is an avatar) decided at once, as official's conditions decide it inside
the meta handler, so a gadget gone before the event is read still counts. A target that is not a monster, a trigger the scene does not
hold and a reaction code of 0 emit nothing. The last is an agent pick: only 7.2 maps
`element_reaction_type` (at 11, 009), so the older clients' reactions arrive as 0, and a 0 would
only tell consumers nothing happened.
Meta row 20 in 044's `meta.rs` calls it with the invoke's entity as the target.

### Server-side reactions (`reaction.rs`)

Official 3.4 resolves a hit's ability and modifier in `AttackResult::fromClient` for every hit, and
counts the reactions its own hits are in `Creature::tryTriggerElementReactionByHurt` and
`AbilityComp::tryTriggerElementReactionByAttackTag`, for the watchers only.

```rust
/// Official `AttackResult::ability_ptr` and its modifier's applier, as `fromClient` finds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitSource { pub ability: Option<Arc<ConfigAbility>>, pub local_id: i32,
    pub applier: Option<EntityId> }
impl HitSource { pub fn attack_tag(&self) -> Option<&str>; }
pub type HitSourceFn = fn(&World, Entity, &AbilityIdentifier) -> HitSource;
/// Official `last_shock_modifier_ori_src_entity_id_`, written by 044.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShockSource(pub EntityId);
pub enum ReactionSite { Hit, Modifier }
/// Official `PlayerWatcherComp::triggerElementReaction`'s call, for 061.
pub struct WatchedReaction { pub uid: Uid, pub target: Entity, pub reaction: ReactionType,
    pub drop_hp: f32, pub is_die: bool, pub site: ReactionSite }
pub fn reaction_by_attack_tag(tag: &str) -> Option<ReactionType>;
```

1. `AcceptedHit.source`: a hit with no `anim_event_id` and an `ability_identifier` asks
   `DamageHooks.hit_source`, which 045's `exec/damage.rs` fills: the caster's applied ability by
   `instanced_ability_id`, and only when found, the modifier owner's applied modifier by
   `instanced_modifier_id` in the scope `is_serverbuff_modifier` names, as official. The
   applier is the modifier's `apply_entity_id`, else its owner. Two id lookups, two map lookups and
   an `Arc` clone per hit, as official's; no allocation. The 7.2 client names the first victim's
   reaction modifier on every hit of a Superconduct chain and handles them one by one. Unlike
   official 3.4, which credits none of the rest after the first kill, a hit whose modifier owner
   died less than a second ago takes the applier the owner's die record kept for that modifier,
   else the hit's attacker. A miss on the living owner costs one more scan of the last second's
   deaths.
2. `attack_tag` reads the site at `local_id`: a `DamageByAttackValue` or `TriggerAttackEvent`'s
   `attackTag`.
3. `apply_pending_hits` runs `reaction::on_hurt` per hit, as official `doHurt`: a hit of 0 damage
   reports a drop of 0, not a death; a damaging one reports only when `change_hp` changed HP, its
   real loss and whether it killed. The reaction is resolved before the HP change, cheapest check
   first: the tag in official's 26-entry `tag_reaction_map` (not the data dictionary, which 7.2
   grows), a monster target (`EntityKind`), then the source: the target's `ShockSource` for
   `Shock`, the attacker for the two overgrow mushroom reactions, else the hit's applier. A source
   in the target's scene with an `original_player` emits `WatchedReaction` with `site: Hit`; the
   seam drops it for an animal (`MONSTER_ENV_ANIMAL` or feature tag 9001), as official's checks.
4. The amplify half, as official's first branch: `HitSource.amplify_reaction` carries the hit's
   `amplify_reaction_type` (7.2 field 1612, recovered in R7; every hit, an anim event one too).
   On a monster target, `Melt` (7) or `Stream` (2) counts for the attacker's original player
   with that reaction and skips the attack tag; any other value leaves the hit to its tag.
5. `HpChange.ability`, `CreatureDamaged.ability` and `AvatarDied.ability`: the hit's ability,
   official `ChangeHpContext::ability_wtr`, for 061's `KILLED_BY_SPECIFIC_ABILITY` and
   `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY`; 045's `LoseHP` and `AttackByEnergy` fill it too.

The reaction codes are 3.4's `ElementReactionType`, which the 7.2 achievement rows use (`16:4`
superconduct, `17:1,18:1,19:1,20:1` the four swirls), and the 7.2-only Moon and Star reactions as
7.1 numbers them (40 to 48, Progress). Tests: the tag map, the source per reaction,
a non-monster target and an unknown tag, the drop and death of a killing hit, a zero-damage hit,
and the ability reaching `CreatureDamaged` and `AvatarDied`. In-game: on `reaction.rs`.

### Server buffs (`buff.rs`)

From `BuffExcelConfigData` (309 rows in 7.2: 233 `SERVER_BUFF_TEAM`, 76 `SERVER_BUFF_AVATAR`):
`serverBuffId`, `serverBuffType`, `time` (seconds, negative for no limit), `groupId`,
`isPersistent`, `isDelWhenLeaveScene`, `stackType` (`BUFF_REFRESH` when absent, as the client's
enum and official's default; `BUFF_EXTEND`, `BUFF_STACK`). `abilityName` and `modifierName` are not
read: the client applies the modifier itself.

Official 3.4 keeps two holders. `PlayerAvatarComp` holds the team buffs and the player's buff uid
counter; each avatar's `BuffComp` holds its own avatar buffs and a shared copy of every team buff
while it is in the scene team. Built the same way:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BuffId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerBuffUid(pub u32);

/// Official `Buff`'s clock: an expiry in the player's game time, or the time left while paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffTime { Permanent, Until(u64), Paused(u64) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffSource { Own(BuffTime), Team }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub source: BuffSource,
    /// Server allocated: the smallest id no other buff of this avatar holds.
    pub modifier_id: u32,
    /// False until the client reports the modifier (official `onadded_avatars_set_`).
    pub modifier_added: bool,
}

#[derive(Component, Clone, Debug, Default)]
pub struct ServerBuffs(Vec<AvatarBuff>);            // on the avatar
#[derive(Component, Clone, Debug, Default)]
pub struct TeamBuffs { last_uid: u32, buffs: Vec<TeamBuff> }   // on the player
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub time: BuffTime,
    /// Official `onadded_avatars_set_` of the shared team `Buff`: only a report shrinks it.
    pub pending: Vec<Guid>,
}

/// Official `BuffComp::addBuff(id, time)`; `duration_ms` 0 takes the row's `time`.
pub fn add_avatar_buff(world: &mut World, avatar: Entity, buff: BuffId, duration_ms: u32)
    -> Result<(), BuffError>;
/// Official `PlayerAvatarComp::addTeamBuff`.
pub fn add_team_buff(world: &mut World, player: Entity, buff: BuffId, duration_ms: u32)
    -> Result<(), BuffError>;
/// Official `PlayerAvatarComp::delTeamBuff` for one id.
pub fn del_team_buff_id(world: &mut World, player: Entity, buff: BuffId);
/// Official `PlayerAvatarComp::delAllBuffs`: the team buffs, then every buff of the field avatars.
pub fn del_all_buffs(world: &mut World, player: Entity);
pub fn server_buff_list(world: &World, avatar: Entity) -> Vec<ServerBuff>;
/// Official `BuffComp::tryRecordModifierAdded`, for 044's `META_MODIFIER_CHANGE`.
pub fn record_modifier_added(world: &mut World, avatar: Entity, uid: ServerBuffUid);
/// Official `getInstancedModifierIdByBuffUid`; 0 for an unknown uid.
pub fn buff_modifier_id(world: &World, avatar: Entity, uid: ServerBuffUid) -> u32;
```

Rules, all official 3.4:

- Both adds refuse an unknown row and a row of the other type (`BuffError::Unknown`,
  `BuffError::WrongType`). A `time` below 0 is permanent; a `duration_ms` of 0 takes
  `(int)(1000 * time)`.
- Stack types: `BUFF_REFRESH` deletes a held buff of the same id first; `BUFF_EXTEND` adds the
  time to a held one's expiry and sends nothing (a paused or permanent one is left as it is);
  `BUFF_STACK` adds another. Then every buff of the same non-zero `groupId` but another id is
  deleted (`delAllBuffByGroupId`), the uid is the player's next (`++last_server_buff_uid_`, from
  1), the expiry is player time plus the duration, and the holder sweeps expired buffs at once
  (official `onMsTimer` and `checkAvatarBuff` right after the add).
- An avatar buff and each avatar's copy of a team buff get a modifier id
  (`getSmallestUnusedServerModifierId`) and send that avatar's own `ServerBuffChangeNotify
  { ADD, avatar_guid_list: [guid], server_buff_list: [one] }` to its player (`notifySelf`). A
  team buff goes to every avatar of the player on the field (`foreachMyAvatarInSceneTeam`); those
  avatars and the eater of an avatar buff are marked `modifier_added: false`, and a team buff
  lists those avatars' guids in its own `pending`. `record_modifier_added` clears the avatar's
  copy and, for a team copy, takes its guid out of the team buff's `pending`.
- `ServerBuff` carries the uid, id, row type (`SERVER_BUFF_AVATAR` 1, `SERVER_BUFF_TEAM` 2), the
  avatar's modifier id and `is_modifier_added`. It fills `SceneAvatarInfo`,
  `AvatarEnterSceneInfo`, `SceneTeamAvatar` and both life state notifies.
- Expiry: a game clock timer per buff on the player's `PausableClock` at its expiry runs the
  holder's sweep, which deletes every expired buff (an extended one is swept by its later timer).
  A team buff's expiry deletes it from the player and from every avatar holding it.
- Delete sends that avatar's `DEL` notify. There is no `ServerBuffRemoved`: no official step
  publishes one and nothing consumes it.
- Team buffs follow the scene team (`onAddToSceneTeam`, `onRemoveFromSceneTeam`): on 041's
  `SceneTeamChanged` an avatar of the player on the field gets every live team buff it lacks,
  pending if its guid is still in that team buff's `pending` (`addAllTeamBuffToAvatar` re-adds the
  shared `Buff`, and leaving the field never touches its set), an avatar off the field loses its
  copies.
- Leaving a scene (`LeftScene`, official `PlayerAvatarComp::onLeaveScene`) deletes the team buffs
  with `isDelWhenLeaveScene`, from the player and from every avatar holding a copy (041's leave
  takes the avatars off the field before `LeftScene`), and pauses the rest. Entering one (the `joined` hook, official
  `tryRecoverAllTeamBuff` and `tryRecoverAllBuff`) resumes the paused team and avatar buffs and
  gives the field avatars the team buffs they lack. Avatar buffs pause only with the player's
  clock, which stops while the player is offline (`BuffComp::onDisconnect`).
- Avatar and team buffs with `isPersistent` are saved with their remaining time and the guids of
  the avatars whose client has not reported the modifier yet (official `Buff::toBin`
  `onadded_avatars_list`); they load paused and resume at the next scene entry. Uids and modifier
  ids are reallocated on load. A loaded own buff keeps its pending flag; a team buff saves and
  loads its `pending` as it is, so the entry gives its copy back pending to each listed avatar and
  not pending to the others, as official `isModifierAdded` reads the restored set.
- `add_server_buff(world, avatar, buff, duration_ms)` is official
  `PlayerAvatarComp::addServerBuff`: an avatar row goes on `avatar` (`add_avatar_buff`), a team
  row on its owner's team (`add_team_buff`), a row of no type is `WrongBuffType` and a missing
  row `UnknownBuff`. Official puts an avatar row on the current avatar; here the caller names the
  avatar (agent pick: the seam's `AddServerBuff` intent carries one). The `AddServerBuff`
  ability action on an avatar keeps calling `add_avatar_buff`, as official
  `addServerBuffHandler` goes to `BuffComp::addBuff`, which refuses a team row; on a monster or
  gadget it goes to `add_creature_buff` (below).
- 044 calls `record_modifier_added` (`META_MODIFIER_CHANGE`). Its `buff_modifier_id` check is not
  built: see the creature buffs below.

### Creature buffs (`creature_buff.rs`)

Official `CreatureBuffComp`, which every 3.4 creature holds and none enables: its `is_enable_` is
set nowhere, so each call returns at once. Built the same way behind `[game.combat]
creature_buffs`, off by default, so the default stays official:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub group: u32,
    pub time: BuffTime,          // on the wall clock, never paused
    pub modifier_id: u32,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct CreatureBuffs { last_uid: u32, buffs: Vec<CreatureBuff> }   // on a monster or gadget

/// Official `CreatureBuffComp::addBuff`; `duration_ms` 0 takes the row's `time`.
pub fn add_creature_buff(world: &mut World, creature: Entity, buff: BuffId, duration_ms: u32)
    -> Result<(), CombatError>;
/// Official `CreatureBuffComp::delBuff`.
pub fn del_creature_buff(world: &mut World, creature: Entity, buff: BuffId);
```

Rules, all official 3.4 except where marked:

- With the switch off, `add_creature_buff` is `CombatError::CreatureBuffsOff` and nothing is
  held. With it on, a creature out of any scene (no `InScene`, official no scene or
  `has_entered_scene_` unset) takes nothing, then only a missing row is refused (`UnknownBuff`);
  the row's type is not checked, so an avatar or team row goes on a creature too.
- The time, the three stack types and the group delete follow `addBuff` as for an avatar buff
  (`CreatureBuffs::add`, `remove` and `sweep` are plain functions over the list), with the
  creature's own uid counter (`last_server_buff_uid_`, from 1), the smallest modifier id no other
  buff of the creature holds, and the wall clock (`TimeUtils::getNow`), so a creature buff never
  pauses.
- Expiry: official sweeps every 200 ms while the creature holds a buff (`onMsTimer`); here a wall
  clock timer at each expiry runs the same sweep, as the avatar buffs do on the game clock. A
  lowered admin offset (`WallClockRewound`) moves the stamps back with their timers, so a buff
  keeps the time it had left, and sweeps what that leaves due.
- No `ServerBuffChangeNotify` (`is_creature_buff`, `entity_id_list`) is sent: official sends it
  with `notifySelf`, whose `getPlayer` is null for a monster or scene gadget. The buffs reach
  clients only in the appear info's own `server_buff_list` (`SceneEntityInfo` field 23, official
  `Creature::toClient`), each with its uid, id, row type and modifier id, by ascending buff id
  (official `buff_mmap_`), in add order within one id.
- Leaving a scene deletes every buff (`onLevelScene`); here the creature's entity, and its
  `CreatureBuffs` with it, go when it leaves.
- The `AddServerBuff` and `RemoveServerBuff` actions (045) on a monster or gadget target go to
  `add_creature_buff` and `del_creature_buff`; any other non-avatar target only logs. Agent pick:
  official's handlers stop at any non-avatar target with "avatar_ptr is null", which the switch
  off reproduces. `RemoveServerBuff`'s `is_team_buff` is ignored on a creature, as no team holds
  its buffs.
- Not built: official `metaHandlerModifierChange` checks a server buff modifier's id against
  `getInstancedModifierIdByBuffUid` (the avatar's `buff_modifier_id`, or the creature's while
  enabled) and refuses a server buff modifier on a non-avatar while disabled. 044 checks
  neither: the refusal would also reach 7.2's `SERVER` modifier source, which 3.4 lacks (044's
  11-28 entries), so both wait for what that source carries.

### Satiation (`satiation.rs`)

Official `Avatar::addSatiation`, `refreshSatiation`, `isSatiationFull`, `resetSatiation` and
`getProtoSatiationData`, with the 7.2 constant `CONST_VALUE_SATIATION_PARAM` = (bound 100,
recover 0.3 per second, penalty 30 s).

```rust
/// Seconds of the player's game time, as official `Avatar::getPlayerTime`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Satiation { pub value: f32, pub penalty_s: f32, pub last_refresh_s: Option<f64> }

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SatiationParams { pub bound: f32, pub recover_per_s: f32, pub penalty_s: f32 }

/// Pure: the penalty runs out first, then `value` decays by `recover_per_s`.
pub fn refresh(sat: &mut Satiation, now_s: f64, params: &SatiationParams);
pub fn is_full(sat: &Satiation, params: &SatiationParams) -> bool;  // penalty > 0 or value >= bound
/// count * (param_b / max(1, max_hp) + param_a); above the bound adds a penalty.
pub fn add(sat: &mut Satiation, param_a: f32, param_b: f32, count: u32, max_hp: f32,
    params: &SatiationParams);

pub fn satiation_full(world: &World, avatar: Entity) -> bool;
/// Official `afterUseItem`: each avatar's `AvatarPropNotify`, then one `AvatarSatiationDataNotify`.
pub fn add_satiation(world: &mut World, player: Entity, avatars: &[Entity], param_a: f32,
    param_b: f32, count: u32);
pub fn reset_satiation(world: &mut World, avatar: Entity);   // on the avatar's death
```

`AvatarPropNotify` carries `PROP_SATIATION_VAL` (1003) and `PROP_SATIATION_PENALTY_TIME` (1004)
in hundredths (`appendHundredIntPropValue`); `AvatarSatiationData` carries `finish_time` =
now + penalty + value / recover and `penalty_finish_time` = now + penalty, in player seconds.
A loaded satiation decays from the player's time at load: official `Avatar::init` runs after
`fromBin` and sets the refresh time to the loaded player time, and the player clock does not run
offline. Built as the `PlayerPhase::Spawned` hook `start_decay_on_load`, which gives every loaded
satiation still without a refresh time the player's time once every load part has run (the load
parts have no order, so the clock may not be loaded yet). It runs before the login burst, so the
burst's finish times and the server's decay share one start; a later scene entry, co-op join or
revive leaves a started decay alone. The save writes the value and penalty refreshed to
the save time, as official `Avatar::toBin`, which also writes the refreshed value back. A save
here cannot write, so `add_satiation` and `start_decay_on_load` set a game clock timer 1 s past
the end of the decay that refreshes the satiation in place; without it a decayed satiation would
stay above zero until the next meal and the tag would be encoded again on every snapshot.
Official `FullSatiationEvent` is `AvatarSatiationFull` (`events.rs`), which the game seam feeds to
061's `FullSatiationTeamAvatarNum` watcher. `AvatarInfo` carries both props as official
`getAvatarPropMap`: the stored value and penalty, not refreshed, in hundredths
(`fill_info_props`, through the seam's `WorldAvatarView::fill_info`). The login burst's
`AvatarSatiationDataNotify` (official `PlayerAvatarComp::notifyAllData`, after the expeditions)
takes each avatar's entry from `avatar_satiation_data`, through the seam's
`WorldAvatarView::satiation_data`, over the avatars `AvatarDataNotify` lists: an avatar never fed
gets now for both times, and a zero decay rate gives each avatar a blank entry with a warning, as
official `getProtoSatiationData`. Official uses the
stored value, which its periodic `toBin` keeps fresh; a copy refreshed to now stands in for it,
since a reconnect inside the grace would otherwise count from the last meal. Official sends the
notify only there, after a meal and on a death: no scene entry or co-op join resends it.

### Share cooldowns (`share_cd.rs`)

Official 3.4 `PlayerShareCDComp`, generalised to 7.2's `maxChargeNum`:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShareCdId(pub u32);

/// One use: the `coolDownList` index it took and its start, in player or wall ms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareCharge { pub index: u32, pub start_ms: u64 }

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ShareCooldowns(BTreeMap<ShareCdId, Vec<ShareCharge>>);   // on the player

/// Official `checkShareCD`.
pub fn check_share_cd(world: &World, player: Entity, id: ShareCdId) -> Result<(), ShareCdError>;
/// Official `updateShareCD`: the use at `index` starts now.
pub fn update_share_cd(world: &mut World, player: Entity, id: ShareCdId, index: u32)
    -> Result<(), ShareCdError>;
```

From `ShareCDExcelConfigData` (28 rows in 7.2: `id`, `coolDownList[{coolDownTime, token}]`,
`maxChargeNum`, and one obfuscated bool, `LPIIIIBBFKM`, set only on row 20081, the row
AstaPS-Resource marks `isUseRealTime`). Rules, from official 3.4:

- The clock is the player's game time (`PausableClock`, official `getPlayerTimeMs`), or wall
  time for an `isUseRealTime` row.
- `check_share_cd`: an unknown row is `Unknown` (official 11101); an id never used passes; a
  stored index past the row's `coolDownList` is `BadIndex` (11102); `now` below
  `CONST_VALUE_SHARECD_SERVER_BUFFER_TIME` (1000 ms in 7.2) is `TooEarly` (official -1); then a
  charge cools while `start + 1000 * coolDownTime(index) > now - buffer`, and the check fails with
  `Cooling` (11103) when `max(1, maxChargeNum)` charges cool. Official 3.4 has one charge, which is
  this rule with a maximum of 1.
- `update_share_cd`: an unknown row or an index past its list fails as above; charges no longer
  cooling at `now - buffer` are dropped, the new one is pushed, and only the newest
  `max(1, maxChargeNum)` are kept, so a one-charge row is official's overwrite.
- Not built: the `cd_token` official sets on update and only its GM command spends;
  `isUseExternalSystem` (no 7.2 row has it); and `AllShareCDDataNotify`, which official sends at
  login and on every scene entry with `cd_start_time` the stored start. The 7.2 protocol maps no
  field of that notify, and from 6.5 its `ShareCDInfo` carries a per-charge list base does not
  have, so no client this server speaks to could read it (007 recovery).
- Called by 045's `AvatarShareCDSkillStart` (official `avatarShareCDSkillStartHandler`: the
  skill's `shareCDId` from `AvatarSkillExcelConfigData`, the action's `shareCDType` as the index,
  check, then update), built in world-ability (11-24-2026).
- `clear_share_cd(world, player, id)`: drops every charge of `id`, so it passes at once. No
  official 3.4 source: 7.2's `ClearShareCD` action (045) calls it.

### HP debts (`debt.rs`)

HP debts are M3 scope and server-executed. No official source covers them (the 3.4 server
predates them), so every rule here follows Starlight (kitkat-multiverse) on 7.0 and is confirmed
by the debt in-game check. The debt is 042's `CUR_HP_DEBTS` on an avatar; any other creature
ignores every call below.

```rust
/// Runtime only, on avatars: the cap `LimitHpDebtsByTagMixin` set, until that modifier goes.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HpDebtLimit { pub cap: f32, pub tags: BTreeSet<String> }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HpDebtChange { pub before: f32, pub after: f32, pub reason: ChangeHpDebts }

/// (repaid, healed) for a heal of `amount`; pure.
pub fn split_heal(amount: f32, debt: f32, cur_hp: f32, max_hp: f32) -> (f32, f32);
pub fn change_hp_debts(world: &mut World, avatar: Entity, delta: f32, tag: &str)
    -> Option<HpDebtChange>;
pub fn set_hp_debt_limit(world: &mut World, avatar: Entity, ratio: f32, tags: Vec<String>);
/// The caller (045's modifier removal) clears the limit itself; no modifier id is kept.
pub fn clear_hp_debt_limit(world: &mut World, avatar: Entity);
pub struct DebtHeal { pub repaid: f32, pub healed: f32 }
pub fn heal_paying_debts(world: &mut World, avatar: Entity, amount: f32, mute: bool) -> DebtHeal;
```

- Cap: `2 * max_hp` by default. A tag listed in `HpDebtLimit.tags` is capped at
  `min(2 * max_hp, cap)`, where `set_hp_debt_limit` fixed `cap = max_hp * ratio + debt` at the
  moment the mixin was added (`maxHpDebtRatio`, `hpDebtTags`). `clear_hp_debt_limit` on the
  modifier's removal restores the default.
- `change_hp_debts` (045's `AddHPDebts` with `+value`, `ReduceHPDebts` with `-value`): the new
  debt is `cur + delta` clamped to `[0, cap]`; write it, send the one-prop diff, then, when it
  changed, `EntityFightPropChangeReasonNotify { prop_type: CUR_HP_DEBTS, prop_delta,
  paid_hp_debts: -delta when negative, reason: PROP_CHANGE_REASON_ABILITY, change_hp_reason:
  ADD_ABILITY when negative else NONE, change_hp_debts }` with `PAY_FINISH` when the debt reached
  0, `ADD_ABILITY` when it rose, else `REDUCE_ABILITY`.
- `heal_paying_debts` (045's `HealHP` on an avatar; other creatures use 042's `heal`): nothing for
  a dead avatar, under `lock_heal`, or at full HP with no debt (agent: `lock_heal` blocks the
  repayment too). `split_heal` pays the debt first: `repaid = min(amount, debt)`, `healed =
  min(max_hp - cur_hp, amount - repaid)`. Pushed to the viewers in this order:
  1. When `repaid > 0`: the `CUR_HP_DEBTS` update, the `CUR_HP_PAID_DEBTS = repaid` update, the
     debt reason notify (`REDUCE_ABILITY`, or `PAY_FINISH` at 0), then `CUR_HP_PAID_DEBTS = 0`
     and its update.
  2. When `healed > 0`: the `CUR_HP` update.
  3. When `healed > 0`: `EntityFightPropChangeReasonNotify { prop_type: CUR_HP, prop_delta:
     healed, reason: ABILITY, or NONE when `mute` (the action's `muteHealEffect`),
     change_hp_reason: ADD_ABILITY }`, and 042's `AvatarHpChanged`.
- `SwitchHealToHPDebtsMixin` (045) runs before `heal_paying_debts`: a matching mixin turns the
  heal into `change_hp_debts(+heal * ratio)` and no HP is healed.
- `heal_paying_debts` returns `DebtHeal`, and 045's `HealHP` then sends the heal entry
  (`healed.rs`) with `real_heal_amount = repaid + healed`.

### Heal numbers (`healed.rs`)

Official 3.4 `AbilityComp::notifyClientBeingHealed`, called by `healHPHandler` after
`changeCurHp`, by `reviveDeadAvatarHandler` for each avatar it revives, by
`AbilityGlobalMainShieldMixin::onBeingHit` after its absorb heal and by `procAfterAvatarDie` after
a revive after die. No item, elite shield or GM heal sends it:

```rust
pub fn being_healed_entry(source: Option<EntityId>, target: EntityId, amount: f32, real: f32)
    -> CombatInvokeEntry;
pub fn notify_being_healed(world: &mut World, source: Option<Entity>, target: Entity,
    amount: f32, real: f32);
```

- The entry is `CombatInvokeEntry { combat_data: BeingHealedNtf(EvtBeingHealedNotify {
  source_id, target_id, heal_amount, real_heal_amount }), forward_type: TO_ALL }`: `source_id`
  is the ability's caster (0 when it has no id, which official only logs), `heal_amount` the
  amount `calcHealHpAmount` asked for, `real_heal_amount` what the target took of it. Official
  3.4 has no debt; here the real heal is the debt repaid plus the HP healed (agent), so an
  overheal reports only the missing HP and a repayment counts.
- Recipients are official `getForwardSendPlayerUidVec(TO_ALL)` about the target: its viewers.
  Official queues the entry into the receiver's next `CombatInvocationsNotify`; here it goes out
  at once, after the heal's prop notifies, in the order official's flush gives.
- 045's actions send it only with the invoking player (`ExecCtx.sender`, official
  `from_player_ptr`), so a server hook's heal sends nothing. A heal the action skips (dead target, `lock_heal`, Starlight's full
  HP without debt guard, `SwitchHealToHPDebtsMixin`) sends nothing; one that ran sends it even at
  a real heal of 0.
- 045's global main shield absorb heal (`damage.rs`, under `recompute_damage`) sends it after
  the heal it ran, with the shield's caster as source, only for a defender with an original
  player (official `findOriginalPlayer`). An absorb heal of 0 sends no entry (official sends
  0/0).
- `after_die_animation` sends it after a `ReviveAfterDie` revive: source the marking ability's
  owner (0 when none, as official's `getReviveSourceEntityId`), the marked HP asked, the HP after
  minus before as real.
- `heal_tag` stays empty and the 7.2 bool at 13 (a mute flag by its 7.1 name) has no base field:
  client recovery. The 7.2 floats at 9 and 12 are mapped by their offsets to official 3.4's
  declaration order (`real_heal_amount` before `source_id`, `heal_amount` after); a swap would
  show the asked amount as the real one.

### Item use checks

No `item.rs`: the seam builds 055's `UseTargets` itself from 041's field, `Life` and
`satiation_full` (agent: a second target type here would only be copied field by field).

## Persistence

- Fields 5 to 7 of `AvatarCombatBin` (042's tag `world-combat/avatar-combat-state`): satiation
  value, penalty, persistent avatar buffs; field 2 of `AvatarCombatStateCompBin`: the player's
  persistent team buffs.

```proto
message ServerBuffBin {
  uint32 buff_id = 1;
  uint32 left_ms = 2;          // 0 = no time limit
  repeated uint64 pending_avatar_guids = 3;   // official `onadded_avatars_list`
}
```

  Buff uids and modifier ids are not saved; they are reallocated on load (buff.rs). The left
  times and the satiation are taken at encode time, so the tag is encoded again on every
  snapshot while an avatar or team buff has a running time or a started satiation is stored above
  zero.
- New tag `world-combat/share-cd`, scope `Player`, schema 1: `ShareCdCompBin { repeated
  ShareChargeBin charges = 1; }`, `ShareChargeBin { uint32 share_cd_id = 1; uint32 index = 2;
  uint64 start_ms = 3; }`, by ascending id, then in use order (official `ShareCDInfoBin` holds
  one charge's id, index, start and token).
- Field 8 of `AvatarCombatBin`: `float cur_hp_debts = 8`, so a debt survives a relog like HP
  (agent). It loads as `SavedHpDebts` beside `SavedCombat` (whose literal the game seam's tests
  build), and the avatar's first recalc writes it back, floored at 0.
- Field 3 of `AvatarCombatStateCompBin`: `LastDeath`'s die type, as the official
  `PlayerAvatarCompBin.die_type`.
- `DieRecords`, `DieInvincible`, `ElementAura`, `PendingHits`, `HpDebtLimit` are runtime only.

## Events and intents

Published (world-side subscribers register directly; player-side ones through 032's routes):

- `CreatureDied { entity, scene, killer: Option<Uid>, killer_entity: Option<Entity>, reason:
  HpReason, attack_tag: Option<String> }` (048, 049 subscribe; the seam routes the avatar case
  to watchers).
- `AvatarDied { uid, avatar: Guid, die_type, scene: Entity, killer: Option<Entity>,
  team_wiped }` (046 `AVATAR_DIE`, 047 `DownLess` and `DieLess`, 051's team-wipe observers). `AllAvatarsDead` (050, 051) is not built, since
  no official step emits it.
- `AvatarBeaten { uid, scene: Entity, avatar: Guid, attacker: Option<Entity> }`: an accepted hit
  on an avatar (047 `BeatenLess`).
- `ShieldAbsorbed { defender, attacker, amount: f32 }`: defined here, emitted by 045's shield
  mixins on each absorb of a hit the recompute resolves, `attacker` the hit attacker's top owner
  or itself (047). Frozen avatars are 044's `AbilityStateChanged` with
  `AbilityState::ElementFrozen`.
- `CreatureDamaged { target, attacker: Option<Entity>, attacker_uid: Option<Uid>, amount: f32,
  element: ElementType, critical: bool }` (049 hate lists, 047 challenges, 061's critical damage
  record). 051 assumed the name `CreatureHurt`; this plan keeps 049's name.
- `ElementReactionTriggered { target, source: Entity, reaction: ReactionType,
  source_uid: Option<Uid>, by_avatar: bool }` (047 challenges, watchers through the seam).
- `SkillCast { avatar: Entity, skill_id: u32 }` (not emitted until a consumer is built),
  There is no `ServerBuffRemoved` (buff.rs) and no `DieAnimationEnded`: official emits
  nothing on a die animation's end.

Consumed: `LeftScene` (039) for leave-scene buffs, `SceneTeamChanged` (041) for team buffs.
Player-core's `AddServerBuff` and `DelServerBuff` intents run in the game seam's executors (032),
through the exported `add_avatar_buff` and `del_avatar_buff` (buff.rs).

## Packets

Handled: the `CombatInvocationsNotify` arguments in the route table (through 039's handler);
`EvtBeingHitNotify`, `EvtBeingHitsCombineNotify` and the forwarded `Evt*Notify` list (`on_notify`);
`EvtAvatarLockChairReq` (`chair.rs`).

Sent:

- Through 039: `CombatInvocationsNotify` per receiver group, with `EvtBeingHitInfo` carrying the
  accepted damage.
- Then, per accepted hit: 042's fight prop notifies, change-reason notify and, on death, the life
  state notifies.
- `ServerBuffChangeNotify`, `AvatarSatiationDataNotify`. Not `AllShareCDDataNotify` (share_cd.rs).
- `EvtAvatarLockChairRsp`.
- HP debts: `EntityFightPropUpdateNotify` and `EntityFightPropChangeReasonNotify` for
  `CUR_HP_DEBTS`, `CUR_HP_PAID_DEBTS` and `CUR_HP`, in `heal_paying_debts`' order (debt, paid
  debt, debt reason, paid debt reset, HP, HP reason).
- After an ability heal, a `ReviveDeadAvatar` revive, a global main shield absorb heal or a
  revive after die: `CombatInvocationsNotify` with one `BEING_HEALED_NTF` entry to the target's
  viewers (`healed.rs`).

Ordering the client sees for one `CombatInvocationsNotify` from a peer: forwarded combat entries
(including the hit), then `EntityFightPropUpdateNotify`, then `LifeStateChangeNotify` when the hit
killed (`apply_pending_hits` runs after 039's handler pushed the forwards).

## Data

| Table | Use | 7.2 |
|---|---|---|
| `BuffExcelConfigData` | server buffs | present, 309 rows |
| `ShareCDExcelConfigData` | share cooldowns | present, 28 rows |
| `MaterialExcelConfigData.satiationParams` | food satiation | present; key name to confirm in 018's name map |
| `ConstValueExcelConfigData` | satiation params, die invincible | present |
| `BinOutput/Common/ConfigGlobalCombat.json` | `attacktagToElementreactionDictionary` for records | present |
| `BinOutput/Ability` debt types, read by 045 | `AddHPDebts` 22, `ReduceHPDebts` 1, `SwitchHealToHPDebtsMixin` 2, `LimitHpDebtsByTagMixin` 1 uses | present |

## Tests

Unit tests:

- `invoke.rs`: `skill_anchor_is_stored_and_not_forwarded`,
  `a_stored_skill_anchor_appears_in_the_authority_info`,
  `set_attack_target_stores_the_target_and_leaves_the_forward_to_039`,
  `an_attack_target_on_an_avatar_is_not_stored`. No route test for row 16: it has no handler
  here (039's own drop).
- `chair.rs`: `a_lock_frees_its_chair_three_seconds_on_unless_seated`,
  `a_solo_lock_echoes_the_chair_and_holds_nothing`, `a_lock_without_a_current_avatar_fails`,
  `in_coop_a_locked_chair_refuses_everyone_until_its_timer_runs_out`,
  `a_sit_down_holds_the_chair_until_the_stand_up`,
  `a_sit_down_and_a_stand_up_reach_the_whole_scene`,
  `a_sit_down_without_a_current_avatar_is_dropped`,
  `an_avatar_leaving_the_scene_frees_its_chair`. In-game: sitting at quest 398's bench by Amber,
  and the co-op sit and seat refusal (`INDEX.md`).
- `forward.rs`: one test per forwarding rule (by type about the entity, non-finite vector,
  bullet hit peer, skill caster, AI sync to the rest of the scene, sit down and stand up to the
  whole scene, sender outside any scene).
- `evt.rs`: `a_standalone_being_hit_notify_is_validated_then_forwarded_whole`,
  `a_combined_notify_takes_every_hit_and_goes_to_everyone`,
  `a_combined_notify_takes_only_its_first_50_hits_but_forwards_them_all`,
  `a_combined_notify_under_a_strict_switch_forwards_only_the_hits_it_took`,
  `a_hit_over_the_damage_limit_is_forwarded_with_no_damage`,
  `a_hit_notify_from_a_player_outside_any_scene_is_dropped`.
- `hit.rs`: `a_non_finite_float_drops_the_entry`, `a_dropped_hit_is_not_forwarded`,
  `a_missing_defender_forwards_with_max_critical_rand`, `a_defender_in_transfer_takes_no_damage`,
  `an_unknown_attacker_deals_no_damage_and_the_forward_shows_none`,
  `a_dead_attacker_from_die_records_still_deals_damage`, `negative_damage_is_dropped`,
  `damage_over_a_set_limit_is_dropped`, `no_damage_limit_applies_by_default`,
  `an_uninvolved_sender_deals_no_damage_only_when_the_check_is_on`,
  `the_sender_check_passes_for_an_owned_attacker_or_a_controlled_defender`,
  `a_dead_defender_takes_no_damage`, `an_invincible_or_hp_locked_defender_takes_no_damage`,
  `die_invincible_avatars_take_no_damage`, `an_accepted_hit_sets_the_reason_by_attacker_kind`,
  `hit_damage_is_queued_not_applied_inside_the_handler`,
  `pending_hits_apply_in_arrival_order_and_a_killing_hit_kills`,
  `an_accepted_hit_on_an_avatar_emits_avatar_beaten_and_a_kill_by_monster`,
  `an_entry_of_another_argument_is_dropped`; with `recompute.rs`:
  `recompute_off_applies_the_client_damage`, `recompute_on_applies_the_server_damage`,
  `a_weapon_defender_keeps_the_client_damage_under_recompute`,
  `an_unresolved_site_keeps_the_client_damage_under_recompute`.
- `recompute.rs`: `server_damage_matches_traced_hits` (golden hits from a gate trace of a 7.2
  session: attacker and defender props, attack config and the client's number; not built),
  `defense_factor_matches_hand_values`, `level_suppression_follows_the_table`,
  `the_critical_roll_matches_the_official_hash`, `a_normal_hit_follows_the_official_formula`,
  `a_true_damage_hit_is_its_damage_extra`,
  `only_an_overdose_or_a_reaction_tag_keeps_the_client_damage`,
  `a_clamp_received_caps_at_its_hp_ratio`, `the_origin_owner_walk_gives_up_past_ten_owners`,
  `a_bullet_wane_scales_the_normal_hit_before_defense`.
- `kill.rs`: `kill_ignores_invincible_and_lock_hp`, `kill_spares_a_godmode_avatar`,
  `a_killing_hit_emits_creature_died_naming_the_killers_player`,
  `the_killer_uid_follows_an_owned_gadget_to_its_player`,
  `an_avatar_death_also_emits_avatar_died_with_its_die_type`,
  `an_avatar_death_clears_its_energy`,
  `a_dead_creature_is_recorded_with_its_hit_reason_and_owner`,
  `die_records_are_forgotten_a_second_after_the_death`,
  `die_invincible_lasts_the_const_window_in_player_time`,
  `the_die_invincible_window_reads_the_const_table`,
  `a_lightning_gadget_attacks_as_the_environment`, `a_gadget_attacks_as_its_owners_kind`;
  with `LastDeath`:
  `the_murderer_of_a_gadget_kill_is_its_owner_and_counts_as_a_monster_kill`,
  `any_kill_by_a_monster_or_gadget_takes_its_die_type_from_the_attacker`,
  `a_fall_drown_abyss_or_gm_death_names_no_murderer`,
  `team_death_carries_the_last_avatar_die_type`,
  `a_team_with_an_avatar_above_the_no_hurt_cut_is_revivable`,
  `a_team_at_or_below_the_no_hurt_cut_is_not_revivable`; team drowning:
  `a_team_already_dead_is_not_drowned_twice`; monsters out of bounds:
  `a_monster_out_of_bounds_dies_in_the_abyss`, `a_boss_out_of_bounds_is_left_alive`,
  `a_dead_monster_out_of_bounds_dies_only_once`.
- `stamina.rs` (team drowning): `stamina_running_out_while_swimming_drowns_every_field_avatar`,
  `stamina_running_out_on_land_kills_nobody`, `swimming_in_with_no_stamina_drowns_at_once`,
  `a_forced_zero_die_cost_drowns_the_team_on_land`.
- `element.rs`: `attach_then_detach_by_modifier_leaves_no_element`,
  `a_reaction_between_unknown_entities_is_ignored`, `a_reaction_on_a_monster_names_its_trigger`,
  `a_reaction_on_an_avatar_or_of_type_zero_is_ignored`; 044's `meta.rs`:
  `trigger_element_reaction_records_the_reaction`.
- `buff.rs`: `an_avatar_buff_notifies_its_avatar_with_a_server_modifier_id`,
  `a_buff_of_the_same_group_replaces_the_old_one`, `a_refreshed_buff_is_deleted_then_added_anew`,
  `an_extended_buff_keeps_its_uid_and_runs_longer`, `a_stacked_buff_is_held_twice`,
  `a_team_buff_goes_to_every_field_avatar_of_its_player`, `a_buff_of_the_other_type_is_refused`,
  `an_unknown_buff_id_fails`, `a_given_duration_overrides_the_row_time`,
  `a_buff_expires_on_the_players_game_clock`, `a_buff_without_a_time_never_expires`,
  `a_team_change_moves_the_team_buffs_with_the_field`,
  `leaving_a_scene_pauses_team_buffs_and_drops_the_leave_scene_ones`,
  `a_reported_modifier_is_marked_added`; in `persist.rs`:
  `persistent_buffs_save_their_remaining_time_and_resume_on_entry`,
  `the_pending_modifier_set_survives_a_relog`,
  `a_running_buff_time_is_encoded_again_on_every_snapshot`; in `buff.rs`:
  `a_team_copy_stays_pending_across_a_trip_off_the_field`.
- `creature_buff.rs`: `an_added_buff_takes_the_next_uid_and_the_smallest_free_modifier_id`,
  `a_refreshed_buff_replaces_the_held_one_and_a_group_mate_goes`,
  `an_extended_buff_keeps_its_uid_and_a_stacked_one_is_held_twice`,
  `a_sweep_drops_only_the_expired_buffs`, `a_creature_buff_expires_on_the_wall_clock`,
  `creature_buffs_take_any_row_type_and_refuse_an_unknown_one`,
  `creature_buffs_are_off_by_default_as_official`, `a_deleted_creature_buff_leaves_the_others`,
  `the_appear_info_lists_the_creatures_buffs_without_a_notify`,
  `the_appear_info_lists_the_buffs_by_ascending_id`, `a_creature_out_of_any_scene_takes_no_buff`,
  `a_creature_buff_keeps_the_time_it_had_left_across_a_rewind`,
  `a_creature_buff_due_at_a_rewind_still_goes`.
- `satiation.rs`: `satiation_decays_at_point_three_per_second_after_the_penalty`,
  `going_over_the_bound_adds_the_thirty_second_penalty`,
  `added_satiation_uses_max_hp_floored_at_one`, `full_means_a_penalty_or_the_bound_reached`,
  `adding_satiation_sends_the_props_then_the_finish_times`,
  `the_login_entry_runs_the_stored_satiation_from_the_player_s_time`,
  `a_zero_decay_rate_still_gives_the_avatar_a_blank_entry`,
  `a_death_resets_satiation_and_says_so`; in `persist.rs`:
  `satiation_is_saved_refreshed_to_the_save_time`,
  `a_loaded_full_avatar_decays_from_the_load_as_the_burst_says`,
  `a_decayed_satiation_is_written_back_and_no_longer_encoded`.
- `share_cd.rs`: `a_share_cd_never_used_passes`, `a_share_cd_rejects_when_every_charge_is_cooling`,
  `an_elapsed_charge_is_reusable_after_the_server_buffer`, `a_one_charge_update_overwrites_the_last`,
  `a_real_time_row_reads_the_wall_clock`, `an_unknown_row_or_index_is_refused`; in `persist.rs`:
  `share_cooldowns_round_trip`; `a_cleared_share_cd_passes_at_once_and_keeps_the_others`.
  Resources: `a_share_cd_row_reads_its_list_and_real_time_flag`.
- `debt.rs`: `split_heal_pays_the_debt_then_heals_up_to_max`, `debt_is_capped_at_twice_max_hp`,
  `debt_never_drops_below_zero_and_reaching_zero_is_pay_finish`,
  `a_debt_change_sends_the_prop_then_its_reason`, `an_unchanged_debt_sends_no_reason`,
  `a_tag_limit_caps_debt_below_the_default`, `clearing_the_limit_restores_the_default_cap`,
  `a_monster_ignores_debt_changes`, `a_heal_pays_the_debt_before_hp_rises`,
  `a_repaying_heal_sends_debt_paid_reason_reset_then_hp_and_its_reason`,
  `a_dead_locked_or_full_avatar_without_debt_is_not_healed`; with field 8:
  `cur_hp_debts_round_trips_in_the_avatar_combat_state`.
- `healed.rs`: `a_heal_without_debt_reports_what_it_asked_and_what_hp_took`,
  `a_heal_paying_a_debt_counts_the_repayment_as_real`,
  `an_overheal_reports_only_the_missing_hp_as_real`, `a_caster_with_no_id_is_source_zero`,
  `the_entry_goes_to_the_targets_viewers_only`; 045's `hp.rs`:
  `a_heal_sends_the_asked_and_real_heal_to_the_targets_viewers`,
  `an_avatar_heal_reports_what_the_debt_and_hp_took`, `a_skipped_heal_sends_no_entry`; 045's
  `revive.rs`: `revive_dead_avatar_sends_each_revived_avatar_its_heal`; 045's `damage.rs`:
  `only_a_team_main_shield_absorb_heal_sends_its_heal_entry`; `revive.rs`:
  `the_die_animation_end_sends_the_revive_its_heal_entry`; proto-v72
  `v72_being_healed_payload_takes_the_dump_numbering`.
- `fall.rs`: `the_default_is_the_7_2_const`, `the_fall_hurt_const_reads_its_four_slots`,
  `a_landing_faster_than_the_min_speed_hurts_more_per_unit_of_speed`,
  `landing_hard_takes_the_rate_of_max_hp`, `every_land_speed_entry_hurts_with_no_repeat_check`,
  `fall_on_ground_or_another_state_takes_nothing`,
  `an_invincible_or_hp_locked_avatar_takes_no_fall_damage`, `a_fall_hard_enough_kills_as_a_fall`,
  `a_falling_damage_ratio_scales_the_hurt`,
  `a_falling_damage_ratio_of_minus_one_or_less_takes_no_hp` (from below max HP, so a missing
  clamp shows as a heal).

In-game checks live in `docs/CATALOGUE.md` (7, Combat and abilities) under the feature each
proves:

- `hit.rs`: CMB-19, CMB-21, CMB-123, CMB-23, CMB-25.
- `kill.rs`: CMB-37, CMB-39.
- `revive.rs`: CMB-42, CMB-134, CMB-43, CMB-135.
- `stamina.rs`: CMB-44.
- `fall.rs`: CMB-46, CMB-47.
- `buff.rs`: CMB-62.
- `creature_buff.rs`: CMB-175.
- `satiation.rs`: CMB-66.
- `debt.rs`: CMB-67.
- `healed.rs`: CMB-174.
- `invoke.rs`: CMB-79.
- `persist.rs`: CMB-68.

## References

- hk4e-sources: `gameserver/src/handler/fight_handler.cpp` (`onCombatInvocationsNotify`,
  `processEvtBeingHitInfo`, `getForwardSendPlayerUidVec`, `getCreatureNotifyPlayerUid`,
  `forwardSendPacket`, the `onEvt*Notify` handlers), `gameserver/src/creature/creature.cpp`
  (`onBeingHit`, `doHurt`, `changeLifeState`, `onDie`, `findOriginalPlayer`),
  `gameserver/src/creature/attack_result.cpp` (`fromClient`, the recompute path),
  `gameserver/src/buff/buff.cpp` (`pause`, `recover`, `toBin`, `getLeftTime`),
  `gameserver/src/buff/buff_comp.cpp` (`onDisconnect`, `tryRecoverAllBuff`),
  `gameserver/src/network/player_send_packet_controller.cpp` (per-receiver batching),
  `gameserver/src/buff/creature_buff_comp.cpp`, `gameserver/src/buff/buff_comp.cpp`,
  `gameserver/src/buff/buff.cpp`, `gameserver/src/player/avatar/avatar.cpp` (`addSatiation`,
  `refreshSatiation`, `isSatiationFull`), `gameserver/src/player/avatar/player_avatar_comp.cpp`
  (`addTeamBuff`, `isDieInvincible`, `onAvatarDie`, `allAvatarDie`, `isRevivableAfterAllDead`),
  `gameserver/src/player/item/player_item_comp.cpp`
  (satiation check on food), `gameserver/src/player/player_share_cd_comp.cpp`,
  `gameserver/src/monster/monster.cpp` (`onDie`, `dropDie`), `gameserver/src/scene/scene.cpp`
  (`addDieCreatureRecord`, `getViewingPlayers`).
- Grasscutter: `src/main/java/emu/grasscutter/game/world/Scene.java` (`handleAttack`, the
  unchecked damage),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerCombatInvocationsNotify.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerEvtDoSkillSuccNotify.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/ability/ShareCDHelper.java` (scene-time cooldown
  start), `src/main/java/emu/grasscutter/game/ability/PartyReviveHelper.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_fight.proto` (`ForwardType`,
  `CombatTypeArgument`, `AttackResult`, `EvtBeingHitInfo`, `CombatInvokeEntry`,
  `ServerBuffChangeNotify`), `cmd_avatar.proto` (`AvatarSatiationDataNotify`),
  `cmd_share_cd.proto`.
- Starlight (kitkat-multiverse), 7.0 evidence for HP debts:
  `Game/Starlight.Game.Ability/HpDebts/HpDebtService.cs` (cap, heal order, reasons),
  `Game/Starlight.Game.Ability/HpDebts/SwitchHealToHpDebtsProcessor.cs`,
  `Game/Starlight.Game.Ability/AbilityComponent.cs` (`SetHpDebtLimit`, `GetHpDebtMaximum`),
  `Game/Starlight.Game.Ability/Handlers/Actions/HealHPHandler.cs`.
- animegamedata2: `ExcelBinOutput/BuffExcelConfigData.json`,
  `ExcelBinOutput/ShareCDExcelConfigData.json`, `BinOutput/Common/ConfigGlobalCombat.json`.

## Tasks

- [x] `hit.rs`: `validate_hit` tests row by row, then `validate_hit`, `on_being_hit`,
  `PendingHits`, `apply_pending_hits`, and the two `[game.combat]` switches in `CombatLimits`
  (`check_hit_sender`, `max_hit_damage`).
- [x] `recompute.rs` (M3, behind `recompute_damage`): the formula tests, then `server_damage` on
  044's site resolution and 045's damage mixins, and `recompute_damage` as the third
  `CombatLimits` field.
- [ ] `recompute.rs`: record golden hits from a 7.2 session for
  `server_damage_matches_traced_hits`. Blocked: no gate trace of a 7.2 session of hits with
  their client numbers exists (CMB-31).
- [x] `kill.rs`: tests, then `DieRecords`, `kill`, `on_killed`, `DieInvincible`, `LastDeath`,
  `team_death`, the events; tell 032 the `team_death` signature. Built:
  `crates/open-shen-world-combat/src/kill.rs`, with `team_death` in `revive.rs`; 032 lists its
  signature.
- [x] `invoke.rs`: handler tests, then `on_set_attack_target` and `on_skill_anchor` registered in
  `init` (rows 0 and 16 left to 039).
- [x] `forward.rs`: one forwarding test per rule, then the handlers.
- [x] `chair.rs`: lock bookkeeping tests, then `SitOnChair`, the `EvtAvatarLockChairReq` handler
  and the sit-down and stand-up handlers moved out of `forward.rs`.
- [x] `element.rs`: tests, then the component and `record_reaction`.
- [x] 017 additions: `BuffRow`, `ShareCdRow`, satiation params.
- [x] `buff.rs`: tests, then the component, timers, notifies, persistence fields.
- [x] `satiation.rs`: tests, then implementation; the game seam builds 055's `UseTargets`.
- [x] `share_cd.rs`: tests, then implementation and its tag.
- [x] `debt.rs`: tests, then `split_heal`, `HpDebtLimit`, the three debt functions and field 8;
  tell 045 the signatures.
- [x] Add the in-game items to `crates/open-shen-world-combat/INDEX.md`; run the full gate.
- [x] M8 `reaction.rs` (design above): tests on `todo!()` stubs seen failing, then `HitSource`,
  `ShockSource`, `WatchedReaction` and the ability on `HpChange`, `CreatureDamaged` and
  `AvatarDied`; the amplify half waits on `amplify_reaction_type`.
- [x] R7 amplify half (design item 4 above): tests on the unchanged `resolve` seen failing, then
  `HitSource.amplify_reaction` and the `Melt`/`Stream` branch.
- [x] R8 amplify in `recompute.rs`: tests on `todo!()` stubs seen failing, then official
  `getElementAmplifyRatio` in `server_damage` and the overdose-only keep in `resolvable`.
- [x] `recompute.rs`: the attacks whose inputs 7.2 now maps but the server does not model yet:
  anim event attacks (`hashed_anim_event_id` 155), gadget damage actions
  (`use_gadget_damage_action` 938, `gadget_damage_action_idx` 975), `TriggerAttackTargetMapEvent`
  (`target_type` 1900) and `bulletWane` (`bullet_fly_time_ms` 1496). Built in world-ability's
  attack site and world-combat's formula (CMB-30).
- [x] Client recovery: which of the seven unnamed 7.2 `ConfigBulletWane` floats are
  `damageWaneInterval`, `damageWaneRatio` and `damageWaneMinRatio` (the 7.2 client's wane reader
  or its class layout), then name them in the pack. Named on the resource branch
  `feat/resources-bullet-wane-names` (progress 11:44:05).
- [x] Route the four other official `Avatar::changeStamina` callers through
  `change_avatar_stamina`: world-ability's `deductStaminaHandler` action and its
  `AbilityCostStaminaMixin` cost (`cost_stamina`), each with its `is_swim` as `force_zero_die`;
  world-ability's skill start cost (`Skill::onSkillStart`) and the console's GM stamina change,
  both with `false`. world-ability's local `change_avatar_stamina` helper then calls this one.
- [x] `healed.rs`: tests, then the base and 7.2 payload mapping, `being_healed_entry`,
  `notify_being_healed` and 045's `HealHP` and `ReviveDeadAvatar` calls (CMB-174).

## Open questions

None.

## Progress

- [11-19-2026] (02:28:05) Damage subset built on `feat/world-combat-damage`: `hit.rs`
  (`check_hit_sender` and `max_hit_damage`, both off; `recompute_damage` stays parsed and unused),
  `kill.rs` without `LastDieType` and `team_death`, `evt.rs` for `EvtBeingHitNotify` and
  `EvtBeingHitsCombineNotify` only, `debt.rs` without field 8, and `fall.rs` (042's fall damage).
  World-gadget gains the hate list and `on_creature_died`; the game seam drops `MonsterDied`'s
  loot through `spawn_world_drops`. Corrections from the official 3.4 server and the 7.2 client:
  - `DieInvincible` starts only at the scene entry after a whole-team death
    (`is_all_die_enter_scene`), not on every avatar death; `start_die_invincible` has no caller
    until 032's revive.
  - `DieRecords` keep a death for one second, then prune.
  - Hit reasons follow `getAttackerChangeHpReason`: a gadget owned by a player is `SubAvatar`,
    any other gadget `SubGear`, not `SubAbility`. The type 39 `SubEnvir` case is not built.
  - Kill events carry 042's `HpReason`; there is no separate `DieReason`.
  - Drop owners are the engaged players and the killer, else the world owner. Official drops to
    the players around the death within `KillDropSightRange`, which is not recovered.
  - Official `dropDie` rolls the excel `kill_drop_id` on top of the script `drop_id`; both are
    rolled.
  - Row 1 checks follow `processEvtBeingHitInfo`: a missing defender forwards with
    `critical_rand = u32::MAX`; a defender in transfer or an unknown attacker forwards with
    damage 0.
  - The combined hit notify is forwarded `TO_ALL` whatever its `forward_type`, as official.
  - The 7.2 `EntityFightPropChangeReasonNotify` carries `change_hp_debts` at 11 since 009's field
    audit batch 2, so the debt reason reaches the client beside `paid_hp_debts`.
    `heal_paying_debts` sends no `BEING_HEALED_NTF` entry, since `CombatData` has no typed payload
    for argument 16, and takes no `heal_tag` or modifier id; the caller clears the limit itself.
  - Fall damage omits official's `1 + Actor_FallingDamageRatio` scale, an ability property not
    read yet.
- [11-19-2026] (02:47:38) First review fixes: fall damage hurts on every `LAND_SPEED` entry with
  no repeat check (official `Avatar::setMotionState` case 38), not on `FALL_ON_GROUND`; the
  combined hit notify takes only its first 50 hits; a hit dropped for `NegativeDamage` or
  `OverLimit` is forwarded by the standalone notifies with damage 0; an avatar's death zeroes its
  energy (`setCurEnergy(0, notify)`), the satiation reset waiting on `satiation.rs`; config load
  refuses a `max_hit_damage` that is not a positive number and warns on `recompute_damage`. The
  Design and Tests sections now describe the built API, and 044, 045 and 049 carry a progress
  line on `DieReason` becoming `HpReason`.
- [11-19-2026] (03:02:00) Second review fixes: under a strict `CombatLimits` switch the combined
  hit notify forwards only the 50 hits it took; the Design section's `AcceptedHit`, hit-kill
  attack tag and `BEING_HEALED_NTF` step now match the code.
- [11-19-2026] (04:21:35) 045 knock-on: world-ability now installs `HpDebtHooks::COMBAT` at init,
  so `AddHPDebts`, `ReduceHPDebts` and `HealHP` on an avatar reach `change_hp_debts` and
  `heal_paying_debts` in the game, not only in tests.
- [11-19-2026] (04:23:29) Design, `feat/world-group-challenge-combat`, forwarded notifies as
  official `FightHandler` does them: each decodes, needs the sender in a scene, answers 201 and
  forwards nothing when a vector it checks is not finite (`Vector3::isValid`), then
  `forwardSendPacket` about the entity it names with `should_be_authority` false. Built in a new
  `forward.rs` (not `evt.rs`, which keeps the hit notifies): `EvtAnimatorParameterNotify`,
  `EvtFaceToDirNotify` (face dir), `EvtFaceToEntityNotify`, `EvtSetAttackTargetNotify`,
  `EvtAnimatorStateChangedNotify` (pos), `EvtRushMoveNotify` (velocity, pos, attack target pos,
  rush to pos), `EvtBulletHitNotify` (hit point, hit normal; `forward_peer` is the peer set),
  `EvtBulletDeactiveNotify` (disappear pos), `EvtBulletMoveNotify`, `EvtAvatarEnterFocusNotify`,
  `EvtAvatarUpdateFocusNotify` (focus forward), `EvtAvatarExitFocusNotify` (finish forward),
  `EvtEntityStartDieEndNotify` and `EvtDoSkillSuccNotify` (forward vector; about its caster only
  when the caster is an avatar). Corrections to the plan from official 3.4:
  `EvtAiSyncSkillCdNotify` is never forwarded (it feeds the AI skill CD cache, which nothing reads
  yet, so it is not handled);
  `EvtEntityStartDieEndNotify` emits nothing; `EvtDoSkillSuccNotify`'s `SkillEvent` (watchers,
  for any skill but the avatar's first) waits for a consumer, as do the `is_server_cache` animator
  parameter cache and the monster's cached attack target. Unit tests: forwarding by type about the
  named entity, a non-finite vector forwarding nothing, the bullet hit's peer, the skill notify's
  caster, a sender outside any scene. In-game check on `forward.rs`. Still open from the brief,
  listed in the report: `buff.rs`, `share_cd.rs`, `recompute.rs`, `element.rs`, `ShieldAbsorbed`.
- [11-19-2026] (04:34:45) Built as designed in `forward.rs` (registered by `forward::register`),
  with tests `a_forwarded_notify_goes_by_its_type_to_the_viewers_of_its_entity`,
  `a_notify_with_a_non_finite_vector_is_not_forwarded`,
  `a_bullet_hit_for_a_peer_goes_to_that_peer_alone`,
  `a_skill_notify_is_about_its_caster_only_when_the_caster_is_an_avatar` and
  `a_forwarded_notify_from_a_player_outside_any_scene_is_dropped`; two in-game checks on the
  crate index, unticked. As in 039, an entity id the scene does not know forwards about no
  creature (the whole scene) where official uses the sender's current avatar's viewers.
- [11-19-2026] (05:09:16) Review fixes on `feat/world-group-challenge-combat`: official
  `onEntityAiSyncNotify` sends the notify whole to every other player in the sender's scene
  (`Scene::notifyAllPlayer` with the sender excluded), now built in `forward.rs` with its alert
  sets left out; `EvtEntityRenderersChangedNotify` and `AnimatorForceSetAirMoveNotify` are
  forwarded too (official `forwardSendPacket` about `entity_id`), the renderer `is_server_cache`
  store left out like the animator parameter cache. The protocol now maps the 7.2
  `EvtAnimatorStateChangedInfo` state hash, normalized time, face angle, force sync and layer, every
  `EvtRushMoveInfo` field and `EvtBulletHitNotify`'s `single_bullet_id` and `hit_entity_id`, so
  those reach 7.2 peers; the 7.2-only `ref_pos`, `ref_id`, `sync_type` and the unnamed animator
  fields still do not (007). The Design section describes `forward.rs`. Not reached from the
  brief: `buff.rs` and `share_cd.rs` (their `BuffRow`, `ShareCdRow` and save fields are this
  plan's own work; nothing produces their inputs yet: player-core's `AddServerBuff` and
  `DelServerBuff` have no executor and 045's `AvatarShareCDSkillStart` action is unregistered),
  `recompute.rs`, `element.rs` and `ShieldAbsorbed`.
- [11-19-2026] (05:44:32) Final review fixes on `feat/world-group-challenge-combat`: the protocol
  maps the 7.2 `AiSyncInfo` flags (`has_path_to_target` 10, `is_self_killing` 12) and the seven
  `EvtAvatarEnterFocusNotify` flags the 7.2 client sends, recovered from its AI sync filler and
  enter focus sender, and marks `EntityAiSyncNotify.local_avatar_alerted_monster_list` as entity
  ids (official looks each up as a scene entity), so mixed 7.2 and 6.5 to 7.0 worlds shift them.
  `EvtAvatarSitDownNotify` and `EvtAvatarStandUpNotify` now go to the whole scene, sender
  included, as official `notifyAllPlayer`; the sit-down watcher trigger and the chair id are not
  built (no reader). Correction to the earlier lines: a forwarded copy carries only the fields
  both base and the receiving version map, so a copy is not whole; the Design section lists the
  gaps, of which the 6.5 to 7.0 ones (AI sync and focus flags, rush targets, animator state hash,
  layer and force sync) wait on recovery in those clients.
- [11-19-2026] (04:51:14) Revive built on `feat/world-combat-revive`, in `revive.rs`: `LastDeath` (die type and
  murderer, official `die_type_` and `murderer_entity_id_`, the die type saved as field 3),
  `ReviveRules` from the two HP percent constants, `is_all_dead`, `team_death`, the entry revive on
  041's `InfoHooks::joined` (official `initEnterSceneAvatar`: the no-hurt cut, else every avatar at
  `CONST_VALUE_HURT_REVIVE_HP_PERCENT`, silent, marking `AllDiedEntry`), `take_all_died_entry` for
  032's `start_die_invincible`, `ReviveAfterDie` with `mark_revive_after_die` (045's `ReviveAvatar`)
  and `after_die_animation` (official `procAfterAvatarDie` up to its choice). Not built:
  `clearAllModifier` (044), `isBanRevive` (roguelike), the drown and abyss `allAvatarDie` callers.
  Not run in-game.
- [11-19-2026] (05:43:04) Revive review fixes: an entry with no field avatars marks no
  `AllDiedEntry` (official returns on a null appear avatar); `LastDeath.murderer` follows official
  `getDieInfoFromAttacker` (a monster is itself, a gadget its owner through the new `KillHooks`
  that world-gadget fills, anyone else none) and a gadget with an owner kills as `KillByMonster`.
  Not built: `initEnterSceneAvatar`'s appear avatar swap (a dead current avatar after the entry
  revive becomes the first living one), which needs 057's switch since `ActiveTeam` has one
  writer; until then a multi-avatar team whose current avatar died keeps it dead on the field.
- [11-19-2026] (05:58:48) Second revive review fixes: an avatar's die type follows official
  `Avatar::onDie` for every reason, so a lethal `LoseHP` or other kill by a monster or gadget takes
  `KILL_BY_MONSTER` or `KILL_BY_GEAR` from the attacker, and a fall, drown, abyss or GM death is
  forced and names no murderer. The Design section now shows `KillHooks`.
- [11-19-2026] (06:24:30) Team death wired on `fix/game-revive-team-switch`, against official 3.4.
  `AfterDie::OthersAlive` carries the first living field avatar in slot order (official
  `replaceWithAliveAvatar`), which the seam fields. The entry revive now does
  `initEnterSceneAvatar`'s appear avatar swap: a dead current avatar gives way to the first
  living one straight away, or, when the no-hurt cut leaves the current one dead, to the last one
  the cut left alive (official assigns in a loop with no break there); a team revived at the hurt
  percent keeps its current avatar. The swap goes through the new `ReviveHooks::set_current`,
  which the seam fills with 057's `replace_current`, and world-scene's `join_scene` moves the
  field's current avatar to match before the burst. Not built: `last_avatar_die_time_`, which
  nothing reads yet.
- [11-19-2026] (06:41:21) Review fixes on `fix/game-revive-team-switch`: `is_all_dead` is removed,
  since `after_die_animation` takes its answer from the first living field avatar and nothing else
  called it. The in-game checks that waited on 057's switch and `is_point_unlocked` drop that
  precondition, and the seam's whole-team revive check expects the nearest unlocked waypoint.
- [11-19-2026] (07:10:11) Final review fixes on `fix/game-revive-team-switch`: the entry revive
  now tops stamina up as official `initEnterSceneAvatar` does after any entry with a dead current
  avatar, to `CONST_VALUE_HURT_REVIVE_HP_PERCENT` of `StaminaRecovery::limit` with temporary
  stamina counted, through `change_stamina` and the new `StaminaReason::Revive`. The living pick
  is now tested with the dead current avatar past slot 0, so the first living one before it wins.
  Not run in-game.
- [11-19-2026] (06:50:49) Built on `feat/world-combat-server-buffs` as the Design section says:
  `BuffExcelConfigData` and the relive and server buff ops in 017's tables, `buff.rs` (own and team
  buffs, the three stack types, the group delete, game clock expiry, the team, leave scene and
  entry rules, the appear info and life state notify lists), `satiation.rs` (reset on an avatar's
  death) and their save fields 5 to 7 and 2 in `AvatarCombatStateCompBin`. 055's dishes reach them
  through the game seam. Still not built: `CreatureBuffComp`, the `AddServerBuff` and
  `DelServerBuff` intent executors (nothing requests them), 044's `META_MODIFIER_CHANGE` call to
  `record_modifier_added`, the login `AvatarInfo` satiation props and `FullSatiationEvent`.
- [11-19-2026] (07:18:32) Server buff review fixes: a leave scene team buff now leaves every
  avatar's copy (041 takes the avatars off the field before `LeftScene`), the pending modifier set
  is saved and restored as official `onadded_avatars_list` (field 3 of `ServerBuffBin`), a loaded
  satiation decays from the first scene entry as official `Avatar::init` and is saved refreshed,
  and the combat state is encoded again on every snapshot while a buff or satiation time runs.
- [11-19-2026] (09:54:34) Second server buff review fixes: a team buff keeps its own pending guid
  list as official `onadded_avatars_set_`, so an avatar swapped off the field and back gets its
  copy back pending and the save lists it; a decayed satiation is written back by a game clock
  timer, so the combat state stops being encoded again once it reaches zero.
- [11-19-2026] (11:28:41) 044's `META_MODIFIER_CHANGE` call to `record_modifier_added` is built
  (`fix/m3-followups`): world-ability's `meta.rs` calls it with the change's `server_buff_uid`
  once the modifier applied, so a buff's copy stops being pending. The rest of the "Still not
  built" list above stands.
- [11-19-2026] (11:44:10) Design on `fix/world-combat-small-gaps`, from official 3.4:
  - `attacker_reason` follows `getAttackerChangeHpReason` whole: an avatar is `SubAvatar`, a
    monster `SubMonster`, a gadget of type 39 (`Lightning`) `SubEnvir`, any other gadget takes its
    owner's kind (avatar `SubAvatar`, monster `SubMonster`), and the rest `SubGear`. A
    player-owned gadget with no owner is `SubGear`, since official reads only `getOwner`.
    `KillHooks` gains `gadget_type`, which world-gadget fills with `GadgetType::code`. Tests
    `a_lightning_gadget_attacks_as_the_environment`, `a_gadget_attacks_as_its_owners_kind`.
  - Fall damage is scaled by `max(0, 1 + Actor_FallingDamageRatio)`, as official
    `Avatar::setMotionState`. The prop is a `Sum` pile with default 0 (official
    `defineActorProperty`); world-ability keeps it in its piles beside the fight prop ones and
    writes its value to world-combat's new `FallingDamageRatio` component, as it writes
    `HpGuards.hp_threshold_ratio`. Tests `a_falling_damage_ratio_scales_the_hurt`,
    `a_falling_damage_ratio_of_minus_one_or_less_takes_no_hp`, and world-ability's
    `a_falling_damage_ratio_property_lands_on_its_entity`. In-game check on `fall.rs`.
- [11-19-2026] (12:05:30) Built as designed above on `fix/world-combat-small-gaps`; the tests were
  seen failing first. A `Lightning` gadget's hits and late hits now count as `SubEnvir`, and a
  gadget owned by a monster as `SubMonster`. The `fall.rs` in-game check uses Shikanoin Heizou's
  burst, one of the 7.2 modifiers that set the prop to -1. Not run in-game.
- [11-19-2026] (12:40:00) Review fixes on `fix/world-combat-small-gaps`:
  `a_falling_damage_ratio_of_minus_one_or_less_takes_no_hp` starts at half HP, so it fails with
  the `max(0)` clamp removed (seen); the module map, Tests lists and In-game checks now carry
  `FallingDamageRatio`, the `SubEnvir` and fall ratio tests and the Heizou burst check.
- [11-19-2026] (15:08:08) Design, `feat/world-combat-recompute`, `recompute.rs` from official 3.4
  `Creature::onBeingHit`, `AttackResult::fromClient` and their helpers:
  - `CombatLimits` gains `recompute_damage` (off by default); config load copies it in and no
    longer warns. With it on, `take_hit` replaces an `Apply` hit's damage with
    `recompute::server_damage` and writes it and `is_crit` into the forwarded info, as official
    `processEvtBeingHitInfo` does after `onBeingHit`. Mixin side effects run in the handler, as
    official, so `server_damage` takes `&mut World` (the plan's `&World` cannot run them).
  - `server_damage(world, ctx, attack, hit) -> Option<Recomputed { damage, critical }>`. `None`
    keeps the client number (row 10) with a `debug!` per ability; a weapon or massive entity
    defender keeps it too (official). The attack config comes from 044's site through
    `DamageHooks.attack`, which world-ability fills; world-combat cannot read abilities.
  - `None`, so the client number, also for every attack 7.2 hides an input of: an anim event attack
    (7.2 does not map `hashed_anim_event_id`), a gadget damage action (`use_gadget_damage_action`),
    `TriggerAttackTargetMapEvent` (`target_type`), a `canHitHead` attack (`hit_pos_type`), a Fire,
    Water, Ice, Grass or Electric attack (their amplify and overdose reactions read
    `amplify_reaction_type` and `addhurt_reaction_type`, mapped at 1612 and 592 since R7 but not yet
    read here; the amplify elements are read from `ConfigGlobalCombat.elemAmplifyDamage`, overdose
    is official's Grass and Electric), a level element ability (its reaction critical reads server
    dynamic values, not modelled), an `ignoreAttackerProperty` attack whose `attackTag` is a
    reaction (`attacktagToElementreactionDictionary`, same reason), and an attacker or defender
    without a level, and a `bulletWane` attack (its wane reads `bullet_fly_time_ms`, unmapped in
    7.2). `create_count` is unmapped too and reads 0, so a mixin's modification applies to the hit
    that ran it.
  - The formula, step by step as official: owner (`canBeModifiedBy` `Owner` or `OriginOwner`)
    then attacker `onHittingOther` mixins and their `ModifiedAttack` merge, defender
    `onBeHittingOther`; `calcElementRatio` (attacker `X_ADD_HURT`, defender `X_SUB_HURT` through
    `calcReduceDamageRatioByDefenseRatio`, `Actor_XMuteHurtDelta` above 0 mutes); true damage is
    `max(0, 1 - mute) * damage_extra`; otherwise the defense
    `max(0, CUR_DEFENSE * clamp(1 - ignore ratio, 0, 1) - ignore delta)`, with
    `ignoreAttackerProperty` `max(0, C / (defense + C)) * (1 - mute) * (damage_extra * (1 -
    defense elem ratio)) * attenuation`, else `1 - defense / (level * A1 + defense + B1)`, level
    suppression (`LevelSuppressExcelConfigData` by `attacker level - defender level`, both
    capped at 80, 0 under `ignoreLevelDiff`; a row whose player flags do not fit the avatar sides
    falls back to row 0), base `damage_extra + CUR_ATTACK * damagePercentage`, times
    `max(0, attack elem ratio + 1 + damagePercentageRatio + ADD_HURT - SUB_HURT)`, times
    `max(0, 1 - defense elem ratio)`, the wane, defense, level and attenuation
    (`AttackAttenuationExcelConfigData.damageSequence` by `attack_count`) factors and `1 - mute`; the critical roll `xorshift32(hash) % 10000` against
    `10000 * clamp(CRITICAL + bonus - ANTI_CRITICAL, min, max)` (`CONST_VALUE_CRITICAL_LIMIT`),
    the hash xoring attacker and defender ids, `attack_timestamp_ms`, the hit point's three float
    bits (a zero skipped) and `attack_count`; then `(1 - attack rock ratio - defense rock ratio)
    * (critical hurt + 1) * damage` (`Actor_ElemAttackByRockRatio` and
    `Actor_ElemDefenseByRockRatio`, read for any element but Rock, as official); under 0.0001 is
    0, else at least 0.01; the defender's `onBeingHit` mixins (clamp setup); times
    `1 + amplify` (0 for every attack that reaches here); capped at 9,999,999; the
    `ClampDamageReceivedMixin` clamp; `A1, B1, C` from `CONST_VALUE_DEFENSE_RESIST_RATIO`. A
    server number more than 0.01 from the client's logs `debug!` with both.
  - Data: resources' ability area gains `LevelSuppress` (by `level`), `AttackAttenuations` (by
    `group`) and the two `ConfigGlobalCombat` reaction tables; the consts are read where used.
    Ability props: world-ability keeps the mute and rock ratio piles beside the fall ratio and
    writes them to world-combat's new `DamageProps` component. Avatars carry no world level, so
    `DamageHooks.avatar_level` is filled by the game seam from player-core's `AvatarCore`.
  - Not built: `server_damage_matches_traced_hits` (no gate trace of a 7.2 session; this run may not
    start the client), the shield damage side (below, 045), the anti-cheat damage log.
  - Tests: `recompute.rs` `defense_factor_matches_hand_values`,
    `level_suppression_follows_the_table`, `the_critical_roll_matches_the_official_hash`,
    `a_normal_hit_follows_the_official_formula`, `a_true_damage_hit_is_its_damage_extra`,
    `an_elemental_hit_keeps_the_client_damage`; `hit.rs` `recompute_off_applies_the_client_damage`,
    `recompute_on_applies_the_server_damage`,
    `a_weapon_defender_keeps_the_client_damage_under_recompute`,
    `an_unresolved_site_keeps_the_client_damage_under_recompute`. In-game check on `hit.rs`,
    reworded to a physical skill hit, with how to turn the switch on.
- [11-19-2026] (16:40:00) Built on `feat/world-combat-recompute`, as the 15:08:08 design:
  `recompute.rs` (`server_damage`, `DamageHooks`, `AttackConfig`, `HitCalc`, `DamageClamp`,
  `DamageProps`), `CombatLimits.recompute_damage` and the `take_hit` write of the server number
  and `is_crit`; the game copies the switch from `[game.combat]` (no more warning) and fills
  `DamageHooks.avatar_level` from `AvatarCore`. `server_damage` takes no `ctx` (nothing reads
  it). A hit from a dead attacker (its die record only) keeps the client number, and so does an
  element official's `calcElementRatio` has no props for (`Frozen`, `AntiFire`). The rock ratio
  factor applies on both non-true paths, as official. The floor-and-clamp helper
  `clamp_received` got its own test, `a_clamp_received_caps_at_its_hp_ratio`. Tests written
  against `todo!()` stubs and seen failing first: the defense, level, critical, normal and true
  damage tests and `recompute_on_applies_the_server_damage`; `an_elemental_hit_keeps_the_client_damage`,
  `a_clamp_received_caps_at_its_hp_ratio` and the three hit.rs keep-the-client tests passed
  before their code was stubbed (they guard paths written with the stubs). Not built:
  `server_damage_matches_traced_hits` (no gate trace of a 7.2 session), the anti-cheat damage log.
  In-game check on `hit.rs` not run (this task may not start the client).
- [11-19-2026] (18:30:00) Review fixes on `feat/world-combat-recompute`: `server_damage` reads the
  element from `attack.element_type` and keeps the client number for an unknown code, as official
  `calcElementRatio` has no props for it; every `None` from it or `DamageHooks.attack` logs a
  `debug!` naming the ability and the reason (per hit, not once per ability). `HitCalc` gains
  `client_damage`, `damage` (official `server_damage` as the defender's `onBeingHit` mixins see
  it, which `MonsterDefendMixin` zeroes) and `unresolved` (045's 18:30:00 entry). The
  `OriginOwner` walk stops after 10 owners as official `findTopOwner` (test
  `the_origin_owner_walk_gives_up_past_ten_owners`, seen failing with the cap raised).
- [11-19-2026] (16:14:00) Second review fixes: the `None`s 18:30:00 left silent now log too (a hit
  without an attacker, a weapon or massive entity defender, no `DamageHooks.attack`, and each
  site lookup in world-ability: no ability identifier, an attacker out of scene, an unresolved
  caster, an ability the caster does not hold).
- [11-20-2026] (02:31:16) `EvtDoSkillSuccNotify`'s `SkillEvent` is built: `forward.rs` emits `SkillSucceeded`
  for an avatar caster, read by the quest `SKILL` content through the game seam (which drops the
  normal attack). `zero_energy` is public for the quest element change.
- [11-20-2026] (06:16:07) Built on `fix/game-world-revive-life-state`, from official 3.4: the
  entry revive told the client nothing, so after a whole-team revive the 7.2 client kept the party
  greyed out and ignored input. Official `initEnterSceneAvatar` pushes every avatar its no-hurt
  cut touches, and every avatar again when it revives the team at the hurt percent, onto
  `refresh_avatar_vec`; `playerEnterScene`, after `playerEnter` and its burst and before
  `SceneInitFinishRsp`, sends each one `notifyProp(CUR_HP)` (`EntityFightPropUpdateNotify` to the
  owner for the current avatar, `AvatarFightPropUpdateNotify` for the rest) and then an
  `AvatarLifeStateChangeNotify` to the owner with the guid, the current life state and the server
  buffs. No `LifeStateChangeNotify`. `revive_on_entry` keeps the list on the player as
  `EntryRefresh`; a `SceneInitFinished` route sends it, since routes settle after the burst and
  before the response. Tests `an_all_dead_entry_tells_the_owner_each_revived_avatar_after_the_burst`,
  `a_no_hurt_entry_tells_the_owner_every_avatar_the_cut_touched` and
  `an_entry_that_fields_a_living_avatar_tells_nothing_after_the_burst`, seen failing first; the
  wiring stays the seam's in-game check. The dungeon revive already notifies through `revive`, as
  official `revivePlayer`. Not built: `clearAllModifier` on the revived avatars (044). Not run
  in-game.
- [11-20-2026] (10:46:40) Design for `SceneEntityDrownReq` on `feat/world-combat-entity-drown`,
  from official 3.4 `SceneHandler::onSceneEntityDrownReq`: no current scene answers `FAIL`, an id
  not in the player's current scene `ENTITY_NOT_EXIST`, anything but a monster (avatar, gadget)
  `SUCC` with nothing done, a boss `SUCC` with nothing done (official `logAbnormalDie`), any other
  monster `SUCC` after `kill` under `SubDrawn` (a dead one is left alone, limbo can hold it). The
  `Rsp` carries only `retcode`, as official. `drown.rs` registers the request; the boss test is a
  new `KillHooks::monster_is_boss`, which the seam fills from world-gadget's `Monster`. The
  despawn with `VISION_DIE` is world-gadget's death pipeline on `CreatureDied`, so the handler
  never despawns. Tests: the monster dies with `DRAWN`, a second request kills nothing, an id of
  another scene is refused, avatars, gadgets and bosses are left alone, no scene fails. In-game:
  a monster drowned in deep water dies and the gate stops logging 1724.
- [11-20-2026] (10:50:56) `SceneEntityDrownReq` built as designed above: `drown.rs`, the
  `KillHooks::monster_is_boss` field, and the seam's fill in `revive.rs`. Tests
  `a_drowned_monster_dies_with_the_drown_die_type`,
  `a_second_request_for_a_dead_monster_kills_nothing`,
  `a_monster_of_another_scene_is_refused_as_not_existing`, `an_avatar_or_a_gadget_is_left_alone`,
  `a_boss_is_left_alone` and `a_player_outside_any_scene_fails`, seen failing on a `todo!()` first.
  The 7.2 request in 009's golden bytes (its test, entity id `0x1000_0601` at the 7.2 shift of 27)
  names a monster, so killing it is what ends the resends. `SceneEntityDrownRsp` has no 7.2 cmd
  id, so the gate drops the answer for a 7.2 client until 009 maps it. Not built: official's
  `VISION_DIE` for a monster found already dead (world-gadget's death pipeline despawns it on
  `CreatureDied`), and the avatar's drowning, official `Avatar::changeStamina` calling
  `allAvatarDie(PLAYER_DIE_DRAWN)` when a swimming avatar's stamina reaches zero. Not run in-game.
- [11-20-2026] (11:13:08) Review fixes for `SceneEntityDrownReq`: a monster without HP (its props
  failed at spawn) is now despawned with `DIE`, as official removes every non-boss, non-limbo
  drowned monster (`a_monster_without_hp_leaves_the_scene`); the pack test
  `a_drowned_hilichurl_dies_and_a_drowned_boss_lives` runs the request through the seam's real
  `monster_is_boss`; the Kills design block names the new field. The resends are expected to end
  once the monster disappears and `SceneEntityDrownRsp` is mapped for 7.2 (009), not the kill
  alone as the line above said; unverified in-game. The avatar check in world-combat's index waits
  on drowning killing the whole team. Not run in-game.
- [11-20-2026] (11:29:21) Second review fix for `SceneEntityDrownReq`: a drowned monster without
  HP now goes through `on_killed` (`CreatureDied` under `SubDrawn`) instead of a bare `DIE`
  despawn, so world-gadget's pipeline raises `MonsterDied` and the group events, takes its weapons
  and summons, and frees its group slot, as official runs every drowned monster through
  `Creature::onDie`. Test `a_monster_without_hp_goes_through_the_death_pipeline`, seen failing
  first. The monster check in world-combat's index now waits on 009 mapping
  `SceneEntityDrownRsp`. Not run in-game.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`): `SceneEntityDrownRsp` is
  mapped to 21549 (`entity_id` 10, `retcode` 4) by elimination, not from a client reader: of the six
  7.2 commands holding only an entity id and a retcode, 3800 and 20461 are other messages and 26119,
  1003 and 28220 have readers. The client registers no reader for the response (nor did 6.7), so
  sending it cannot end the 1724 resends; only the monster's death or despawn can. The monster
  drown check in world-combat's index should not wait on this mapping. The 1724 in-game check now
  drowns a hilichurl near Starfell Lake, since the golden entity was a monster. Not run in-game.
- [11-20-2026] (11:39:24) Design for the avatar's drowning on `feat/world-combat-stamina-drown`,
  from official 3.4 `Avatar::changeStamina` and `PlayerAvatarComp::allAvatarDie`: the Team
  drowning block under Kills. Tests: stamina reaching zero in a swim state drowns every field
  avatar with HP kept and `LastDeath` `DRAWN`, zero stamina on land kills nobody, an already dead
  team is not drowned again. In-game: swim until stamina runs out; the team drowns and reloads
  at the shore.
- [11-20-2026] (11:44:09) The avatar's drowning built as the 11:39:24 design: `drown_team` in
  `kill.rs`, `change_avatar_stamina` in `stamina.rs` for the motion change (now charged after the
  new state is kept, a zero cost included), the swim dash tick and the step request, and
  `set_dead_keeping_hp` in `life.rs`. `on_killed` sets an avatar's `StaminaMotion` back to
  `STANDBY`, as official `Avatar::onDie`. Tests `a_team_already_dead_is_not_drowned_twice`,
  `stamina_running_out_while_swimming_drowns_every_field_avatar`,
  `stamina_running_out_on_land_kills_nobody` and `swimming_in_with_no_stamina_drowns_at_once`,
  seen failing on `todo!()` stubs first. The avatar check moved from `drown.rs` to `stamina.rs`
  in world-combat's index; the three drown revive checks lost their "once" condition. Not wired:
  world-ability's `deductStaminaHandler` (official passes `is_swim` as `is_force_zero_die`) and
  the console's GM stamina change, which official also routes through `Avatar::changeStamina`.
  Not run in-game.
- [11-20-2026] (12:06:22) Review fixes for the avatar's drowning: `drown_team` sets the die
  type `DRAWN` in its context, as official `allAvatarDie` does, so `Life`, both life state
  notifies and `AvatarDied` carry it; an avatar saved dead keeps its saved HP on load (042),
  as official `Avatar::fromBin`; `a_team_already_dead_is_not_drowned_twice` now drowns a living
  team twice; `change_avatar_stamina` takes `force_zero_die` and is exported, its world-ability
  and console callers left as a task. Tests `a_forced_zero_die_cost_drowns_the_team_on_land` and
  `an_avatar_saved_dead_stays_dead_with_its_saved_hp`, seen failing first. The avatar drown
  check no longer watches 1724; the monster drown check does. Not run in-game.
- [11-20-2026] (12:20:30) Second review: a test that drowning leaves a monster-killed team's
  `LastDeath` as it was (seen failing without the empty-team return), the Tasks item names all
  four other `Avatar::changeStamina` callers, and a relog-after-drowning check is on the
  `props/init.rs` entry. Not run in-game.
- [11-20-2026] (13:41:51) The four other `Avatar::changeStamina` callers routed through
  `change_avatar_stamina` on `fix/world-ability-stamina-and-own-mp-detail`, each checked against
  official 3.4: `deductStaminaHandler` with its `AbilityActionDeductStamina.is_swim`, the
  `AbilityCostStaminaMixin` cost with its `AbilityMixinCostStamina.is_swim`, the skill start cost
  and the console's persist stamina set with `false` (on the current avatar, `change_stamina`
  without one). world-ability's helper now calls world-combat's; `ReviveStamina` stays on
  `change_stamina`, as official `reviveStaminaHandler` calls `changeCurStamina`. A zero mixin or
  skill start cost now runs the drown check, as official, where the helper skipped it before.
  Tests `a_swim_deduction_that_empties_stamina_drowns_the_team`,
  `a_land_deduction_that_empties_stamina_drowns_nobody`,
  `a_swim_cost_that_empties_stamina_drowns_the_team`,
  `a_skill_start_that_empties_stamina_drowns_nobody` and
  `a_gm_stamina_of_zero_drowns_a_swimming_team`, seen failing on `todo!()` stubs first. In-game
  check on world-ability's `src/exec/mixins/` entry. Not run in-game.
- [11-20-2026] (15:40:59) Review fixes on `fix/world-ability-stamina-and-own-mp-detail`: a deduction or
  mixin cost whose payload does not decode changes no stamina (official stops on a failed
  `ParseFromString`), tests `a_deduction_whose_payload_did_not_decode_is_refused` and
  `a_cost_whose_payload_did_not_decode_is_refused` seen failing first; land guards
  `a_land_cost_that_empties_stamina_drowns_nobody` and `a_gm_stamina_of_zero_on_land_drowns_nobody`
  added. The console's persist stamina check is unticked again, since its code changed. 034, 045
  and the indexes now name `change_avatar_stamina`.
- [11-20-2026] (16:14:59) Design on `feat/world-combat-element-share-cd`, from official 3.4
  `onCombatInvocationsNotify`, `metaHandleUpdateElementReaction` and `PlayerShareCDComp`, written
  into the Design, Persistence and Tests sections above: rows 4 and 17 of the route table,
  `element.rs`, `share_cd.rs` generalised to 7.2's `maxChargeNum`, the `world-combat/share-cd`
  part and field 8. Changes from the earlier design: rows 0 and 16 get no handler (039 already
  drops them, as official's `default`), so `being_healed_entries_are_dropped` is not written;
  `ElementAura` keys a raw modifier id (044's ids stay in world-ability); a share charge keeps its
  `coolDownList` index and starts in player time, as official `updateShareCD`, not scene time.
- [11-20-2026] (16:24:32) Built on `feat/world-combat-element-share-cd` as the 16:14:59 design:
  `invoke.rs` (`SkillAnchor` in the authority info, `AttackTarget`), `element.rs`, `share_cd.rs`
  with `ShareCdBuffer`, 017's `ShareCdRow` (the fixture pack gains `ShareCDExcelConfigData.json`;
  the 7.2 pack test pins 28 rows, 20081 the only real time one, 20050 two charges), field 8 through
  `SavedHpDebts`, and 044's meta row 20 calling `record_reaction`. `HpRatioChanged` now
  carries `old_hp`, `cur_hp` and `max_hp` for 049's `hp_drop.rs`. Every new test was seen failing
  on a `todo!()` stub or the unwired row first. Not built: `AllShareCDDataNotify` (no client this
  server speaks to maps it), the `cd_token`, 045's `AvatarShareCDSkillStart` executor (the only
  caller of `check_share_cd` and `update_share_cd`), 044's `ElementAura` writer and the config
  `elementType` it needs, the mist trial reaction stats, and the golden hits. In-game checks
  on `invoke.rs` and `persist.rs`, not run; `element.rs` and `share_cd.rs` have nothing a client
  shows until those callers exist.
- [11-20-2026] (17:04:33) Review fixes on `feat/world-combat-element-share-cd`: the standalone
  `EvtSetAttackTargetNotify` caches its target through `cache_attack_target` before forwarding, as
  official `onEvtSetAttackTargetNotify` (test
  `a_standalone_attack_target_is_cached_on_the_monster_and_forwarded`); a non-finite skill anchor
  is not stored (`a_non_finite_skill_anchor_is_not_stored`); both seen failing first. The element
  test's out-of-scene case is now a monster without `InScene`, so only the scene guard stops it.
  `SceneMonsterInfo.attack_target_id` is left to world-gadget.
- [11-21-2026] (01:05:00) Fix from an in-game report: grass a co-op player set on fire burned
  only for that player, since `MassiveEntityElementOpBatchNotify` had no handler. `forward.rs`
  now sends it to the whole scene as official `onMassiveEntityElementOpBatchNotify`, dropped when
  its durability or a shape vector is not finite. Official stamps a per-scene `op_idx` first; the
  7.2 mapping has no field for it, so the notify goes out as the client sent it.
- [11-21-2026] (06:55:00) In-game: in co-op the guest's Amber set the host's grass on fire and both
  clients showed it burning, with `MassiveEntityElementOpBatchNotify` sent to both; the
  `forward.rs` check is ticked.
- [11-21-2026] (04:12:34) `del_all_buffs` added on `feat/feature-tower-abyss` for 050's tower
  levels (official `delAllBuffs`: the team buffs cleared, then each field avatar's buffs deleted
  with a `DEL` notify apiece; an off-field avatar keeps its own buffs). Test
  `deleting_all_buffs_clears_the_team_and_every_field_avatar`.
- [11-21-2026] (13:25:11) `CreatureHurt` added on `fix/script-world-gadget-element-monuments`
  (official `Creature::doHurt`, which runs at zero damage too): `take_hit` also queues a
  `NoDamage::Guarded` or `DefenderDead` hit on a defender not `LifeState::Dead` (lock-HP and
  prop-less gadgets, every elemental monument), and `apply_pending_hits` skips only a dead
  defender, damages a living one above 0, then emits `CreatureHurt` for 053's `OnBeHurt`.
  Tests `a_guarded_or_prop_less_defender_is_hurt_without_damage` and
  `a_damaging_hit_is_hurt_after_its_damage_and_a_dead_defender_is_not`, each seen failing first.
- [11-21-2026] (21:58:07) `del_team_buff_id` (official `delTeamBuff` for one id) added on
  `feat/script-dungeon-tower-bindings` for 050's tower team change, which puts the immediate pick
  on again.
- [11-22-2026] (11:06:04) Task boxes synced with main: the `kill.rs` task ticked
  (`crates/open-shen-world-combat/src/kill.rs`, `team_death` in `revive.rs`). Left open: the
  traced 7.2 golden hits for `server_damage_matches_traced_hits`. Docs only.
- [11-22-2026] (20:31:51) `drown_team` became `all_avatar_die(world, player, reason)`, official `allAvatarDie`
  for any no-hurt die type, with `FAIL` when no current avatar is in a scene; the abyss callers
  are built: 039's `AvatarOutOfBounds` (answered in `kill.rs`) and 050's `DungeonPlayerDieReq`.
  Tests: the abyss death keeps each avatar's HP and sets `LastDeath` `ABYSS`; no current avatar in
  a scene fails. Not run in-game.
- [11-23-2026] (02:26:23) Chairs built on `feat/world-avatar-lock-chair`, in `chair.rs`, against
  official 3.4: the 7.2 client's `EvtAvatarLockChairReq` had no handler, so it never got its
  `EvtAvatarLockChairRsp` and the avatar never sat (quest 398's seat by Amber). The lock answers
  with the chair, position and current avatar; outside co-op it always succeeds and holds
  nothing, in co-op a chair a current avatar in the scene holds is `FAIL`, else held for three
  seconds or until the sit-down. The sit-down and stand-up set and clear the chair before going to
  the whole scene, and are dropped without a current avatar. Not built: the sit-down watcher
  trigger, the matched dungeon team's co-op mode. The 7.2 request's unnamed field 11 is not
  mapped. Not run in-game.
- [11-24-2026] (02:53:20) On `feat/proto-v72-m8-recovery-r2`: `AcceptedHit` and
  `CreatureDamaged` carry `critical` (the hit's `is_crit`, or the recomputed one), for 061's
  critical damage record. Constructors in world-ability, world-gadget and world-group tests
  updated. No new check here; 061's record carries the in-game item.
- [11-24-2026] (07:39:58) On `feat/world-ability-skill-cooldowns`: `share_cd.rs` gains
  `clear_share_cd` for 045's `ClearShareCD`; 045's `AvatarShareCDSkillStart` now calls
  `check_share_cd` and `update_share_cd`. In-game checks are on 045's entries.
- [11-24-2026] (10:52:00) M8 server-side reactions on `feat/world-combat-server-reactions`:
  `reaction.rs` resolves each hit's attack tag through official's 26-tag map to its source's
  player and emits `WatchedReaction` after the damage; `HitSource` carries the hit's ability onto
  `CreatureDamaged`, `HpChange` and `AvatarDied`. Not built: the Melt and Vaporize amplify half
  (7.2 maps no `amplify_reaction_type`, client recovery). Tests seen failing on `todo!()` first;
  in-game checks on the `reaction.rs` entry, unticked.
- [11-24-2026] (14:40:03) M8 recovery batch R7 (`feat/m8-recovery-r7`): 7.2 maps
  `amplify_reaction_type` at 1612 and `addhurt_reaction_type` at 592. The 7.2 client's hit to
  proto copy writes them as a pair right after the hit effect result and before
  `bullet_fly_time_ms`, the place the 5.8 client's copy writes the two named fields, in that
  order; official 3.4 `fromClient` reads them in the same order. Built: the protocol mapping with
  its golden test, `HitSource.amplify_reaction` and the Melt and Vaporize branch of
  `reaction::resolve` (design item 4). Tests seen failing first. In-game check on the
  `reaction.rs` entry (achievement 82034), unticked. `server_damage` still keeps the client
  number for elemental attacks; reading the two fields there is a follow-up.
- [11-24-2026] (23:40:00) M8 recovery batch R8 (`feat/m8-recovery-r8`):
  - 7.2 maps eleven more `AttackResult` fields, from the 7.2 client's `AttackResult` reader and its
    hit to proto copy and back: `target_type` 1900, `hashed_anim_event_id` 155,
    `element_durability_attenuation` 1384, `use_gadget_damage_action` 938,
    `gadget_damage_action_idx` 975, `element_amplify_rate` 409, `is_resist_text` 1847,
    `mute_element_hurt` 1826, `endure_delta` 801, `resolved_dir` 8 and `bullet_fly_time_ms` 1496,
    each with a golden test. The reader gives each number its type and slot; the copy writes the
    anim event id's hash at 155 and the bullet fly time times 1000 at 1496, and reads 1496 back
    times 0.001. `damage_shield` stays unmapped: 778 and 897 are the copy's two floats right after
    `damage`, and the reverse copy also reads them in that order, so neither side tells them
    apart (runtime request).
  - `recompute.rs` reads the amplify and addhurt reactions as official `getElementAmplifyRatio`:
    the rate from `elemAmplifyDamage` (Melt and Stream), and above 0 the attacker's reaction add
    hurt (official's 17 `Actor_ElemReact*Delta` ability props, now in `DAMAGE_PROPS`) plus its
    elemental mastery bonus (`CONST_VALUE_ELEMENT_MASTERY_PARAM` slots 2 and 3), giving
    `bonus * rate + rate + bonus`; the damage is scaled by `1 + ratio` before the cap. A Fire,
    Water or Ice hit is no longer kept, and a Grass or Electric hit is kept only with an overdose
    reaction (its level coefficient is not modelled). An amplified gadget hit keeps the client
    number (official copies the owner's reaction bonuses onto a gadget). Tests seen failing on
    `todo!()` stubs first; in-game check on the `recompute.rs` entry, unticked.
- [11-24-2026] (19:45:00) L6-3 on `fix/world-combat-recompute-ratio`: recomputed hits landed
  exactly 1/1.25 of the client's (Kaeya's E on a Lv1 hilichurl, Zhongli's normal attack on a Lv5
  one). `server_damage` matches official 3.4; the attacker's `CurAttack` lacked the Pyro
  resonance, whose override map the server dropped (fixed in world-ability, see plan 044's
  19:35:00 entry). `the_observed_hits_differ_only_by_the_pyro_resonance` pins both
  observed pairs to the formula with the pack's stats.
- [11-24-2026] (23:55:00) L6-10 on `fix/world-combat-fall-and-aura`: no fall damage in-game. The
  7.2 landing entry has no position, so world-scene dropped it before `fall::on_entity_move` ran
  (fixed there with `InvokeVerdict::Withhold`, see plan 039's entry of the same time). The 7.2
  client sends no `EvtBeingHit` for a landing; the server computes it, as official. `fall.rs`
  itself is unchanged. With no seq on the landing, a fall death carries the previous move's seq
  plus 50 (`die_info`).
- [11-25-2026] (12:00:00) L6-12 on `fix/game-city-shop-and-fall-shield`: a fall under Zhongli's
  Jade Shield lost the same HP as one without it. Official 3.4 `Avatar::setMotionState`
  (`LAND_SPEED`) skips the hurt only under the `Invincible` or `LockHP` pile, then calls
  `changeCurHp(SUB_FALL)`, which skips only the GM global invincibility; no shield is consulted
  (shields absorb on the client, before a hit is reported). `fall.rs` already matches, so no code
  changed; its in-game check is split into the shield half (HP lost as without one) and the
  godmode half (no HP lost).
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: the game seam executes
  player-core's `DelServerBuff` through the exported `del_avatar_buff` (032); the "no executor
  yet" note under Events is out of date for both buff intents.
- [11-25-2026] (20:12:55) L11-10 on `fix/world-drown-rsp-emoji-collection`: a 7.2 run saw
  `SceneEntityDrownRsp` (21549) come back without the entity id PRO-39's check expected. Official
  3.4 `onSceneEntityDrownReq` never touches the response beyond its retcode (`set_entity_id` has
  no caller), as the 10:46:40 design above already said, so `drown.rs` keeps the bare retcode and
  the new test `the_response_carries_the_retcode_and_no_entity_id` pins it; PRO-39's check and
  feature line are reworded to expect no entity id. The test passed on its first run, since it
  pins existing behaviour. Not run in-game.
- [11-25-2026] (22:23:28) `feat/proto-v72-combat-and-preview-leftovers`: `EvtAnimatorParameterListNotify` (7.2 only, 26877) is forwarded like
  `EvtAnimatorParameterNotify` but always `TO_ALL_EXCEPT_CUR` and never cached, since it has
  no forward type or cache flag (agent pick). Test written with the implementation; in-game check
  under CMB-163, not run.
- [11-26-2026] (02:33:08) on `fix/game-world-worker-spin-after-clock-move` (ACC-42): after a clock set back the die records' front
  held a record stamped at the later clock, so none was dropped until real time passed it and the
  queue grew with every death. `DieRecords::push` now drops every expired record and every one
  stamped after the new death. Test `a_death_after_a_clock_set_back_drops_the_records_stamped_later`,
  seen failing first.
- [11-26-2026] (09:27:15) The entry refresh's HP notify checked against official 3.4
  `notifyPropInternal`, which `playerEnterScene`'s `notifyProp(CUR_HP)` runs: an avatar on the
  scene sends `EntityFightPropUpdateNotify` to its owner (`notifySelf`), then the same to the
  players viewing it without the owner (`notifyEntityFightProp`, `include_me` false); one off the
  scene sends `AvatarFightPropUpdateNotify` to its owner and nothing else, as `shouldNotify` is
  false there. No `AvatarFightPropUpdateNotify` for the avatar on the scene, so this is not
  `notifyDiffProp` and stays outside `send_diff`. `tell_refreshed` sent the owner's notify only;
  it now sends the viewers' after it. The life state notify was already official (`sendProto` to
  the owner, after the HP). Test `the_entry_refresh_tells_the_owner_then_the_other_viewers_the_current_avatar_hp`,
  seen failing first. In-game check under CMB-136, not run.
- [11-26-2026] (11:07:45) CMB-30 design, `feat/world-combat-recompute-mapped-attacks`, from official
  3.4 `AttackResult::fromClient`, `fillByAttackInfo`, `getDamagePercentageWaneRatio`,
  `Creature::findAttackEventConfig`, `Gadget::findAttackEventConfig` and
  `Gadget::getTriggerAction`. Still behind `recompute_damage`, off by default.
  - Site order, as official: a nonzero `hashed_anim_event_id` is an anim event attack, else
    `use_gadget_damage_action` a gadget damage action, else the ability identifier. An anim event
    is the attacker's config `combat.animEvents` entry whose name hashes (the ability string hash)
    to the hit's; an avatar's config by its row's `combatConfigHash`, a monster's by the row id
    world-ability now keeps on it (`MonsterConfigId`, set in `init_monster_abilities`), a
    gadget's by its row's `jsonName` (045's `LuaCallHooks::gadget_id`). A gadget damage action is
    the attacker gadget's `gadget.triggerActions[gadget_damage_action_idx]` for a
    `ConfigBulletPattern` or `ConfigMultiBulletPattern`, `gadget.collisionActions[..]` for a
    `ConfigGadgetCollidedPattern`, read only when that action is a
    `ConfigGadgetDamageByAttackValue`. A `TriggerAttackTargetMapEvent` site reads the
    `attackInfoMap` entry of the hit's `target_type` (official `TargetType` codes, the order
    `CampTargetType` already uses). The resolved anim event name is what `ModifyDamage` mixins
    match their `animEventNames` against (`AttackConfig.anim_event_id`).
  - Outside an ability official evaluates each attack float as its fixed value; a keyed or
    expression float there keeps the client number. An anim event the attacker's config lacks, a
    non-damage or missing trigger action, a `target_type` the map lacks and an attacker that is no
    gadget under `use_gadget_damage_action` keep it too (official would deal its empty attack).
  - `bulletWane`, only for an attacker of excel type `Bullet` (official `EntityType` 3): official
    `max(damageWaneMinRatio, 1 - int(max(0, fly_s - waneDelay) / damageWaneInterval) *
    damageWaneRatio)`, 1 for an interval at or under `FLT_EPSILON`, `fly_s` the hit's
    `bullet_fly_time_ms` over 1000. It multiplies the normal branch's elemental base before the
    defense factor, as official; true damage and `ignoreAttackerProperty` hits skip it.
    `AttackConfig.bullet_wane` carries it (None reads 1).
  - Client recovery: the 7.2 pack hides the three damage wane keys among seven unnamed floats
    (3.4 has seven wane floats besides `waneDelay`: damage, element durability and hit level), and
    every 7.2 `bulletWane` holds the same values, so values cannot place them. The server reads
    the 3.4 names when present; under hidden names the wane is 1 while no unnamed float, as an
    interval, has stepped (and none exceeds 1, so none can be a min ratio above 1), else the hit
    keeps the client number.
  - Tests: resources `a_named_bullet_wane_steps_as_official`,
    `an_unnamed_bullet_wane_is_one_only_before_any_candidate_step`,
    `trigger_attack_target_map_event_reads_its_attack_by_target_type`,
    `anim_events_and_gadget_damage_actions_read_their_attack_info`; world-combat
    `a_bullet_wane_scales_the_normal_hit_before_defense`; world-ability
    `an_anim_event_attack_resolves_from_the_attacker_config`,
    `a_gadget_damage_action_resolves_from_the_gadget_pattern`,
    `a_target_map_event_resolves_by_the_hit_target_type`,
    `a_bullet_wane_applies_only_to_a_bullet_attacker`. No traced 7.2 hits exist yet
    (`server_damage_matches_traced_hits`, CMB-31), so the golden numbers are the official
    formulas'. In-game check under CMB-30, unticked.
- [11-26-2026] (11:18:30) Built on `feat/world-combat-recompute-mapped-attacks` as the 11:07:45
  design: resources `ConfigCombat.anim_events`, `ConfigEntity.damage_actions`, `BulletWane`
  (`AttackInfo.bullet_wane`) and the `TriggerAttackTargetMapEvent` action kind with
  `ActionParams::AttackTargetMap`; world-combat `AttackConfig.anim_event_id` and `bullet_wane`;
  world-ability's attack site in official `fromClient` order and `MonsterConfigId`. Every test of
  the design was seen failing on `todo!()` stubs (the formula test on the unwaned formula) before
  its implementation. In-game checks under CMB-30 not run (this task may not start the client).
- [11-26-2026] (16:10:00) On `fix/proto-v72-field-audit-batch-2` (009's batch 4 entry): 7.2 maps
  `AbilityIdentifier.is_serverbuff_modifier` at 1, so `hit_source` looks the modifier up in the
  server buff scope when it is set (world-ability
  `a_server_buff_hit_finds_its_modifier_in_the_server_buff_scope`, seen failing first).
- [11-26-2026] (11:44:05) CMB-30 client recovery, resources branch `feat/resources-bullet-wane-names`:
  the seven unnamed 7.2 `ConfigBulletWane` floats are named from the 7.2 client. The wane class's
  layout and the attack result's three readers place them: the damage wane ratio getter (official
  `getDamagePercentageWaneRatio`'s formula) reads `BHJLGEGPPOG` as `damageWaneInterval`,
  `MNGLPGMHFJE` as `damageWaneRatio` and `NEJGAEOJPEF` as `damageWaneMinRatio`; the element
  durability getter reads `KIHIAPGFJOO`, `PLEHJGPCBKK` and `LGKOBLJOIDA` as the
  `elementDurabilityWane*` interval, ratio and min ratio; the hit level wane divides by
  `CEPBCHBAGKA`, `hitLevelWaneInterval`. Evidence in the resource repository's `names/SOURCES.md`.
  A pack built with the new names gives every 7.2 bullet wane `damageWaneInterval` 0.05,
  `damageWaneRatio` 0.1 and `damageWaneMinRatio` 0.1, so the `BulletWane` reader of
  `feat/world-combat-recompute-mapped-attacks` applies the official wane instead of keeping the
  client number past `waneDelay`. The other unnamed keys the recompute
  keeps the client number for (in `ModifyDamageMixin`, `ModifyDamageCountMixin` and
  `ModifyBeHitDamageMixin`) have no 3.4 name their values or the classes place, so they stay
  unnamed. No server code changed and no in-game check was added.
- [11-26-2026] (14:12:44) On `fix/game-ability-server-buff-team-type`: `add_server_buff` routes
  a buff by its row's `serverBuffType` as official `PlayerAvatarComp::addServerBuff` (avatar
  row on the named avatar, team row on its owner's team, no type or no row refused), exported
  for the seam's `AddServerBuff` intent. The ability action stays avatar-only, as official.
  Tests `a_server_buff_goes_where_its_row_type_says` and
  `a_server_buff_of_no_type_or_no_row_is_refused`, seen failing first; CMB-164, its in-game
  check blocked until something pushes the intent.
- [11-27-2026] (15:10:57) On `fix/world-combat-72-reaction-types`, review fixes for 047's
  reaction challenges: `ElementReactionTriggered` gains `by_avatar`, decided in `record_reaction`
  from the trigger's top owner (official `findTopOwnerOrSelf`: past ten gadget owners, the trigger
  itself), so 047 no longer walks owners when the queue drains, after the gadget may be gone.
  `top_owner` moves from `mist_trial.rs` to `kill.rs` beside `gadget_owner` for both callers,
  and `ReactionType` names `CRYSTALLIZE_FIRE` to `CRYSTALLIZE_ICE` (27 to 30). Tests
  `a_gadget_trigger_is_an_avatar_s_when_its_top_owner_is_one` and
  `an_avatar_past_ten_gadget_owners_is_not_the_trigger_s_top_owner`, seen failing first on a
  `todo!()` stub. The 7.2 codes past 37 are not named: the 7.0 and 7.1 dumps agree on 38 to 48
  (`PhlogistonSolidification` to `StarSwirlWind`), but the 7.2 numbering was not confirmed (the
  7.2 database holds no type or string for the enum that small calls reach), so nothing counts
  them yet.
- [11-27-2026] (19:47:57) On `fix/world-combat-72-reaction-numbers`, the 7.2 `ElementReactionType`
  past 37, from static analysis of the 7.2 client. Its per-reaction bonus getter (0x14D643CB0,
  which the reaction damage at 0x14D654830 calls with the reaction code) has a case for each 3.4
  reaction with a bonus and for exactly 40, 41, 42, 44, 45, 47 and 48. The 7.1 client's Moon and
  Star bonus getter switches on 40 to 48 with the same two empty, 43 (`StarSuperconductor`) and 46
  (`BrokenIce`), so 7.2 keeps 7.1's numbering there; the switch cannot tell two cased codes apart,
  so a swap inside the set is not ruled out by it alone. `ReactionType` names the seven
  (`MOON_SHOCK` 40 to `STAR_SWIRL_WIND` 48); 38, 39, 43 and 46 have no case to pin them and stay
  unnamed. The element tests' `MELT` constant held 3, which is `Burning`; it is gone and the tests
  use `ReactionType::MELT` (7). No unit test for the constants (nothing in the repository holds
  the client's values) and no in-game check: nothing reads them yet (047).
- [11-28-2026] (08:09:40) Coverage sweep of the 22 open items against main
  (`docs/plan-sweep-062-068-075-061-043`). No GAP, so no code changed.
  - STALE, the 21 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under CMB-19 to CMB-135, where their state lives (most are ticked there, none here, as
    none was run in this task). The list now names the catalogue features per file.
  - BLOCKED, kept open: the golden hits for `server_damage_matches_traced_hits` (CMB-31), which
    need a gate trace of a 7.2 session of hits with the client's numbers.
- [11-28-2026] (10:05:30) On `fix/world-ability-global-value-abilities` (044's plan sweep
  follow-up): official `isLevelElementAbility` counts `evaluateGlobalValueAbilities` as well as
  `levelElementAbilities` (`JsonConfigMgr::isGlobalCombatLevelElementAbility`). Design: 017's
  `DefaultAbilities::is_level_element_ability` holds that rule, and `exec/damage.rs`'s attack site
  asks it in place of the level element list alone, so an attack of a global value ability (the
  Bloom and Hyperbloom cores, quick-time combat waves, rogue balls) keeps the client's number as a
  level element one does. Unit tests only; the in-game check is CMB-165's. Official's two other
  readers of the flag are not modelled here for either list: `getAttackerPropertyDynimacFloat`
  (the attack floats read the modifier owner's global values) and the modifier's
  `elementDurability` in `addModifierOnIndex` (evaluated on the holder). Test
  `a_level_element_or_global_value_ability_attack_keeps_the_client_damage`, seen failing first.
- [11-28-2026] (10:25:17) Review fixes on the same branch: CMB-165's in-game check also turns on
  `open_shen_world_ability=debug` and expects the "a level element ability" keep line naming the
  OverGrow core and bullet abilities, since a reaction attack tag already kept the client number
  before this change; its text no longer says official keeps the client number (official
  recomputes on the modifier owner's global values, keeping is the stand-in above). PLT-172 is
  closed: 7.2 ships no `dungeonAbilities` key and `LevelEntity` reads by alias (018).
- [11-28-2026] (11:18:53) On `fix/world-ability-level-element-durability-holder`, the second
  reader of the flag the 10:05:30 entry left out. Official `addModifierOnIndex` hands
  `ActorAbility::evaluate` the holder (the `AbilityComp` the modifier lands on) as its global value
  source when the parent ability's `getIsLevelElementAbility` is set (`isLevelElementAbility` at
  init, both lists), none otherwise, and does so for `duration` as well as `elementDurability`.
  The modifier's `properties` (`addProperties`) and every other caller pass none. Official
  `evaluateFloatSpecial` with a source reads the override map (server first under the switch),
  then the source's dynamic values, a death record, `abilitySpecials`, and last the caster's
  dynamic values and fight props: the holder's global value beats the specials, and a key the
  holder lacks still falls through to the caster. Design: `eval_with` takes that source;
  `meta.rs`'s modifier change sets it to the holder for a listed ability's `elementDurability`
  and `duration`. Tests `a_level_element_or_global_value_modifier_reads_the_holder_s_global_values`
  and `an_ordinary_modifier_reads_the_caster_s_global_values_after_the_specials`, seen failing
  first. No in-game check: nothing reads the stored durability yet, and modifier expiry is off by
  default (044). Official's `duration` scaling in the same function (freeze shorten, debuff ratio,
  state and element type duration ratios) is still not built.
  - 7.2 OverGrow: `DGMMHCBBEJK` lists `ElementAbility_OverGrow_Mushroom` and
    `ElementAbility_OverGrow_Alter_Mushroom` but not `ElementAbility_OverGrow_Avatar_Mushroom` or
    `ElementAbility_OverGrow_Nefer_Mushroom`, the abilities of the gadgets
    `Element_OverGrow_Avatar_Mushroom` and `Element_OverGrow_Nefer_Mushroom`. List membership is
    official's only test, so their modifiers evaluate on the caster like any other ability, and
    no code singles them out. Every modifier of the four has a constant `elementDurability` and
    `duration` in 7.2, so the source changes no number for them today.
  - Review fixes: tests `the_override_map_beats_the_holder_s_global_values` and
    `a_key_the_holder_lacks_falls_through_to_the_specials_then_the_caster` (written after the
    code, so not seen failing), and the caster now holds a `BuffRatio`, so the ordinary
    modifier's test proves the specials come before the caster.
- [11-28-2026] (12:17:00) On `fix/world-ability-killed-caster-resolves`: CMB-165's burst kept the
  client number as "its caster does not resolve", since our `KillSelf` despawned the client-made
  core earlier in the same union. Official `killSelfHandler` skips client gadgets, and ours now
  does too, so the burst is expected to reach the level element check, pending CMB-165's rerun.
  Details in 044's entry of the same time.
- [11-29-2026] (07:12:50) `fix/proto-v72-massive-element-op-fields`: v72 now maps the notify's
  `reaction_source_type` 1, `user_id` 6, `source_element_type` 8 and `op_idx` 10 (009, 11-29).
  `on_massive_element_op` stamps `op_idx` from the scene's `MassiveOpIndex` (from 0, as official
  `Scene::getNextMassiveEntityOpIndex`) before the whole-scene send; official neither fills nor
  checks `user_id`, so it goes out as the client sent it. Test
  `a_massive_element_op_gets_the_scene_op_index_and_keeps_the_sender_fields`, seen failing first.
  CMB-78's grass check is unticked for the change.
  - Review fixes: tests `a_dropped_massive_element_op_takes_no_op_index` (seen failing with the
    stamp moved above the finite check) and `each_scene_counts_its_own_massive_element_op_index`;
    CMB-78's check now also asks that A sees its own burn and the trace shows `op_idx` rising.
- [11-30-2026] (03:45:00) CMB-30 ticked as built on `feat/ability-runtime-gaps`, build-first
  sprint: the 11-26 design is on main with its tests, and the live pack (7.2.0-wave63) carries the
  named `bulletWane` keys, so the wane steps as official past `waneDelay`. The Amber charged shot
  check stays unticked.
- [11-30-2026] (11:30:00) CMB-31 on `feat/combat-damage-shields-zones`, build-first sprint: not
  built. Our server's recompute debug log ("server damage X for the client's Y") shows the server
  number below the client's for anim event and client gadget hits, so the server formula does not
  match the 7.2 client yet. Neither side's props are logged beside those hits (the gadget
  inherits its owner's), so no golden hit can be built from them; the golden test waits for hits
  logged with both creatures' fight props and levels and the attack site. CMB-31 keeps its
  client recovery blocker.
- [11-30-2026] (14:00:00) Review fixes for the shield side on
  `feat/combat-damage-shields-zones`. `server_damage` keeps the client number before the
  defender's `onBeingHit` mixins when the hit is already unresolved, and 045 holds each absorb's
  `ShieldAbsorbed` and heal until the defender's mixins end, dropping both if one of them left
  the hit unresolved. Known gaps, both under recompute only: a shield that absorbs before a
  later mixin leaves the hit unresolved still drains, as before this branch; and the heal, like
  the drain, lands when the hit is invoked, while its damage waits in `PendingHits` for
  `apply_pending_hits`, so in one batch a heal can land ahead of an earlier hit official would
  have applied first (official runs `onBeingHit` then `doHurt` per hit). Carrying the heal on
  the queued hit needs a hook from world-combat back into 045's heal path, not built. Tests
  `a_hit_left_unresolved_before_the_defender_runs_leaves_its_shield_alone`,
  `an_absorb_on_a_hit_a_later_mixin_leaves_unresolved_neither_heals_nor_emits` and
  `a_team_area_level_override_leaves_the_defender_shield_alone`, seen failing first. CMB-28's
  Zhongli and Noelle checks are unticked for the change.
- [12-02-2026] Drowning a team at or under the no-hurt cut (CMB-134) checked against official
  3.4: `allAvatarDie(PLAYER_DIE_DRAWN)` keeps HP, `procAfterAvatarDie` outside a dungeon calls
  `rebornTeam` only when `isRevivableAfterAllDead` (an avatar above the cut by more than 0.01),
  else `notifyAllAvatarDie`; `findRebornPositionRotation` takes the last valid position only
  for a revivable no-hurt death. The existing flow already matches, so nothing changes here; to
  make the check runnable, 034 adds the console's `hp <percent>` (ACC-302), and CMB-134's check
  now names it.
- [12-02-2026] (18:53:34) CMB-174 on `feat/world-combat-being-healed-notify`, build-first sprint:
  the heal entry official `notifyClientBeingHealed` sends. Base maps argument 16 to
  `EvtBeingHealedNotify` and 7.2 maps the message (cmd 1642) from the dump's field layout;
  `healed.rs` builds and sends the entry, 045's `HealHP` sends it after every heal it runs
  (through `heal_paying_debts`, which now returns its `DebtHeal`, or `change_hp`) and
  `ReviveDeadAvatar` after each revive, both only with an invoking player. The real heal counts
  a debt repayment (agent). Left: `heal_tag` and the 7.2 mute bool, client recovery; the 7.2
  float order is read from the dump's offsets, so the in-game check settles it.
- [12-02-2026] (20:01:01) CMB-174 review fixes: official also sends the heal entry from
  `AbilityGlobalMainShieldMixin::onBeingHit` and `procAfterAvatarDie`, so 045's global main shield
  absorb heal and `after_die_animation`'s revive after die now send it; `notify_being_healed`
  takes an optional source. The 7.2 golden uses a distinct source, target and floats, so a swap of
  either pair fails it.
- [12-03-2026] (00:40:00) CMB-175 on `feat/world-combat-creature-buffs`, build-first sprint:
  `creature_buff.rs` (official `CreatureBuffComp`: add with the three stack types and the group
  delete, delete, wall clock expiry, the appear info's `server_buff_list`) behind the new
  `[game.combat] creature_buffs` switch, off by default because official 3.4 never enables the
  comp. 045's `AddServerBuff` and `RemoveServerBuff` actions route a monster or gadget target to
  it (world-ability `buff_holder`). Design in "Creature buffs" above; the modifier id check of
  `metaHandlerModifierChange` stays unbuilt. Not run in-game.
- [12-03-2026] Design, `fix/player-quest-lock-team-release` (CMB-143): the login `AvatarInfo`
  satiation props, official 3.4 `Avatar::getAvatarPropMap`, which appends `PROP_SATIATION_VAL`
  (1003) and `PROP_SATIATION_PENALTY_TIME` (1004) from the stored `satiation_val_` and
  `satiation_penalty_time_` with `appendHundredIntPropValue` (`ival` and `val` both
  `(int)(100 * value)`), without a refresh. `satiation.rs` gains
  `fill_info_props(&Satiation, &mut prop_map)`, which `notify_props` shares the pair with; the
  seam's `world_avatar_fields` calls it for an avatar holding a `Satiation`, so every
  `AvatarInfo` (the login `AvatarDataNotify` included) shows the stored values instead of 0.
  Test: `the_avatar_info_carries_the_stored_satiation_in_hundredths`. In-game check under CMB-143.
- [12-03-2026] Built as designed above on `fix/player-quest-lock-team-release` (CMB-143):
  `fill_info_props` in `satiation.rs`, called by the seam's `world_avatar_fields` before the saved
  view; the test was seen failing on a `todo!()` stub first. In-game check under CMB-143, not run.
- [12-02-2026] `feat/world-scene-boss-move`: `on_monster_out_of_bounds` in `kill.rs` for 039's
  `MonsterOutOfBounds`, as designed above (official `Monster::checkPosition`): a dead monster
  left alone, a boss logged, any other `kill`ed under `SubAbyss`. Tests seen failing on a
  `todo!()` first. In-game check under CMB-176, not run.
- [12-03-2026] `feat/world-scene-boss-move`, review fixes: the seam's `monster_is_boss` answers
  true for a monster with no excel row (official takes the boss branch then, for the drown
  request too), and world-gadget names an abyss death's `BornPos` as `MonsterDied::pos` (049).
  Tests seen failing first. In-game check under CMB-176, not run.
- [12-03-2026] `feat/world-play-all-avatar-die`, review fixes: `AvatarDied::team_wiped` is
  official `isAllAvatarDead` at each death, so a drown or abyss wipe of several avatars reports
  the wipe once; `all_avatars_dead` counts every life state but alive as dead, as official.
  Tests failed first against `todo!()` stubs.
- [12-03-2026] (17:10:00) CMB-174 on `fix/world-combat-client-recovery`, static read of the 7.2
  client, docs only. The 1642 class's parser (0x14B4B2E70) reads the string at 2 (offset 0x18),
  the uint32s at 4 (0x2C) and 8 (0x20), the floats at 9 (0x24) and 12 (0x30) and the bool at 13
  (0x28). Its handler (0x15086E8E0) posts two local events: unless the bool at 13 is set, one to
  the healed entity (event type 0x15, class `HHAGCFNPPIG`), then always one about the entity at
  4 (event type 0x43, `GGNBCMGLDHM`, which also carries the entity at 8), so the uint32 at 4 is
  the caster as mapped. The bool at 13 mutes the healed entity's event; we leave it false, so
  both run. The string is the heal tag: the ability predicate 0x14A5C7270 matches the healed
  event's string against a heal tag check's list. Both floats reach both events unchanged in
  the same slots, and no reader of those slots is reachable statically (their getters have no
  direct callers), so the float order still needs a runtime read. Not changed: the entry sends
  no heal tag; sending `HealHP`'s `heal_tag` would let the client's heal tag checks match.
- [12-03-2026] (12:16:20) CMB-174 on `fix/world-heal-tag-vehicle-landing`: the
  `BEING_HEALED_NTF` entry now carries `HealHP`'s `heal_tag` (base field 5000, 7.2's string at
  2), so the 7.2 client's heal tag checks can match; `ReviveDeadAvatar`, shield absorb and revive
  after die heals send it empty, having no tag. Tests `the_heal_tag_fills_the_entrys_tag` and
  `a_heal_sends_its_heal_tag`, the second seen failing first. In-game check under CMB-174, not
  run.
- [12-05-2026] (04:11:57) B-53 on `fix/world-ability-client-entity-attacker`: achievement 82028 stayed open
  after four Superconduct kills. The attacker (Keqing's client gadget) was found; the cause was
  the modifier: the 7.2 client sends every hit of the chain under the first victim's
  Superconduct modifier, whose `apply_entity_id` and the hit's `attacker_id` are the gadget, and
  each hit is settled before the next, so the first kill removed the owner and the later hits
  had no applier. Unlike official 3.4, which credits none of the rest after the first kill
  (`fromClient` keeps only the die record, for global values), `hit_source` now takes the hit's
  attacker as the applier when the named modifier's owner has a die record in the scene. Tests
  seen failing first:
  world-combat `a_hit_naming_a_killed_creature_s_modifier_is_applied_by_its_attacker`, world-gadget
  `a_superconduct_chain_counts_each_kill_for_the_gadget_s_player`. In-game checks under CMB-74 and
  QST-178, not run.
- [12-05-2026] (05:10:00) B-53 review fixes on `fix/world-ability-client-entity-attacker`: a
  co-op hit from another player under a dead owner's modifier no longer takes the credit. The
  `DieRecord` keeps the dead creature's modifier appliers (`KillHooks::dead_modifiers`, filled by
  045), `hit_source` takes the recorded applier for the named modifier and falls back to the
  hit's attacker only when the record holds none; the 1 s window stays. Tests: world-ability
  `a_hit_under_a_dead_owner_s_modifier_takes_the_applier_recorded_at_its_death`, seen failing
  on a `todo!()` first; world-combat `a_hit_a_second_after_the_modifier_owner_died_has_no_applier`;
  the world-gadget chain test now checks each hit's applier, both targets and the reaction.
  In-game checks under CMB-74 and QST-178, not run.
- [12-06-2026] (02:55:00) Client recovery, static read of the 7.2 client. No server change.
  - `EvtBeingHealedNotify` (CMB-174, class `KAGHFCGJBBN`): the entity handler (0xBDB9240) passes
    it to `HKFDCJJNHAH.NBDKHEOCMCC` (0x1086E8E0). Unless the bool at 13 (+0x28) is set, that raises
    the healed entity's event `HHAGCFNPPIG` (type 21) with the float at 9 (+0x24) at +0x38 and the
    float at 12 (+0x30) at +0x3C, the caster and the heal tag; it always raises the caster's event
    `GGNBCMGLDHM` (type 67) with 9 at +0x3C and 12 at +0x44. Both classes name the getters alike:
    `PGHDBOIKNPI` returns the float at 9, `KBPNAMAHHDA` the float at 12. Neither getter has a
    direct caller, so the heal number reads one of them through its event base; which one is
    still a runtime read: heal a full HP teammate (ours sends 0 at 9 and the amount at 12) and see
    whether a number shows.
  - CMB-31: the golden hits need, beside each hit's client number, both creatures' fight props,
    levels and the attack site, which only the server holds. That is a server debug log to build
    (Waiting "build:" line), not a client read.
