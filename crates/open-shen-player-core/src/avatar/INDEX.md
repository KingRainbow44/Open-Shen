# Index of `avatar/`

The `player-core/avatars` part: the avatar roster on the shared avatar entity, obtaining avatars,
the avatar save part and the avatar login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `depot.rs`: `check_change_element_to` and `change_element` (official `changeElemType` and
  `changeSkillDepotId` on the current avatar: the candidate depot whose energy skill costs the
  element, its state opened, the base, talent and depot sources rebuilt,
  `AvatarSkillDepotChangeNotify` to the avatar's scene, else its owner, then `ElementChanged` with
  the old and new depot's element), `DepotPlan` (the caller zeroes the energy first); the 7.2 `unlocked_skill_depot_id_list` in the notify, `AvatarInfo` and
  `AvatarSceneInfo` names every depot the avatar has used.
  - [ ] **In-game:** resonate the traveler with a second element at a statue, then open the
    talents page; both elements' talents can be viewed and the second keeps its levels after a
    relog.
- `expedition.rs`: `AvatarExpedition` (official `AvatarExpeditionComp`: absent is `NONE`),
  `expedition_slots` (official `getAvatarExpeditionCountLimit`), `check_start` and `start` (official
  `onAvatarExpeditionStartReq` order and retcodes, a wall timer to `FINISH_WAIT_REWARD` with a
  one-avatar `AvatarExpeditionDataNotify` and `ExpeditionFinished`, caught up silently on
  `Spawned`; a start later than
  now, left by a clock since set back, starts again now, and a timer a live clock rewind fires
  before the end re-arms for it), `shorten_ratio` and
  `expedition_duration` (official `startExpedition` and `hourToSec`: the avatar's best
  `PROUD_EFFECT_EXPEDITION_SHORTEN_TIME` for the expedition's city, fixed at the start and
  saved), `requested_starts` (the 7.2 `basic_info_list`, else the single fields) and `start_all`
  (each entry checked and started in turn, a refused one skipped; the answer lists the started
  ones), `call_back` (a running one ends with no reward), `take_reward` (one roll of the hours'
  drop, reason `EXPEDITION`, plus the extra output passives' share: official `takeReward`'s best
  hit ratio for the city and hours, then `randomExtraItemsForLifeEffectTalent`), `reward_targets` (the asked avatar, or with the 7.2 `is_claim_all`
  every one waiting for its reward, in guid order), the four expedition handlers (the reward
  answer fills the 3.4 `item_list` and the 7.2 `item_data_list`, one entry per avatar taken with
  its guid; a refused avatar keeps its reward and its retcode goes into `retcode_list`) and the
  login burst notify listing every formal avatar.
  - [ ] **In-game:** `prop player_level 14` and `unlockmap` (expedition 101 needs scene 3 point
    7), then from waypoint 6 (scene 3, x 2683, z -1642) walk to Katheryne at the Adventurers'
    Guild and open Expeditions; send an avatar out for 4 hours; after them, a relog in between,
    the avatar shows as done, the reward is collected and the avatar is free again. Call back a
    second one early; it returns with no reward. Both states hold after a relog.
  - [ ] **In-game:** collect a finished expedition's reward; the reward screen lists the items
    granted on a row that shows the avatar, not `?`.
  - [ ] **In-game:** send two characters on expeditions at once; both show as dispatched, and
    after their time both rewards can be collected.
  - [ ] **In-game:** send Fischl or Bennett on a four hour Mondstadt expedition; the page shows
    three hours left, and the avatar is done after three hours, also across a relog. Another
    avatar sent at the same time still takes four.
  - [ ] **In-game:** with two expeditions finished, press the expedition page's claim-all button;
    both avatars come back free and the reward screen lists both rewards.
  - [ ] **In-game:** send an avatar whose passive raises expedition output (7.2 proud skill
    602301 or another `PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT` row) on a 20 hour expedition in that
    passive's city and collect it; the reward screen shows the extra items (about a quarter of
    the drop) apart from the drop, and the bag gains both.
  - [ ] **In-game:** with the admin clock offset at +1 hour, send an avatar on a four hour
    expedition, wait a minute and set the offset back to 0; the avatar shows as done when the
    page's countdown ends, and its reward can be collected without a relog.
- `fashion.rs`: `CostumeId`, `unlock_costume` (official `addCostume`: `AvatarGainCostumeNotify`,
  the 7.2 `ByCostume` pictures), the `isDefaultUnlock` costumes unlocked the same way at each
  login (a fresh login drops their notify; the burst's `owned_costume_list` carries them),
  `check_change_costume` and `change_costume` with the `AvatarChangeCostumeReq` handler
  (official `avatarChangeCostume` retcodes, 0 the default outfit, the head image following), the
  owned and worn costume readers; a successful change raises `CostumeChanged`, on which the game
  sends the avatar's cooling skills after the response (official `notifySkillInfo`).
  - [ ] **In-game:** obtain a costume item (340000, Barbara's) by command, open Barbara's outfit
    page and wear it; the model changes in the menu and on the field, a co-op partner sees it,
    and it is still worn after a relog. Wear the default outfit again; the model changes back.
  - [ ] **In-game:** use Barbara's elemental skill, then change her outfit while it cools; the
    skill button still shows the cooldown running after the change.
- `fetter.rs`: Friendship: `AvatarFetter` (formal avatars, level 1 from obtain or `Spawned`),
  `walk_exp` and `add_exp` (official `addExpNumber`, the exp dropped at the top level, none for a
  mirror),
  `add_team_exp` (the active team but the travelers, one `AvatarFetterDataNotify`),
  `add_exp_for` (listed avatar ids, one notify; the home's companionship exp), the
  `AvatarInfo.fetter_info` entry list from the five fetter files (official
  `checkRefreshFettersInVec` states and 1-based cond indices), `take_level_reward` with the
  `AvatarFetterLevelRewardReq` handler (official `getFetterLevelReward`).
  - [x] **In-game:** give an avatar in the team friendship exp (item 105) by command up to level
    10, open its friendship page and claim the reward (the 7.2 claim names no level); the level
    and voice lines update, and the reward shows as claimed after a relog.
  - [ ] **In-game:** after that claim, the avatar's name card shows in the name card list.
- `force.rs`: `ForceParams` (`CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM`'s nine ratios),
  `combat_force` (official `calcAvatarCombatForce` over every prop source, ability included),
  `comparison_factor` (official `calcCombatForceComparisonFactor`), the weight `trial.rs` compares.
- `info.rs`: `avatar_info` (prop map, fight props, life state, skill levels, inherent proud skills,
  talents, core proud skill level, extra skill levels, the `skill_map` charges of
  `ModifySkillPoint` merged with the cooldowns of the seam's `SkillCooldowns`, the worn trace effect and weapon skin, equip guids, the
  `team_resonance_list` of team's `TeamResonances`, then the game's
  `WorldAvatarView` fill of the world-owned fields), `avatar_data_notify` (team fields from
  `team::fill_avatar_data`, the renames), `notify_all` (the `AvatarDataNotify` burst part, trial avatars and mirrors after
  the roster, then `AvatarWeaponSkinDataNotify`, then `AvatarExpeditionDataNotify`), the trial type and `trial_avatar_info`, `write_scene_info` for `AvatarSceneInfo` with its artifacts and
  its weapon (gadget id from the weapon row, empty ability and renderer blocks),
  `level_prop_pair` (the `PROP_LEVEL` pair of `SceneEntityInfo.prop_list`), `send_changed_props`
  (`AvatarPropNotify` with the level, exp and promote level that changed), `WorldAvatarView` (the
  seam's reader of the avatar's scene entity id, 0 when unset or off field, its scene entity, and
  its fill of the world-owned fields), `notify_skill_info` (official `notifySkillInfo`:
  `AvatarSkillInfoNotify` with the avatar's cooling skills to its own player, none when empty).
  - [ ] **In-game:** finish the born screen with a fresh account and open the party screen; the
    chosen traveler is listed at level 1 with the default wind glider.
  - [x] **In-game:** finish the born screen; the HP bar is full and the attributes page shows the
    traveler's level 1 base HP, ATK and DEF.
- `level.rs`: `add_exp` (official `FormalAvatar::addExp`: zeroed at the cap, held at the last
  level row), `check_upgrade` and `upgrade` for exp books (official `checkAvatarUpgrade`: Mora
  from the quality's cost ratio, a feed that reaches the cap without one book refused),
  `upgrade_in_order` (both per item, the first refusal stopping the rest),
  `check_promote`, `promote` and the `AvatarPromoteReq` handler (official
  `checkUpgradePromoteLevel` retcodes), `TakenPromoteRewards`, `take_promote_reward` with the
  `AvatarPromoteGetRewardReq` handler (official `takeAvatarPromoteReward`) and the pending
  promote reward list, `max_level`, `raise_to_level` (a card's initial level),
  `check_extra_level`, `extra_level` and the 7.2 `AvatarExtraLevelUpgradeReq` handler (levels 95
  to 100: the 7.2 client's check of the top promote row, its cap and an `extra_levels` step from
  the level; reason 1214; the level sent by `AvatarPropNotify` only), the `AvatarLevelUp` and
  `AvatarPromoted` events, `ProudSkillChangeNotify` (entity id from `WorldAvatarView`) when a
  promotion opens an inherent proud skill.
  - [x] **In-game:** level an avatar with Hero's Wit in the character screen; the level and exp
    bar rise to what the preview showed, Mora drops by a fifth of the exp, and the books leave the
    bag.
  - [x] **In-game:** ascend an avatar at its level cap; the cap shown rises to the next one, the
    gem, the materials and the Mora leave the bag, and the attributes page shows the new base HP,
    ATK and DEF.
  - [ ] **In-game:** ascend an avatar to its first ascension and claim the reward chest on its
    ascension page; the Primogems are added, the chest shows as claimed and stays so after a relog.
  - [x] **In-game:** type `tp 2031 230 -686 3 @<uid>` on stdin (scene 3), then send the server
    contact `prop player_level 50`, `give 104003 420`, `give 202 1000000` three times, then the traveler's ascension materials
    `give 104101 1`, `give 104102 9`, `give 104103 9`, `give 104104 6`, `give 100024 168`,
    `give 112005 18`, `give 112006 30` and `give 112007 36`; level and ascend the traveler to 90
    at ascension 6. `give 104300 3`; the traveler's level page offers the Masterless Stella
    Fortuna step for one. Confirm it: the level shows 95 and the attributes page's base HP, ATK
    and DEF rise. Confirm the next step for two: it shows 100, the max level panel shows, and both
    hold after a relog.
- `mirror.rs`: Mirror avatars (official `MirrorAvatar::initByAvatar`): `SnapshotKind` (official
  `AvatarSnapshotType`), `MirrorAvatar`, `snapshot` (a copy with the current depot only and its
  gear spawned as `TrialEquip` under fresh guids, `AvatarAddNotify`, replacing an earlier one of
  the source and kind only once the copy exists), `mirror_of`, `mirrors`, `by_guid`, `remove_kind`
  (off the team, despawned in `Phase::Player` with one `AvatarDelNotify`), the `Spawned` redress
  of loaded mirrors. The mist trial (062) lends them.
  - [ ] **In-game:** once an activity lends mirror avatars, enter it and field one; it shows its
    source's level, talents and gear, levelling the source leaves it unchanged, and it is gone
    from the character list once the activity ends.
- `mod.rs`: `register`, `AvatarCore`, `AvatarDepots`, `Roster`, `ChooseAvatar`, `by_id`, `by_guid`,
  `by_guid_with_trials` (trial avatars and mirrors too), `ids`, `avatars`, `count`, `talent_count`, `choose_avatar`, the burst rank, the
  `Spawned` rebuild of the item summaries, roster, depots, scene info and prop sources, which hides
  avatars the pack lacks and repeated avatar ids.
- `obtain.rs`: `obtain`, `ObtainOutcome`, `AddNotify`, `AvatarAddNotify` (a sent one joins a
  current team of three or fewer outside co-op, `is_in_team` set), the initial weapon
  granted and worn, the avatar's profile pictures unlocked, `constellation_item` and `duplicate_item` (`CONST_VALUE_RARE_GROWTH_PARAM`:
  the constellation material below six, the Masterless Stella Fortuna for a five-star at six)
  granted for a duplicate with `AddNoGachaAvatarCardNotify`; `gain_from_card`, the
  `ITEM_USE_GAIN_AVATAR` card (initial level raised, the card's `AddNoGachaAvatarCardNotify`);
  `add_talent_material`, the 7.2 `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL` (the avatar's
  constellation item).
  - [x] **In-game:** on a fresh account play Act I to 354 with the quest accept overlay's gain
    items loaded, and finish the talk with Amber (35402); Amber joins the current team as slot 2,
    and 35404's switch to Amber tutorial is playable.
  - [x] **In-game:** finish main quest 307 with fewer than four in the current team; Kaeya joins
    the roster and the current team, and the reward popup shows his card. Same for 308 and Lisa.
  - [x] **In-game:** obtain an avatar through a command, then again; a constellation item
    appears in the bag and the card screen shows it as the transfer item.
  - [x] **In-game:** obtain a duplicate of a five-star avatar already at constellation six; a
    Masterless Stella Fortuna appears in the bag and its tutorial tip shows.
  - [x] **In-game:** obtain a duplicate of a four-star avatar already at constellation six; no
    item is added and the card screen shows no transfer item.
  - [x] **In-game:** finish the born screen with a fresh account; the traveler holds its starting
    sword on the field and in the weapon screen.
  - [x] **In-game:** `give 6002 1` (the use-on-gain "Kamisato Ayaka's Stella Fortuna",
    `MATERIAL_AVATAR_TALENT_MATERIAL`); one Kamisato Ayaka's Stella Fortuna 1102, her
    constellation item, appears in the bag and 6002 does not.
- `persist.rs`: `AVATARS`, the `player-core/avatars` entry, `ChooseAvatar`, every depot's skill
  levels and unlocked talents, the owned and worn trace effects and weapon skins and the worn
  weapon's and artifacts' links (`LinkSlot` index the `EquipType`) included; trial avatars as
  `TrialAvatarBin` (activity ones left out), an unknown grant reason dropped; skill cooldowns with
  at least `CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME` left (`SkillCdBin`); costumes, friendship,
  taken promote rewards, expeditions and renames; mirrors with their kind, source and gear by value
  (`MirrorBin`).
- `props.rs`: `base_props`, `max_energy`, `special_energy` (a special energy burst's gauge size
  and start cost into `Base`), `equip_props` (weapon base, sub stat and refinement affix,
  artifact main stat by level row and sub stats, set bonuses), `active_set_affixes`, `rebuild_base`
  and `rebuild_equip` for `PropSources::Base` and `Equip`, `talent_sources`, `charge_deltas` and
  `rebuild_talent` (official `foreachMyTalent` order: unlocked talents, inherent proud skills,
  then each skill's proud skill at its level plus its extra levels, by skill id: `addProps` into
  `PropSources::Talent`, `AddAbility` hashes into `GrantedAbilities`, open configs with `paramList`
  into `GrantedTalents`), `depot_abilities` and `rebuild_depot` (the current depot's
  `skillDepotAbilityGroup` targets into `GrantedAbilities` under `SkillDepot`, official
  `getCurSkillDepotAbilitiesFromAbilityGroup`), `fight_prop_map` totals (the `Ability` source reaches only max HP and
  max energy, as official).
  - [ ] **In-game:** in co-op, the host stands in Bennett's burst field while the guest joins,
    which resends the team's `AvatarInfo`, then opens the attributes page; ATK shows the unbuffed
    value, as official.
  - [ ] **In-game:** finish the born screen and open the traveler's attributes page; the ATK
    shown includes the Dull Blade's 23 base ATK.
  - [ ] **In-game:** unlock the anemo traveler's second constellation; the attributes page shows
    Energy Recharge 16% higher than before.
  - [ ] **In-game:** open the talents page of an avatar with a constellation and an ascension
    passive; the skills, passives and constellations are listed in the client's own order with
    their levels. Raise its elemental skill to level 2 and use it; the damage follows the level 2
    numbers the page shows, without a relog.
  - [x] **In-game:** finish the born screen, log out, wait for the save, log in again; no born
    screen shows and the same traveler is on the field at level 1.
- `recommend.rs`: The 7.2 character screen's `GetAvatarRecommendationReq` and
  `GetReliquaryRecommendationReq`, answered `SUCC` with no recommendation, the reliquary answer
  echoing the avatar id and element type; the Training Guide's
  `BatchGetGameplayRecommendationReq`, answered `SUCC` with the request echoed and each entry
  refused `AVATAR_ID_ERROR` (official 3.4 with no recommendation config).
  - [x] **In-game:** open the character screen and switch between several avatars, the traveler
    among them; the gate trace shows both requests answered and no undecodable frame.
  - [x] **In-game:** open the Adventurer's Handbook, Domains tab, Training Guide entry, and press
    its Training Guide button; the guide opens on the party and lists each avatar's talent and
    level-up materials instead of dropping back to the Paimon menu.
- `rename.rs`: `AvatarRenames` (official `AvatarRenameData` by avatar, owned or not),
  `renamed_by_quest`, `rename_by_quest` (the trimmed name), `notify_renames`
  (`AvatarRenameInfoNotify` of every rename), `rename_list`; no item rename, no audit.
- `skill.rs`: `DepotState` (skill levels, unlocked talents, inherent proud skills), `ProudSkillId`,
  `TalentId`, `open_depot` (the skills and inherent proud skills a depot opens, official
  `checkOpenSkillDepot`), `check_skill_upgrade` and `upgrade_skill` (which rebuilds `Talent`)
  with the `AvatarSkillUpgradeReq` handler (official `upgradeAvatarSkill`),
  `check_unlock_talent` and `unlock_talent` with the
  `UnlockAvatarTalentReq` handler (official `unlockTalent`), `extra_levels` (the
  `AddTalentExtraLevel` bonus by proud skill group, official `findTalent` slots), then the new
  talent's `ProudSkillExtraLevelNotify` and `AvatarSkillMaxChargeCountNotify` in mixin order.
  - [ ] **In-game:** finish the born screen with a fresh account; the client leaves the loading
    screen and the traveler's talents page shows the normal attack at level 1.
  - [x] **In-game:** raise an avatar's normal attack talent with its books and Mora; the talents
    page shows level 2 and the materials and Mora leave the bag.
  - [x] **In-game:** unlock an avatar's first three constellations; the constellation screen
    lights each one, and after the third the boosted talent shows +3 on the talents page.
  - [ ] **In-game:** unlock Sucrose's first constellation with her on the field; her elemental
    skill shows two charges without a relog.
- `skin.rs`: `TraceEffectId`, `WeaponSkinId`, `Wardrobe` (owned costumes, trace effects and weapon
  skins), `AvatarFashion` (the worn ones), `unlock_trace_effect` with `AvatarGainTraceEffectNotify`,
  `check_trace` and `set_trace` with the `AvatarChangeTraceEffectReq` handler (the row's
  `avatarId` must be the avatar's), `unlock_weapon_skins`, `check_wear_skin` and `wear_skin` with
  the `AvatarChangeWeaponSkinReq` handler (formal avatars of the skin's `weaponType`), and
  `weapon_skin_data`, the `AvatarWeaponSkinDataNotify` sent on unlock, on wear and in the burst.
  - [ ] **In-game:** obtain a weapon skin item (341001) by command, open a sword user's weapon
    page and equip the sword skin on two sword users; the skin picker shows the skin owned, both
    show it worn, a catalyst user cannot pick it, and after the next scene entry the skin shows
    on the field. Relog; both still wear it.
  - [x] **In-game:** with the sword skin worn by the field avatar, teleport to another waypoint;
    after the scene entry the field model's sword shows the skin (it now rides in the scene
    weapon info too). Record whether wearing it in place refreshes the field model or needs a
    scene entry.
  - [ ] **In-game:** unlock a trace effect for an owned avatar and apply it in the trail picker;
    the picker shows it owned and worn, and after the next scene entry the effect shows on the
    field.
- `trial.rs`: Official trial avatars: `TrialId`, `TrialGrant` (main and granting sub quest, or
  `Activity`, reason 13, or `MistTrial`, reason 4, both never saved), `TrialAvatar`, `GrantMode`, `DelNotify`, `trial_avatars`,
  `grant` (official `setUpTrialAvatarInTeam` without the lock team: a fielded formal avatar of the
  id that the trial does not outweigh stays and nothing is sent, else `AvatarAddNotify`, the temp
  team's `AvatarTeamUpdateNotify`, then it leads), `remove` and `remove_by_grant` (off the team at
  once, a removed lead handing `last_current` to the new one, despawned with its gear and
  `AvatarDelNotify` in `Phase::Player`), `adjusted_level` (the world level formula of a dynamic
  trial), `promote_at`, the loadout from the trial, template and trial reliquary rows with the
  avatar's initial weapon, and the `Spawned` rebuild of saved trial avatars.
  - [ ] **In-game:** on a fresh account, reach the domain of main quest 306; the granted trial
    character (Amber) is in the party and leads it, and is gone from the party once the quest
    removes it.
  - [x] **In-game:** same for main quest 307 (Kaeya) and 308 (Lisa).
  - [x] **In-game:** with a trial character in the party, switch to the traveler and back with
    the number keys; both switches go through.
  - [ ] **In-game:** own Amber, level her well past 20 and put her in the party, then reach
    306's domain; your own Amber stays in the party and no trial Amber is added.
