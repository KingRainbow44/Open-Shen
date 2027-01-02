# Index of `avatar/`

The `player-core/avatars` part: the avatar roster on the shared avatar entity, obtaining avatars,
the avatar save part and the avatar login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `anim.rs`: `AnimHash` (official `Avatar::anim_hash`, runtime only, never saved) and the
  `AvatarChangeAnimHashReq` handler (any avatar of the player, trial and mirror ones too; the guid
  echoed either way), the hash written into `AvatarInfo` and `AvatarSceneInfo`; the 7.2
  `EntityChangeAnimHashReq` (the avatar by scene entity id, `ENTITY_NOT_EXIST` for none).
- `expedition.rs`: `AvatarExpedition` (official `AvatarExpeditionComp`: absent is `NONE`),
  `expedition_slots` (official `getAvatarExpeditionCountLimit`), `check_start` and `start` (official
  `onAvatarExpeditionStartReq` order and retcodes, a fallen avatar refused through the view's
  life state, one on an activity expedition path through feature-activity's
  `ExpeditionPathAvatars`, `ExpeditionStarted` per avatar sent out, a wall timer to `FINISH_WAIT_REWARD` with a
  one-avatar `AvatarExpeditionDataNotify` and `ExpeditionFinished`, caught up silently on
  `Spawned`; a start later than
  now, left by a clock since set back, starts again now, and a timer a live clock rewind fires
  before the end re-arms for it; `on_clock_rewound` moves a running start back by the rewind and
  resends it), `shorten_ratio` and
  `expedition_duration` (official `startExpedition` and `hourToSec`: the avatar's best
  `PROUD_EFFECT_EXPEDITION_SHORTEN_TIME` for the expedition's city, fixed at the start and
  saved), `requested_starts` (the 7.2 `basic_info_list`, else the single fields) and `start_all`
  (each entry checked and started in turn, a refused one skipped; the answer lists the started
  ones, and the refused ones' retcodes in `retcode_list` when any started),
  `call_back` (a running one ends with no reward), `take_reward` (one roll of the hours'
  drop, reason `EXPEDITION`, plus the extra output passives' share: official `takeReward`'s best
  hit ratio for the city and hours, then `randomExtraItemsForLifeEffectTalent`), `reward_targets` (the asked avatar, or with the 7.2 `is_claim_all`
  every one waiting for its reward, in guid order), the four expedition handlers (the reward
  answer fills the 3.4 `item_list` and the 7.2 `item_data_list`, one entry per avatar taken with
  its guid; a refused avatar keeps its reward and its retcode goes into `retcode_list`) and the
  login burst notify listing every formal avatar.
- `fetter.rs`: Friendship: `AvatarFetter` (formal avatars, level 1 from obtain or `Spawned`),
  `max_level_count` (avatars at the top level), `walk_exp` and `add_exp` (official `addExpNumber`, the exp dropped at the top level, none for a
  mirror, one `FetterLevelUp` when the level moved),
  `add_team_exp` (team's `team_product_avatars` but the travelers, one `AvatarFetterDataNotify`),
  `add_exp_for` (listed avatar ids, one notify; the home's companionship exp), the
  `AvatarInfo.fetter_info` entry list from the five fetter files (official
  `checkRefreshFettersInVec` states and 1-based cond indices), `take_level_reward` with the
  `AvatarFetterLevelRewardReq` handler (official `getFetterLevelReward`), and the entry refresh:
  `ShownFetters`, `refresh_related` with `FetterFact` (quest, parent quest, point, pose, player
  birthday, true once basic's `LoginOnBirthday` is set) and the
  level, promote and point unlock listener, one notify per avatar whose entries changed;
  `unlock_photograph_pose` (`ITEM_USE_UNLOCK_PHOTOGRAPH_POSE`).
- `focus.rs`: `AvatarFocus` (official `FormalAvatar::is_focus`, sent in `AvatarInfo`) and the
  `FocusAvatarReq` handler (formal avatars only, `CAN_NOT_FIND_AVATAR` with nothing echoed).
- `force/mod.rs`: `ForceParams` (`CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM`'s nine ratios),
  `combat_force` (official `calcAvatarCombatForce` over every prop source, ability included),
  `comparison_factor` (official `calcCombatForceComparisonFactor`), the weight `trial.rs` compares.
- `force/strengthen.rs`: `strengthen_point` (official `Avatar::getStrengthenPoint`: quality and
  level, weapon, worn artifacts and current depot skill levels from 017's strengthen rows) and
  `strengthen_point_data` (official `getDungeonStrengthenPointData` over a chosen team).
- `info.rs`: `avatar_info` (prop map, fight props, life state, skill levels, inherent and, apart, special proud skills,
  talents, core proud skill level, extra skill levels, the `skill_map` charges of
  `ModifySkillPoint` merged with the cooldowns of the seam's `SkillCooldowns`, the worn trace effect and weapon skin, the focus flag and anim hash, equip guids, the
  `team_resonance_list` of team's `TeamResonances`, then the game's
  `WorldAvatarView` fill of the world-owned fields; its `life_state` read, alive without one),
  `avatar_data_notify` (team fields from
  `team::fill_avatar_data`, the renames), `notify_all` (the `AvatarDataNotify` burst part, trial avatars and mirrors after
  the roster, then `AvatarWeaponSkinDataNotify`, then `AvatarExpeditionDataNotify`, last the level-up plan), the trial type and `trial_avatar_info`, `write_scene_info` for `AvatarSceneInfo` with its artifacts and
  its weapon (gadget id from the weapon row, empty ability and renderer blocks),
  `level_prop_pair` (the `PROP_LEVEL` pair of `SceneEntityInfo.prop_list`), `send_changed_props`
  (`AvatarPropNotify` with the level, exp and promote level that changed), `WorldAvatarView` (the
  seam's reader of the avatar's scene entity id, 0 when unset or off field, its scene entity, its
  combat state, and its fill of the world-owned fields), `notify_skill_info` (official
  `notifySkillInfo`: `AvatarSkillInfoNotify` with the avatar's cooling skills to its own player,
  none when empty).
- `level.rs`: `add_exp` (official `FormalAvatar::addExp`: zeroed at the cap, held at the last
  level row), `check_upgrade` and `upgrade` for exp books (official `checkAvatarUpgrade`: Mora
  from the quality's cost ratio, a feed that reaches the cap without one book refused),
  `upgrade_in_order` (both per item, the first refusal stopping the rest),
  `check_promote`, `promote` and the `AvatarPromoteReq` handler (official
  `checkUpgradePromoteLevel` retcodes), `open_special_prouds` (a finished quest's special proud
  skills, sent in `ProudSkillChangeNotify`), `TakenPromoteRewards`, `take_promote_reward` with the
  `AvatarPromoteGetRewardReq` handler (official `takeAvatarPromoteReward`) and the pending
  promote reward list, `max_level`, `raise_to_level` (a card's initial level),
  `check_extra_level`, `extra_level` and the 7.2 `AvatarExtraLevelUpgradeReq` handler (levels 95
  to 100: the 7.2 client's check of the top promote row, its cap and an `extra_levels` step from
  the level; reason 1214; the level sent by `AvatarPropNotify` only), `set_level_by_gm` and
  `GmLevelError` (official GM `BREAK` then `LEVEL`: the promote level raised a step at a time to
  the row the level needs, then the level, free), the `AvatarLevelUp` and
  `AvatarPromoted` events, `ProudSkillChangeNotify` (entity id from `WorldAvatarView`) when a
  promotion opens an inherent proud skill.
- `mirror.rs`: Mirror avatars (official `MirrorAvatar::initByAvatar`): `SnapshotKind` (official
  `AvatarSnapshotType`), `MirrorAvatar`, `snapshot` (a copy with the current depot only, the
  extra props, and its gear spawned as `TrialEquip` under fresh guids, `AvatarAddNotify`, replacing an earlier one of
  the source and kind only once the copy exists), `mirror_of`, `mirrors`, `by_guid`, `remove_kind`
  (off the team, despawned in `Phase::Player` with one `AvatarDelNotify`), the `Spawned` redress
  of loaded mirrors. The mist trial and the crystal link (062) lend them.
- `mod.rs`: `register`, `AvatarCore`, `AvatarDepots`, `Roster`, `ChooseAvatar`, `by_id`, `by_guid`,
  `by_guid_with_trials` (trial avatars, mirrors and the shooter too), `born_male`, `ids`, `avatars`, `count`, `talent_count`, `choose_avatar`, the burst rank, the
  `Spawned` rebuild of the item summaries, roster, depots, scene info and prop sources, which hides
  avatars the pack lacks and repeated avatar ids, keeps the shooter out of the roster and chooses a
  Traveler for a save that names none.
- `obtain.rs`: `obtain`, `ObtainOutcome`, `AddNotify`, `AvatarAddNotify` (a sent one joins a
  current team of three or fewer outside co-op and a quest lock, `is_in_team` set), the initial
  weapon granted and worn, the avatar's profile pictures unlocked, `constellation_item` and
  `duplicate_items` (the Masterless Stella Fortuna for a
  five-star at six by `CONST_VALUE_RARE_GROWTH_PARAM`, then the card change row's items for the
  repeat, its rarity's row for an avatar without one; without the table the constellation
  material below six) granted for a duplicate with `AddNoGachaAvatarCardNotify`; `gain_from_card`, the
  `ITEM_USE_GAIN_AVATAR` card (initial level raised, the card's `AddNoGachaAvatarCardNotify`);
  `add_talent_material`, the 7.2 `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL` (the avatar's
  constellation item).
- `persist.rs`: `AVATARS`, the `player-core/avatars` entry, `ChooseAvatar`, every depot's skill
  levels and unlocked talents, the owned and worn trace effects and weapon skins and the worn
  weapon's and artifacts' links (`LinkSlot` index the `EquipType`) included; trial avatars as
  `TrialAvatarBin` (activity ones left out), an unknown grant reason dropped; skill cooldowns with
  at least `CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME` left (`SkillCdBin`), all loaded back unless
  `CooldownRestore` (`[game.player] official_cooldown_restore`) keeps only `needStore` skills';
  equip affix cooldowns still running (`EquipAffixCdBin`, official `avatar_equip_affix_list`);
  costumes, friendship, taken promote rewards, expeditions, renames and the focus flag; mirrors
  with their kind, source and gear by value (`MirrorBin`), a mirror being removed left out.
  taken promote rewards, expeditions, renames, the focus flag and extra props; mirrors with their kind, source and gear by value
- `props/extra.rs`: `AvatarExtraProps` (official `ExtraPropComp`), `add_extra_prop` (official
  `addExtraProp`, the count capped at the row's `maxCount`, an id without a row ignored),
  `extra_props` (each prop the count times its value, truncated) and `rebuild_extra`, the `Extra`
  source, run on `Spawned` and after each add.
- `props/mod.rs`: `base_props`, `max_energy`, `special_energy` (a special energy burst's gauge size
  and start cost into `Base`), `equip_props` (weapon base, sub stat and refinement affix,
  artifact main stat by level row and sub stats, set bonuses), `active_set_affixes`, `rebuild_base`
  and `rebuild_equip` for `PropSources::Base` and `Equip`, the equip affixes' talents and
  abilities under `EquipAffix` (official `getAllTargetAbilitiesFromEquipComp`; no weapon affix
  where an exclusive rule bars the login's platform, official `calcWeaponEquipAffix`, refreshed by
  the `Login` hook `refresh_weapon_affixes`), `talent_sources`,
  `team_talents` (the `isTeamTalent` rows of the same order), `charge_deltas` and
  `rebuild_talent` (official `foreachMyTalent` order: unlocked talents, inherent proud skills,
  then each skill's proud skill at its level plus its extra levels, by skill id: `addProps` into
  `PropSources::Talent`, `AddAbility` hashes into `GrantedAbilities`, open configs with `paramList`
  into `GrantedTalents`), `depot_abilities` and `rebuild_depot` (the current depot's
  `skillDepotAbilityGroup` targets into `GrantedAbilities` under `SkillDepot`, official
  `getCurSkillDepotAbilitiesFromAbilityGroup`), `fight_prop_map` totals (the `Ability` source reaches only max HP and
  max energy, as official).
- `recommend.rs`: The 7.2 character screen's `GetAvatarRecommendationReq` and
  `GetReliquaryRecommendationReq`, answered `SUCC` with no recommendation, the reliquary answer
  echoing the avatar id and element type; official `GetGameplayRecommendationReq` and the
  Training Guide's `BatchGetGameplayRecommendationReq` (the request echoed, one entry per
  request), each entry from the avatar's server recommendation row: the depot's skill order, a
  slot's main stats or the 7.2 weapon list, plain or by element, and no sets for the 7.2 set
  requests, `AVATAR_ID_ERROR` without a row.
- `rename/audit.rs`: The item rename audit: `RenameCooldown` (official `updateAvatarRenameCoolDown`
  over `CONST_VALUE_AVATAR_RENAME_COOL_DOWM`), the switch (`[game.audit]` on and the row's audit
  fail mail), the parked audit with `SubmitRenameAudit`, `on_audit_result` (the verdict, a fail
  mailing the rename item back as a `SendKeyedMail` keyed by the audit, or granting it without
  the mail id), the login auto fail after `CONST_VALUE_AVATAR_RENAME_AUTO_FAIL_HOUR` whatever the
  switch and the inappropriate name reset, `ResetReason`, `ResetOutcome` and `reset` (official
  `resetAvatarRename` and its mails).
- `rename/mod.rs`: `AvatarRenames` (official `AvatarRenameData` by avatar, owned or not, with its
  pending `RenameAudit`), `renamed_by_quest`, `rename_by_quest` (the trimmed name),
  `notify_renames` (`AvatarRenameInfoNotify` of every rename), `rename_list`, and the
  `ItemRenameAvatarReq` handler (a running cooldown answers `AVATAR_RENAME_IN_CD` with `cd_time`)
  with `check_item_rename` (official order, `AVATAR_RENAME_IN_AUDIT` while one waits) and
  `rename_with_item` (one rename item paid, then parked for a verdict or set at once).
- `shooter.rs`: The shooter (7.0's 10000134 or 10000135): `ShooterAvatar` on the player, never in
  `Roster`; `give` (it and its first gun, once, by the pack's `CONST_VALUE_TPS_*` rows),
  `client_knows` (not 6.5, 6.6 and 7.0, whose login lists leave both out), the guns of
  `AvatarInfo` and the scene info, `send_ammunition` (the whole stock), `change_ammunition`
  (follows the client's shots, answers a box's rounds up to the stock's most), `refill_fielded`, `keep_own` (of two in a save the one the player was born as),
  `wear_guns`, `unlock_gun_accessory` and `guns_changed` (`ShooterGunsChanged`).
- `skill/depot.rs`: `check_change_element` (official `avatarChangeElementType`: the world scene the
  player is in, an area the world owner unlocked, its level 1 row's element, the traveler only),
  `check_change_trial_depot` (a quest fight's change of a lent Traveler, by depot),
  `check_change_element_to` and `change_element` (official `changeElemType` and
  `changeSkillDepotId` on the current avatar: the candidate depot whose energy skill costs the
  element, its state opened, the base, talent and depot sources rebuilt,
  `AvatarSkillDepotChangeNotify` to the avatar's scene, else its owner, then `ElementChanged` with
  the old and new depot's element), `DepotPlan` (the caller zeroes the energy first); the 7.2 `unlocked_skill_depot_id_list` in the notify, `AvatarInfo` and
  `AvatarSceneInfo` names every depot the avatar has used; `element` (official
  `getCurElementType` of any avatar entity, a copy included).
- `skill/mod.rs`: `DepotState` (skill levels, unlocked talents, inherent proud skills),
  `ProudSkillId`, `TalentId`, `open_depot` (the skills and inherent proud skills a depot opens,
  official `checkOpenSkillDepot`), `finished_special_prouds` (the special ones whose quests are
  finished, which `open_depots` adds), `check_skill_upgrade` and `upgrade_skill` (which rebuilds
  `Talent`) with the `AvatarSkillUpgradeReq` handler (official `upgradeAvatarSkill`),
  `set_skill_levels_by_gm` (the depot's three `SkillLevels`, free, all or none),
  `check_unlock_talent` and `unlock_talent` with the
  `UnlockAvatarTalentReq` handler (official `unlockTalent`), `constellation_talents` and
  `unlock_constellations` (official GM `TALENT UNLOCK` by count, free), `extra_levels` (the
  `AddTalentExtraLevel` bonus by proud skill group, official `findTalent` slots, from the
  talents, inherent proud skills and lent team talents of `extra_configs`), then the new
  talent's `ProudSkillExtraLevelNotify` and `AvatarSkillMaxChargeCountNotify` in mixin order.
- `skin/fashion.rs`: `CostumeId`, `unlock_costume` (official `addCostume`:
  `AvatarGainCostumeNotify`, the 7.2 `ByCostume` pictures), the `isDefaultUnlock` costumes unlocked
  the same way at each login (a fresh login drops their notify; the burst's `owned_costume_list`
  carries them), `check_change_costume` and `change_costume` with the `AvatarChangeCostumeReq`
  handler (official `avatarChangeCostume` retcodes, refused in a dungeon and while the current
  avatar fights, 0 the default outfit, the head image following), `wear_by_quest` (an owned outfit,
  anywhere), the
  owned and worn costume readers; a successful change raises `CostumeChanged`, on which the game
  sends the avatar's cooling skills after the response (official `notifySkillInfo`). Wind gliders:
  `FlycloakId`, `unlock_flycloak` (official `addFlycloak`, `AvatarGainFlycloakNotify`, the
  `ITEM_USE_GAIN_FLYCLOAK` use op), `check_wear_flycloak` and `wear_flycloak` with the
  `AvatarWearFlycloakReq` handler (the 7.2 guid list, `AvatarFlycloakChangeNotify` to the world
  per changed avatar; a glider an exclusive rule keeps off the login's platform refused with 169,
  `FLYCLOAK_PLATFORM_TYPE_ERR`), the login hook that silently puts 140001 back on an avatar
  wearing one (official `FashionComp::onLogin`), the owned and worn glider readers (140001 owned
  and worn by default). `BeyondDelCostumeSetReq` and `BeyondRenameCostumeSetReq` answer
  `FEATURE_CLOSED`: Beyond costume sets are not built.
- `skin/mod.rs`: `TraceEffectId`, `WeaponSkinId`, `PhotographPoseId`, `Wardrobe` (owned costumes,
  trace effects, weapon skins, gained gliders and photograph poses), `AvatarFashion` (the worn
  ones), `unlock_trace_effect` with `AvatarGainTraceEffectNotify`, `check_trace` and
  `set_trace` with the `AvatarChangeTraceEffectReq` handler (the row's `avatarId` must be the
  avatar's), `unlock_weapon_skins`, `check_wear_skin` and `wear_skin` with the
  `AvatarChangeWeaponSkinReq` handler (formal avatars of the skin's `weaponType`,
  `WeaponSkinChanged` once per avatar on success, a guid listed twice counted once), and
  `weapon_skin_data`, the `AvatarWeaponSkinDataNotify` sent on unlock, on wear and in the burst.
- `training.rs`: `TrainingPlans`, the Training Guide's level-up plan: the add, set and remove
  handlers, each sending the whole plan, which the burst sends too.
- `trial.rs`: Official trial avatars: `TrialId`, `TrialGrant` (main and granting sub quest, or
  `Activity`, reason 13, `MistTrial`, reason 4, `TrialAvatarActivity`, reason 2, `ElementTrial`, reason 3, `RoleCombat`, reason 0, `CrystalLink`, reason 7, `VintageHunting`, reason 12, `IrodoriMaster`, reason 8, or `InstableSpray`, reason 10, all never saved), `TrialAvatar`, `GrantMode`, `DelNotify`, `trial_avatars`,
  `grant` (official `setUpTrialAvatarInTeam` without the lock team: a fielded formal avatar of the
  id that the trial does not outweigh stays and nothing is sent, else `AvatarAddNotify`, the temp
  team's `AvatarTeamUpdateNotify`, then it leads), `taken_by_another` (official `addTrialAvatar`'s
  refusal checked ahead: another trial holds the row's avatar, the same lending's own excepted),
  `remove` and `remove_by_grant` (off the team at
  once, a removed lead handing `last_current` to the new one, despawned with its gear and
  `AvatarDelNotify` in `Phase::Player`), `adjusted_level` (the world level formula of a dynamic
  trial), `promote_at`, the loadout from the trial, template and trial reliquary rows (official
  `initTrialConfig`: a row with the seeded server columns takes its own weapon at the dynamic
  level, artifacts, talents, inherent proud skills and skill level, each list its template's when
  flagged; a row without them the template's and the avatar's initial weapon; the row's
  `specifiedCostumeId` worn, else the avatar's replace costume row), and the `Spawned`
  rebuild of saved trial avatars.
