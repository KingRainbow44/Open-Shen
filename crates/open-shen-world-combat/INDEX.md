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
- `src/buff.rs`: Server buffs, official `BuffComp` and the team buffs of `PlayerAvatarComp`:
  `ServerBuffs` on each avatar, `TeamBuffs` and the buff uid on the player, `add_avatar_buff`,
  `add_team_buff` (refresh, extend and stack, the group delete), `del_team_buff_id`, `del_all_buffs` (official
  `delAllBuffs`: the team buffs and every buff of the field avatars), expiry on the player's game clock,
  `ServerBuffChangeNotify`, team buffs following `SceneTeamChanged`, paused on `LeftScene` and
  resumed by the `InfoHooks::joined` entry, `server_buff_list` in the appear infos and life state
  notifies, `record_modifier_added` and `buff_modifier_id`.
  - [x] **In-game:** eat an ATK-boosting dish, then another of the same kind; the buff icon shows
    once, with the second dish's duration; log out and in, the buff is still there.
- `src/chair.rs`: Official `onEvtAvatarLockChairReq`, `onEvtAvatarSitDownNotify` and
  `onEvtAvatarStandUpNotify`: `SitOnChair` on the current avatar (a lock's three-second unlock
  timer kept as a deadline), held and checked only in co-op (`Scene::isInMpMode`: the world's
  mode, or a home), `FAIL` for a chair another current avatar in the scene holds or without a
  current avatar; the sit-down and stand-up then go to the whole scene, sender included. Leaving
  the scene frees the chair (`InfoHooks::avatar_left`).
  - [ ] **In-game:** on quest 398's "Take a seat by Amber" step, walk to the bench near
    (2242, 216, -895) in scene 3 and sit; the avatar sits down and the quest step completes.
  - [ ] **In-game:** in co-op, the host sits on a bench, then stands up; the guest sees the host
    sit down and stand up, and the host's own avatar does both as before.
  - [ ] **In-game:** in co-op, the host sits on a bench and the guest tries the same seat; the
    guest's avatar does not sit. Once the host stands up, the guest can sit there.
- `src/config.rs`: `CombatConfig`, the `[game.combat] abyss_kill_limbo_monster` switch.
- `src/debt.rs`: HP debts on avatars (Starlight rules): `HpDebtLimit`, `split_heal`,
  `change_hp_debts`, `set_hp_debt_limit`, `clear_hp_debt_limit`, `heal_paying_debts`.
  - [ ] **In-game:** with an HP-debt avatar in the team, use the skill that takes debt, then heal;
    the debt bar fills, then drains, and HP does not rise until the debt is paid.
- `src/drown.rs`: The `SceneEntityDrownReq` handler, official `onSceneEntityDrownReq`: a monster
  `kill`ed under `SubDrawn` (die type `DRAWN`), one without HP sent straight to the death
  pipeline (`CreatureDied` under `SubDrawn`), bosses (`KillHooks::monster_is_boss`), avatars and
  gadgets left alone, an id outside the player's scene `ENTITY_NOT_EXIST`.
  - [ ] **In-game:** `tp` to Starfell Lake in scene 3 and lure a hilichurl into deep water; it
    plays its drown animation and disappears, and the gate log stops showing 1724 for it.
- `src/element.rs`: `ElementAura` (one element per applied modifier, by raw modifier id),
  `ReactionType` (with the 3.4 codes the attack tag map names), `record_reaction` (official `metaHandleUpdateElementReaction`: a monster's
  reaction with its trigger found in the monster's scene, code 0 ignored) and
  `ElementReactionTriggered`.
- `src/energy.rs`: `EnergyGain`, `FieldPosition`, `EnergyRatios`
  (`CONST_VALUE_ENERGY_RECHANGE_RATIO`), `ball_energy`, `energy_element`, `add_energy` (one avatar
  or the scene team), `item_energy` and `use_energy_item` (the `ITEM_USE_ADD_ELEM_ENERGY` and
  `ITEM_USE_ADD_ALL_ENERGY` uses, from the player's current avatar, each gain emitting
  `ElementEnergyItemUsed`), `clear_energy`,
  `zero_energy` (on an avatar's death, and before the quest element change swaps its depot),
  `add_special_energy` and `clear_special_energy` (Mavuika's and Skirk's gauge, which no
  particle, item or `ReviveElemEnergy` reaches).
  - [x] **In-game:** use Kaeya's skill on a hilichurl and pick up its Cryo particles; each fills
    his on-field burst ring by 3 energy, so three fill about a third of it.
  - [x] **In-game:** pick up Cryo particles with Kaeya on the field, then switch to an off-field
    Electro avatar; its burst bar rose about a fifth as much per particle as Kaeya's.
  - [x] **In-game:** eat a dish that restores energy to the whole team, once with a high energy
    recharge avatar on the field; the on-field bar rises more than the off-field ones and the
    high recharge avatar gains more than the others.
- `src/error.rs`: `CombatError`.
- `src/events.rs`: `LifeStateChanged`, `HpRatioChanged` (non-avatars, with old, current and max
  HP), `AvatarHpChanged`,
  `SkillSucceeded` (an avatar caster's `EvtDoSkillSuccNotify`), `AvatarMotionChanged` (an
  accepted motion change of an owned avatar, for the watcher stats), `AvatarFellHurt` and
  `ElementEnergyItemUsed` (official `UseElementEnergyItemEvent`).
- `src/evt.rs`: `EvtBeingHitNotify` and `EvtBeingHitsCombineNotify`: each hit through `take_hit`,
  then the notify forwarded whole about no creature (the combined one always `TO_ALL`, its hits
  taken only up to official's 50, and only those forwarded under a strict switch). A dropped hit
  is forwarded with its damage cleared.
- `src/fall.rs`: `FallHurt` (`CONST_VALUE_FALL_HURT`), `FallingDamageRatio` and the `ENTITY_MOVE`
  fall damage handler, which hurts on every `LAND_SPEED` entry with no repeat check, as official,
  and emits `AvatarFellHurt` for a hurt above `f32::EPSILON`.
  - [ ] **In-game:** jump off a high cliff without gliding; the avatar loses HP on landing (the
    client's `LAND_SPEED` move), and from high enough it dies (fall death type), the party bar
    greys it out.
  - [ ] **In-game:** with a shield up (Zhongli's Jade Shield), land from the same height; HP
    drops by as much as without it, as official, whose fall hurt never consults a shield.
  - [ ] **In-game:** with `godmode` on, land from the same height; no HP is lost.
  - [ ] **In-game:** jump off the same cliff with Shikanoin Heizou and use his burst in the air
    before landing; no HP is lost on landing, while the same fall without the burst hurts.
- `src/forward.rs`: The combat notifies official only forwards (`EvtFaceToDirNotify`, bullets,
  focus, rush move, animator, forced air move, renderers, attack target (cached on its monster
  first), die end, `EvtDoSkillSuccNotify` about an avatar caster): dropped on a non-finite
  vector, else sent to the viewers of the entity named with the fields its version maps. `EntityAiSyncNotify` hands its
  alert list to world-gadget as `AiSyncAlerts` and goes to the rest of the sender's scene;
  `MassiveEntityElementOpBatchNotify` to the whole scene, sender included, unless its durability
  or shape is not finite (no `op_idx`: 7.2 maps no field for it).
  - [x] **In-game:** in co-op, A sets a grass bush on fire with Amber near B; B sees the bush
    burn too.
  - [ ] **In-game:** in co-op, the host aims a bow (focus), fires charged shots and uses a dash
    skill near the guest; the guest sees the host aim, the arrows fly and hit, and the dash move.
  - [x] **In-game:** in co-op, let a monster the host controls turn on the guest and die; the
    guest sees it face its target and play its death animation to the end.
  - [ ] **In-game:** in co-op, let a monster the host controls chase the host around a wall;
    the guest sees it path and give up as the host does, which needs `EntityAiSyncNotify`'s
    `has_path_to_target`. Expected to fail with a 6.5 to 7.0 guest, whose flags are unmapped.
  - [ ] **In-game:** in co-op, the host uses a skill that hides or shows the avatar's model (a
    stealth or dive skill); the guest sees the model hide and return with the host's.
- `src/guard.rs`: `Pile` (official `PileBoolValue` slots, `PileSlot`), `HpGuards` (invincible,
  lock HP, lock heal, limbo, threshold ratio), `GmInvincible` on the player entity.
  - [x] **In-game:** run `godmode on` and stand in a monster's attack; the HP bar does not drop.
    Run `godmode off`; the next hit lowers it.
- `src/hit.rs`: `CombatLimits` (`check_hit_sender`, `max_hit_damage`, `recompute_damage`, all
  off), `HitVerdict`, `validate_hit` (official `processEvtBeingHitInfo` and `onBeingHit` bounds),
  the `EVT_BEING_HIT` route (under `recompute_damage` an accepted hit takes `server_damage` where
  it resolves, written with `is_crit` into the forwarded hit), `PendingHits` (zero-damage hits
  on lock-HP or prop-less defenders too), `apply_pending_hits`, `CreatureDamaged`, `AvatarBeaten`,
  `CreatureHurt` (official `doHurt`, every hit on a defender not dead), `HitSource` and
  `HitSourceFn` (official `AttackResult::fromClient`'s ability and modifier applier, none for an
  anim event hit, and the hit's `amplify_reaction` for every hit; the ability rides on `CreatureDamaged` and the damage's `HpChange`, with the
  hit's attack tag for the kill).
  - [x] **In-game:** hit a hilichurl with normal attacks; its HP bar drops by the damage numbers
    the client shows and it dies when the bar is empty.
  - [x] **In-game:** in co-op, let the guest hit a monster the host's client controls; both
    clients show the same HP bar and the monster dies on both screens at the same time.
  - [x] **In-game:** stand in a monster's attack; the avatar's HP bar drops and the party HUD on a
    co-op partner's screen shows the same HP.
  - [ ] **In-game:** with `[game.combat] max_hit_damage = 1.0`, hit a hilichurl; its HP bar does
    not move and the server log warns of hits over the limit.
  - [ ] **In-game:** with `[game.combat] recompute_damage = true` and
    `open_shen_world_combat=debug`, hit a hilichurl with a physical normal attack and an Anemo
    skill; the HP bar drops by the client's numbers and the server log has no "server damage"
    line for either (a Pyro hit keeps the client's number by design).
- `src/hp.rs`: `HpReason` (client `ChangeHpReason` values), `HpChange`, `HpOutcome`, `Blocked`,
  `change_hp` with the official limbo rules, `Avatar::onDie` die types and the death's move seq
  (last move seq plus 50), `heal`, `set_hp_ratio`, the HP reason notify.
  - [ ] **In-game:** heal a damaged avatar with a healing dish; the HP bar rises and the green
    heal number shows (the update notify, then its reason notify).
  - [ ] **In-game:** fight a boss with a phase that cannot be killed before a scripted transition;
    its HP bar stops at the threshold during that phase and drops again after it.
- `src/invoke.rs`: The `SET_ATTACK_TARGET` route (`AttackTarget` cached on a monster by
  `cache_attack_target`, shared with `forward.rs`, the forward left to world-scene) and the
  `SKILL_ANCHOR_POSITION_NTF` route (a finite `SkillAnchor` on any entity, never forwarded,
  returned in the authority info's `client_extra_info`).
  - [x] **In-game:** in co-op, fight a hilichurl camp the host's client controls; on the guest's
    screen each hilichurl still turns to and attacks its target (argument 4 still forwarded).
- `src/kill.rs`: `kill`, `on_killed` (after every killing `change_hp`), `CreatureDied`,
  `AvatarDied`, `all_avatar_die` (official `allAvatarDie`: living field avatars dead with HP
  kept under the reason's die type, `DRAWN` or `ABYSS`, then `LastDeath`; `FAIL` without a
  current avatar in a scene), the `AvatarOutOfBounds` answer (official `Avatar::checkPosition`:
  the team down with `ABYSS`), `DieRecords` (a second, as official), `original_player` (up the gadget owners to
  the player, official `findOriginalPlayer`), `DieInvincible` and its
  window (`CONST_VALUE_DIE_INVINCIBLE_CONFIG`) on the player, `LastDeath` (die type and murderer
  of the player's last avatar death), `KillHooks` and `attacker_die_info` (official
  `getDieInfoFromAttacker`: a monster, else a gadget's owner), `attacker_reason` (official
  `getAttackerChangeHpReason`, `SubEnvir` for a `Lightning` gadget). An avatar's death zeroes
  its energy, resets its satiation and sets its kept motion state back to `STANDBY`. `AvatarDied`
  carries the killing change's ability (official `ChangeHpContext::ability_wtr`).
  - [x] **In-game:** let an avatar with a full burst bar die, then revive it with a revive dish;
    its burst bar is empty, and stays empty after a relog.
  - [ ] **In-game:** let the whole team die, revive at a statue; for about five seconds after the
    loading screen no monster hit lowers HP.
- `src/lib.rs`: `PLUGIN` (`world-combat`), the re-exports, the `InfoHooks::entity` hook filling
  `fight_prop_list`, `life_state` (0 for any entity without `Life` but an avatar or monster) and
  `PROP_LEVEL` in `prop_list` from `CreatureLevel`.
  - [ ] **In-game:** walk to a hilichurl camp of the world level's monster level; the name plate
    above a hilichurl shows that level.
  - [ ] **In-game:** finish the born screen with a fresh account; the field HP bar reads the
    traveler's real max HP from level and weapon, both numbers equal.
  - [x] **In-game:** in co-op, the guest joins; the host's party list shows the guest's avatar
    with a full HP bar, not empty or missing, and the guest sees the host's the same way.
  - [ ] **In-game:** open a chest, pick a flower, then hit an ore deposit and a wooden crate; each
    still reacts to the interaction or the hit.
  - [x] **In-game:** walk to a hilichurl camp; every hilichurl shows an HP bar once hit.
  - [x] **In-game:** walk up to a town NPC; it shows, plays its idle animation and opens its
    dialogue when talked to.
  - [x] **In-game:** stand next to a town NPC and attack near it; no HP bar shows above the NPC.
- `src/life.rs`: `Life`, `DieInfo`, `ReviveHp` (`Kept` revives without an HP write),
  `set_life_state`, `revive`, the life state notifies.
  - [ ] **In-game:** take fall damage until the active avatar dies; the avatar collapses, the
    party bar greys it out and a co-op partner sees the death animation.
  - [x] **In-game:** in co-op, kill a monster with one hit; the partner sees the hit effect before
    the death.
  - [x] **In-game:** revive a fallen avatar with a revive dish; it returns to the party with the
    dish's HP and can be switched in.
- `src/mist_trial.rs`: `MistTrialStats` on a mist trial dungeon's scene entity (official
  `MistTrialDungeonStatProxy`): per-player stat values keyed from the level's statistics rows,
  counted from avatar and monster hurts, monster kills by attack tag, heals, bursts, server
  reactions on monsters, gear stops and won challenges, with `damage_borne`, `reaction_counts`,
  `burst_count` and the strongest blow and its avatar; every move raises `MistTrialStatRaised`.
  Only hurts and bursts count after `settle`.
  - [ ] **In-game:** in a mist trial level whose challenge list asks for kills by plunging
    attacks, kill a monster with one; that line counts up on the challenge list right away.
- `src/persist.rs`: Save parts `world-combat/avatar-combat-state` (HP, energy, life, HP debt,
  satiation and persistent own buffs per avatar, the persistent team buffs, each buff's pending
  avatars, the `LastDeath` die type; encoded again while a buff or satiation time runs),
  `world-combat/stamina`, `world-combat/share-cd` and `world-combat/gm-invincible` (godmode,
  so it follows a relog and a co-op join).
  - [ ] **In-game:** run `godmode on` for a player, then have it join another player's world;
    in the host's world a monster's hits leave its HP bar full.
  - [ ] **In-game:** with an HP-debt avatar, take HP debt with its skill, log out and back in; the
    debt bar shows the same debt.
  - [x] **In-game:** log out with a damaged avatar and log back in; its HP is unchanged on the
    field HP bar and on the party and attributes pages.
- `src/props/formula.rs`: `max_hp`, `cur_attack`, `cur_defense`, `cur_speed`,
  `charge_efficiency`, `hp_ratio`, `normalise_hp`.
- `src/props/gadget.rs`: `GadgetCombat` and `gadget_combat` (official `Gadget::assignProp`: the
  prop row's curve-scaled bases, else the config's flat props, else `from_creator`) and
  `init_gadget_props` (a `from_creator` gadget copies its creator's base layer and level; full
  HP, alive from 0.01 HP, the config's lock HP and invincible piles).
- `src/props/init.rs`: `init_avatar_combat`, `SavedCombat` and `SavedHpDebts` restore (the debt
  floored at 0), `saved_view` (that restore ahead of the first recalc), `CreatureLevel`,
  `MpScale`, `init_monster_props` (with the config's `isInvincible` and `isLockHP` in the base
  guard slots), `refresh_mp_props`, `adjust_monster_level`.
  - [ ] **In-game:** hit a monster whose config sets `isLockHP` (the Abyss Ice slime ball,
    `ConfigMonster_Abyss_Ice_01_SlimeBallV2`) until its bar should empty, walk out of view and
    back; the HP bar shows the same value as before the hits.
  - [x] **In-game:** drown with a full-HP team and log out before the revive screen; after logging
    back in every avatar stands a tenth of its max HP down, not at a third of max.
- `src/props/mod.rs`: `FightProps` (base, ability, derived, current tables), `PropTable`, `Layer`,
  `DERIVED`, `CUR`, `client_map` and the appear info `appear_map`, `special_energy` (the
  `MAX_SPECIAL_ENERGY` gauge) and `burst_pool` (element energy, else the gauge: recalc clamp,
  save and restore).
- `src/props/notify.rs`: `PropDiff`, `diff`, `send_diff`, `fight_prop_pairs`,
  `send_full_avatar_props` (the appear map, as official), the login burst part for avatars
  already summed.
  - [ ] **In-game:** take fall damage, kill the client and log in again within the reconnect
    hold; the party and attributes pages show the same damaged HP as the field HP bar.
- `src/props/recalc.rs`: `CombatSet`, `InCombat`, `Refresh`, `refresh` (diffs the appear map, so
  an ability-only change sends only max HP and max energy, as official `flushModifiedProps`), the
  `recalc_fight_props` react system; an avatar's first sum sends `AvatarFightPropNotify`.
  - [ ] **In-game:** log in and open the attributes page of the main character; Max HP, ATK, DEF,
    crit rate and energy recharge equal the values computed by hand from the 7.2 tables for that
    level and gear.
  - [ ] **In-game:** equip an artifact with an HP% main stat on a damaged avatar; Max HP rises on
    the attributes page and the HP bar keeps the same fraction.
  - [x] **In-game:** open the attributes page of every avatar in the team, detail view included;
    every value shows although no `FIGHT_PROP_NONEXTRA_*` is sent.
  - [x] **In-game:** eat an ATK-boosting dish and open the attributes page at once, before any
    teleport; it shows the dish's ATK bonus once, and the gate trace shows no
    `AvatarFightPropUpdateNotify` carrying ATK for it.
- `src/proto.rs`: The generated `open_shen.world_combat` save messages.
- `src/reaction.rs`: Official `tryTriggerElementReactionByHurt` and `ByAttackTag`:
  `reaction_by_attack_tag` (the static 26-tag map), `ShockSource` (official
  `last_shock_modifier_ori_src_entity_id_`), `WatchedReaction` and `ReactionSite`; a hit's attack
  tag on a monster with an attacker resolves its source (the attacker for the mushroom tags, the
  shock source for Shock, else the modifier's applier) up to its player, and reports the HP drop
  and death after the damage. The animal checks are the watchers'. A hit whose
  `amplify_reaction` is Melt or Vaporize counts that for the attacker's player instead.
  - [ ] **In-game:** with achievement 82028 open, superconduct-kill four hilichurls within 2 s
    (Cryo on them, then an Electro hit that kills); the achievement completes.
  - [ ] **In-game:** with achievement 82022 open, swirl Pyro, Hydro, Electro and Cryo within 2 s;
    the achievement completes.
  - [x] **In-game:** with achievement 82025 open, freeze four hilichurls within 2 s; the
    achievement completes.
  - [ ] **In-game:** with achievement 82034 open, melt-kill four hilichurls within 2 s (Cryo on
    them, then a Pyro hit that melts and kills each); the achievement completes.
- `src/recompute.rs`: `server_damage`, official 3.4 `Creature::onBeingHit` (defense,
  `LevelSuppressExcelConfigData`, `AttackAttenuationExcelConfigData`, the hashed critical roll,
  rock ratios, the 0.01 floor, the 9,999,999 cap, `ClampDamageReceivedMixin`'s clamp, the Melt
  and Vaporize amplify ratio with the attacker's reaction bonus and elemental mastery);
  `DamageHooks` (the attack site, the damage mixins, avatar levels and the hit's source, filled
  above this crate),
  `AttackConfig`, `HitCalc`, `DamageClamp`, `DamageProps` (`DAMAGE_PROPS`). None, so the client's
  number, for a weapon or massive defender, an unresolved site, a side without a level, an unknown
  element, a mixin it does not model (`HitCalc.unresolved`), an overdose hit, a reaction tag
  without attacker props and an amplified gadget hit, each with a `debug!`.
  - [ ] **In-game:** with `recompute_damage` on, melt a Cryo-affected hilichurl with Bennett's
    Pyro normal attack; the server's HP drop for that hit matches the doubled number the client
    shows, and the server log has no keep-the-client line for it.
- `src/revive.rs`: `ReviveRules` (`CONST_VALUE_NO_HURT_DIE_SUB_HP_PERCENT`,
  `CONST_VALUE_HURT_REVIVE_HP_PERCENT`), `team_death`, the `InfoHooks::joined`
  entry revive (official `initEnterSceneAvatar`: a dead current avatar gives way to the first
  living one, or after the no-hurt cut to the last one left alive, through the seam's
  `ReviveHooks::set_current`, and stamina is topped up to the hurt revive percent of max) with
  `AllDiedEntry` and `take_all_died_entry`, `EntryRefresh` (official `refresh_avatar_vec`: the
  avatars the entry revive touched, told on `SceneInitFinished` after the burst, each its HP then
  an `AvatarLifeStateChangeNotify`), `ReviveAfterDie` with
  `mark_revive_after_die`, and `after_die_animation` (official `procAfterAvatarDie` up to its
  choice, `OthersAlive` naming the first living field avatar).
  - [ ] **In-game:** die to fall damage with a one-avatar team; the revive screen appears and the
    avatar revives at a statue/waypoint.
  - [x] **In-game:** let the whole team die to monsters and press revive; after the loading screen
    every avatar stands with about a third of its max HP.
  - [x] **In-game:** drown with a full-HP team; after the loading screen the team stands back at
    the shore, each avatar a tenth of its max HP down.
  - [x] **In-game:** drown with the current avatar at or below a tenth of its max HP and another
    above; the living one loads in as the current avatar.
  - [x] **In-game:** swim until stamina runs out and drown; after the loading screen the stamina
    wheel is about a third full, not empty.
- `src/satiation.rs`: `Satiation`, `SatiationParams` (`CONST_VALUE_SATIATION_PARAM`), official
  `refresh`, `is_full` and `add`, `satiation_full`, `add_satiation` (props 1003 and 1004, then
  `AvatarSatiationDataNotify`), `reset_satiation`, `start_decay_on_entry` (the
  `InfoHooks::joined` entry that starts a loaded satiation's decay), the game clock timer that
  writes a satiation back once it has decayed.
  - [x] **In-game:** eat healing dishes until the client says the character is full; the next dish
    is refused, and after about thirty seconds plus the decay time eating works again.
  - [x] **In-game:** eat healing dishes until full, log out and back in at once; the next dish is
    still refused, and eating works again once the rest of the penalty and decay has run.
- `src/share_cd.rs`: Official `PlayerShareCDComp` with 7.2's `maxChargeNum`: `ShareCooldowns`
  (charges per id on the player), `check_share_cd` (each cooldown plus `ShareCdBuffer`,
  `CONST_VALUE_SHARECD_SERVER_BUFFER_TIME`), `update_share_cd`, `clear_share_cd` (7.2's
  `ClearShareCD`), player or wall time by the row.
- `src/stamina.rs`: `StaminaRecovery`, `StaminaMotion`, `StaminaCosts`, `StaminaHooks` (the
  monster alert that picks the dash cost slot), `change_stamina`,
  `set_limit`, `set_temporary_stamina` (the console's GM write), the 200 ms drain and recovery timer, the `ENTITY_MOVE` motion costs and the
  `SceneAvatarStaminaStepReq` handler. An accepted motion change emits `AvatarMotionChanged`. `change_avatar_stamina` (official `Avatar::changeStamina`,
  for the motion change, swim dash tick and step costs here, and world-ability's ability costs and
  the console's GM stamina set outside) drowns the team (`all_avatar_die`) when a
  swimming avatar's stamina reaches zero, or any avatar's with `force_zero_die`. An avatar
  leaving a scene stands and stops dashing (`clear_motion_state`, official `clearMotionState`);
  `on_disconnect` does the same to the current avatar and stops its timer (`TimerStopped`, official
  `stopTimer`) until it enters a scene again.
  - [x] **In-game:** sprint until stamina runs low, then stand still; the stamina wheel drains
    while sprinting, waits about 1.5 s, then refills, and is never corrected by a jump.
  - [x] **In-game:** climb a cliff and swim across a lake; the wheel drains while climbing and
    swimming and refills on land.
  - [x] **In-game:** glide for 10 s; the wheel drains while gliding and refills after landing.
  - [x] **In-game:** sprint until the wheel is half empty, stop, and log out within a second; after
    logging back in the wheel starts at or above the logout value and below full, never reset to
    full.
  - [x] **In-game:** swim an avatar in deep water until stamina runs out; the drown animation
    plays and the team loads back in at the shore.
- `src/statistic.rs`: `DungeonFightStatistic` on a scene entity (official `DungeonFightStatistic`):
  avatar and monster hits from `apply_pending_hits`, monster kills from `on_killed` and skills from
  `EvtDoSkillSuccNotify` counted per avatar, a summon's credited to its top owner; 050's tower
  levels put one on.
- `src/testing.rs`: Test harness: one scene, its owner viewing it, creatures placed by hand.
