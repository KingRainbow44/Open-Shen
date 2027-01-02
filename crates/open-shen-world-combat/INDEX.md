# Index of `open-shen-world-combat/`

Creature combat state for one world task: fight props summed from `PropSources`, HP with its
guards, life state with death and revive, client-reported hits, kills, HP debts, fall damage,
elemental energy, in-scene stamina, server buffs, satiation, element auras and share cooldowns.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_combat` with `InternalBuild`.
- `proto/save.proto`: Save parts `AvatarCombatStateCompBin` (with `ServerBuffBin`),
  `StaminaCompBin`, `ShareCdCompBin` and `GmInvincibleCompBin`; pinned by `proto/schema.lock`.
- `src/buff/creature.rs`: Server buffs on monsters and gadgets, official `CreatureBuffComp`, off
  unless `creature_buffs` is set: `CreatureBuffs` (stack types, group delete, own uids and
  modifier ids), `add_creature_buff` (none out of any scene), `del_creature_buff`, wall clock
  expiry (stamps moved back on `WallClockRewound`) and the appear info's `server_buff_list` (by
  ascending buff id).
- `src/buff/mod.rs`: Server buffs, official `BuffComp` and the team buffs of `PlayerAvatarComp`:
  `ServerBuffs` on each avatar, `TeamBuffs` and the buff uid on the player, `add_avatar_buff`,
  `add_team_buff` (refresh, extend and stack, the group delete), `add_server_buff` (official
  `addServerBuff`, by the row's type), `del_team_buff_id`, `del_all_buffs` (official
  `delAllBuffs`: the team buffs and every buff of the field avatars), expiry on the player's game clock,
  `ServerBuffChangeNotify`, team buffs following `SceneTeamChanged`, paused on `LeftScene` and
  resumed by the `InfoHooks::joined` entry, `server_buff_list` in the appear infos and life state
  notifies, `record_modifier_added` and `buff_modifier_id`.
- `src/config.rs`: `CombatConfig`, the `[game.combat] abyss_kill_limbo_monster` and
  `creature_buffs` switches.
- `src/element/mod.rs`: `ElementAura` (one element per applied modifier, by raw modifier id),
  `ReactionType` (with the 3.4 codes the attack tag map names), `record_reaction` (official `metaHandleUpdateElementReaction`: a monster's
  reaction with its trigger found in the monster's scene, code 0 ignored) and
  `ElementReactionTriggered`.
- `src/element/reaction.rs`: Official `tryTriggerElementReactionByHurt` and `ByAttackTag`:
  `reaction_by_attack_tag` (the static 26-tag map), `ShockSource` (official
  `last_shock_modifier_ori_src_entity_id_`), `WatchedReaction` and `ReactionSite`; a hit's attack
  tag on a monster with an attacker resolves its source (the attacker for the mushroom tags, the
  shock source for Shock, else the modifier's applier, else the dead owner's recorded applier) up
  to its player, and reports the HP drop
  and death after the damage. The animal checks are the watchers'. A hit whose
  `amplify_reaction` is Melt or Vaporize counts that for the attacker's player instead.
- `src/error.rs`: `CombatError`.
- `src/events.rs`: `LifeStateChanged`, `HpRatioChanged` (non-avatars, with old, current and max
  HP and the change's `ban_hp_percentage_drop`), `AvatarHpChanged`,
  `SkillSucceeded` (an avatar caster's `EvtDoSkillSuccNotify`), `AvatarMotionChanged` (an
  accepted motion change of an owned avatar, for the watcher stats, with how long the state it
  left was kept by the client's scene clock), `AvatarFellHurt`,
  `AvatarSatiationFull` (official `FullSatiationEvent`), `ElementEnergyItemUsed` (official
  `UseElementEnergyItemEvent`) and `AvatarSatDown` (official `triggerSitDown`'s scene and
  position).
- `src/hazard/drown.rs`: The `SceneEntityDrownReq` handler, official `onSceneEntityDrownReq`: a
  monster `kill`ed under `SubDrawn` (die type `DRAWN`), one without HP sent straight to the death
  pipeline (`CreatureDied` under `SubDrawn`), bosses (`KillHooks::monster_is_boss`), avatars and
  gadgets left alone, an id outside the player's scene `ENTITY_NOT_EXIST`.
- `src/hazard/fall.rs`: `FallHurt` (`CONST_VALUE_FALL_HURT`), `FallingDamageRatio` and the
  `ENTITY_MOVE` fall damage handler, which hurts on every `LAND_SPEED` entry with no repeat check,
  as official, and emits `AvatarFellHurt` for a hurt above `f32::EPSILON`.
- `src/hazard/mod.rs`: Hazard module list.
- `src/hit/evt.rs`: `EvtBeingHitNotify` and `EvtBeingHitsCombineNotify`: each hit through
  `take_hit`, then the notify forwarded whole about no creature (the combined one always `TO_ALL`,
  its hits taken only up to official's 50, and only those forwarded under a strict switch). A
  dropped hit is forwarded with its damage cleared.
- `src/hit/mod.rs`: `CombatLimits` (`check_hit_sender`, `max_hit_damage`, `recompute_damage`, all
  off), `HitVerdict`, `validate_hit` (official `processEvtBeingHitInfo` and `onBeingHit` bounds),
  the `EVT_BEING_HIT` route (under `recompute_damage` an accepted hit takes `server_damage` where
  it resolves, written with `is_crit` into the forwarded hit; with it off a hit `counts_absorbs`
  names still runs it, and the client's damage stands), `PendingHits` (zero-damage hits
  on lock-HP or prop-less defenders too), `apply_pending_hits`, `CreatureDamaged`, `AvatarBeaten`,
  `ShieldAbsorbed` (world-ability's shields emit it on a hit the server works out, world-group's
  challenges count it), `CreatureHurt` (official `doHurt`, every hit on a defender not dead), `HitSource` and
  `HitSourceFn` (official `AttackResult::fromClient`'s ability and modifier applier, none for an
  anim event hit; a dead owner's modifier takes the applier its `DieRecord` kept, else the hit's
  attacker, and the hit's `amplify_reaction` for every hit; the ability rides on `CreatureDamaged` and the damage's `HpChange`, with the
  hit's attack tag for the kill).
- `src/hit/recompute.rs`: `server_damage`, official 3.4 `Creature::onBeingHit` (defense,
  `LevelSuppressExcelConfigData`, `AttackAttenuationExcelConfigData`, the hashed critical roll,
  rock ratios, a bullet's `bulletWane` ratio, the 0.01 floor, the 9,999,999 cap,
  `ClampDamageReceivedMixin`'s clamp, the Melt
  and Vaporize amplify ratio with the attacker's reaction bonus and elemental mastery);
  `DamageHooks` (the attack site, the damage mixins, avatar levels, the hit's source and whose
  absorbs a challenge counts, filled above this crate),
  `AttackConfig`, `HitCalc`, `DamageClamp`, `DamageProps` (`DAMAGE_PROPS`). None, so the client's
  number, for a weapon or massive defender, an unresolved site, a side without a level, an unknown
  element, a mixin it does not model (`HitCalc.unresolved`), an overdose hit, a reaction tag
  without attacker props and an amplified gadget hit, each with a `debug!`; `MasteryCurve` and
  `mastery_bonus` (the mastery const's add hurt, crystal shield and reaction add hurt curves).
- `src/hp/debt.rs`: HP debts on avatars (Starlight rules): `HpDebtLimit`, `split_heal`,
  `change_hp_debts`, `set_hp_debt_limit`, `clear_hp_debt_limit`, `heal_paying_debts` (returns
  its `DebtHeal`).
- `src/hp/guard.rs`: `Pile` (official `PileBoolValue` slots, `PileSlot`), `HpGuards` (invincible,
  lock HP, lock heal, limbo, threshold ratio), `GmInvincible` on the player entity.
- `src/hp/healed.rs`: official `notifyClientBeingHealed`: `being_healed_entry` builds the
  `BEING_HEALED_NTF` entry, `notify_being_healed` sends it `TO_ALL` to the target's viewers.
- `src/hp/mod.rs`: `HpReason` (client `ChangeHpReason` values), `HpChange`, `HpOutcome`, `Blocked`,
  `change_hp` with the official limbo rules, `Avatar::onDie` die types and the death's move seq
  (last move seq plus 50), `heal`, `set_hp_ratio`, the HP reason notify (`PropChangeParam`,
  official `FightPropNtfParam`, overrides its reason and params).
- `src/invoke/chair.rs`: Official `onEvtAvatarLockChairReq`, `onEvtAvatarSitDownNotify` and
  `onEvtAvatarStandUpNotify`: `SitOnChair` on the current avatar (a lock's three-second unlock
  timer kept as a deadline), held and checked only in co-op (`Scene::isInMpMode`: the world's
  mode, or a home), `FAIL` for a chair another current avatar in the scene holds or without a
  current avatar; a sit-down emits `AvatarSatDown`, then the sit-down and stand-up go to the
  whole scene, sender included. Leaving
  the scene frees the chair (`InfoHooks::avatar_left`).
- `src/invoke/forward.rs`: The combat notifies official only forwards (`EvtFaceToDirNotify`, bullets,
  focus, rush move, animator, forced air move, renderers, attack target (cached on its monster
  first), die end, `EvtDoSkillSuccNotify` about an avatar caster): dropped on a non-finite
  vector, else sent to the viewers of the entity named with the fields its version maps. `EntityAiSyncNotify` hands its
  alert list to world-gadget as `AiSyncAlerts` and goes to the rest of the sender's scene;
  `MassiveEntityElementOpBatchNotify` to the whole scene, sender included, unless its durability
  or shape is not finite, with the scene's next op index (`MassiveOpIndex`, from 0) at `op_idx`.
- `src/invoke/mod.rs`: The `SET_ATTACK_TARGET` route (`AttackTarget` cached on a monster by
  `cache_attack_target`, shared with `forward.rs`, the forward left to world-scene) and the
  `SKILL_ANCHOR_POSITION_NTF` route (a finite `SkillAnchor` on any entity, never forwarded,
  returned in the authority info's `client_extra_info`).
- `src/lib.rs`: `PLUGIN` (`world-combat`), the re-exports, the `InfoHooks::entity` hook filling
  `fight_prop_list`, `life_state` (0 for any entity without `Life` but an avatar or monster) and
  `PROP_LEVEL` in `prop_list` from `CreatureLevel`.
- `src/life/kill.rs`: `kill`, `on_killed` (after every killing `change_hp`), `CreatureDied` (with
  the killing hit's element, `HpChange::hit_element`, the killing change's ability and `ban_drop`),
  `AvatarDied`, `all_avatar_die` (official `allAvatarDie`: living field avatars dead with HP
  kept under the reason's die type, `DRAWN` or `ABYSS`, then `LastDeath`; `FAIL` without a
  current avatar in a scene), the `AvatarOutOfBounds` answer (official `Avatar::checkPosition`:
  the team down with `ABYSS`), the `MonsterOutOfBounds` answer (official
  `Monster::checkPosition`: a living non-boss with an excel row `kill`ed under `SubAbyss`), `DieRecords` (a second, as official, with the dead creature's modifier appliers from `KillHooks::dead_modifiers`), `original_player` (up the gadget owners to
  the player, official `findOriginalPlayer`), `DieInvincible` and its
  window (`CONST_VALUE_DIE_INVINCIBLE_CONFIG`) on the player, `LastDeath` (die type and murderer
  of the player's last avatar death), `KillHooks` and `attacker_die_info` (official
  `getDieInfoFromAttacker`: a monster, else a gadget's owner), `attacker_reason` (official
  `getAttackerChangeHpReason`, `SubEnvir` for a `Lightning` gadget). An avatar's death zeroes
  its energy, resets its satiation and sets its kept motion state back to `STANDBY`. `AvatarDied`
  carries the killing change's ability (official `ChangeHpContext::ability_wtr`) and
  `team_wiped` (official `isAllAvatarDead` right after it, `all_avatars_dead`: no field avatar
  alive), so a wipe of several avatars marks only its last death.
- `src/life/mod.rs`: `Life`, `DieInfo`, `ReviveHp` (`Kept` revives without an HP write),
  `set_life_state`, `revive`, the life state notifies.
- `src/life/team.rs`: `ReviveRules` (`CONST_VALUE_NO_HURT_DIE_SUB_HP_PERCENT`,
  `CONST_VALUE_HURT_REVIVE_HP_PERCENT`), `team_death`, the `InfoHooks::joined`
  entry revive (official `initEnterSceneAvatar`: a dead current avatar gives way to the first
  living one, or after the no-hurt cut to the last one left alive, through the seam's
  `ReviveHooks::set_current`, and stamina is topped up to the hurt revive percent of max) with
  `AllDiedEntry` and `take_all_died_entry`, `EntryRefresh` (official `refresh_avatar_vec`: the
  avatars the entry revive touched, told on `SceneInitFinished` after the burst, each its HP then
  an `AvatarLifeStateChangeNotify`), `ReviveAfterDie` with
  `mark_revive_after_die`, and `after_die_animation` (official `procAfterAvatarDie` up to its
  choice, `OthersAlive` naming the first living field avatar; a revive in place sends its heal
  entry).
- `src/persist.rs`: Save parts `world-combat/avatar-combat-state` (HP, energy, life, HP debt,
  satiation and persistent own buffs per avatar, the persistent team buffs, each buff's pending
  avatars, the `LastDeath` die type; encoded again while a buff or satiation time runs),
  `world-combat/stamina`, `world-combat/share-cd` and `world-combat/gm-invincible` (godmode,
  so it follows a relog and a co-op join).
- `src/props/formula.rs`: `max_hp`, `cur_attack`, `cur_defense`, `cur_speed`,
  `charge_efficiency`, `hp_ratio`, `normalise_hp`.
- `src/props/gadget.rs`: `GadgetCombat` and `gadget_combat` (official `Gadget::assignProp`: the
  prop row's curve-scaled bases, else the config's flat props, else `from_creator`) and
  `init_gadget_props` (a `from_creator` gadget copies its creator's base layer and level, and
  under `recompute_damage` its ability layer as `PropSource::Creator`; full HP, alive from 0.01
  HP, the config's lock HP and invincible piles).
- `src/props/init.rs`: `init_avatar_combat`, `SavedCombat` and `SavedHpDebts` restore (the debt
  floored at 0), `saved_view` (that restore ahead of the first recalc), `CreatureLevel`,
  `MpScale`, `init_monster_props` (with the config's `isInvincible` and `isLockHP` in the base
  guard slots), `refresh_mp_props`, `adjust_monster_level`.
- `src/props/mod.rs`: `FightProps` (base, ability, derived, current tables), `PropTable`, `Layer`,
  `DERIVED`, `CUR`, `client_map` and the appear info `appear_map`, `special_energy` (the
  `MAX_SPECIAL_ENERGY` gauge) and `burst_pool` (element energy, else the gauge: recalc clamp,
  save and restore).
- `src/props/notify.rs`: `PropDiff`, `diff`, `send_diff`, `fight_prop_pairs`,
  `send_full_avatar_props` (the appear map, as official), the login burst part for avatars
  already summed.
- `src/props/recalc.rs`: `CombatSet`, `InCombat`, `Refresh`, `refresh` (diffs the appear map, so
  an ability-only change sends only max HP and max energy, as official `flushModifiedProps`), the
  `recalc_fight_props` react system; an avatar's first sum sends `AvatarFightPropNotify`.
- `src/proto.rs`: The generated `open_shen.world_combat` save messages.
- `src/share_cd.rs`: Official `PlayerShareCDComp` with 7.2's `maxChargeNum`: `ShareCooldowns`
  (charges per id on the player), `check_share_cd` (each cooldown plus `ShareCdBuffer`,
  `CONST_VALUE_SHARECD_SERVER_BUFFER_TIME`), `update_share_cd`, `clear_share_cd` (7.2's
  `ClearShareCD`), player or wall time by the row.
- `src/stats/fight.rs`: `DungeonFightStatistic` on a scene entity (official
  `DungeonFightStatistic`): avatar and monster hits from `apply_pending_hits`, monster kills from
  `on_killed` and skills from `EvtDoSkillSuccNotify` counted per avatar, a summon's credited to its
  top owner; 050's tower levels put one on.
- `src/stats/mist_trial.rs`: `MistTrialStats` on a mist trial dungeon's scene entity (official
  `MistTrialDungeonStatProxy`): per-player stat values keyed from the level's statistics rows,
  counted from avatar and monster hurts, monster kills by attack tag, heals, bursts, client
  reported reactions on monsters (`ElementReactionTriggered`), gear stops and won challenges,
  with `damage_borne`, `reaction_counts`, `burst_count` and the strongest blow and its avatar;
  every move raises `MistTrialStatRaised`. Only hurts and bursts count after `settle`.
- `src/stats/mod.rs`: Stats module list.
- `src/testing.rs`: Test harness: one scene, its owner viewing it, creatures placed by hand.
- `src/vitals/dive.rs`: `DiveCosts` (the `CONST_VALUE_DIVE_*` stamina constants) and the dive meter's
  rules on the stamina timer and motion change: what an underwater or surface dash costs, and the
  fill after the wait. The meter itself is player-core's prop, changed through
  `StaminaHooks::change_dive`, and by abilities through `change_dive_stamina`.
- `src/vitals/energy.rs`: `EnergyGain`, `FieldPosition`, `EnergyRatios`
  (`CONST_VALUE_ENERGY_RECHANGE_RATIO`), `ball_energy`, `energy_element`, `add_energy` (one avatar
  or the scene team, a team gain emitting `ElementEnergyItemUsed`), `item_energy` (the
  `ITEM_USE_ADD_ELEM_ENERGY` and `ITEM_USE_ADD_ALL_ENERGY` uses as an `EnergyGain`), `spend_energy`,
  `zero_energy` (on an avatar's death, and before the quest element change swaps its depot),
  `add_special_energy` and `clear_special_energy` (Mavuika's and Skirk's gauge, which no particle,
  item or `ReviveElemEnergy` reaches).
- `src/vitals/mod.rs`: Vitals module list.
- `src/vitals/satiation.rs`: `Satiation`, `SatiationParams` (`CONST_VALUE_SATIATION_PARAM`), official
  `refresh`, `is_full` and `add`, `satiation_full`, `add_satiation` (props 1003 and 1004, then
  `AvatarSatiationDataNotify`; `AvatarSatiationFull` for an add ending penalised or above the
  bound), `reset_satiation`, `start_decay_on_load` (the `PlayerPhase::Spawned` hook that starts a
  loaded satiation's decay), the game clock timer that writes a satiation back once it has
  decayed, `fill_info_props` (the stored pair in `AvatarInfo`), `avatar_satiation_data` (the
  login burst's entry).
- `src/vitals/stamina.rs`: `StaminaRecovery`, `StaminaMotion` (with the scene ms its state was entered),
  `StaminaCosts`, `StaminaHooks` (the
  monster alert that picks the dash cost slot, and `VehicleStaminaHooks`: the driven vehicle's
  timer step and its stamina for world-ability), `change_stamina`,
  `set_limit`, `set_temporary_stamina` (the console's GM write), the 200 ms drain and recovery timer, the `ENTITY_MOVE` motion costs and the
  `SceneAvatarStaminaStepReq` handler. An accepted motion change emits `AvatarMotionChanged`. `change_avatar_stamina` (official `Avatar::changeStamina`,
  for the motion change, swim dash tick and step costs here, and world-ability's ability costs and
  the console's GM stamina set outside) drowns the team (`all_avatar_die`) when a
  swimming avatar's stamina reaches zero, or any avatar's with `force_zero_die`. An avatar
  leaving a scene stands and stops dashing (`clear_motion_state`, official `clearMotionState`);
  `on_disconnect` does the same to the current avatar and stops its timer (`TimerStopped`, official
  `stopTimer`) until it enters a scene again.
