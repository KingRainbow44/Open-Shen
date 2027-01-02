# Human - Player Avatars

"One entity, components from both sides"

"Equipment as entities, materials as a map"

"As proposed"

"World / player / features"

"Official model"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"World first"

- What a duplicate at constellation six gives: "In recent versions, there is an item called `Masterless Stella Fortuna` which is given to the player when they receive a copy of an avatar at C6."

---

# Agent - Player Avatars

## Scope

Builds `crates/open-shen-player-core/src/avatar/` and `src/equip/`: the avatar roster on the one
shared avatar entity, obtaining avatars (and turning duplicates into constellation materials or
the Masterless Stella Fortuna), level, promotion, levels 95 to 100, skill, constellation and
passive upgrades, skill depot switching for the traveler's elements, costumes, wings, weapon skins
and trace effects, friendship and expeditions, wearing and taking off equipment as relation
changes that feed `PropSources` and `GrantedAbilities`, trial avatars as granted temporary roster
entries, mirror avatars as snapshots, the avatar notifies, and the `player-core/avatars` save tag.

Left to other plans: HP, energy, life state, satiation, buffs, fight property totals and the
weapon gadget (042, 043, 048); executing abilities and talent mixins (044); scene entry of the team
and `SceneTeamUpdateNotify` (041); teams, custom teams and resonance (057); the `WearEquipReq`,
`TakeoffEquipReq` and `AvatarUpgradeReq` handlers (032); gacha duplicates and their starglitter
(063, which calls `duplicate_items` here for the transfer items); which activities and
quests take mirror snapshots (062, 058).

## Depends on

- 054_PLAYER_BASIC: `PlayerEvent`, `emit_player`, `next_guid`, `cond::{CondKey, eval}`,
  `profile` head image checks, `PlayerProps`, `DailyRefresh`.
- 055_PLAYER_ITEM: `grant`, `grant_equipment`, `EquipInit`, `check_cost`,
  `check_equipment_cost`, `pay`, `Weapon`, `Reliquary`, `TrialEquip`, `weapon::apply_exp`,
  `ActionReason`.
- 057_PLAYER_TEAM_PROGRESS: `team::active_avatars`, `team::fill_avatar_data`,
  `team::on_avatar_removed`, `scene_progress::is_area_unlocked`, `is_point_unlocked`,
  `WorldFacts`.
- 020_ECS_CORE: `Avatar`, `AvatarSceneInfo`, `Equipment`, `EquippedBy`, `EquipSummary`,
  `PropSources`, `PropSource`, `PropMap`, `GrantedAbilities`, `GrantedTalents`, `GrantedTalent`,
  `AbilitySource`, `spawn_object`,
  `GuidIndex`, `Timers`. 021: `PersistEntry`, `changed_on_objects`, `LoadCx::claim`,
  `LoadCx::link`. 015: string tag `player-core/avatars` (021's example).
- 017_RESOURCES_TABLES: `formula::avatar_base_props`, `formula::weapon_base_props`,
  `drop::roll`, `reward::items`; rows under Data.
- 003_TYPES (assumed): `AvatarId`, `Guid`, `ItemId`, `SkillId`, `SkillDepotId`, `FightProp`,
  `ElementType`, `WeaponType`, `AbilityHash` with `AbilityHash::of(&str)`, `UnixMillis`, and the
  version-neutral `EntityId` that entity id fields carry (the gate's serializer shifts it per
  client version).
- 008_PROTO_REPO and 009_PROTO_V72: the 7.2-only messages under Packets enter the base schema
  with M4, each with a stable command id, field names from the maintainer-supplied 7.2 version
  dump.
- 032_GAME_SEAM must add: `AvatarUpgradeReq` as a crossing (its response carries fight property
  maps), and the registration of `WorldAvatarView` (below). 032's `equip::{check_wear, wear,
  WearPlan}` are defined here with those names.

## Design

### Module layout

```
src/avatar/mod.rs        register, AvatarCore, RosterKind, Roster, Spawned hook
src/avatar/obtain.rs     obtain, ObtainOutcome, add_talent_material
src/avatar/level.rs      add_exp, upgrade, promote, promote rewards, extra levels 95 to 100
src/avatar/skill.rs      AvatarDepots, DepotState, skill upgrade, talent unlock, extra levels
src/avatar/depot.rs      traveler element switch
src/avatar/fashion.rs    AvatarFashion, Wardrobe, costumes, wings
src/avatar/skin.rs       weapon skins, trace effects
src/avatar/mirror.rs     SnapshotKind, snapshot, remove_kind
src/avatar/fetter.rs     AvatarFetter, add_exp, fetter list, level reward
src/avatar/expedition.rs AvatarExpedition, start, call back, take reward, timers
src/avatar/props.rs      PropSources, GrantedAbilities and GrantedTalents writers, prop math
src/avatar/trial.rs      trial grants and removal
src/avatar/info.rs       AvatarInfo builder, WorldAvatarView, notifies
src/avatar/persist.rs    AVATARS entry
src/equip/mod.rs         EquipSlot, AvatarEquip, check_wear, wear, check_takeoff, takeoff
```

### The avatar entity, player-core half

`ChildOf(player)` through 020's `spawn_object`, guid from `next_guid`. Components written here:

```rust
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AvatarCore { pub level: u32, pub exp: u32, pub promote_level: u32, pub born: UnixMillis }

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum RosterKind {
    Formal { repeat_count: u32, taken_promote_rewards: BTreeSet<u32> },
    Trial { trial_id: TrialId, grant: TrialGrant },
    /// A copy of formal avatar `source` taken for an activity or quest.
    Mirror { kind: SnapshotKind, source: Guid },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialGrant { Quest { main_quest: MainQuestId }, Activity { activity_id: u32 }, Command }

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarDepots {
    pub current: SkillDepotId,
    pub depots: BTreeMap<SkillDepotId, DepotState>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepotState {
    pub skill_levels: BTreeMap<SkillId, u32>,
    pub talents: BTreeSet<TalentId>,          // constellations; core proud level is the count
    pub inherent_proud: BTreeSet<ProudSkillId>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarFashion { pub costume: Option<CostumeId>, pub flycloak: FlycloakId,
    pub trace_effect: Option<TraceEffectId>, pub weapon_skin: Option<WeaponSkinId> }

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarFetter { pub level: u32, pub exp: u32, pub rewarded: BTreeSet<u32> }

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarExtraProps(pub BTreeMap<u32, u32>);   // AvatarExtraPropExcel id to count
/// `ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY`, official `addExtraProp`: capped at the row's `maxCount`.
pub fn add_extra_prop(world: &mut World, avatar: Entity, id: u32, count: u32);

// Equipment part, saved as guids: equip/mod.rs
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarEquip { pub weapon: Option<Guid>, pub relics: [Option<Guid>; 5] }
```

Shared components the module writes (020): `Avatar { avatar_id }`, `AvatarSceneInfo`,
`Equipment`, `EquippedBy` on items, `PropSources` (`Base`, `Equip`, `Talent`, `Extra`),
`GrantedAbilities` (`SkillDepot`, `Talent`, `EquipAffix`, `Trial`), `GrantedTalents`.
On the player entity: `Wardrobe` (owned costumes, wings, trace effects and weapon skins),
`ChooseAvatar(Guid)` (the official `choose_avatar_guid`: the born avatar, set once by 054's
`set_born_data` and never moved, as official `setChooseAvatarGuid` is called only from
`setBornAvatar`; a save that names no Traveler the player owns gets the first one on load), and the runtime `Roster` index (`AvatarId -> Entity`, formal avatars whose id
the pack knows), read through:

```rust
pub fn by_id(world: &World, player: Entity, avatar_id: AvatarId) -> Option<Entity>;
/// Formal and trial avatars of this player, through 020's `GuidIndex`; `None` for hidden ones.
pub fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity>;
pub fn choose_avatar(world: &World, player: Entity) -> Option<Guid>;
pub fn count(world: &World, player: Entity) -> usize;   // formal avatars
pub fn is_trial(world: &World, avatar: Entity) -> bool;
/// The unlocked inherent proud skills of the current depot.
pub fn proud_skills(world: &World, avatar: Entity) -> impl Iterator<Item = ProudSkillId> + '_;
/// Unlocked constellations of the current depot.
pub fn talent_count(world: &World, avatar: Entity) -> u32;
/// `mainCostItemId` of the avatar's first talent, the material a duplicate card turns into.
pub fn constellation_item(pack: &ResourcePack, avatar_id: AvatarId) -> Option<ItemId>;
/// Official 3.4's card change award for the repeat this copy makes, then 7.2's Stella rule.
pub fn duplicate_items(pack: &ResourcePack, avatar_id: AvatarId, talents: u32)
    -> Vec<ItemCount>;
```

Id newtypes defined here: `TalentId(u32)`, `ProudSkillId(u32)`, `CostumeId(u32)`,
`FlycloakId(u32)`, `ExpeditionId(u32)`, `TrialId(u32)` (`TrialAvatarExcelConfigData` id),
`WeaponSkinId(u32)`, `TraceEffectId(u32)`, `SnapshotKind(u32)`, and

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum EquipSlot { Bracer = 1, Necklace = 2, Shoes = 3, Ring = 4, Dress = 5, Weapon = 6 }
impl EquipSlot { pub const fn relic_index(self) -> Option<usize>; }   // Bracer 0 .. Dress 4
```

The numbers are the client's `EquipType` (`EQUIP_BRACER` 1 to `EQUIP_WEAPON` 6), so they go on
the wire unchanged; the relic array of 020's `Equipment` is indexed by `relic_index`.

### Obtaining (`obtain.rs`)

```rust
pub fn obtain(world: &mut World, player: Entity, avatar_id: AvatarId, card: Option<ItemId>,
    reason: ActionReason, notify: AddNotify) -> ObtainOutcome;
/// The official `addFormalAvatar` `is_notify`: the born avatar reaches the client in the burst.
pub enum AddNotify { Send, Skip }

#[derive(Debug, PartialEq, Eq)]
pub enum ObtainOutcome { Created { guid: Guid }, Converted { items: Vec<ItemCount> }, Unknown }

pub fn add_talent_material(world: &mut World, player: Entity, avatar_id: AvatarId, count: u32);
```

New avatar:

1. Row from `AvatarExcelConfigData`; missing row is `Unknown` with a `warn!`.
2. Spawn with `AvatarCore { level: 1, exp: 0, promote_level: 0, born: now }` (a card's
   `ITEM_USE_GAIN_AVATAR` params 2 and 3 can set level and constellations, as Grasscutter reads
   them), `RosterKind::Formal`, the row's `skillDepotId` as current depot, opened as official
   `checkOpenSkillDepot` does: the energy skill and each non-zero `skills` entry whose skill row
   has a `proudSkillGroupId` at level 1 (sub skills get no level), and the inherent proud skills
   whose `needAvatarPromoteLevel` the promote level reaches, each its group's level 1 row
   (official `findProudSkillId`). The same opening runs on every `Spawned` (official avatar
   init), adding what an old save lacks. No costume is worn: the default outfit is costume 0
   until one is chosen, and `isDefault` is not a wear rule. Official `initDefaultWearCostume`
   wears an owned `isDomesticWearByDefault` costume on domestic servers only, a column the 7.2
   data does not name; not built. Then the default wing 140001 (no `AvatarFashion.flycloak`) and
   fetter level 1.
3. The initial weapon (`initialWeapon`) through `grant_equipment` with reason `ADD_AVATAR` (M1
   passes no reason yet), worn at once, even past the bag limit (the official
   `forceAddEquipByAddAvatar`). Its `StoreItemChangeNotify` goes out at once, before
   `AvatarAddNotify`, as official. No weapon fails the obtain (`Failed`), as official
   `addFormalAvatar` does.
4. Insert into `Roster`, write every shared component (`props::rebuild_all`), send
   `AvatarAddNotify { avatar, is_in_team: false }` from the react system in `Phase::Player`, so
   world-combat's `Added<Avatar>` init in `Phase::World` has run and `WorldAvatarView` can fill
   the world fields. Emit `AvatarObtained`.

Duplicate (the avatar id is already in `Roster`): `duplicate_items(pack, avatar_id,
constellations)` is granted with the same reason and `AddNoGachaAvatarCardNotify { item_id:
card, is_transfer_to_item, transfer_item_list, reason }` is sent, no `avatar_id`, as official
`internalUseItem`'s repeat branch, one list entry per granted item. With no transfer item,
`is_transfer_to_item` is false and the list is empty (agent).
`duplicate_items` is two parts, in this order:

1. 7.2's `CONST_VALUE_RARE_GROWTH_PARAM` (`[5, 225, 104300, 7016, 6]`): at `[4]` (6)
   constellations or more, an avatar whose `qualityType` is five-star (`QUALITY_ORANGE`,
   `QUALITY_ORANGE_SP`; value `[0]`) gets one `[2]`, item 104300 Masterless Stella Fortuna,
   recovered from the item's tutorial (obtained when a five-star character already at
   constellation six gets a Stella Fortuna). Values `[1]` (225) and `[3]` (7016, the push tip
   the client shows) are not read.
2. Official 3.4's `AvatarCardChangeExcelConfig`, the optional server-only
   `Server/AvatarCardChange.json` (`AvatarTables::card_changes`, `AvatarCardChangeRow`: the
   avatar, then `repeatTransferList` ranges of `repeatCountMin`, `repeatCountMax` and
   `transferItems`), picked as official `MaterialExcelConfigMgr::findAvatarRepeatAward` does
   (`AvatarCardChangeRow::repeat_award`): at or past the last range's max its items, else the
   first range holding the repeat. Official's rows give the constellation item and 10
   starglitter (five-star) or 2 (four-star) for repeats 1 to 6, then 25 or 5 starglitter. The
   repeat is `constellations + 1`: official stores a per-avatar repeat count and raises it on
   each duplicate; the count here (unlocked constellations plus the constellation items still
   held, `constellation_count`) stands in for it, so the human's answer (a copy of an avatar
   at C6) keeps its six (agent pick). An avatar without a row takes its rarity's (five-star or
   not) lowest-id row with that avatar's constellation item swapped for its own: every official
   row of a rarity is the same but for it (documented equal fallback, `079#duplicate-character-
   conversion`). A pack without the table, or with no row of the avatar's rarity, keeps 7.2's
   rule: below six the constellation material, `mainCostItemId` of the current depot's first
   talent, else nothing beyond part 1.

Gacha uses its own conversion (063): it calls `obtain` only for an avatar `by_id` does not find,
and for a duplicate grants `duplicate_items` itself through 055's `grant`, each as a transfer
item. Official 3.4's avatar token drops are empty, so a pack carrying the table carries no
avatar rows in `Server/GachaTokenDrop.json` (the starglitter would come twice otherwise).
`add_talent_material` serves `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL`.

A new avatar with `AddNotify::Send` follows official `addAvatar`'s `enter_saved_team`: when the
current preset holds 3 or fewer formal avatars and the player is not in co-op
(`WorldFacts::in_mp`), `AvatarAddNotify.is_in_team` is true and the avatar is appended to the
current preset through `set_up_team` with the current avatar kept as lead
(`AvatarTeamUpdateNotify`, then `ActiveTeam`, which the scene team follows). Official also skips
this while its quest lock team or lock team holds anyone: a held `QuestTeamLock` skips it here
too; the lock team is not built (trial avatars use the temp team instead). The life checks of
`set_up_team` cannot refuse an append that keeps the lead, so it is passed none. A `set_up_team` refusal is logged and the
avatar stays out of the team, as official logs `saveAvatarTeam failed`.

Avatar cards (`gain_from_card` in `obtain.rs`, official `internalUseItem`'s
`ITEM_USE_GAIN_AVATAR`, run by 055's `grant` for a `useOnGain` card with the grant's reason):
param 0 is the avatar id (unparsable: logged, nothing happens), param 1 the initial level
(blank: 1, official's default; whether its parser writes 0 for a blank is not visible, agent). A
new avatar is obtained with `AddNotify::Send`, raised to the initial level by exp as official
`setInitialLevelAndPromoteLevel` (`raise_to_level`: never lowers), then
`AddNoGachaAvatarCardNotify { item_id: card, avatar_id, initial_level, initial_promote_level: 0,
is_transfer_to_item: false, reason }` follows. Param 2, the initial promote level, is "0" in every
7.2 card, so the promote raise is not built and the notify sends 0 (7.2 maps neither initial
field, so neither reaches the client). A duplicate goes through
`convert_duplicate` as above with `item_id` the card. Official sends `reason` unless it is
`GACHA`; cards never come from gacha here (063 calls `obtain`), so it is always sent.

### Level and promotion (`level.rs`)

```rust
pub fn add_exp(world: &mut World, avatar: Entity, exp: u32) -> AvatarExpOutcome;
pub fn check_upgrade(world: &World, player: Entity, guid: Guid, item: ItemId, count: u32)
    -> Result<UpgradePlan, Retcode>;
pub fn upgrade(world: &mut World, plan: UpgradePlan) -> AvatarExpOutcome;
pub fn upgrade_in_order(world: &mut World, player: Entity, guid: Guid, items: &[(ItemId, u32)])
    -> (Option<u32>, Retcode);
pub fn check_promote(world: &World, player: Entity, guid: Guid) -> Result<PromotePlan, Retcode>;
pub fn promote(world: &mut World, plan: PromotePlan);
pub fn max_level(tables: &AvatarTables, avatar_id: AvatarId, promote_level: u32) -> Option<u32>;
pub fn take_promote_reward(world: &mut World, player: Entity, guid: Guid, promote_level: u32)
    -> Result<RewardId, Retcode>;

#[derive(Debug, PartialEq, Eq)]
pub struct AvatarExpOutcome { pub old_level: u32, pub new_level: u32 }
```

- Exp (official `FormalAvatar::addExp`): walks `AvatarLevelExcelConfigData.exp` while the exp
  covers the current level's row, up to the `unlockMaxLevel` of the current promote row
  (`max_level`). With no row for the next level the exp is set to the current row's exp and the
  walk stops; reaching the cap zeroes the exp. Nothing is left over to return.
- `check_upgrade` (official `checkAvatarUpgrade`): count 0 is `ITEM_COUNT_IS_ZERO`; an unknown
  avatar, an avatar already at the cap, and an item that is not one `MATERIAL_EXP_FRUIT` use of
  `ITEM_USE_ADD_EXP` are `FAIL`. The gain is the use param times the count; Mora is
  `max(1, floor(gain * ratio))`, the ratio the `CONST_VALUE_AVATAR_UPGRADE_COST_RATIO` slot of the
  avatar's quality (`QUALITY_ORANGE_SP` 0, `QUALITY_ORANGE` 1, `QUALITY_PURPLE` 2; any other
  quality is `FAIL`). The cost goes through 055's `check_cost` (short Mora `SCOIN_NOT_ENOUGH`,
  short books `ITEM_COUNT_NOT_ENOUGH`). A feed that reaches the cap without one book is `FAIL`
  (`getTotalExpToLevel(cap) + book_exp <= total_exp + gain`). The plan carries a `CostToken`;
  `upgrade` pays then applies.
- The seam handles `AvatarUpgradeReq` (`seam/equip.rs`): `CAN_NOT_FIND_AVATAR` for an unknown
  guid, then the old level and fight prop map, then `upgrade_in_order`: `check_upgrade` and
  `upgrade` once per item in order, the 3.4 `item_id` and `count` when the count is above 0, then
  each entry of the 7.2 `item_param_list` (base keeps both, human answer). The first refusal
  answers its retcode and stops the rest, the earlier items staying applied; a request with
  neither checks the 0 pair, so it answers `ITEM_COUNT_IS_ZERO`. The new level and map are filled
  when at least one item was applied (agent). Each entry's waste and at-cap checks see only that
  entry, as official 3.4, whose request carries one `item_id` and `count` and runs
  `checkAvatarUpgrade` on that one item (human answer: follow official); the result depends on
  list order. The maps come from
  `props::fight_prop_map` until world-combat's `FightProps` is on main. The 7.2
  `AvatarUpgradeRsp` carries no maps, so the 7.2 level-up screen reads 042's
  `AvatarFightPropUpdateNotify`, which official 3.4 sends before the response (the handler's
  `FightPropGuard` flushes the diff, `flushModifiedProps`); here the level-up rebuilds `Base`, and
  042's recalc sends the diff in the settle that precedes every response.
  `AvatarUpgradeRsp` carries no maps, so the 7.2 level-up screen reads the fight prop notifies.
  Official 3.4 `onAvatarUpgradeReq` flushes the avatar's fight props (`flushModifiedProps(true)`:
  `AvatarFightPropUpdateNotify` to the owner, then `EntityFightPropUpdateNotify` to the viewers
  when on the scene) inside the handler, so both precede the response. Ours: the level-up's
  rebuilt `Base` source is recalculated by 042's `recalc_fight_props` in the settle the runtime
  runs before it queues the response, so the same notifies precede it; the order between the two
  notifies is 042's `send_diff`.
- `check_promote` (official `checkAvatarPromote` and `checkUpgradePromoteLevel`): open state 3
  shut is `OPEN_STATE_NOT_OPEN`; an unknown avatar is `FAIL`; at the avatar's top promote row is
  `AVATAR_ON_MAX_BREAK_LEVEL`; a level below the current row's `unlockMaxLevel` is
  `AVATAR_LEVEL_LESS_THAN`; the next row's `requiredPlayerLevel` is `PLAYER_LEVEL_LESS_THAN`; any
  shortfall in `costItems` or `scoinCost` is `ITEM_COUNT_NOT_ENOUGH`. `promote` pays, raises the
  promote level, opens the inherent proud skills now reached, rebuilds `Base` and the scene info,
  sends `AvatarPropNotify`, then `ProudSkillChangeNotify` when the inherent list changed (entity
  id through `WorldAvatarView`), and emits `AvatarPromoted`; `Talent` is rebuilt with the base,
  as the new inherent proud skills join it. Current HP goes to full while alive on promotion and
  on level-up alike (official `internalUpgradePromoteLevel` and `upgradeLevel`, `setCurHpFull`
  with no change reason): the game seam answers `AvatarLevelUp` and `AvatarPromoted` with
  world-combat's `set_hp_ratio(1.0)`, which skips the dead and an avatar not yet summed; equip
  changes alone keep the HP ratio (`wearEquipKeepHpRate`, `takeOffEquipKeepHpRate`), as
  world-combat's recalc does for every source change. Order differs: official fills the HP
  before `AvatarPropNotify` and the proud skill notifies; here the queued event sends the HP after
  them, since player-core has no link to world-combat. Not built: `isAvatarSwitchClosed`
  (`FeatureSwitchMgr`, 142), which official upgrade and promotion both check, is never closed here.
- Promote rewards: `avatarPromoteRewardLevelList` and `avatarPromoteRewardIdList` of the avatar
  row; every reward level not in `taken_promote_rewards`, reached or not, is listed in
  `AvatarInfo.pending_promote_reward_list` (official `FormalAvatar::toClient`);
  `AvatarPromoteGetRewardReq` grants a reached one once with `AVATAR_PROMOTE_REWARD`.
- Every change of level, exp or promote sends `AvatarPropNotify { avatar_guid, prop_map }` with
  `PROP_LEVEL` 4001, `PROP_EXP` 1001, `PROP_BREAK_LEVEL` 1002 (the avatar prop ids).
  `AvatarInfo.prop_map` also carries `PROP_SATIATION_VAL` 1003 and `PROP_SATIATION_PENALTY_TIME`
  1004 as hundredths (official `Avatar::getAvatarPropMap`), 0 until world-combat's satiation.

Levels 95 to 100 (7.2 only; the rule is the 7.2 client's own extra level check, 009 open question
3):

```rust
pub fn check_extra_level(world: &World, player: Entity, guid: Guid)
    -> Result<ExtraLevelPlan, Retcode>;
pub fn extra_level(world: &mut World, plan: ExtraLevelPlan) -> AvatarExpOutcome;
```

- `AvatarExtraLevelExcelConfigData` has two rows: 90 to 95 for one Masterless Stella Fortuna and
  95 to 100 for two (`costItems`; the from and to levels sit under obfuscated keys that 018's name
  map names `fromLevel` and `toLevel`, matched by their values). 017 loads it as
  `AvatarTables.extra_levels`, `AvatarExtraLevelRow` keyed by `fromLevel`.
- `check_extra_level`: a roster avatar (`FAIL` otherwise) at its top promote row (no row for the
  next promote level), at or past that row's `unlockMaxLevel`, with an extra level row for its
  level (`FAIL` otherwise); `costItems` payable through `check_cost` (its retcode), reason
  `AVATAR_EXTRA_LEVEL_UPGRADE` (1214, the 7.2 client's action reason enum). The client shows the
  extra level panel on the same check.
- `extra_level` pays, sets the level to `toLevel` with exp 0, rebuilds `Base` (017's curves reach
  100; `AvatarLevelExcelConfigData` stops at 90, so these levels are never walked by exp), sends
  `AvatarPropNotify`, emits `AvatarLevelUp`, and the handler answers
  `AvatarExtraLevelUpgradeRsp { retcode, avatar_guid, old_level, cur_level }`, the levels 0 on a
  refusal. World-combat recalculates fight props from the changed `Base` source; the order
  against `AvatarFightPropNotify` is checked in-game.
- `AvatarInfo` carries nothing for it: the 7.2 client reads the extra level from `PROP_LEVEL`
  alone (009 open question 3).

The GM level set (034's `avatar level`):

```rust
pub enum GmLevelError { NotFormal, OutOfRange(u32) }
/// Official GM `BREAK` then `LEVEL`: promote raised a step at a time to the row `level` needs.
pub fn set_level_by_gm(world: &mut World, avatar: Entity, level: u32)
    -> Result<AvatarExpOutcome, GmLevelError>;
```

- A level outside 1 to the top promote row's `unlockMaxLevel` is `OutOfRange(top)`. The promote
  level is raised one step at a time to the lowest row whose `unlockMaxLevel` holds the level,
  each step through the body `promote` runs after paying (depots, `Base`, `Talent`, scene info,
  `AvatarPropNotify`, `ProudSkillChangeNotify`, extra levels, `AvatarPromoted`), so watchers and
  friendship conds see one `AvatarPromoted` a step as they assume. Then a changed level is set
  with exp 0 (official keeps the exp) through the body `extra_level` runs after paying. No cost,
  no open state or player level check.
- Official `setLevelByGm` also fills the HP and rechecks friendship conds; both come from the
  `AvatarLevelUp` and `AvatarPromoted` events (the seam's HP fill, `fetter::on_player_event`).

### Skills and constellations (`skill.rs`)

```rust
pub fn check_skill_upgrade(world: &World, player: Entity, guid: Guid, skill: SkillId,
    old_level: u32) -> Result<SkillPlan, Retcode>;
/// The new level.
pub fn upgrade_skill(world: &mut World, plan: SkillPlan) -> u32;
pub fn check_unlock_talent(world: &World, player: Entity, guid: Guid, talent: TalentId)
    -> Result<TalentPlan, Retcode>;
pub fn unlock_talent(world: &mut World, plan: TalentPlan);
/// Pure: `proud_skill_extra_level_map` (proud skill group to bonus) for a depot's talents.
pub fn extra_levels(depot: &AvatarSkillDepotRow, tables: &AvatarTables,
    talents: &BTreeSet<TalentId>) -> BTreeMap<u32, u32>;
```

- Skill upgrade (official `SkillComp::upgradeAvatarSkill`): a skill not in the current depot's
  `skill_levels`, a missing skill row, a level other than `old_level` and a missing next
  `ProudSkillExcelConfigData` row of the skill's `proudSkillGroupId` are `FAIL`; a level at
  `CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL` (10) is `PROUD_SKILL_MAX_LEVEL`; `breakLevel` above the
  promote level is `AVATAR_BREAK_LEVEL_LESS_THAN`; `coinCost` then `costItems`. Sends
  `AvatarSkillChangeNotify { avatar_guid, entity_id, skill_depot_id, avatar_skill_id,
  old_level, cur_level }`, emits `SkillUpgraded`. The handler answers `CAN_NOT_FIND_AVATAR`
  with `cur_level` 0 for an unknown guid, as official sets `cur_level` only once the avatar is
  found; otherwise `cur_level` is the new level, or `old_level` on a refused check.
- Talent unlock (official `TalentComp::unlockTalent` and `internalAddTalent`): open state 4 shut
  is `OPEN_STATE_NOT_OPEN`; a talent outside the depot's non-zero `talents` is `FAIL`;
  `TALENT_ALREAY_UNLOCKED`; `PREV_TALENT_NOT_UNLOCKED`; pays `mainCostItemId` times
  `mainCostItemCount`. Sends `AvatarUnlockTalentNotify` to the world, rebuilds `Talent`
  (`props.rs`), then walks the new talent's mixins in config order as official
  `BaseTalent::enable` does: an `AddTalentExtraLevel` whose skill's total moved sends
  `ProudSkillExtraLevelNotify { avatar_guid, talent_type: 3, talent_index, extra_level }` to
  the world, a `ModifySkillPoint` sends `AvatarSkillMaxChargeCountNotify { avatar_guid,
  skill_id, max_charge_count }` to the owner (official `Skill::modifyMaxChargeCount`). Emits
  `TalentUnlocked`. `talent_type` 3 is official `data::TalentType::AvatarSkill`.
- `entity_id` in these notifies comes from `WorldAvatarView::entity_id` as a version-neutral
  `EntityId` (absent, so 0 on the wire, when off field); the gate's serializer shifts it to the
  receiving client's layout (003).
- `extra_levels` (official `TalentComp::findTalent` and `getProtoProudSkillExtraLevels`): an
  `AvatarSkill` mixin's `talentIndex` 0 or past the depot's `skills` length names the energy
  skill, any other index `skills[index - 1]`; an empty slot adds nothing. Bonuses are summed per
  proud skill group, uncapped.

### Open configs and the `Talent` source (`props.rs`)

Talents, proud skills, weapon refinements and artifact sets name an `openConfig`, a list of
talent mixins in `BinOutput/Talent` (`AvatarTalents`, `EquipTalents`, `RelicTalents`,
`TeamTalents`), read by 017 as `AvatarTables.open_configs`. player-core resolves them; the world
executes them:

```rust
pub struct OpenConfigTable { /* 017: name to Vec<TalentMixin> */ }
pub enum TalentMixin {
    AddAbility { ability_name: String },
    AddTalentExtraLevel { talent_type: TalentType, talent_index: u32, extra_level: u32 },
    ModifySkillPoint { skill_id: SkillId, point_delta: i32 },
    Other,   // ModifyAbility, ModifySkillCD, ... executed by 044
}

pub struct TalentSources { pub props: PropMap, pub abilities: Vec<AbilityHash>,
    pub talents: Vec<GrantedTalent> }
/// Official `foreachMyTalent` order: unlocked talents, inherent proud skills, skill proud skills.
pub fn talent_sources(tables: &AvatarTables, depot_id: SkillDepotId, depot: &DepotState)
    -> TalentSources;
/// `ModifySkillPoint` deltas of the same talents and proud skills, by skill.
pub fn charge_deltas(tables: &AvatarTables, depot_id: SkillDepotId, depot: &DepotState)
    -> BTreeMap<SkillId, i32>;
pub(crate) fn rebuild_talent(world: &mut World, avatar: Entity);
```

020 defines the shared `GrantedTalents(BTreeMap<AbilitySource, Vec<GrantedTalent>>)` and
`GrantedTalent { open_config, params }`; player-core writes them (this plan and 057), 044 reads
them. `GrantedAbilities` stays hash-only.

`rebuild_talent` runs on obtain, on `Spawned`, on promotion, on talent unlock and on skill
upgrade. It writes
`PropSources::Talent` (the talents' and proud skills' `addProps`, official
`BaseTalent::getProp`; 7.2 talent 72 gives `CHARGE_EFFICIENCY` 0.16),
`GrantedAbilities[Talent]` (each `AddAbility`'s `AbilityHash::of(abilityName)` in mixin order,
official `getTargetAbilitiesFromTalent`) and `GrantedTalents[Talent]` (each non-empty
`openConfig` with its `paramList`, which world-ability reads for the parameter mixins such as
`ModifyAbility`). `AddTalentExtraLevel` goes to `extra_levels`, `ModifySkillPoint` to
`charge_deltas`. Four of the six top-level Talent files are hash-named in 7.2; the open config
names inside them are not, so no name map is needed.

The talent order is official 3.4 `TalentComp::foreachMyTalent` over the current depot, each map
ordered by its key (human answer "official init order; recover and build"):

1. `unlocked_talent_map`: the unlocked talents, by talent id;
2. `proud_skill_map`: the inherent proud skills, by proud skill id;
3. the core proud skill (`coreProudSkillGroupId` at the core level): the 7.2
   `AvatarSkillDepotExcelConfigData` has no such column, so 7.2 has none and nothing is written;
4. `skill_talent_map`: for each depot skill whose `AvatarSkillExcelConfigData.proudSkillGroupId`
   is non-zero, by skill id, the `ProudSkillExcelConfigData` row of that group at the skill's
   current level plus the group's `extra_levels` from the depot's talents (official
   `SkillComp::addSkill` and `setSkillTalent`; `ProudSkill` reads its config at `level_ +
   extra_level_`); a level with no row is skipped, as official `addSkillTalent` fails it;
5. `dynamic_talent_map_` (open config name order): nothing adds one yet.

Team talents (`team_talent_map_`, then team resonances) follow in official `foreachTalent`; they
belong to 057. Since step 4 follows skill levels, `upgrade_skill` runs `rebuild_talent` too.

### Traveler elements (`depot.rs`)

```rust
pub fn check_change_element(world: &World, player: Entity, scene: SceneId, area_id: u32)
    -> Result<DepotPlan, Retcode>;
/// Quest exec `CHANGE_AVATAR_ELEMET`: the same checks with the element given, no area needed.
pub fn check_change_element_to(world: &World, player: Entity, element: ElementType)
    -> Result<DepotPlan, Retcode>;
/// Quest exec `CHANGE_SKILL_DEPOT`: any depot of the avatar's `candSkillDepotIds`.
pub fn check_set_depot(world: &World, player: Entity, avatar_id: AvatarId, depot: SkillDepotId)
    -> Result<DepotPlan, Retcode>;
pub fn change_element(world: &mut World, plan: DepotPlan);
/// The `costElemType` of the current depot's energy skill.
pub fn element(world: &World, avatar: Entity) -> ElementType;
/// Elements whose traveler depot the player may switch to (areas unlocked in 057).
pub fn unlocked_elements(world: &World, player: Entity) -> BTreeSet<ElementType>;
```

`AvatarChangeElementTypeReq { area_id, scene_id }`, checked by `check_change_element` and handled
by the game seam (`avatar.rs`, which zeroes the energy as world-combat's), in official
`avatarChangeElementType` order: `scene_id` must be the world scene the player is in (`FAIL`), the
area unlocked in the world owner's 057 records, as official `Scene::isAreaUnlocked` (`AREA_LOCKED`),
its level 1 `WorldAreaConfigData` row must name an `elementType` (`FAIL`), the current avatar must
be `AVATAR_IDENTITY_MASTER` (`FAIL`), then `check_change_element_to`: the candidate depot whose
energy skill `costElemType` matches (`FAIL` if none) and not the current one
(`SKILL_DEPOT_IS_THE_SAME`). No reply is sent: the 7.2 id of `AvatarChangeElementTypeRsp` is not
told apart and the statue does not wait for it, so a refusal is logged. The new depot gets a fresh
`DepotState` on first use (skills level 1), so each element keeps its own levels and
constellations, as `AvatarBin.depot_map` does. Sends `AvatarSkillDepotChangeNotify`, rebuilds
`SkillDepot` and `Talent` sources, emits `SkillDepotChanged`. As official `clearSkill`, it drops
every `SkillCooldowns` entry, then sends `AvatarSkillInfoNotify` after the depot notify when the
new depot lists a skill (`notify_skill_info`). A depot's special proud skills (`LHFOOPMJHBN`), each
opened by a finished sub quest, join `inherent_proud` in `open_depots` (login, gain, element change; never a trial avatar's)
and at the quest's end (`open_special_prouds`). The 7.3 client keeps them in a list of its own: it
fills it from `special_proud_skill_list` in `AvatarInfo` and `AvatarSkillDepotChangeNotify`, and
live from `ProudSkillChangeNotify`, whose one list it sorts by `proudSkillType`, 5 for these.

### Costumes and wings (`fashion.rs`)

- `AvatarChangeCostumeReq { avatar_guid, costume_id }`: refused in a dungeon (`IS_IN_DUNGEON`,
  from `WorldFacts`) and while the current avatar fights (`AVATAR_IN_COMBAT`, the seam's
  `WorldAvatarView::in_combat`), as official `avatarChangeCostume`; 0 resets to default; otherwise
  owned and `characterId == avatar_id` (`COSTUME_AVATAR_ERROR`). Updates `AvatarFashion`,
  `AvatarSceneInfo.costume_id`, the head image if it shows this avatar (054), and emits
  `CostumeChanged`. world-scene sends `AvatarChangeCostumeNotify` with the entity info to
  `Recipient::World` for every costume change, on the field or not (it reacts to
  `Changed<AvatarSceneInfo>`; official `FashionComp::notifyCostumeChange` notifies the world
  whatever the avatar's place, and the 7.2 dressing room waits for it), so co-op partners see it.
- `AvatarWearFlycloakReq { avatar_guid_list, flycloak_id }` (7.2 lists the avatars; an empty
  list reads the 3.4 `avatar_guid`): official `onAvatarWearFlycloakReq` then `wearFlycloak`, so an
  unowned glider is `NOT_HAS_FLYCLOAK`, a guid naming no formal avatar `CAN_NOT_FIND_AVATAR` and a
  shut open state 54 `OPEN_STATE_NOT_OPEN`, checked for the whole list before any avatar changes
  (agent: official handled one guid). Each avatar whose glider changes gets
  `AvatarFlycloakChangeNotify { avatar_guid_list: [guid], flycloak_id }` to `Recipient::World`
  (official `notifySceneTeam`), then the response echoes the request. Official also refuses a
  platform-exclusive glider (169) and takes one off at login; its rules are server data
  (079#platform-exclusive-gliders), not built.
- `unlock_costume` and `unlock_flycloak` (055 use ops `ITEM_USE_GAIN_COSTUME` and
  `ITEM_USE_GAIN_FLYCLOAK`, both on gain in 7.2) add to `Wardrobe` and send
  `AvatarGainCostumeNotify` or `AvatarGainFlycloakNotify`; a glider needs its
  `AvatarFlycloakExcelConfigData` row, as official `addFlycloak` does. `CostumeObtained` and
  `FlycloakObtained` are not emitted: nothing reads them. An owned costume leaves `Wardrobe`
  untouched, so nothing is re-saved. The default glider (official `getDefaultFlycloakId`,
  140001) counts as owned without being listed in `Wardrobe.flycloaks`, which official `onLogin`
  adds it to; the owned list sent and `hasFlycloak` include it.
- Each `Login` unlocks every `isDefaultUnlock` costume not yet owned through `unlock_costume`
  (official `tryAddDefaultUnlockCostume` calls `addCostume`). The game's login drops every packet
  the login hooks push, so on a fresh login the client learns of them only from the burst's
  `owned_costume_list`; a rebind has nothing new to send. Sending the notify after the burst is a
  game login change outside this plan.

### Weapon skins and trace effects (`skin.rs`)

7.2-only cosmetics, designed from the 7.2 data and the working 7.x handlers (AstaPS, Starlight
(kitkat-multiverse)), marked as recovered:

```rust
/// The `weaponSkinId` of an `AvatarWeaponSkinExcelConfigData` row.
pub struct WeaponSkinId(pub u32);
/// Player entity: `Wardrobe` gains `weapon_skins: BTreeSet<WeaponSkinId>`, the owned skins;
/// avatar entity: `AvatarFashion` gains `weapon_skin: Option<WeaponSkinId>`, the worn one.
/// `ITEM_USE_ADD_WEAPON_SKIN`: param 0 is a comma list of skin ids; true when one was new.
pub fn unlock_weapon_skins(world: &mut World, player: Entity, skins: &[WeaponSkinId]) -> bool;
pub fn check_wear_skin(world: &World, player: Entity, avatars: &[Guid], skin: Option<WeaponSkinId>)
    -> Result<SkinPlan, Retcode>;
pub fn wear_skin(world: &mut World, plan: SkinPlan);
pub(crate) fn weapon_skin_data(world: &World, player: Entity) -> AvatarWeaponSkinDataNotify;
/// `ITEM_USE_UNLOCK_AVATAR_TRACE`: param 0 is the trace effect id.
pub fn unlock_trace_effect(world: &mut World, player: Entity, trace: TraceEffectId);
pub fn check_trace(world: &World, player: Entity, avatar: Guid, trace: Option<TraceEffectId>)
    -> Result<TracePlan, Retcode>;
pub fn set_trace(world: &mut World, plan: TracePlan);
```

- Weapon skins: `AvatarWeaponSkinExcelConfigData` rows carry `weaponSkinId` (named by 018's
  name map), `itemId` and `weaponType`; 017 loads them keyed by `weaponSkinId` into
  `AvatarTables.weapon_skins`. The group table is not read: the unlock item lists its skins
  itself. `unlock_weapon_skins` (grant step 3 of 055, `ITEM_USE_ADD_WEAPON_SKIN` as a `useOnGain`
  op) adds each skin the pack knows and sends `AvatarWeaponSkinDataNotify` when one was new.
  `AvatarChangeWeaponSkinReq { avatar_guid_list, weapon_skin_id }` wears one skin on several
  avatars at once, 0 taking it off: an empty list is `FAIL`; each avatar formal and owned
  (`CAN_NOT_FIND_AVATAR`); a skin the pack lacks or the player does not own is `FAIL`; each
  avatar's `weaponType` equal to the skin's (`AVATAR_CAN_NOT_USE`). It sets
  `AvatarFashion.weapon_skin` and 020's `AvatarSceneInfo.weapon_skin_id`, then sends
  `AvatarWeaponSkinDataNotify { weapon_skin_info_list { weapon_skin_id,
  equipped_avatar_guid_list, expire_time }, record_weapon_skin_id_list }` before the response,
  which echoes the request with the retcode. That notify is also in the login burst, right after
  `AvatarDataNotify`: one info per owned skin in id order, its wearers in guid order, and every
  owned skin in the record list. Every skin is kept without expiry: the row's use time type
  (`USE_TIME_TYPE_NONE` 0, `USE_TIME_TYPE_LEY_LINE` 1) marks a skin the server may ban for a time,
  not one that expires, and nothing here bans a skin; `expire_time` is left 0, as official 3.4
  leaves an expiry unset on what never expires (the 7.2 client keeps its low 32 bits as seconds,
  Open questions). The worn skin rides in
  `SceneAvatarInfo.weapon_skin_id` and in `SceneWeaponInfo.weapon_skin_id` (base 10, 7.2 field
  11, named in the maintainer-supplied 7.2 version dump; AstaPS fills the same field), which
  `scene_weapon` sets, so scene entry and `AvatarEquipChangeNotify` carry it. A success emits
  `WeaponSkinChanged` per avatar named; for each one on the field the game, after the response,
  gives the weapon a new entity id and sends the weapon slot's `AvatarEquipChangeNotify` to the
  world, as a weapon change does (a guess, Open questions).
- Trace effects: `AvatarTraceEffectExcelConfigData` rows carry `avatarId` and `itemId`; the trace
  effect id is the item id. `unlock_trace_effect` adds to `Wardrobe` and sends
  `AvatarGainTraceEffectNotify`. `AvatarChangeTraceEffectReq { avatar_guid, trace_effect_id }`:
  owned and the row's `avatarId` equal to the avatar's (`FAIL`), 0 removing it. It updates
  `AvatarFashion.trace_effect` and `AvatarSceneInfo`; world-scene sends
  `AvatarChangeTraceEffectNotify { entity_info }` to `Recipient::World` when the avatar is on the
  field (reacting to `Changed<AvatarSceneInfo>`, as for costumes); the response follows.
- `AvatarDataNotify.owned_trails_list` (base's existing field) lists the owned trace effects.

### Friendship (`fetter.rs`)

- `level(world, avatar) -> u32`: the fetter level, 0 for an entity that is not an avatar.
- `add_exp(world, avatar, exp)`: walks `AvatarFettersLevelExcelConfigData.needExp` to level 10;
  trial avatars, mirrors (their copied friendship stays frozen) and the traveler gain nothing.
  Each level sends `AvatarFetterDataNotify { fetter_info_map }` once per settle round; an add
  that moved the level emits `FetterLevelUp { guid, level }` once (official
  `FetterLevelUpdateEvent`).
- Team exp (item 105 and the team's avatar exp) goes to official
  `getMyAvatarGuidSetForTeamProduct`: the player's own field avatars, plus the selected preset's
  avatars outside co-op.
- `AvatarFetterLevelRewardReq { avatar_guid, fetter_level }`: level 10 grants
  `FetterCharacterCardExcelConfigData.rewardId` (the name card) once
  (`FETTER_REWARD_ALREADY_GOT`, `FETTER_REWARD_LEVEL_NOT_ENOUGH`).
- The fetter list (voice, story, expression and pose entries) is computed, not saved: an entry
  is open when its conds in the five fetter files (`FettersExcelConfigData`,
  `FetterStoryExcelConfigData`, `FetterInfoExcelConfigData`, `PhotographExpressionExcelConfigData`,
  `PhotographPosenameExcelConfigData`) hold through 054's `cond::eval` plus local kinds (fetter
  level, avatar level, promote level, waypoints). It is read fresh into each `AvatarInfo`.
- The refresh (official `checkRefreshFetterCompAndNotifyClient`): the runtime `ShownFetters`
  holds the entries the client last got (set at `Login` and by every `AvatarFetterDataNotify`);
  a recheck sends one notify for that avatar only when its entries differ. Rechecks run on
  `AvatarLevelUp` and `AvatarPromoted` for that avatar, and through `refresh_related` with a
  `FetterFact` for every formal avatar with an entry naming it: `PointUnlocked` (the point id
  alone, as official's map), and the game seam's finished `QuestStateChanged` and
  `ParentQuestStateChanged` (official `onFinishQuestEvent`, `onFinishParentQuestEvent`). The
  notify follows the event's settle, not the request's response (agent). The dungeon and area
  conds and the avatar birthday cond (no 7.2 row uses it) are false, so their rechecks are not
  wired. `FETTER_COND_PLAYER_BIRTHDAY` is official `is_login_on_birthday_`: the saved
  `LoginOnBirthday` mark, set by a login, a daily reset or `SetPlayerBirthdayReq` on the
  birthday and never cleared; setting it rechecks `FetterFact::PlayerBirthday`. A save from
  before the mark loads it when `birthday_benefit_year` is above 0, as the mail only goes out on
  a birthday login.

### Expeditions (`expedition.rs`)

```rust
/// Absent is the client's `NONE`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarExpedition { pub state: ExpeditionState, pub id: u32, pub hours: u32,
    pub started: UnixMillis, pub shorten_ratio: f32 }
pub enum ExpeditionState { Doing = 1, FinishWaitReward = 2, CallbackWaitReward = 3 }
```

- `AvatarExpeditionStartReq` carries the 7.2 `basic_info_list` (009: field 14, each entry's
  `avatar_guid` at 13), or from older clients the single `avatar_guid`, `exp_id` and `hour_time`;
  `requested_starts` reads the list first. Each entry gets the official `onAvatarExpeditionStartReq`
  checks in turn, against what the earlier entries started, so the slot limit and a repeated
  expedition count across one request. `start_all` starts each entry that passes and skips a refused
  one; the answer is `SUCC` with the busy map, in the 7.2 `basic_info_list` (field 10) the
  entries started and in `retcode_list` (7.2 field 12, which the client toasts from) each refused
  entry's retcode in request order, else the first refusal's retcode alone with an empty list
  (agent picks: official 3.4 takes one entry, and AstaPS's 7.x echo of the list says the dispatch
  page refreshes from it; the list stays empty when nothing starts, as the claim-all reward answer
  does, so one refusal is not reported twice). The checks, in
  official order: open state 39 (`OPEN_STATE_NOT_OPEN`); count below the slot limit
  (`AVATAR_EXPEDITION_COUNT_LIMIT`); the expedition not already running (`FAIL`); a formal avatar (a
  trial or unknown one is `FAIL`, as official, not `TRIAL_FORBID`); alive
  (`AVATAR_EXPEDITION_AVATAR_DIE`, 152); not the traveler (`AVATAR_EXPEDITION_MAIN_FORBID`); the
  avatar idle, the row in `ExpeditionDataExcelConfigData`, its `openConditionVec` held (player
  level, quest and `EXP_OPEN_COND_POINT` through 057's `is_point_unlocked`) and `hour_time` in
  `timeRewardVec`, each `FAIL`. Official does not check the active team, so a team member may go.
  The life state is world-combat's, read through `WorldAvatarView.life_state`, which the game seam
  fills as `AvatarInfo.life_state` is filled: the saved life until the avatar's first recalc, then
  `Life`; without a view, or with no state for the avatar, it is alive.
- The slot limit is the official `getAvatarExpeditionCountLimit`:
  `CONST_VALUE_EXPEDITION_INIT_LIMIT` (2) plus the sum of `PlayerLevelExcelConfigData
  .expeditionLimitAdd` over every level up to the player's (7.2: one each at 26, 31 and 36, so 5
  from rank 36). A pure `expedition_slots(init, adds, level) -> u32` holds it.
- The shorten ratio is official `startExpedition`'s: over the avatar's proud skills (the current
  depot's inherent ones, as 068 reads them), the largest `PROUD_EFFECT_EXPEDITION_SHORTEN_TIME`
  ratio whose city (`lifeEffectParams[0]`, the ratio is `[1]`) is the expedition row's `cityId`,
  at most 1, else 0. It is fixed at the start, saved (`ExpeditionBin.shorten_ratio`) and sent in
  `AvatarExpeditionInfo.shorten_ratio`. Pure `shorten_ratio(city_id, rows) -> f32`; a row whose
  params do not parse is skipped (official refuses it at config load). The 7.2 data has six such
  rows, each 0.25; Fischl's (312301) and Bennett's (322301) are for city 1.
- A wall timer at `started` plus official `hourToSec` (`expedition_duration(hours, ratio)`: the
  ratio clamped to 0..=1, `(1 - ratio) * hours * 3600` seconds, at least 1) sets
  `FinishWaitReward` and sends `AvatarExpeditionDataNotify`; `Spawned` catches up and reschedules.
  A `started` later than now can only come from 034's admin clock set back since; on `Spawned` or
  the timer it starts again now, rescheduled for its full time (agent: official cannot set its
  clock back while running).
- `AvatarExpeditionCallBackReq` (official `callBack`): a `Doing` expedition ends with no reward;
  a finished one becomes `CallbackWaitReward` and keeps its reward.
- `AvatarExpeditionGetRewardReq`: `drop::roll(pack, rewardDropId, 1, player_level, below)`
  (count 1, as the official `ExpeditionComp` calls `DropUtils::dropItems`), checked with
  `check_loose` and granted with reason `EXPEDITION` (official); `ExpeditionFinished` is not
  emitted yet (an event outside this module). A roll error answers `FAIL` and keeps the reward
  waiting. With the 7.2 `is_claim_all` (official 3.4 has none), `reward_targets` picks every
  formal avatar whose reward waits, in guid order, and each is taken in turn; a refusal keeps
  that reward waiting, goes into `retcode_list` (7.2 field 5) and the rest are still taken. The
  answer is `SUCC` when anything was taken, else the first refusal's retcode, or `FAIL` when
  nothing waits (agent picks; unlike 068, which answers 0 with the list even when every take is
  refused, an all-refused claim-all answers the first refusal's retcode alone). The response
  fills the 3.4 `item_list` and,
  since the 7.2 client maps only `item_data_list`, one
  `AvatarExpeditionItemData { item_list, basic_info { avatar_guid, exp_id, hour_time,
  shorten_ratio } }` per avatar taken (without the guid the 7.2 result row shows `?`);
  `extra_item_list` (the 3.4 one and each entry's 7.2 one) carries the extra output proud skills'
  share: official `takeReward` takes the best ratio in (0, 1) among the avatar's inherent proud
  skills of `PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT` (params city, hours, chance per 10000, ratio;
  7.2's nine rows keep 3.4's layout) whose city and hours match and whose chance hits, then
  official `randomExtraItemsForLifeEffectTalent` for one batch with the fraction rolled; the drop
  and the share are granted together.
  `AvatarExpeditionAllDataReq` answers the whole map.

### Mirror avatars (`mirror.rs`)

The official mirror avatar (`MirrorAvatar::initByAvatar`): a frozen copy of a formal avatar that
an activity or quest lends to a team, so the source can change or level without touching it.

```rust
/// The official `AvatarSnapshotType`; 3.4 names three, 7.2 ones are recovered as their users are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotKind(pub u32);
impl SnapshotKind {
    pub const ROGUE_ACTIVITY: Self = Self(1);
    pub const MIST_TRIAL_ACTIVITY: Self = Self(2);
    pub const TEAM_CHAIN_ACTIVITY: Self = Self(3);
}
pub fn snapshot(world: &mut World, player: Entity, source: Guid, kind: SnapshotKind)
    -> Result<Guid, Retcode>;
/// The snapshot of `source` for `kind`, if one was taken.
pub fn mirror_of(world: &World, player: Entity, source: Guid, kind: SnapshotKind) -> Option<Guid>;
pub fn remove_kind(world: &mut World, player: Entity, kind: SnapshotKind) -> u32;
```

- `snapshot` copies the source as it is: `AvatarCore`, the current depot only (the other depots
  dropped), skill levels and talents, `AvatarFashion`, extra props, and each worn weapon and
  artifact as a new entity with a fresh guid and 055's `TrialEquip` marker, so it is outside the
  bag. A second snapshot of one source and kind replaces the first, taken off only once the new
  copy is spawned, so a failed snapshot keeps the earlier mirror.
- A mirror is its own entity with `RosterKind::Mirror`, not in `Roster`, `avatar_type` 3 in
  `AvatarInfo`. Upgrades, promotion, skills, talents, wearing, fashion changes, fetter exp and
  expeditions refuse it (`FAIL`), and world-combat resets its cooldowns, as the official snapshot
  clears them.
- It reaches a team through 057's overrides (`OverrideSource::Activity` or `Quest`); `remove_kind`
  despawns every mirror of a kind and its gear, sends `AvatarDelNotify`, calls
  `team::on_avatar_removed`, emits `AvatarRemoved`. The owning activity or quest calls it when it
  ends (official `isMirrorAvatarOrSnapshotNeedToKeep` keeps team chain mirrors while their dungeon
  runs).
- Mirrors are saved with their kind, source and gear by value (`MirrorBin`), so a relog
  mid-activity keeps them; the gear is respawned under fresh guids on load.

### Equipment relations (`equip/mod.rs`)

```rust
/// The client's `EquipType`: relics `Bracer` 1 to `Dress` 5, `Weapon` 6.
pub enum EquipSlot { Bracer = 1, Necklace, Shoes, Ring, Dress, Weapon }
pub struct WearPlan { avatar: Entity, item: Entity, slot: EquipSlot,
    previous: Option<Entity>, other_avatar: Option<Entity> }
pub fn check_wear(world: &World, player: Entity, avatar_guid: Guid, equip_guid: Guid)
    -> Result<WearPlan, Retcode>;
/// The avatars whose slot changed, the wearer first.
pub fn wear(world: &mut World, plan: WearPlan) -> Vec<Entity>;
pub struct TakeoffPlan { avatar: Entity, slot: EquipSlot }
pub fn check_takeoff(world: &World, player: Entity, avatar_guid: Guid, slot: u32)
    -> Result<TakeoffPlan, Retcode>;
pub fn takeoff(world: &mut World, plan: TakeoffPlan);
pub fn equip_change_notify(world: &World, avatar: Entity, slot: EquipSlot)
    -> Option<AvatarEquipChangeNotify>;
```

Checks (official `EquipComp::wearEquip`): the avatar and the item owned by `player`
(`CAN_NOT_FIND_AVATAR`, `ITEM_NOT_EXIST`); the slot from the item's `equipType` (`FAIL` without
one); the item already worn by this avatar, a weapon whose `weaponType` differs from the
avatar's, and a weapon worn by another avatar while this one has none are `FAIL`. Takeoff
(official `takeOffEquip`): the weapon is `EQUIP_CAN_NOT_WAKE_OFF_WEAPON`, an unknown or empty slot
`FAIL`. Trial avatars wear only their `TrialEquip` and trial equipment goes on no one else
(`Retcode::FAIL`, `trial.rs`). Not built: official refuses an item whose `useLevel` is
above the player level (619), which no 7.2 weapon or artifact row sets; `isEquipSwitchClosed`
(142) is never closed here.

World-side checks are the seam's (`seam/equip.rs`), in official order: `isCurAvatarOnScene`
(`AVATAR_NOT_ON_SCENE`), then `findFormalAvatar` (`CAN_NOT_FIND_AVATAR`). world-scene's
`can_change_equip` answers other retcodes (`CUR_SCENE_IS_NULL`, `IN_TRANSFER`) and is not used.

`wear`:

1. If another avatar B wears the item, B receives this avatar's `previous` item in that slot
   (weapons always have one; an empty relic slot leaves B's slot empty).
2. Update 020's `Equipment` of both and `EquippedBy` on the moved items (removed from an item
   that is now unworn).
3. `props::rebuild_equip` on each affected avatar (`PropSource::Equip`, and `EquipAffix` in
   `GrantedAbilities` and `GrantedTalents`), and their `AvatarSceneInfo` weapon and relic
   fields.
4. Emit `EquipChanged` per avatar and slot. The seam sends `AvatarEquipChangeNotify` to every
   player in the world for each returned avatar (official `Avatar::notifySceneTeam`), the weapon's
   entity id from world-scene's `OnField.weapon_id` until 048's `respawn_weapon_gadget` exists.

055's weapon and artifact upgrades call `rebuild_equip` and `write_scene_info` on the wearer
directly (`item/weapon.rs` `changed`, `item/relic_upgrade.rs`), so no react system is needed.

### Property and ability sources (`props.rs`)

Pure functions, tested with 7.2 rows:

```rust
/// Base HP, ATK, DEF from 017's `avatar_base_props`, the row's `critical`, `criticalHurt`,
/// `chargeEfficiency` (official `getLevelProp`: 0 counts as 1), the max energy of the energy
/// skill's element, and the promote row's other non-zero `addProps`.
pub fn base_props(avatars: &AvatarTables, avatar: AvatarId, level: u32, promote: u32)
    -> Option<PropMap>;
/// A special energy burst (7.2 `SPECIAL_ENERGY_MAVUIKA`, `SPECIAL_ENERGY_SKIRK`): the skill's
/// `specialEnergyCostMax` as `MAX_SPECIAL_ENERGY` (77) and `specialEnergyCostStart` as
/// `START_SPECIAL_ENERGY` (78), as Starlight (kitkat-multiverse) sets them; `rebuild_base` adds
/// them to `Base` beside `max_energy`, so the gauge reaches `AvatarInfo` and the appear info.
pub fn special_energy(avatars: &AvatarTables, depot: SkillDepotId)
    -> Option<[(FightProp, f32); 2]>;
/// Every source summed, then official `refreshCalProp`'s `MAX_HP`, `CUR_ATTACK`, `CUR_DEFENSE`.
pub fn fight_prop_map(sources: &PropSources) -> BTreeMap<u32, f32>;
/// Weapon base and sub stat, refinement affix props, artifact main stat by level, sub stats,
/// and active set bonuses.
pub fn equip_props(pack: &ResourcePack, weapon: Option<&Weapon>, relics: &[&Reliquary])
    -> PropMap;
/// Official `getAllTargetAbilitiesFromEquipComp`: each active affix's talent and `AddAbility`
/// entries, the weapon's affixes then the set bonuses, each by affix id.
fn equip_affix_grants(pack: &ResourcePack, weapon: Option<&Weapon>, relics: &[&Reliquary])
    -> (Vec<GrantedTalent>, Vec<AbilityHash>);
/// Set bonuses: affix `equipAffixId * 10 + i` is active when the set count reaches
/// `setNeedNum[i]`.
pub fn active_set_affixes(sets: &[(u32, u32)], set_rows: &Table<ReliquarySetRow>) -> Vec<u32>;
pub fn talent_sources(tables: &AvatarTables, depot: &DepotState) -> TalentSources;
pub fn extra_props(pack: &ResourcePack, extra: &AvatarExtraProps) -> PropMap;

pub fn rebuild_all(world: &mut World, avatar: Entity);
pub fn rebuild_base(world: &mut World, avatar: Entity);
pub fn rebuild_equip(world: &mut World, avatar: Entity);
pub(crate) fn rebuild_talent(world: &mut World, avatar: Entity);
```

- Weapon affix ids are `skillAffix[i] * 10 + refinement` (7.2: 1155020 to 1155024 for 115502).
  Main stat value is the `ReliquaryLevelExcelConfigData.addProps` entry of the main stat's
  `propType` at `(rank, level)`; sub stats sum `propValue` of every append id.
- `SkillDepot` abilities: the current depot's `skillDepotAbilityGroup` `targetAbilities` in
  order (044's `BinOutput/AbilityGroup` table, official
  `getCurSkillDepotAbilitiesFromAbilityGroup`); official 3.4 adds no skill `abilityName`,
  `extraAbilities` or leader talent here (its `getAllSkillDepotExtraAbilities` has no caller);
  `Talent`: unlocked talents' `AddAbility` entries in talent id order, then
  the inherent proud skills' (level 1, by proud skill id), as above; `EquipAffix`: each active
  affix row's `openConfig` as a talent with its `paramList`, and that config's `AddAbility`
  entries, the weapon's affixes (`skillAffix * 10 + refinement`) then the active set bonuses,
  each sorted by affix id (official keeps both in maps keyed by it); a row with no `openConfig`
  grants nothing. Official `calcWeaponEquipAffix` also drops the affixes of a weapon whose
  `EXCLUSIVE_RULE_WEAPON_AFFIX` rule excludes the player's platform; those rules are server
  data (079#platform-exclusive-weapon-affixes), so every weapon's affixes apply everywhere;
  `Trial`: none beyond the avatar's own. Embryo ids are positional, so 044 relies on this order.
- Writes go through 020's `PropSources::set` and `GrantedAbilities::set`, so an unchanged rebuild
  trips no change detection. Totals are world-combat's (`recalc_fight_props`).
- Until world-combat has summed an avatar (before its first recalc, so in a fresh login's burst
  and in `AvatarAddNotify`), `avatar_info` sends `fight_prop_map(sources)` with `CUR_HP` equal to
  `MAX_HP` (official `setCurHpFull` at create) and `life_state` `LIFE_ALIVE` (1), as official
  `addFormalAvatar` creates every avatar alive; the first recalc's `AvatarFightPropNotify` then
  corrects the client. The game's `WorldAvatarView` fill replaces both with world-combat's
  saved state while one is loaded and not yet restored (a fresh login's burst), and with the
  live values once summed. The
  formulas are official `FightPropComp::calcMaxHp` (`(BASE_HP * max(0, 1 + HP_PERCENT) + HP) *
  max(0, 1 + HP_MP_PERCENT)`), `calcCurAttack` (the same shape) and `calcCurDefense` (no MP
  percent).

### Trial avatars (`trial.rs`)

```rust
pub fn grant(world: &mut World, player: Entity, trial_id: TrialId, grant: TrialGrant)
    -> Result<Guid, Retcode>;
pub fn remove(world: &mut World, player: Entity, trial_id: TrialId) -> bool;
pub fn remove_by_grant(world: &mut World, player: Entity, grant: TrialGrant) -> u32;
```

- `TrialAvatarExcelConfigData.trialAvatarParamList` is `[avatar_id, level]`; `isDynamicLevel`
  takes the level from the world level of `WorldFacts` (agent: the official
  `getDynamicLevelByWorldLevel`, exact mapping to verify). `TrialAvatarTemplateExcelConfigData`
  by level gives skill levels and artifacts.
- The trial avatar is its own entity with `RosterKind::Trial`, a fresh guid, the avatar row's
  initial weapon at the trial level as `TrialEquip`, and no fetter, wing choice or expedition.
  It is not in `Roster` and never collides with a formal avatar of the same id.
- Quest grants (058) put it in a trial team (057's `TeamMode::Trial`); removal despawns it and
  its trial gear, sends `AvatarDelNotify`, calls `team::on_avatar_removed`, emits `AvatarRemoved`.
- Trial avatars are saved with their grant; on load a trial whose grant names a quest the quest
  crate reports as finished is removed by 058 through `remove_by_grant`.
- (agent, 053 batch 12) `TrialGrant::Activity` is official grant reason 13 (`(13, 0)` on the
  wire), the char amusement dungeon's lending (051). It is never saved, as official holds those
  avatars only inside the dungeon, and the quest cleanup leaves it alone. Tests: its record, and a
  save that drops it.

### Renames (`rename.rs`, M8 sweep batch 15)

Official `AvatarRenameData`, cut to what a quest or item rename needs: per renamed avatar id, the
current name and whether a quest set it. 059's `QuestRenameAvatarReq` writes it (the Wanderer,
`AvatarRenameExcelConfigData` row 1, avatar 10000075), and so does `ItemRenameAvatarReq`.

```rust
/// Player entity: official `avatar_rename_data_map_`, by avatar id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRenames(pub BTreeMap<AvatarId, AvatarRename>);
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRename { pub name: String, pub by_quest: bool }

/// Official `has_set_by_quest` of the avatar's rename data; false without one.
pub fn renamed_by_quest(world: &World, player: Entity, avatar: AvatarId) -> bool;
/// Official `setAvatarRenameByQuest`'s store; call `notify_renames` after the quest event.
pub fn rename_by_quest(world: &mut World, player: Entity, avatar: AvatarId, name: &str);
/// Official `notifyAvatarRenameData`: every rename in one `AvatarRenameInfoNotify`.
pub fn notify_renames(world: &mut World, player: Entity);
```

The rename data exists whether or not the player owns the avatar, as official. Every entry goes
into `AvatarRenameInfoNotify` (whole list) and the burst's `AvatarDataNotify.avatar_rename_list`.

```rust
pub(crate) struct ItemRenamePlan { rename_id: u32, avatar: AvatarId, name: String, cost: CostToken }
/// Official `checkItemAvatarRename`, refusals in its order.
pub(crate) fn check_item_rename(world: &World, player: Entity, rename_id: u32, name: &str)
    -> Result<ItemRenamePlan, Retcode>;
/// Pays the item, then official `setAuditAvatarData`: parked for a verdict, or set at once.
pub(crate) fn rename_with_item(world: &mut World, player: Entity, plan: ItemRenamePlan, now: UnixMillis);
```

`ItemRenameAvatarReq` (official `onItemRenameAvatarReq`) trims the name and answers the
`rename_id` with the retcode. Before any check, a `RenameCooldown.next_rename` still ahead
answers `AVATAR_RENAME_IN_CD` with `cd_time`, its Unix seconds. `check_item_rename` refuses in
official order: no rename row (`FAIL`); a row without `renameItemID` (`FAIL`, official's unknown
rename type); the rename item not held (`ITEM_COUNT_NOT_ENOUGH`, through 055's `check_cost` with
reason `AVATAR_RENAME`); `check_nickname`'s retcode; when the avatar has rename data, a pending
audit (`AVATAR_RENAME_IN_AUDIT`), then the same name (`NICKNAME_NOT_CHANGED`);
`renamePreQuestID` not finished (`FAIL`, the `QuestFinished` cond); a name on the row's
inappropriate list (`AVATAR_RENAME_IN_IP_BLACK_LIST`). Agent pick: 7.2's rows dropped 3.4's
rename type column (only `AVATAR_RENAME_TYPE_WANDERER` renamed by item), so every row with a
rename item renames by item, the Manekin rows 3 and 4 included. The 7.2 response's
`cooldown_info` stays empty: no official server fills it and its first field is unnamed.

#### The rename audit, its cooldown and the resets (q131, "Build it")

```rust
/// Official `AvatarRenameAuditData` in state 1: an item rename waiting for its verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameAudit { pub name: String, pub submitted: UnixMillis }
// `AvatarRename` gains `pub audit: Option<RenameAudit>`.

/// Player entity: official `avatar_rename_during_last_time_count_` and its two times.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RenameCooldown { count: u32, window_end: UnixMillis, next_rename: UnixMillis }

/// Official `ResetAvatarRenameReason`.
pub enum ResetReason { None, IpBlackList, QuestAudit, Active }

/// What `reset` did; anything but `Cleared` sent nothing.
pub enum ResetOutcome { Cleared, NoName, UnknownAvatar }

/// Official `handleAvatarRenameAuditResult` for the row's avatar; `None` for an unknown row.
pub fn on_audit_result(world: &mut World, player: Entity, rename_id: u32, name: &str, pass: bool)
    -> Option<AuditOutcome>;
/// Official `resetAvatarRename`: clears a set name and notifies, then the reason's mail.
pub fn reset(world: &mut World, player: Entity, avatar: AvatarId, reason: ResetReason) -> ResetOutcome;

// player-core `intent.rs`
/// `SendMail` appended under `key`, so a replay while the first append is queued mails once.
pub struct SendKeyedMail { pub to: Uid, pub mail: OutgoingMail, pub key: u64 }
```

- The switch: official `isItemAvatarRenameAuditClosed`. Here the item rename audit is open while
  054's `AuditRules.enabled` (`[game.audit] url` set, the same moderation service) and the row
  carries its audit fail mail (079#avatar-rename-mails); otherwise it is closed and
  `rename_with_item` sets the name at once and notifies, as before. A row without the fail mail
  never parks a rename, so a failed verdict cannot swallow the paid item (agent).
- Audit open, `rename_with_item` pays the item, parks `RenameAudit { name, submitted: now }`
  (the shown name stays, nothing is notified), pushes `SubmitRenameAudit`, then runs official
  `updateAvatarRenameCoolDown`: with `count` 0 the window ends `window` from now; at or past
  `window_end` the count restarts at 1 and the window moves to `now + window`, else the count
  rises; below `limit` the next rename waits `interval`, at `limit` it waits `punish` and the
  count restarts at 0. The four come from `CONST_VALUE_AVATAR_RENAME_COOL_DOWM` (7.2 values 1,
  1440, 3, 10080, minutes and a count); without the row no cooldown starts. Agent pick: the
  slots read as interval, window, limit, punish, since the 3.4 getters' bodies are not in the
  sources (Open questions).
- The verdict (`on_audit_result`): the row's `relatedAvatarID` without rename data, without a
  pending audit (`NotWaiting`) or with another pending name (`Mismatch`) changes nothing. A pass
  sets the name, clears the audit and sends `notify_renames` (`Applied`). A fail clears the
  audit and mails the row's audit fail mail with one rename item (`Rejected`); the shown name
  stays. The fail mail is a `SendKeyedMail` keyed by the rename id and the audit's submit time:
  a crash between its append and the next save replays the verdict against the restored audit,
  and dbgate's `(uid, request_id)` dedup appends the second mail once. When the row's fail mail
  is 0 at that moment (a reseed or rollback dropped it after the rename parked), the rename item
  goes straight back through 055's `grant_or_mail` (reason `AVATAR_RENAME_AUDIT_FAILED`; a full
  bag mails it as an overflow). Agent pick: official always mails, and keeping the audit parked
  instead would fail again at every login without ever clearing.
- Login (official `onLoginOfflineMsgDone`, after the offline ops): each parked audit fails as a
  verdict would once `submitted + CONST_VALUE_AVATAR_RENAME_AUTO_FAIL_HOUR` (7.2: 24) hours has
  passed, whatever the switch, so a parked rename always ends even after `[game.audit] url` is
  unset (official `checkAndAutoFailAvatarRenameAudit`, `submit + 3600 * hours`: a missing or 0
  const fails it at the next login). Official gates this on the quest rename audit switch, which
  has no counterpart here; an audit only exists if one was parked. Then each set name on its
  row's inappropriate list is reset with `IpBlackList`, switch or not (official
  `checkAndAutoResetAllIPBlackListAvatarName`), skipped while the row's IP reset mail is 0, as
  `is_open` skips a row without its fail mail: official mails the rename item back, so an
  unseeded pack keeps the name rather than lose the item.
- `reset`: no row for the avatar (`UnknownAvatar`), no rename data or an empty name (`NoName`)
  does nothing. Otherwise the name is cleared (the quest mark and any audit stay, as official)
  and `notify_renames` goes out (`Cleared`); then `IpBlackList` mails the row's IP reset mail
  with one rename item, `QuestAudit` and `Active` its reset mail with none, `None` nothing. A row
  without that mail column sends no mail and logs it.
- Mails: `SendMail` with the `MailExcelConfigData` id, no arguments and the template's expiry.
  The ids are server-only columns (079#avatar-rename-mails); the row reads them as
  `auditFailMailId`, `resetMailId` and `ipResetMailId` when the pack seeds them, else 0. The
  reset mails are not keyed: a crash between a reset's mail append and the next save resets the
  restored name again and mails twice, the IP reset one with a second rename item. The same
  window holds for every other mail a saved change sends.
- The callout: `SubmitRenameAudit { uid, rename_id, avatar, name, auto_fail_at }`, executed by the
  game as 054's `SubmitAudit` is, a `POST` to `[game.audit] url`. The body mirrors official
  `AvatarRenameAuditData`: `entity_id` `<region>_<uid>_<rename_id>`, `queue_key` from
  `[game.audit] rename_queue_key` (official `item_queue_key`, empty by default), one
  `audit_field_list` entry `name` with the name and its `auto_fail_time` (Unix seconds of
  `submitted + hours`, the submit time without the const, as official), and `aux_field_list` `uid`, `rename_id`, `avatar_id`, `source_type` (1,
  item), `aid`, `region`, `lang`.
- The operator channel, as 054's verdict: the offline ops `AvatarRenameAuditResult { rename_id,
  name, pass }` (official `AvatarRenameAuditResultOp`, kind 7) and `ResetAvatarRename {
  avatar_id, reason }` (official `ResetAvatarRenameOp`, kind 8), appended by 035's admin API
  through the uid's partition: gRPC `RunOp` with `avatar_rename_audit_result` under
  `admin.player.audit` or `reset_avatar_rename` under `admin.player.rename`, or the CLI's
  `player rename-audit-result <uid> <rename_id> <name> (pass|fail)` and `player rename-reset
  <uid> <avatar_id> (ip-black-list|quest-audit|active)`. The game's handlers call
  `on_audit_result` and `reset`. The `RunOp` reply only says the op was queued, so whatever did
  not apply is a rejected op, parked in the dead-letter list with its reason for `offline-op dead
  list`: an unknown rename row, a verdict with no rename waiting (`NotWaiting`) or another name
  waiting (`Mismatch`), and a reset of an avatar no row names or with no name set. Agent pick:
  official answers such a verdict -1 and the 054 nickname verdict applies it as ignored.
- Saved in `AvatarRenameBin.audit` and `AvatarCompBin.rename_cooldown`.
- Not built: the quest rename audit (official `isQuestAvatarRenameAuditClosed` and its `QUEST`
  callout; a quest rename stays direct, so a `QuestAudit` reset is the operator's to send), the
  remote word filter, and the GM commands.

Tests: `rename_by_quest` stores the name and marks it by quest without a notify, and
`notify_renames` sends the whole list; the
renames round-trip in the save part; `AvatarDataNotify` lists them. The item rename pays the item
and notifies the trimmed name, keeps a quest mark, refuses in official order without paying, and a
refused request answers its retcode with the rename id. The audit: an open audit parks the name
without a notify and pushes the callout; a pending audit refuses a second rename; the cooldown
refuses with its `cd_time`, follows the window, limit and punishment; a pass sets the name, a fail
mails the item back keyed by the audit, a fail whose mail id is gone grants the item back, and a
mismatch changes nothing; the login fails an expired audit with the switch off too, and at once
without the const; a quest rename keeps a pending audit; the login resets an inappropriate name
and keeps it while the IP reset mail is 0; each reset reason mails as official and reports its
outcome; the audit and the cooldown round-trip in the save. Game: the callout body and its
`auto_fail_time` without the const; the handlers reject what did not apply and accept what did
(a pure `verdict_applied` and `reset_applied` mapping plus a world-level handler test); a keyed
mail is appended under its key. CLI: the reset reason maps to the v1 enum. In-game only: the
client's view of a pending rename and of each mail.

### Info and notifies (`info.rs`)

```rust
/// Inserted by the game (032); without it `avatar_info` fills the player fields only.
#[derive(Resource, Clone, Copy)]
pub struct WorldAvatarView {
    pub fill_info: fn(&World, Entity, &mut AvatarInfo),   // built
    // entity_id: fn(&World, Entity) -> Option<EntityId>, added with its first caller below
}
pub fn avatar_info(world: &World, avatar: Entity) -> Option<AvatarInfo>;   // None: not an avatar
pub fn avatar_data_notify(world: &World, player: Entity) -> AvatarDataNotify;
pub fn notify_all(world: &mut World, player: Entity);
```

Player-owned `AvatarInfo` fields: `avatar_id`, `guid`, `prop_map`, `equip_guid_list`,
`talent_id_list`, `skill_depot_id`, `skill_level_map`, `core_proud_skill_level`,
`inherent_proud_skill_list`, `proud_skill_extra_level_map`, `fetter_info`, `expedition_state`,
`avatar_type` (1 formal, 2 trial, 3 mirror), `wearing_flycloak_id`, `born_time`,
`pending_promote_reward_list`, `costume_id`, `trial_avatar_info`, `unlocked_skill_depot_id_list`,
`team_resonance_list` (057), `is_focus`, `anim_hash`, and the 7.2 fields for the trace effect, the weapon skin, the extra
level tier and the effective max level. World-owned and filled through `WorldAvatarView`:
`life_state`, `fight_prop_map`, `equip_affix_list`. `equip_affix_list` is world-ability's
`equip_affix_list(world, avatar)`: each affix of the seam's `AffixCooldowns` (045 starts them,
`AvatarBin.equip_affix_cds` saves them) still cooling at the
owner's player clock, by affix id, `left_cd_time` its end minus now (official
`EquipComp::toClient`'s `cd - pass`, after `notifyAllData`'s `updateAffixCdTime` drops the ended
ones; official's other callers skip that update and list stale values). The `skill_map` cooldowns come from 045's
`SkillCooldowns` seam component, read directly (045 "Skill cooldowns"). A function table set by
the game is used instead of a trait, so player-core builds `AvatarDataNotify` without naming
world-combat.

Player-side rules in `avatar_info` (Starlight (kitkat-multiverse) `Avatar.cs`): a proud skill id
is its group's level 1 `ProudSkillRow` (official `findProudSkillId`); `core_proud_skill_level`
is the smallest `talent id % 10` among the depot's locked talents minus one, or 6 when every
talent is unlocked; `skill_map`'s `max_charge_count` is the skill row's `maxChargeNum` plus every
`ModifySkillPoint` delta for that skill (the world fills only the cooldowns). Official
`SkillComp::toClient` lists a skill in `skill_map` only while it has a cooldown left or a charge
delta, so a born avatar's map is empty.

`notify_all` (031, after 055) sends `AvatarDataNotify { avatar_list, owned_costume_list,
owned_flycloak_list, temp_avatar_guid_list, avatar_team_map, cur_avatar_team_id,
backup_avatar_team_order_list, choose_avatar_guid }` (the team fields from
`team::fill_avatar_data`, plus `owned_trails_list`), then `AvatarWeaponSkinDataNotify`,
then `AvatarExpeditionDataNotify` (the skin notify's place is AstaPS's, to verify), then
`AvatarSatiationDataNotify` with an entry for every avatar `AvatarDataNotify` lists, as official
`notifyAllData`. world-combat fills each entry through the seam's
`WorldAvatarView::satiation_data` and sends the notify itself after a meal or a death.

### Focus and anim hash (`focus.rs`, `anim.rs`)

`FocusAvatarReq` (official `onFocusAvatarReq`): the formal avatar of the guid (a trial or mirror
one is not found, `CAN_NOT_FIND_AVATAR` with nothing echoed) takes `AvatarFocus(is_focus)`, saved
as `AvatarBin.is_focus` (official `FormalAvatarBin.is_focus`) and sent in `AvatarInfo.is_focus`
(official `FormalAvatar::toClient`); the answer echoes the guid and the flag. No notify follows.

`AvatarChangeAnimHashReq` (official `onAvatarChangeAnimHashReq`): any avatar of the player,
trial and mirror ones too (official `findAvatar`), takes `AnimHash`, sent in `AvatarInfo` and
`SceneAvatarInfo` (official `Avatar::toClient` and the scene info); the answer echoes the guid
either way and the hash on success. Runtime only: official `AvatarBin` has no anim hash and the
avatar constructor zeroes it, so it is not saved (the triage note asked for a save; official
wins). No notify follows; the next appear carries it.

## Persistence

Tag `player-core/avatars`, scope `Player`, schema 1. `changed`:
`changed_on_objects` for `AvatarCore`, `RosterKind`, `AvatarDepots`, `AvatarEquip`,
`AvatarFashion`, `AvatarFocus`, `AvatarFetter`, `AvatarExpedition`, `AvatarExtraProps`, plus
`changed_on_root::<Wardrobe>`, `ChooseAvatar` and `AvatarRenames`. It claims every avatar entity (formal, trial and
mirror) and every `TrialEquip` entity;
equipment guids in `AvatarEquip` are resolved with `LoadCx::link`, whichever of this tag and
`player-core/items` loads first (021's fix-up).

```proto
message AvatarCompBin {
  repeated AvatarBin avatars = 1;
  repeated uint32 costumes = 2;
  repeated uint32 flycloaks = 3;                // gained; the default one is not listed
  repeated TrialAvatarBin trials = 4;
  repeated uint32 trace_effects = 5;
  repeated uint32 weapon_skins = 6;             // owned; the wearer keeps weapon_skin_id
  fixed64 choose_avatar_guid = 7;               // ChooseAvatar, 0 before born
  repeated AvatarRenameBin renames = 8;         // AvatarRenames, ascending avatar id
  RenameCooldownBin rename_cooldown = 9;        // RenameCooldown
}
message AvatarRenameBin { uint32 avatar_id = 1; string name = 2; bool by_quest = 3;
  AvatarRenameAuditBin audit = 4; }             // set while an item rename waits for its verdict
message AvatarRenameAuditBin { string name = 1; fixed64 submit_time_ms = 2; }
message RenameCooldownBin { uint32 count = 1; fixed64 window_end_ms = 2; fixed64 next_rename_ms = 3; }
message MirrorBin { uint32 kind = 1; fixed64 source_guid = 2;
  WeaponBin weapon = 3; repeated ReliquaryBin relics = 4; }    // gear by value, fresh guids on load
message AvatarBin {
  fixed64 guid = 1;  uint32 avatar_id = 2;  uint32 level = 3;  uint32 exp = 4;
  uint32 promote_level = 5;  fixed64 born_ms = 6;  uint32 depot_id = 7;
  repeated DepotBin depots = 8;
  fixed64 weapon_guid = 9;  repeated fixed64 relic_guids = 10;   // five slots, 0 empty
  uint32 costume_id = 11;  uint32 flycloak_id = 12;
  FetterBin fetter = 13;  ExpeditionBin expedition = 14;
  map<uint32, uint32> extra_props = 15;
  repeated uint32 taken_promote_rewards = 16;  uint32 repeat_count = 17;
  uint32 trace_effect_id = 19;  uint32 weapon_skin_id = 20;
  MirrorBin mirror = 21;                                         // set only for mirror avatars
  map<uint32, SkillCdBin> skill_cds = 22;
  repeated EquipAffixCdBin equip_affix_cds = 23;                 // still cooling, ascending id
  bool is_focus = 24;                                            // AvatarFocus
}
// Official `AvatarEquipAffixBin` keeps the passed time; the player clock stops offline, so a start holds.
message EquipAffixCdBin { uint32 id = 1; uint32 cd_ms = 2; fixed64 cd_start_ms = 3; }
message DepotBin { uint32 depot_id = 1; map<uint32, uint32> skill_levels = 2;
  repeated uint32 talents = 3; repeated uint32 inherent_proud = 4; }
message FetterBin { uint32 level = 1; uint32 exp = 2; repeated uint32 rewarded_levels = 3; }
message ExpeditionBin { uint32 state = 1; uint32 exp_id = 2; uint32 hour_time = 3;
  fixed64 start_ms = 4; float shorten_ratio = 5; }
message TrialAvatarBin { fixed64 guid = 1; uint32 trial_id = 2; uint32 grant_reason = 3;
  uint32 grant_id = 4; uint32 grant_quest = 5; }      // the rest, gear included, rebuilt on load
```

`extra_props` (15) and `repeat_count` (17) wait on their features and are not in the lock file
yet; `flycloak_id` (12, 0 for the default glider) and `flycloaks` (3) are.

`skill_cds` (22) all come back at a login (human, 11-24-2026, CMB-154). Official
`SkillComp::init` gives a saved cooldown back only to a skill whose row sets `needStore` (the
revives and the 60 s constellation and passive triggers), so a relog readies every other skill;
`[game.player] official_cooldown_restore` (player-core `CooldownRestore`, off by default) does that.

The official `AvatarBin` holds both halves; here world-combat saves HP, energy, life state,
satiation and buffs under its own tag keyed by the same guid (032 crossing 2). `Spawned` rebuilds
`Roster`, `Avatar`, `Equipment`, `EquippedBy`, `AvatarSceneInfo`, `PropSources`,
`GrantedAbilities`, `GrantedTalents`, and expedition timers. A save naming an avatar id the pack no
longer has keeps the avatar unchanged and hides it from everything the client sees: it is not in
`Roster`, so `by_id`, `by_guid`, `count`, the notifies, the head image check and 057's active team
all skip it (agent, as 055 does for items). Two avatars with the same id keep the lower guid in
`Roster` and the other hidden, with a `warn!`. An avatar or depot id of 0 refuses the load
(`PartError::Invalid`), as official `PlayerAvatarComp::init` fails the login on an avatar that
does not init. `Spawned` also raises 054's `GuidSeq` past the highest loaded object seq, so a
stale seq never hands out a guid in use.
New fields get their lines in the crate's lock file (007, 010).

## Events and intents

Publishes `PlayerEvent` variants `AvatarObtained`, `AvatarRemoved`, `AvatarLevelUp`,
`AvatarPromoted`, `SkillUpgraded`, `TalentUnlocked`, `SkillDepotChanged`, `CostumeObtained`,
`FlycloakObtained`, `CostumeChanged`, `FetterLevelUp`, `ExpeditionStarted`, `ExpeditionFinished`,
`EquipChanged` (mechanism 1). `event.rs` has none of `AvatarRemoved`, `SkillDepotChanged`,
`CostumeObtained`, `FlycloakObtained`, `CostumeChanged`, `FetterLevelUp`, `ExpeditionStarted` or
`ExpeditionFinished` yet, so nothing emits them. Writes shared `Avatar`, `AvatarSceneInfo`, `Equipment`,
`EquippedBy`, `PropSources`, `GrantedAbilities`, `GrantedTalents` (mechanism 3). `check_wear`,
`wear`, `check_upgrade`, `upgrade`, `upgrade_in_order` are steps of 032 transactions (mechanism 5). Reads 057's
`WorldFacts` (mechanism 6) and world fields only through `WorldAvatarView`. Pushes no intents.

## Packets

Handled here: `AvatarPromoteReq`, `AvatarPromoteGetRewardReq`, `AvatarSkillUpgradeReq`,
`UnlockAvatarTalentReq`, `AvatarChangeElementTypeReq`, `AvatarChangeCostumeReq`,
`AvatarWearFlycloakReq`, `AvatarFetterLevelRewardReq`, `AvatarExpeditionAllDataReq`,
`AvatarExpeditionStartReq`, `AvatarExpeditionCallBackReq`, `AvatarExpeditionGetRewardReq`,
`AvatarChangeWeaponSkinReq`, `AvatarChangeTraceEffectReq`, `AvatarExtraLevelUpgradeReq`,
`ItemRenameAvatarReq`, `FocusAvatarReq` and `AvatarChangeAnimHashReq` (below), and the 7.2 character screen's `GetAvatarRecommendationReq` (answered
empty) and `GetReliquaryRecommendationReq` (each slot's recommended main stats, below), and the handbook Training Guide's `BatchGetGameplayRecommendationReq` (each
entry refused, below).
Handled by 032 with functions here: `WearEquipReq`, `TakeoffEquipReq`, `AvatarUpgradeReq`.

Sent: `AvatarDataNotify`, `AvatarAddNotify`, `AvatarDelNotify`, `AddNoGachaAvatarCardNotify`,
`AvatarPropNotify`, `AvatarSkillChangeNotify`, `AvatarUnlockTalentNotify`,
`ProudSkillChangeNotify`, `ProudSkillExtraLevelNotify`, `AvatarSkillDepotChangeNotify`,
`AvatarFlycloakChangeNotify`, `AvatarGainCostumeNotify`, `AvatarGainFlycloakNotify`,
`AvatarFetterDataNotify`, `AvatarExpeditionDataNotify`, `AvatarWeaponSkinDataNotify`,
`AvatarGainTraceEffectNotify`, `AvatarRenameInfoNotify`, and the responses. world-scene sends
`AvatarChangeCostumeNotify` and `AvatarChangeTraceEffectNotify` to `Recipient::World`.

Orderings (agent, to verify): promote sends `AvatarPropNotify`, then (from world-combat)
`AvatarFightPropNotify`, then the response. Talent unlock: `AvatarUnlockTalentNotify`,
`ProudSkillExtraLevelNotify`, ability change, fight props, response, matching Grasscutter's
`unlockConstellation`. A new avatar: `AvatarAddNotify` precedes the store notifies of the grant
that created it.

The 7.2-only messages `AvatarChangeWeaponSkinReq` and `Rsp`, `AvatarWeaponSkinDataNotify`,
`AvatarChangeTraceEffectReq` and `Rsp`, `AvatarChangeTraceEffectNotify`,
`AvatarGainTraceEffectNotify`, `AvatarExtraLevelUpgradeReq` and `Rsp`, the new `AvatarInfo`
and `AvatarDataNotify` fields, and the two new fields of the existing base `SceneAvatarInfo`
(the trace effect id and the weapon skin id, which `skin.rs` writes into 020's
`AvatarSceneInfo`) enter the base schema with M4, each message with a stable command id
(008), names and fields from the maintainer-supplied 7.2 version dump. Custom teams are 057's.

## Data

Rows for 017 (`excel/avatar.rs`), named in the 7.2 dump unless marked:

- `AvatarExcelConfigData`: `id`, `qualityType`, `skillDepotId`, `candSkillDepotIds`,
  `initialWeapon`, `weaponType`, `avatarPromoteId`, `avatarPromoteRewardLevelList`,
  `avatarPromoteRewardIdList`, `critical`, `criticalHurt`, `chargeEfficiency`, base and curve
  fields (017).
- `AvatarLevelExcelConfigData`, `AvatarPromoteExcelConfigData` (`costItems`, `scoinCost`,
  `unlockMaxLevel`, `requiredPlayerLevel`, `addProps`).
- `AvatarSkillDepotExcelConfigData` (`skills`, `subSkills`, `energySkill`, `talents`,
  `inherentProudSkillOpens`, `extraAbilities` and `leaderTalent` (loaded, not granted),
  `skillDepotAbilityGroup`), with `BinOutput/AbilityGroup` for its `targetAbilities`; the special
  proud skill list is obfuscated (`LHFOOPMJHBN`).
- `AvatarSkillExcelConfigData` (`proudSkillGroupId`, `abilityName`, `costElemType`,
  `costElemVal`, `maxChargeNum`),
  `ProudSkillExcelConfigData` (`proudSkillGroupId`, `level`, `breakLevel`, `costItems`,
  `coinCost`, `openConfig`, `addProps`, `paramList`), `AvatarTalentExcelConfigData`
  (`talentId`, `mainCostItemId`, `mainCostItemCount`, `prevTalent`, `openConfig`, `paramList`).
- `AvatarCostumeExcelConfigData` (`skinId`, `characterId`, `itemId`, `isDefault`,
  `isDefaultUnlock`);
  `AvatarFlycloakExcelConfigData` has its id under two obfuscated keys equal on every row; 017
  reads `FLEHHGDBLBH` as 3.4's `flycloakId` (`AvatarFlycloakRow`, 017's 11-28-2026 entry).
- `AvatarFettersLevelExcelConfigData`, `FetterCharacterCardExcelConfigData`, and the five entry
  files `FettersExcelConfigData`, `FetterStoryExcelConfigData`, `FetterInfoExcelConfigData`,
  `PhotographExpressionExcelConfigData`, `PhotographPosenameExcelConfigData`.
- `ExpeditionDataExcelConfigData` (`openConditionVec`, `timeRewardVec { htime, rewardDropId }`);
  the expedition reward drops are overlay drop tables (017). `PlayerLevelExcelConfigData
  .expeditionLimitAdd` (054's rows) for the slot limit.
- `AvatarExtraLevelExcelConfigData` (2 rows: `costItems`, from and to level under obfuscated keys,
  018 name map entries `fromLevel` and `toLevel`).
- `AvatarWeaponSkinExcelConfigData` (26 rows: `itemId`, `weaponType`, group id),
  `AvatarWeaponSkinGroupExcelConfigData` (`groupId`, the skin list), and
  `AvatarTraceEffectExcelConfigData` (25 rows: `avatarId`, `itemId`).
- `MaterialExcelConfigData` row 104300 (Masterless Stella Fortuna, `MATERIAL_RARE_GROWTH_MATERIAL`).
- `TrialAvatarExcelConfigData`, `TrialAvatarTemplateExcelConfigData`.
- `AvatarExtraPropExcelConfigData`: its prop list and cap under the scrambled `ELFNAOBKMPA` and
  `OJLPEBLFIHA`, read by alias (`extraProps`, `maxCount`); rows 1002 to 1004 are missing
  (`079#avatar-extra-props`).
- `WorldAreaConfigData.elementType`, `ReliquarySetExcelConfigData` (`setNeedNum`,
  `equipAffixId`), `EquipAffixExcelConfigData` (`affixId`, `addProps`, `openConfig`,
  `paramList`), `ConstValueExcelConfigData` (`CONST_VALUE_AVATAR_UPGRADE_COST_RATIO`,
  `CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL`, `CONST_VALUE_AVATAR_MAX_PROMOTE_LEVEL`,
  `CONST_VALUE_EXPEDITION_INIT_LIMIT`, `CONST_VALUE_RARE_GROWTH_PARAM`).
- `BinOutput/Talent` open configs (017 `OpenConfigTable`): subfolders named, top level hashed.
- `AvatarRenameExcelConfigData` (3 rows: `relatedAvatarID`, `renameQuestID`, `renameItemID`,
  `renamePreQuestID`, the id under `JLOMDPAMHIB`) and `AvatarInappropriateNameExcelConfigData` (384 rows: the rename ids under
  `KELOEBMDMIL`, the names under `JLDGDNFODEF`), both read optionally. Client recovery: the three
  keys are agent readings of the 7.2 values (ids 1, 3, 4, the rename id 1 that 303202's content
  names, `MiscRenameExcelConfigData`'s id 2 under the same key; the 3.4 invalid name list is
  keyed by avatar, the 7.2 lists hold the rename ids 1, 3, 4) until 018's name map names them.

## Tests

Unit tests, in the file they cover:

- `mod.rs`: `a_repeated_avatar_id_keeps_the_lower_guid`,
  `by_guid_finds_only_this_player_s_shown_avatars`,
  `the_burst_rank_matches_the_game_s_avatar_rank`.
- `obtain.rs`: `a_new_avatar_has_level_one_its_depot_and_its_initial_weapon_worn` (written without
  the weapon as `a_new_avatar_has_level_one_and_its_depot`), `a_skipped_add_notify_sends_nothing`,
  `a_duplicate_leaves_the_roster_as_it_was` (until duplicates convert),
  `an_exhausted_guid_sequence_fails_without_an_avatar`,
  `a_save_with_a_stale_guid_seq_still_obtains_a_fresh_guid`, `rosters_of_two_players_do_not_mix`,
  `a_duplicate_card_becomes_the_constellation_material`,
  `a_five_star_duplicate_at_six_constellations_gives_one_masterless_stella_fortuna`,
  `a_four_star_duplicate_at_six_constellations_gives_no_transfer_item`,
  `the_initial_weapon_is_granted_even_with_a_full_bag`, `an_unknown_avatar_id_creates_nothing`,
  `constellation_item_is_the_first_talent_cost_item`,
  `talent_count_counts_only_the_current_depot`, `by_guid_finds_formal_and_trial_avatars`.
- `level.rs`: `six_heros_wits_take_an_avatar_from_1_to_19_with_13600_exp` (7.2 golden),
  `exp_stops_at_the_promote_cap_and_is_zeroed_there`,
  `a_missing_next_level_row_stops_the_walk_with_the_exp_capped_at_the_row`,
  `total_exp_to_a_level_sums_the_levels_below_it`, `the_cost_ratio_slot_follows_the_quality`,
  `upgrade_mora_is_one_fifth_of_the_exp_and_the_books_are_paid`,
  `an_upgrade_short_of_mora_or_books_is_refused_and_pays_nothing`,
  `a_count_of_zero_a_non_book_and_a_stranger_s_avatar_are_refused`,
  `an_upgrade_that_still_reaches_the_cap_without_one_book_is_refused`,
  `an_avatar_at_its_cap_cannot_be_upgraded`,
  `a_level_up_sends_the_changed_props_rebuilds_the_base_and_emits_the_event`,
  `exp_within_a_level_sends_only_the_exp_and_no_event`,
  `promotion_needs_the_cap_level_and_the_player_level`,
  `a_promotion_short_of_any_cost_is_item_count_not_enough`,
  `the_top_promote_row_is_the_max_break_level`,
  `promotion_pays_raises_the_cap_and_unlocks_the_inherent_proud_skill_of_that_level`,
  `the_proud_skill_change_carries_the_entity_id_the_world_view_reads`,
  `the_promote_handler_answers_the_check_retcode`,
  `a_refused_item_stops_the_rest_and_keeps_what_was_applied`,
  `a_refused_first_item_applies_nothing_and_reports_no_level`,
  `every_item_applied_answers_succ_with_the_last_level`,
  `a_promote_reward_is_listed_until_taken_and_granted_once`,
  `an_extra_level_pays_the_row_and_raises_the_level_with_the_props_and_the_event`,
  `an_extra_level_needs_the_top_promote_row_its_cap_and_a_row_for_the_level`,
  `an_extra_level_short_of_the_cost_answers_the_cost_retcode`,
  `the_extra_level_handler_answers_both_levels_on_success_and_none_on_a_refusal`,
  `the_gm_level_raises_the_promote_level_to_the_lowest_row_that_allows_it`,
  `the_gm_level_emits_one_promoted_event_for_each_promote_step`,
  `the_gm_level_keeps_a_promote_level_that_already_allows_it`,
  `the_gm_level_refuses_zero_and_a_level_past_the_top_cap`.
- `seam/equip.rs` (032's seam): `the_single_pair_goes_first_then_every_list_entry_in_order`,
  `a_7_2_request_feeds_only_its_list`,
  `an_empty_request_keeps_the_zero_count_pair_for_its_retcode`,
  `a_zero_count_list_entry_is_kept_so_it_refuses_the_rest`.
- Protocol `v72/tests/golden.rs` (009): `v72_avatar_upgrade_req_reads_the_books_as_a_list_at_8`,
  `v72_avatar_promote_req_reads_the_guid_at_3`,
  `v72_avatar_skill_upgrade_req_takes_the_client_numbering`.
- `skin.rs`: `a_weapon_skin_goes_only_on_its_weapon_type`,
  `one_skin_is_worn_by_several_avatars`, `skin_id_zero_takes_the_skin_off`,
  `a_skin_the_player_lacks_is_fail`, `an_unknown_avatar_is_can_not_find_avatar`,
  `unlocking_weapon_skins_keeps_known_ones_and_notifies_once`,
  `the_skin_handler_sends_the_skin_data_before_the_response`,
  `the_weapon_skin_data_lists_each_skin_with_its_wearers_and_no_expiry`,
  `a_trace_effect_goes_only_on_its_avatar`, `unlocking_a_trace_effect_adds_it_to_the_wardrobe`;
  055's `grant.rs`: `a_weapon_skin_item_unlocks_its_known_skins_on_gain_and_is_not_stored`;
  `tests/pack.rs` with `OPEN_SHEN_TEST_PACK`:
  `every_7_2_weapon_skin_item_classifies_and_names_known_skins`.
- `mirror.rs`: `a_snapshot_keeps_the_source_stats_after_the_source_levels`,
  `a_snapshot_keeps_only_the_current_depot`, `snapshot_gear_is_outside_the_bag`,
  `a_mirror_refuses_upgrades`, `remove_kind_despawns_mirrors_and_their_gear`,
  `a_snapshot_that_fails_keeps_the_earlier_mirror`.
- `skill.rs`: `a_skill_upgrade_charges_the_next_proud_skill_row`,
  `a_skill_needs_the_break_level_of_its_row`, `talents_unlock_only_after_their_previous_one`,
  `the_second_constellation_adds_three_levels_to_its_skill_group`,
  `extra_level_index_9_targets_the_energy_skill`,
  `extra_level_index_0_or_past_the_skills_targets_the_energy_skill`,
  `a_constellation_s_skill_point_sends_the_new_max_charge_count`,
  `the_skill_handler_echoes_the_request_and_reports_the_new_level` (an unknown guid answers 0).
- `props.rs`: `talent_sources_keep_talent_then_proud_skill_order`,
  `talent_sources_follow_the_walk_order_with_each_skill_s_level_proud_skill_last`,
  `a_skill_upgrade_swaps_its_proud_skill_in_the_talent_source`,
  `a_talent_s_extra_levels_pick_the_raised_level_proud_skill`,
  `unlocking_a_talent_rebuilds_the_talent_source` (through `check_unlock_talent`),
  `a_promotion_grants_the_ability_of_the_passive_it_opens`,
  `a_restored_avatar_s_unlocked_talent_is_in_the_talent_source`,
  `depot_abilities_are_the_depot_group_s_targets_in_order`,
  `an_obtained_avatar_s_depot_group_is_in_the_skill_depot_source`,
  `a_depot_change_swaps_the_skill_depot_source`,
  `a_restored_avatar_s_depot_group_is_in_the_skill_depot_source`; `tests/pack.rs` with
  `OPEN_SHEN_TEST_PACK`: `the_elementless_travelers_get_their_normal_attack_ability`.
- `info.rs`: `avatar_info_carries_the_level_props_and_the_starting_glider`,
  `the_burst_sends_one_avatar_data_notify_with_the_roster_then_the_weapon_skins`,
  `an_avatar_missing_from_the_pack_is_kept_and_hidden`,
  `modify_skill_point_raises_max_charge_count`,
  `core_proud_level_counts_the_unlocked_constellations` (the fixture avatar has three).
- `depot.rs`: `an_area_element_picks_the_matching_traveler_depot`,
  `each_traveler_depot_keeps_its_own_skill_levels`, `switching_to_the_same_depot_is_refused`.
- `fetter.rs`: `fetter_exp_crosses_each_level_of_the_7_2_table`,
  `the_level_ten_reward_is_granted_once`, `trial_avatars_gain_no_fetter_exp`,
  `a_mirror_in_the_active_team_gains_no_fetter_exp`.
- `expedition.rs`: `the_shorten_ratio_is_the_best_one_for_the_expedition_s_city`,
  `the_duration_takes_the_ratio_off_and_lasts_at_least_a_second`,
  `a_city_shorten_proud_skill_brings_the_avatar_back_early`,
  `an_expedition_finishes_after_its_hours_even_across_a_relog`,
  `an_expedition_started_before_the_clock_went_back_restarts_on_load`,
  `calling_back_gives_no_reward`, `the_traveler_cannot_go_on_an_expedition`,
  `starting_past_the_slot_limit_is_refused`, `expedition_slots_are_five_from_rank_thirty_six`,
  `the_reward_answer_lists_the_items_in_both_the_3_4_and_the_7_2_list`,
  `claim_all_picks_every_waiting_avatar_in_guid_order`,
  `claim_all_takes_every_finished_expedition_in_one_answer`,
  `claim_all_takes_the_rest_past_a_refused_expedition`,
  `a_start_request_reads_the_7_2_list_before_the_single_fields`,
  `one_request_sends_two_avatars_and_answers_with_both`,
  `a_refused_entry_is_skipped_and_an_all_refused_request_answers_its_retcode`.
- `fashion.rs`: `the_default_unlock_costumes_are_owned_from_login_and_notified_once`,
  `a_login_with_every_default_costume_owned_leaves_the_wardrobe_unchanged`.
- `equip/mod.rs`: `slots_carry_the_client_equip_type_numbers`,
  `wear_updates_equipment_equipped_by_and_the_equip_prop_source`,
  `wearing_a_weapon_worn_by_another_avatar_swaps_both`,
  `wearing_an_artifact_from_another_avatar_leaves_its_slot_empty_when_ours_was_empty`,
  `a_bow_cannot_go_on_a_sword_user`, `wearing_what_the_avatar_already_wears_fails`,
  `an_unknown_avatar_or_item_is_refused`, `a_weapon_cannot_be_taken_off_and_an_empty_slot_fails`,
  `taking_off_an_artifact_empties_its_slot_and_its_props`,
  `the_equip_change_notify_carries_the_worn_weapon_or_artifact`.
- `props.rs`: `ayaka_level_90_promote_6_base_hp_is_12858` (017's golden, through `base_props`),
  `totals_apply_the_percent_and_flat_props_with_hp_full`,
  `a_four_piece_set_activates_both_set_affixes`, `a_two_piece_set_activates_only_the_first`,
  `main_stat_value_is_the_level_row_entry_of_its_prop_type`,
  `weapon_affix_id_is_skill_affix_times_ten_plus_refinement`,
  `an_unchanged_rebuild_does_not_mark_prop_sources_changed`,
  `max_energy_is_the_energy_skill_cost_under_its_element`,
  `a_special_energy_burst_gives_the_gauge_size_and_the_burst_cost`.
- `trial.rs`: `a_trial_avatar_does_not_replace_the_formal_one_of_the_same_id`,
  `removing_a_trial_avatar_despawns_its_trial_gear`, `trial_gear_cannot_be_worn_by_others`.
- `persist.rs`: `avatar_comp_bin_encodes_to_the_golden_bytes`,
  `the_roster_round_trips_and_is_rebuilt_on_spawn`,
  `worn_artifacts_round_trip_in_their_slots_with_their_props`,
  `owned_and_worn_weapon_skins_and_owned_poses_round_trip`,
  `an_avatar_or_depot_id_of_zero_refuses_the_load`,
  `equipment_links_survive_a_load_in_either_tag_order`,
  `a_round_trip_keeps_every_depot_of_a_traveler`, `a_mirror_round_trips_with_its_kind_and_gear`.

In-game checks live in `docs/CATALOGUE.md` (1, Account, login and the player) under the
feature each proves:

- `obtain.rs`: ACC-126, ACC-127.
- `props.rs`: ACC-142.
- `level.rs`: ACC-131, ACC-133, ACC-135.
- `skill.rs`: ACC-137, ACC-138.
- `depot.rs`: ACC-149.
- `equip/mod.rs`: ACC-139.
- `skin.rs`: ACC-155, ACC-157, ACC-266.
- `fashion.rs`: ACC-154, ACC-265.
- `fetter.rs`: ACC-160.
- `expedition.rs`: ACC-162, ACC-163, ACC-165.
- `trial.rs`: ACC-169.

## References

- hk4e-sources: `gameserver/src/player/avatar/player_avatar_comp.cpp` (`addFormalAvatar`,
  `avatarUpgrade`, `avatarPromote`, `takeAvatarPromoteReward`, `avatarChangeElementType`,
  `avatarChangeCostume`, `addCostume`, `addFlycloak`, `notifyAllData`, `addTrialAvatar`,
  `getAvatarExpeditionCountLimit`, `addMirrorAvatars`, `findMirrorAvatarOrCreateFromSnapshot`,
  `isMirrorAvatarOrSnapshotNeedToKeep`), `gameserver/src/player/avatar/mirror_avatar.cpp`
  (`initByAvatar`, `toClient`), `hk4e_data/src/txt_data_manual/PlayerExcelConfig.cpp`
  (`getExpeditionLimitAddByPlayerLevel`, the prefix sum of `expedition_limit_add`),
  `hk4e_proto/src/server_only/enum.server.pb.h` (`AvatarSnapshotType`),
  `gameserver/src/player/avatar/avatar.cpp` (`assignProp`, `changeSkillDepotId`,
  `wearCostume`), `gameserver/src/player/avatar/formal_avatar.cpp` (`addExp`,
  `upgradePromoteLevel`), `gameserver/src/player/avatar/trial_avatar.cpp`,
  `gameserver/src/player/avatar/player_trial_avatar_comp.cpp`,
  `gameserver/src/player/avatar/fetter/fetter_comp.cpp`,
  `gameserver/src/player/avatar/expedition/expedition_comp.cpp`,
  `gameserver/src/player/avatar/fashion/fashion_comp.cpp`, `gameserver/src/item/equip_comp.cpp`
  (`wearEquip`, `internalWearEquip`, `refreshAffix`), `gameserver/src/skill/skill_comp.cpp`,
  `gameserver/src/talent/talent_comp.cpp`, `gameserver/src/talent/talent_mixin.cpp`,
  `gameserver/src/extra_prop/extra_prop_comp.cpp`, `hk4e_proto/src/server_only/bin.server.pb.cc`
  (`AvatarBin`, `FormalAvatarBin`, `TrialAvatarBin`, `AvatarSkillDepotBin`),
  `gameserver/src/player/item/player_item_comp.cpp` (`internalUseItem`, `ITEM_USE_GAIN_AVATAR`),
  `hk4e_data/src/txt_data_manual/MaterialExcelConfig.cpp` (`findAvatarRepeatAward`).
- Grasscutter: `src/main/java/emu/grasscutter/game/avatar/Avatar.java` (`recalcStats`,
  `equipItem`, `upgradeSkill`, `unlockConstellation`, `calcConstellationExtraLevels`,
  `changeElement`), `src/main/java/emu/grasscutter/game/systems/InventorySystem.java`
  (`upgradeAvatar`, `promoteAvatar`, `upgradeAvatarFetterLevel`),
  `src/main/java/emu/grasscutter/game/gacha/GachaSystem.java` (no transfer item at six),
  `src/main/java/emu/grasscutter/game/props/ItemUseAction/ItemUseGainAvatar.java`,
  `src/main/java/emu/grasscutter/game/expedition/ExpeditionSystem.java`.
- AstaPS: `src/main/java/emu/grasscutter/server/packet/recv/HandlerAvatarChangeElementTypeReq.java`,
  `src/main/java/emu/grasscutter/game/player/TeamManager.java` (trial avatar grants),
  `src/main/java/emu/grasscutter/game/avatar/AvatarExtraLevelHelper.java` (levels 95 to 100),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerAvatarChangeWeaponSkinReq.java`,
  `HandlerAvatarChangeTraceEffectReq.java`.
- Starlight (kitkat-multiverse): `Protocol/Starlight.Protocol.V70/autogenerated/all.proto`
  (`AvatarChangeWeaponSkinReq`, `WeaponSkinInfo`, `AvatarChangeTraceEffectReq`,
  `AvatarExtraLevelUpgradeRsp`).
- animegamedata2: `ExcelBinOutput/TutorialDetailExcelConfigData.json` (detail 71601, the
  Masterless Stella Fortuna rule), `ExcelBinOutput/AvatarExtraLevelExcelConfigData.json`.
- Starlight: `Libraries/Starlight.Game.Resources/Excel/Avatars.cs` (`AvatarTalentData`).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_avatar.proto`, `cmd_skill.proto`,
  `cmd_item.proto` (`AvatarEquipChangeNotify`), `cmd_property.proto` (`AvatarPropNotify`).
- animegamedata2: `ExcelBinOutput/AvatarSkillDepotExcelConfigData.json`,
  `ExcelBinOutput/EquipAffixExcelConfigData.json`, `BinOutput/Talent/EquipTalents/`.

## Tasks

- [x] 017 rows for avatar, depot, skill, proud skill, talent, costume, fetter, expedition, trial,
  set and affix tables; the `OpenConfigTable` loader over `BinOutput/Talent`. Built:
  `crates/open-shen-resources/src/excel/{avatar,item}.rs` and `binout/talent.rs`.
  - [x] M4: avatar level, promote cost and caps, material use, weapon type, artifact equip type,
    rank and set, artifact level, set and equip affix rows.
  - [x] Fetter level, card and entry rows (five files), expedition rows, the costume
    `isDefaultUnlock` column, the avatar identity type, the costume and talent material item ops.
- [x] `mod.rs`, `equip/mod.rs` types; `props.rs` pure functions with golden tests first. Built:
  `crates/open-shen-player-core/src/avatar/{mod,props}.rs`,
  `crates/open-shen-player-core/src/equip/mod.rs`.
  - [x] M4: `EquipSlot`, `WearPlan`, `TakeoffPlan`; `equip_props` (weapon refinement affix,
    artifact main and sub stats, set bonuses), `active_set_affixes`, `rebuild_equip`.
  - [x] The `SkillDepot` source: `depot_abilities`, `rebuild_depot` on obtain and `Spawned`.
  - [x] The `EquipAffix` source: `equip_affix_grants` in `rebuild_equip` (CMB-153).
  - [x] The platform-exclusive weapon affix rules (079#platform-exclusive-weapon-affixes).
  - [x] `AvatarInfo.equip_affix_list` from 045's `AffixCooldowns`.
- [x] `obtain.rs`: tests, then `obtain`, `add_talent_material`; unstub 055's use-on-gain call.
- [x] `level.rs`: golden tests, then upgrade, promote, rewards and handlers.
  - [x] M4: exp walk, `check_upgrade` and `upgrade`, `check_promote` and `promote`, the
    `AvatarPromoteReq` handler, `ProudSkillChangeNotify` through `WorldAvatarView`.
- [x] `skill.rs`: tests, then skill upgrade, talent unlock, extra levels. Built:
  `crates/open-shen-player-core/src/avatar/skill.rs`.
  - [x] M4: skill upgrade, talent unlock and extra levels in `skill.rs`; the open configs are
    017's `OpenConfigTable`, resolved into the `Talent` source by `props.rs`.
- [x] `equip/mod.rs`: swap tests, then `check_wear`, `wear`, `check_takeoff`, `takeoff`.
  - [x] M4: all four and `equip_change_notify`.
  - [x] Trial equipment (`trial.rs`), and 055's weapon and artifact upgrades re-running
    `rebuild_equip` on the wearer directly (`item/weapon.rs` `changed`, `item/relic_upgrade.rs`)
    instead of a react system.
- [x] `depot.rs`, `fashion.rs`, `fetter.rs`, `expedition.rs`: tests, then code and handlers.
  - [x] The depot list, costumes, friendship exp, levels, entries and rewards, expeditions
    (start, timer, call back, reward).
  - [x] The 7.2 start list: `requested_starts` and `start_all`, several expeditions per request.
  - [x] The refused entries' retcodes in the start answer's `retcode_list` (ACC-168).
  - [x] The expedition shorten ratio (`shorten_ratio`, `expedition_duration`, saved) and the
    avatar guid in the 7.2 reward entries.
  - [x] The expedition extra output proud skills (`extra_ratio`, `extra_share`, `Taken`).
  - [x] The dead avatar check (152) through `WorldAvatarView.life_state`.
  - [x] Flycloaks (`AvatarWearFlycloakReq` with the 7.2 guid list, `unlock_flycloak`,
    `AvatarGainFlycloakNotify`, the owned list) and the friendship refresh on quest, point,
    level and promote changes.
  - [x] The `PlayerEventKind` variants `FetterLevelUp`, `CostumeChanged`, `ExpeditionStarted`
    and `ExpeditionFinished`. `CostumeObtained` and `FlycloakObtained` are not added: nothing
    reads them.
  - [x] The platform-exclusive glider rules (079#platform-exclusive-gliders). Built:
    `flycloak_usable` and `take_off_exclusive_flycloaks` in `avatar/fashion.rs`, over
    `AvatarTables::exclusive_object_can_use` (ACC-285).
  - [x] The platform-exclusive glider rules (079#platform-exclusive-gliders).
- [x] `trial.rs`: tests, then grants and removal. Built:
  `crates/open-shen-player-core/src/avatar/trial.rs`.
- [x] M4: the 7.2-only messages into base with stable command ids (008); 018 name map entries for
  the extra level keys; `skin.rs` and the extra level: tests, then code and handlers. Built:
  `crates/open-shen-player-core/src/avatar/skin.rs`,
  `crates/open-shen-player-core/src/avatar/level.rs` and 018's
  `AvatarExtraLevelExcelConfigData` name map row.
  - [x] the weapon skin and trace effect messages; trace effects in `skin.rs`.
  - [x] the extra level: `check_extra_level`, `extra_level` and the `AvatarExtraLevelUpgradeReq`
    handler in `crates/open-shen-player-core/src/avatar/level.rs`, the rows in 017's
    `AvatarTables.extra_levels`.
  - [x] In-game fixes (11-23-2026): `AvatarChangeCostumeNotify` for an off-field avatar too;
    `SceneWeaponInfo.weapon_skin_id` from `scene_weapon`, tests first.
- [x] `mirror.rs`: tests, then `snapshot`, `mirror_of`, `remove_kind` (M5, with the first quest
  that lends one); hand 057 and 062 the contract.
  - [x] `mirror.rs` and `MirrorBin`: `snapshot`, `mirror_of`, `remove_kind`, saved and redressed
    on load. The callers are 062's activities (feature-activity `crystal_link.rs`,
    `lifecycle.rs`, the roguelike files) under 057's team mode contract (057 Design). 059's
    `LOCK_MIRROR_AVATAR_TEAM` lends trial avatars instead (player-quest `exec/mirror.rs`).
- [x] `props.rs`: `special_energy`, the gauge size and burst cost of Mavuika's and Skirk's
  bursts in `Base` (045's special energy design), with its test.
- [x] `info.rs`: `avatar_info`, `avatar_data_notify`, `notify_all`. Built:
  `crates/open-shen-player-core/src/avatar/info.rs`.
- [x] `persist.rs`: golden and fix-up tests, then `AVATARS`. Built:
  `crates/open-shen-player-core/src/avatar/persist.rs`.
  - [x] M4: worn artifacts in `AvatarBin.relic_guids` (10), linked by `EquipType`.
  - [x] The equipment link, traveler depot and mirror round trip tests.
- [x] `rename.rs`: tests, then `AvatarRenames`, `rename_by_quest`, the save field and the
  burst list, as designed under "Renames"; 017's rename and inappropriate name rows.
  - [x] `ItemRenameAvatarReq` with the item rename audit closed: `check_item_rename`,
    `rename_with_item`, 017's `renameItemID` and `renamePreQuestID`.
  - [x] The rename audit, its cooldown and the resets with the operator channel (q131), as
    designed under "The rename audit, its cooldown and the resets": `rename_audit.rs`, the save
    fields, `SubmitRenameAudit` and the game's callout, the `AvatarRenameAuditResult` and
    `ResetAvatarRename` offline ops through 035's admin API and CLI; 017's three mail columns.
  - [ ] The pack seed of the three rename mail columns (079#avatar-rename-mails); until then no
    row parks a rename and no reset sends a mail.
  - [ ] The quest rename audit, the remote word filter and the rename GM commands (not asked).

## Open questions

- `CONST_VALUE_AVATAR_RENAME_COOL_DOWM`'s slot order: the 3.4 sources call
  `getAvatarRenameLastTime`, `getAvatarRenameLimitNum`, `getAvatarRenameCdInterval` and
  `getAvatarRenamePunishTime` but hold none of their bodies. `rename_audit.rs` reads the 7.2
  values 1, 1440, 3, 10080 as interval, window, limit and punishment (agent pick): the limit must
  be the 3 and the interval the 1, but the window and the punishment could be the other way round
  (three renames in a week locking one day, not three in a day locking a week). A rename reply's
  `cd_time` after the limit-th rename on an official account settles it.
- Should the statue let 7.2's normal avatars with candidate depots (10000117, 10000118) change
  element? Official 3.4 `avatarChangeElementType` refuses any avatar but
  `AVATAR_IDENTITY_MASTER`, and `check_change_element` does too.
- Answered (12-29-2026, from the 7.3 client): a depot's special proud skills go in
  `special_proud_skill_list` alone, see `skill/depot.rs` above.
- Answered (human, "recover now statically"): the 7.2 client sends `AvatarExpeditionAllDataReq`
  on 8434, `AvatarExpeditionCallBackReq` on 6802 and the reward request on 20594 (the dump's
  25701 label is wrong), all mapped in 009. Still open: `AvatarChangeElementTypeRsp`, since its
  sender module reads four retcode-only responses (21521, 7958, 24165, 34656) and nothing tells
  them apart.
- Answered (human, "verify via client"): `AvatarExtraLevelUpgradeReq` is 25701 (`avatar_guid`
  13), sent from the level break confirm, and its response is 5936; both are base commands 1738
  and 1739. 6735 and 28743 carry an avatar special state bitmask, which `AvatarInfo` 29 holds too;
  `AvatarInfo` 30 is a packed animator state (009 Progress 11-22-2026). No `AvatarInfo` field
  carries the extra level tier or the 95 and 100 caps: the 7.2 client checks `PROP_LEVEL` and
  `PROP_BREAK_LEVEL` alone (009 open question 3), and `check_extra_level`, `extra_level` and the
  `AvatarExtraLevelUpgradeReq` handler are built on that check in
  `crates/open-shen-player-core/src/avatar/level.rs`.
- Answered (human, "official init order; recover and build"): each active skill's proud skill at
  its current level (`skill_talent_map`) joins the `Talent` source in official `foreachMyTalent`
  order, written into the talent order under Skills and constellations.
- Weapon skins on the field: recovered (11-23-2026). The 7.2 `SceneWeaponInfo` holds the skin
  at 11 under the same obfuscated name as `SceneAvatarInfo.weapon_skin_id`; base and v72 now map
  it and `scene_weapon` fills it. Still open: what refreshes a field avatar's weapon model when
  the skin changes. No official server has skins; AstaPS replaces the entity and flashes a fake
  weapon change, which is not built here. Narrowed (11-27-2026): the 7.2 notify handler only
  replaces the skin list and the record list, and `AvatarChangeWeaponSkinRsp`'s handler only
  writes the skin into each listed avatar's data and its weapon's; neither touches the scene
  entity, so the field model refresh must come from a scene packet. Which one, or decide on a
  refresh. Narrowed (11-27-2026, 009): `AvatarEquipChangeNotify`'s handler copies
  `SceneWeaponInfo.weapon_skin_id` (7.2 11) into the client's weapon data and raises its equip
  change event, but that event's listeners are UI pages; the field model path was not reached.
  Built on a guess (11-30-2026): the weapon change AstaPS fakes, a new weapon entity id named
  by `AvatarEquipChangeNotify` after the response, which official 3.4 also sends on a weapon
  swap; still to be seen on the 7.2 client.
- `AvatarWeaponSkinDataNotify` timestamp: recovered (11-27-2026). It is 7.2 field 7, a uint64 the
  avatar module keeps and reads only to print, as a date in seconds since the epoch, in the
  message `AvatarChangeWeaponSkinRsp` shows when it refuses a `USE_TIME_TYPE_LEY_LINE` skin with
  `RET_BAN_WEAPON_SKIN`: the end of a skin ban. Nothing here bans a skin, so it stays unmapped
  and unsent (009's 11-27 14:40 entry).
- The use time type key: recovered (11-28-2026). `OHIOEHOEJMI` holds the two-value enum
  `USE_TIME_TYPE_NONE` 0 and `USE_TIME_TYPE_LEY_LINE` 1 (the 6.7 and 7.0 dumps' names; the 7.2
  change reply handler compares the row's value with 1). Its only 7.2 use is the ban message
  above: a `LEY_LINE` skin is one the server may ban until the notify's timestamp, not one that
  expires, so keeping every skin without expiry stands. The key's field name is still unrecovered
  (018).
- `WeaponSkinInfo.expire_time`: the unit is settled, the no-expiry value is not. The 7.2 notify
  handler (0x1507FE9B0, per skin 0x153996660) copies only its low 32 bits onto the skin's entry, so
  the client reads seconds, the unit of every official 3.4 expiry (`uint32`, `now + secs`); AstaPS's
  year 9999 milliseconds arrived as 3525302296 (2081). Official 3.4 has no weapon skins, so 0 for a
  never-expiring skin is an agent pick (official leaves an expiry unset when nothing expires, as
  for a material without a delete config); no reader of the entry's field was found, so whether
  the client treats 0 as never or as long past is unverified (ACC-156). How a
  `USE_TIME_TYPE_LEY_LINE` skin expires is unknown.
- The use time type key: `OHIOEHOEJMI` holds the `USE_TIME_TYPE_*` enum in the 7.2 client but has
  no recovered name, so 018 lists it to locate; the expiry above waits on both. Its one 7.2 use
  found (11-27-2026): the change reply's ban message above reads it from the skin's row.
- `FETTER_COND_UNLOCK_PHOTOGRAPH_POSE` (7.2 only, 212 `PhotographPosenameExcelConfigData` open
  conds): its param is the pose's own `fetterId`, and `MATERIAL_PHOTOGRAPH_POSE` items unlock it
  through `ITEM_USE_UNLOCK_PHOTOGRAPH_POSE`. Building it needs an owned pose set in the save, that
  use op in 055 and the 7.2 notify the client expects, none recovered or decided; until then the
  cond is false and those poses stay locked. Answered (human, 11-21-2026): recover the 7.2 notify
  first, then build (a `Wardrobe` pose set saved in `AvatarCompBin`, filled by the use op).
  Built (11-30-2026): the 11-28 live trace showed no pose notify is needed, so
  `Wardrobe.photograph_poses` (saved as `AvatarCompBin.photograph_poses`, 10) holds each pose by
  its `fetterId`, the use op fills it and refreshes the entries naming it
  (`FetterFact::Pose`), and the cond is true for an owned pose.
- The 7.2 expedition reward answer carries one `AvatarExpeditionItemData` per avatar taken,
  shaped from the 7.2 field names; whether the client needs more in each (the 3.4 `start_time`,
  which v72 does not map) is the in-game check's job.

## Progress

- [11-16-2026] (13:51:31) 021 agent: equip references load through `LoadCx::link`, not
  `LoadCx::object`, per the human answer on 021's restore edges (Depends on, Persistence).
- [11-16-2026] (14:28:45) 021 agent: what a `None` from `link` does to an equip slot is not
  decided; for the weapon slot it meets the rule that a weapon cannot be taken off. Left to this
  plan's owner.
- [11-17-2026] (19:40:00) 009 agent: base renamed `cand_skill_depot_id_list` to the 7.2 client's
  `unlocked_skill_depot_id_list` (same wire field); the field list above now uses the new name.
- [11-17-2026] (20:19:39) 021 agent: `link` now takes a `LinkSlot`; pass the avatar's guid as
  `owner` and the equip slot as `index` (weapon 0, relics 1 to 5, say). A `link` that gives
  `None` while a part not loaded this session may own the object keeps its guid, and `save`
  writes it back into that avatar and slot from the new `SaveCx::unresolved` (slot and guid
  pairs, ordered by slot) whenever the slot is empty; nothing is pinned, so roster changes made
  as a guest save. A slot refilled, or an avatar removed, drops the guid.
- [11-17-2026] (22:14:11) Correction to the 021 entry above: its `index` example (weapon 0) is
  not this plan's numbering. Pass the `EquipSlot` value as `index`: relics 1 to 5 (`Bracer` 1 to
  `Dress` 5) and weapon 6, the client's `EquipType`.
- [11-18-2026] (03:50:37) M1 slice "roster only" built test-first, inside the crate only:
  `avatar/mod.rs` (`AvatarCore`, `AvatarDepots` with `current` only, `Roster`, `by_id`, `count`,
  the `Spawned` rebuild of `Roster` and `AvatarSceneInfo`), `obtain.rs` (`obtain`,
  `ObtainOutcome`, `AddNotify`), `info.rs` (`avatar_info`, `avatar_data_notify`, `notify_all` at
  burst rank 500, the player-owned `AvatarSceneInfo` fields), `persist.rs` (`AVATARS`, with
  `AvatarBin` fields 1 to 7 only), and `PlayerEventKind::AvatarObtained`. Deviations, written into
  the design above: `obtain` takes the official `is_notify` as `AddNotify` (official
  `setBornAvatar` adds the born avatar without `AvatarAddNotify`); `avatar_info` returns `Option`.
  Interim, until the parts below exist: `obtain` has no `card` parameter yet and sends
  `AvatarAddNotify` itself (no `WorldAvatarView`, so no react system is needed yet); the glider
  140001 (worn and the only owned one) and fetter level 1 are constants in `info.rs`. Not built,
  and why: the initial weapon and `AvatarEquip` (055's `grant_equipment`, `Weapon` and items tag;
  until then `equip_guid_list` and `SceneAvatarInfo.weapon` stay empty, which the 7.2 client may
  refuse, see the in-game checks); duplicates (055's grant, and no talent rows for the
  constellation item): a duplicate is left unchanged and answers `Converted` with no items;
  skill levels, talents and inherent proud skills (017's `AvatarSkillDepotRow` has only `id`, no
  `skills`, `energySkill`, `talents` or `inherentProudSkillOpens`); the default costume (017's
  `AvatarCostumeRow` has no `characterId` or `isDefault`); `RosterKind`, `by_guid`,
  `AvatarFashion`, `Wardrobe`, `AvatarFetter`, `WorldAvatarView`, and everything M4 and later.
  In-game checks recorded unticked in `src/avatar/INDEX.md`.
- [11-18-2026] (04:11:55) 017 agent: the avatar, depot, skill, costume, proud skill and talent rows
  under Data are in `open-shen-resources` (`AvatarTables.proud_skills`, `.talents`). The ability
  group is 7.2's `skillDepotAbilityGroup`, read as `skill_depot_ability_group`; depot id lists keep
  their 0 slots, so match a requested skill or talent against non-zero entries only.
- [11-18-2026] (04:29:15) Review fixes on the M1 slice, written into the design above. Built: avatars whose
  id the pack lacks are left out of `Roster`, so `by_id`, the new `by_guid`, `count`, the notifies
  and 057's teams skip them while the save keeps them; a repeated avatar id keeps the lower guid;
  an avatar or depot id of 0 refuses the load; `Spawned` raises `GuidSeq` past the loaded objects;
  `ObtainOutcome::Failed` (no guid left, or the guid taken) is told apart from `Unknown` (no row),
  and born data answers 115 for both as official `setPlayerBornData` does; `ChooseAvatar`, saved
  as `AvatarCompBin.choose_avatar_guid` (field 7), is the born avatar and fills
  `choose_avatar_guid`; `props.rs` writes `PropSources::Base` on obtain and on `Spawned`
  (`base_props`, official `getLevelProp` and `getPromoteProp`), and `avatar_info` sends
  `fight_prop_map` (official totals, HP full) and `life_state` 1 until world-combat fills them;
  `prop_map` carries the satiation props 1003 and 1004 as 0; the burst rank 500 is pinned to the
  game's `RANK_AVATAR` by a test that reads the game's burst table. Not built, and why: the initial
  weapon (official `addFormalAvatar` fails without `setInitWeapon`; waits on 055's
  `grant_equipment`, `Weapon` and the items tag, then `AvatarEquip`, `Equipment`,
  `equip_guid_list`, `SceneAvatarInfo.weapon` and the `Equip` prop source; in-game check recorded);
  `skill_level_map`, `skill_map`, talents, inherent proud skills, the max energy prop and the
  `SkillDepot` ability source (017's `AvatarSkillDepotRow` has only `id`; the depot fields are
  being added to 017 on another branch, after which `AvatarDepots` grows `DepotState` and
  `base_props` adds the energy skill's max energy); `chargeEfficiency` is not read by 017, so the
  official default 1 is sent, which every 7.2 row holds; the `Equip`, `Talent` and `Extra` prop
  sources, `GrantedAbilities`, `GrantedTalents` and `WorldAvatarView`. 017 gaps this plan needs,
  besides the depot fields: `qualityType` and `candSkillDepotIds` on `AvatarExcelConfigData`, and
  `characterId` and `isDefault` on the costume rows.
- [11-18-2026] (11:57:58) 017 agent: the Data section above omits two skill columns the design
  reads, now in 017 as `AvatarSkillRow.cost_elem_val` (the energy skill's max energy for
  `base_props`, official `getMaxElemEnergy`) and `max_charge_num` (`skill_map.max_charge_count`);
  7.2 skill 10019 gives 80 and 1. The other 017 gaps the entry above lists (`qualityType`,
  `candSkillDepotIds`, the depot fields, `characterId` and `isDefault`) are in on the same branch.
- [11-18-2026] (13:04:56) Skill levels and the initial weapon, built test-first with 055's M1
  slice, written into the design above: `skill.rs` (`DepotState` with `skill_levels` and
  `inherent_proud`, `ProudSkillId`, `open_depot` over the 017 depot, skill and proud skill
  rows; no `talents` field until talents exist), `AvatarDepots.depots` per depot, opened on
  obtain and on every `Spawned`; `avatar_info` sends `skill_level_map`,
  `inherent_proud_skill_list` and `equip_guid_list` (by `EquipType`, relics then the weapon, as
  official `EquipComp::toClient`), and `AvatarSceneInfo` carries the same plus `equip_id_list`
  and `weapon` (item id, guid, level, promote, affix map; world-scene sets the entity id,
  `gadget_id` stays 0 since 017's `WeaponRow` has no `gadgetId`); `props.rs` adds `max_energy`
  (the energy skill's `costElemVal` under its element's max energy prop) to `Base` and writes
  `PropSources::Equip` from the worn weapon's `weapon_base_props`; `AvatarBin` gains `depots` (8,
  `DepotBin` 1, 2 and 4, 3 kept for talents) and `weapon_guid` (9), linked with `LinkSlot { owner:
  avatar guid, index: 6 }`. Deviations: `AvatarEquip` is not built, as 020's `Equipment` holds
  the entities and the save writes their guids through `SaveCx::guid_of`; the `SaveCx::unresolved`
  write-back is not built, since `player-core/items` is the same crate and scope and always
  loads with this tag. `proud_skill_extra_level_map`, `talent_id_list` and
  `core_proud_skill_level` stay empty and 0, which is what a born avatar carries. Not built:
  talents, constellations, `extra_levels`, `skill_map`, refinement affix props, relics.
- [11-18-2026] (13:11:45) From 031 and 032 (`feat/game-seam-login`): `avatar::count` decides the born screen at
  login; `avatar_info` fills `SceneTeamAvatar.avatar_info` through the seam's
  `InfoHooks::team_avatar` in multiplayer. `WorldAvatarView` is still not built here, so the seam
  registers none.
- [11-18-2026] (13:24:04) Review fixes: `equip_guid_list` now skips a worn weapon the pack lacks,
  as `equip_id_list`, `weapon` and the store already did; the avatars' `Spawned` hook writes the
  item summaries itself before reading them, so it no longer depends on `item::register` running
  first. `unlocked_skill_depot_id_list` is left empty for a born avatar: 3.4 has no such field,
  so there is no official value; it is a candidate if the 7.2 talents page check fails. Design
  text above: step 3 keeps reason `ADD_AVATAR`, and the proud skill id rule follows
  `findProudSkillId`.
- [11-18-2026] (14:19:57) From 032 on `feat/game-avatar-entity-props`: the game seam now reads
  `level_prop_pair` and `props::fight_prop_map` for the field avatar's `SceneEntityInfo`
  (`prop_list` and `fight_prop_list`), the same values `avatar_info` sends. `info.rs` gains
  `pub fn level_prop_pair(&AvatarCore) -> PropPair`, built on the private `AvatarProp::Level`.
- [11-18-2026] (22:50:15) 009 agent: per the human answer, the trace effect list and base's
  `AvatarDataNotify.owned_trails_list` are "the SAME field" under the base name (v72 maps it at
  14); the trace effects section and `notify_all` now name `owned_trails_list`.
- [11-19-2026] (00:33:14) M4 slice design, checked against official 3.4 before any code. Built in
  this order, each test-first: 017 rows (`AvatarLevelExcelConfigData`; promote `costItems`,
  `scoinCost`, `unlockMaxLevel`, `requiredPlayerLevel`; material `materialType` and `itemUse`;
  weapon `weaponType`; artifact `equipType`, `setId`, `rankLevel`; affix `propValue`;
  `ReliquaryLevelExcelConfigData`, `ReliquarySetExcelConfigData`, `EquipAffixExcelConfigData`),
  055's `check_cost` and `pay` for materials (a missing count is `ITEM_COUNT_NOT_ENOUGH`, a stack
  paid to zero sends `StoreItemDelNotify` after the change notify) and an `EquipSummary` on
  artifacts, then `level.rs`, `equip/mod.rs`, the artifact links in the save, and the seam's
  `AvatarUpgradeReq`, `WearEquipReq` and `TakeoffEquipReq`. Official rules replacing the agent
  guesses above: `check_upgrade` answers `ITEM_COUNT_IS_ZERO` for count 0 and `FAIL` at the cap,
  for a material that is not one `MATERIAL_EXP_FRUIT` with `ITEM_USE_ADD_EXP`, and when the cap
  would still be reached without one item (`getTotalExpToLevel(cap) + item_exp <= total_exp +
  gain`, official `checkAvatarUpgrade`); Mora is `max(1, floor(gain * ratio))`, the ratio the
  `CONST_VALUE_AVATAR_UPGRADE_COST_RATIO` slot of the avatar's quality (`QUALITY_ORANGE_SP` 0,
  `QUALITY_ORANGE` 1, `QUALITY_PURPLE` 2, the order official init writes them; any other quality
  is `FAIL`); reaching the cap zeroes the exp (official `FormalAvatar::addExp`). `check_promote`:
  open state 3 shut is `OPEN_STATE_NOT_OPEN`; `AVATAR_ON_MAX_BREAK_LEVEL` past the avatar's top
  promote row; `AVATAR_LEVEL_LESS_THAN` below `unlockMaxLevel`; `PLAYER_LEVEL_LESS_THAN`; any cost
  shortfall is `ITEM_COUNT_NOT_ENOUGH` (official `checkUpgradePromoteLevel`). Wear: a weapon of
  another type, the item already worn by the avatar, or a weapon worn by another avatar while
  this one has none is `FAIL` (official `EquipComp::wearEquip`); takeoff of the weapon is
  `EQUIP_CAN_NOT_WAKE_OFF_WEAPON` and of an empty slot `FAIL`. Unit tests: the exp walk, the
  upgrade and promote checks and effects, the swap rules, the equip prop sums (weapon affix, main
  stat by level row, sub stats, set affixes), the save links and the material payment. In-game:
  the level, ascend, equip and stats checks in `INDEX.md`. The seam reads the response's fight
  prop maps from `props::fight_prop_map` until world-combat's `FightProps` is on main, and sends
  `AvatarEquipChangeNotify` itself (048's weapon gadget does not exist yet).
- [11-19-2026] (01:03:18) M4 first slice built: the rows, level and exp books, promotion, wear and
  take off for weapons and artifacts with their equip props and save links, and the seam's three
  handlers; unit tests pass, every in-game check is unticked. Left for the next slice: skill
  upgrades, constellations and duplicates (Masterless Stella Fortuna at C6), the promote rewards,
  the 7.2 weapon skins, trace effects and levels 95 to 100, abilities and talents from equip
  affixes (044). Gaps found: the 7.2 client sends `AvatarUpgradeReq` with an `item_param_list`
  (AstaPS: cmd id 25279, the list at 8, `avatar_guid` at 2) that base lacks, and the 7.2
  `AvatarPromoteReq` is unrecovered, so neither request decodes from the 7.2 client yet.
- [11-19-2026] (01:32:48) Review fixes on the first M4 slice, written into the design above (Level
  and promotion, Equipment relations, Tests, Tasks). Built: the exp walk stops with the exp held
  at the current row's exp when the next level has no row (official `addExp`);
  `WorldAvatarView { entity_id }` in `info.rs`, registered by the seam from world-scene's
  `InScene`, so `ProudSkillChangeNotify` carries the avatar's entity id (official `TalentComp`),
  0 off field; `fill_info` is added with world-combat. Correction: the 7.2 `AvatarUpgradeReq` is
  not mapped in v72 at all, so the 7.2 client's request goes unhandled and gets no response; it
  is not decoded as count 0. Base also lacks `item_param_list`, and the 7.2 `AvatarUpgradeRsp`
  has no fight prop maps. Not built, and recorded: promotion and level-up set current HP to full
  while alive (official `internalUpgradePromoteLevel` and `upgradeLevel`, 042), equip changes
  alone keep the ratio (`wearEquipKeepHpRate`); `isAvatarSwitchClosed` (142) on upgrade and
  promotion; the react system re-running `rebuild_equip` on 055 weapon or artifact upgrades;
  official `wearEquip`'s `useLevel` check (619), unused by 7.2 rows.
- [11-19-2026] (01:40:35) Second review fixes: level-up refills HP like promotion (official
  `upgradeLevel`), recorded for 042 with equip changes keeping the ratio; the three unbuilt
  `persist.rs` tests are marked still to write; the world view test hook now answers only for an
  avatar entity, so a call with the wrong entity fails it.
- [11-19-2026] (02:12:00) From 042 on `fix/world-combat-login-props`: `WorldAvatarView` built in
  `info.rs` with `fill_info` only (a plain `fn`, the resource absent meaning player fields only);
  `avatar_info` runs it last. The game seam fills `fight_prop_map` from world-combat's
  `client_map` once summed and `life_state` from `Life`. `entity_id` waits for the skill notifies.
  Test: `the_world_view_fills_the_world_owned_fields_last`.
- [11-19-2026] (02:29:11) Review fixes on `fix/world-combat-login-props`: step 4 is not how the code runs.
  `obtain` sends `AvatarAddNotify` inline, before world-combat's `Added<Avatar>` init, so it
  carries player-core's full-HP snapshot and the first recalc's `AvatarFightPropNotify` corrects
  it. Moving the send to a `Phase::Player` react system is a follow-up for the avatar branch. A
  fresh login's `AvatarDataNotify` now carries the saved HP, energy and life state through
  world-combat's `saved_view`.

- [11-19-2026] (02:48:54) Human answer on the 7.2 `AvatarUpgradeReq`: "preserve **both** in
  base, and write both". Base keeps `item_id` and `count` and gains `repeated ItemParam
  item_param_list` (4); the handler applies the pair, then the list, as written under Level and
  promotion. Recovered from the 7.2 client by static analysis (009): `AvatarUpgradeReq` 25279
  (`avatar_guid` 2, `item_param_list` 8; the client fills only the list), `AvatarPromoteReq` 6528
  (`guid` 3; AstaPS's 12 is wrong) and `AvatarSkillUpgradeReq` 5959 (`old_level` 6,
  `avatar_skill_id` 9, `avatar_guid` 12), each with a golden test seen failing first. The 7.2
  `AvatarUpgradeRsp` (29443) and `AvatarPromoteRsp` (6321) have no field base lacks, so nothing
  more is written. Still unmapped among this plan's packets: `AvatarChangeElementTypeRsp`,
  `AvatarExpeditionAllDataReq` and `AvatarExpeditionCallBackReq`, and the 7.2-only
  `AvatarChangeWeaponSkinReq`, `AvatarChangeTraceEffectReq` and `AvatarExtraLevelUpgradeReq`,
  which base does not have yet. In-game checks recorded unticked in `v72/INDEX.md` and
  `seam/INDEX.md`.
- [11-19-2026] (03:08:11) Review fixes on the 7.2 upgrade: the per-item loop moved into
  player-core's `upgrade_in_order`, with three tests for its stop and keep rules; the seam and
  v72 golden tests are listed under Tests; the list-order dependence and the three unmapped
  messages are recorded under Open questions instead of being settled.
- [11-19-2026] (03:13:23) Second review fix: 032's player-core imports and its `AvatarUpgradeReq`
  crossing now name `upgrade_in_order`, its item order and its stop rule.
- [11-19-2026] (04:30:00) M4 talents slice design, checked against official 3.4 before any code.
  `skill.rs`: `check_skill_upgrade(world, player, guid, skill, old_level) -> Result<SkillPlan,
  Retcode>` and `upgrade_skill(world, plan) -> u32` (official `SkillComp::upgradeAvatarSkill`):
  a skill not in the current depot's `skill_levels`, a missing skill row, a level other than
  `old_level` and a missing next `ProudSkillExcelConfigData` row are `FAIL` (not
  `SKILL_DEPOT_NOT_FOUND`); a level at `CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL` is
  `PROUD_SKILL_MAX_LEVEL`; `breakLevel` above the promote level is
  `AVATAR_BREAK_LEVEL_LESS_THAN`; Mora (`coinCost`) then `costItems` through `check_cost` with
  `UPGRADE_SKILL`. The level rises, `AvatarSkillChangeNotify` goes to the owner, the scene info
  is rewritten, `SkillUpgraded` is emitted. The `AvatarSkillUpgradeReq` handler answers
  `CAN_NOT_FIND_AVATAR` for an unknown guid and echoes guid, skill and `old_level`, `cur_level`
  the new level or `old_level`. `DepotState.talents: BTreeSet<TalentId>` (saved in `DepotBin`
  3); `check_unlock_talent(world, player, guid, talent) -> Result<TalentPlan, Retcode>` and
  `unlock_talent(world, plan)` (official `TalentComp::unlockTalent` and `internalAddTalent`):
  open state 4 shut is `OPEN_STATE_NOT_OPEN`; a missing talent row or one not among the depot's
  non-zero `talents` is `FAIL`; `TALENT_ALREAY_UNLOCKED`; `PREV_TALENT_NOT_UNLOCKED`; the
  `mainCostItemId` times `mainCostItemCount` cost through `check_cost` with `UNLOCK_TALENT` (7.2
  rows have no vice cost, so none is read). `AvatarUnlockTalentNotify` goes to every player in
  the world (official `notifySceneTeam`), then one `ProudSkillExtraLevelNotify` per skill whose
  extra level changed (official `BaseTalent::changeExtraLevel`, same recipients), then
  `TalentUnlocked`. 017 gains `AvatarTables.open_configs`, the `BinOutput/Talent/**` open
  configs by name with `AddTalentExtraLevel { talent_type, talent_index, extra_level }` read and
  every other mixin kept as `Other`. `extra_levels(depot_row, skills, talents, open_configs) ->
  BTreeMap<u32, u32>`: the proud skill group of `skills[index - 1]` or, for index 9, the energy
  skill, summed and uncapped (official `getProtoProudSkillExtraLevels`; the cap above is not
  official). `AvatarInfo` and `SceneAvatarInfo` carry `talent_id_list`,
  `core_proud_skill_level` (the unlocked count, equal to the rule above while `prevTalent` holds
  the order) and `proud_skill_extra_level_map`. Unit tests: every check and effect above, the
  extra level sum, the talents round trip. In-game: raise a talent, unlock a constellation.
- [11-19-2026] (06:10:00) M4 talents slice built test-first, as designed above, plus: duplicates
  (`constellation_item`, `duplicate_item` from `CONST_VALUE_RARE_GROWTH_PARAM`: below `[4]` the
  first talent's `mainCostItemId`, at `[4]` or more item `[2]` only when the quality's stars equal
  `[0]`; granted with the obtain reason, then `AddNoGachaAvatarCardNotify` with the grant's
  `is_new`, `item_id` 0 until `obtain` takes a card; `repeat_count` is not built, as `RosterKind` is
  not); trace effects in `skin.rs` (`TraceEffectId`, `Wardrobe` with `trace_effects` only,
  `AvatarFashion` with `trace_effect` only, `unlock_trace_effect`, `check_trace`, `set_trace`, the
  `AvatarChangeTraceEffectReq` handler answering `CAN_NOT_FIND_AVATAR` for an unknown guid (agent),
  `owned_trails_list`, `AvatarInfo` and `SceneAvatarInfo.trace_effect_id`,
  `AvatarCompBin.trace_effects` 5 and `AvatarBin.trace_effect_id` 19); 017's
  `AvatarTables.open_configs` and `.trace_effects`. Base gained `AvatarChangeWeaponSkinReq` and
  `Rsp`, `WeaponSkinInfo`, `AvatarWeaponSkinDataNotify`, `AvatarChangeTraceEffectReq`, `Rsp` and
  `Notify` and `AvatarGainTraceEffectNotify` (commands 1725 to 1731); v72 maps them at 25745, 9892,
  26932, 23711, 25284, 1453 and 29672, recovered from the 7.2 client's cmd id getters, readers and
  writers. `ProudSkillExtraLevelNotify` sends `talent_type` 3 (official
  `data::TalentType::AvatarSkill`, recorded at first as an agent pick) and v72 mapped only
  `extra_level` and `avatar_guid` until the fix below. Not built, and why: levels 95 to 100 (the 7.2
  `AvatarExtraLevelUpgradeReq` is not recovered; the client's candidate is a request with a guid and
  one uint32 sharing `AvatarInfo` field 29's name, cmd id 6735, whose meaning static analysis has
  not settled, and which of `AvatarInfo` 29 and 30 is the tier and which the max level is AstaPS's
  guess only); weapon skins (`AvatarWeaponSkinExcelConfigData`'s skin id and the group's skin list
  sit under obfuscated keys that 018's name map does not name yet); world-scene's
  `AvatarChangeTraceEffectNotify` to `Recipient::World` on a changed scene info; the vice talent
  cost (no 7.2 row has one); `isAvatarSwitchClosed` (142) on skill and talent upgrades, never closed
  here. The multi-item `AvatarUpgradeReq` keeps the per-entry checks (human: banked). In-game checks
  recorded unticked in `src/avatar/INDEX.md` and `v72/INDEX.md`.
- [11-19-2026] (07:40:00) M4 review fixes: the `Talent` sources are built (design above):
  017's `TalentMixin` gains `AddAbility` and `ModifySkillPoint` and `AvatarTalentRow` its
  `addProps`; `props.rs` writes `PropSources::Talent`, `GrantedAbilities[Talent]` and
  `GrantedTalents[Talent]` from the unlocked talents then the inherent proud skills on obtain,
  `Spawned`, promotion and unlock; `ModifySkillPoint` raises `skill_map.max_charge_count` and
  sends `AvatarSkillMaxChargeCountNotify` on unlock; `extra_levels` follows official
  `findTalent` (index 0 or past `skills` is the energy skill); an unknown guid's skill upgrade
  answers `cur_level` 0. v72 now maps `ProudSkillExtraLevelNotify.talent_type` at 10 and
  `talent_index` at 13, recovered from the 7.2 client's handler for cmd 4283 (it switches on the
  first and maps the second to the energy skill at 9). `talent_count_counts_only_the_current_depot`
  is in `mod.rs`, where `talent_count` lives. Not built: the current level's proud skill of each
  active skill as a `Talent` entry (official `skill_talent_map`), which no plan places yet.
- [11-19-2026] (06:07:00) M4 second review fixes: the `Talent` source tests now go through
  unlock, promotion and a restore, so dropping any `rebuild_talent` call fails one; the fixture's
  skill 90032 has `maxChargeNum` 1, so its constellation charge test expects 2.
- [11-19-2026] (21:25:00) `SkillDepot` source, branch `fix/player-core-depot-abilities`, for the
  human-reported "the Traveler cannot attack": no avatar was granted its depot group, so the
  client never created `Avatar_PlayerGirl_ExtraAttack_Common`, whose `ButtonHoldChargeMixin`
  starts the normal attack. Design, against official 3.4 `initTargetAbility` (the common
  abilities, then `getCurSkillDepotAbilitiesFromAbilityGroup`, then talents, equips and ability
  groups):
  - Resources: `AbilityGroupTable` in `AvatarTables.ability_groups` (044's entry of the same
    time).
  - `props.rs`: `depot_abilities(tables, depot) -> Vec<AbilityHash>`, the depot row's
    `skillDepotAbilityGroup` targets by `abilityName`, in order; no group, or an unknown depot,
    gives none; a group the pack lacks gives none with a `warn!` (official logs
    `findAbilityGroupConfig fails`). `rebuild_depot(world, avatar)` writes it to
    `GrantedAbilities` under `SkillDepot`, called on obtain and `Spawned` beside
    `rebuild_talent`, for every avatar; `depot.rs`'s element change calls it once built. The
    group's `abilityOverride` is not carried: `GrantedAbilities` is hash-only and official
    `fillTargetAbilityVec` passes override 0 (`"Default"`) too.
  - Design above corrected: the `SkillDepot` list is the group alone, as official.
  - Tests listed under Tests, each seen failing first. In-game: world-ability's `grant.rs`
    check (each avatar's normal attack combo plays) covers it, left unticked.
  - Not built: depot `extraAbilities` (official 3.4 never grants them, and every 7.2 depot has
    none).
  - 7.2 data gaps for the Pyro, Hydro and Cryo travelers, a client recovery follow-up (human:
    recover the groups and skill ability names from the 7.2 client in a later task, not an
    overlay; until then those depots grant nothing):
    - Depot groups `Avatar_Player_AbilityGroup_{Boy,Girl}_{Fire,Water,Ice}` (depots 502, 503,
      505, 702, 703, 705) are absent from `BinOutput/AbilityGroup`; the Common group and the
      four other element groups (Wind, Rock, Electric, Grass) exist.
    - Their skill and burst rows in `AvatarSkillExcelConfigData` (10097, 10098, 10087, 10088,
      10127, 10128) carry no `abilityName`; the Anemo rows (10067, 10068) do.
    - Present: `Avatar_Player{Boy,Girl}_ExtraAttack_{Fire,Water,Ice}`, Boy-only
      `ElementalArt_Fire` (with `_Click`, `_ElemBall`, `_Hold`, `_Hold_Attack`),
      `ElementalArt_Water` (with `_ElemBall`), `Fire_ElementalBurst`, `Fire_EmotionControl`,
      `{Fire,Water}_WeaponHide`; unprefixed, like Anemo's `Avatar_Player_UziExplode`,
      `Avatar_Player_ElementalArt_Ice`, `Avatar_Player_Ice_ElementalBurst_Initiate` (with
      `_CameraExit`, `_WeaponDisplay`) and `Avatar_Player_Water_ElementalBurst_Initiate`. Only the
      links are missing: the groups and the skill rows' `abilityName`.
    - Talents (51 to 56, 61 to 66, 81 to 86) and proud skill groups (521 and 522, 621 and 622,
      821 to 823) are present.
- [11-19-2026] (21:48:33) Depot ability review fixes: a 7.2 ability group entry that carries
  `abilityGroupTargetType` but fails to parse now fails the load as `PackError::Entry` naming the
  file and key, instead of being dropped like a stray key (044's table); the Data list names
  `skillDepotAbilityGroup`, and keeps `extraAbilities` and `leaderTalent`, which the row loads but
  nothing grants.
- [11-19-2026] (21:48:50) From 054 (`fix/player-core-profile-pictures`): `obtain` unlocks the new
  avatar's 7.2 `PROFILE_PICTURE_UNLOCK_BY_AVATAR` pictures through 054's `unlock_pictures`, and
  `ids` lists the roster's avatar ids for 054's `Login` repair. The friendship level 10 name card
  still waits on `fetter.rs`; once its reward is granted, 055's `useOnGain` grant unlocks it.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#drop-trees`, `079#duplicate-character-conversion`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the Pyro,
  Hydro and Cryo traveler ability groups the pack lacks.
- [11-20-2026] (01:00:12) Human answer on the multi-item `AvatarUpgradeReq`: follow official 3.4's
  waste and at-cap checking. Official `AvatarUpgradeReq` has only `count` (2), `item_id` (5) and
  `avatar_guid` (6); `onAvatarUpgradeReq` runs `checkAvatarUpgrade(guid, item_id, count)` once
  and `avatarUpgrade` on success, so every check (below the cap, one `ITEM_USE_ADD_EXP` exp
  fruit, the Mora ratio, the cost, the waste rule) sees one item. The per-entry rule
  `upgrade_in_order` already runs is that check per entry; nothing changed, and the open question
  is closed. The client's fill order of `item_param_list` is still not recovered.
- [11-20-2026] (01:00:12) Ability groups `Avatar_Player_AbilityGroup_{Boy,Girl}_{Fire,Water,Ice}`
  (depots 502, 503, 505, 702, 703, 705) are server-side, superseding the 21:25:00 data gap note
  and the 22:18:21 client recovery line: the 7.2 client's
  `AbilityGroup_Other_PlayerElementAbility` holds the same 10 groups it has held since 6.7
  (Common, Wind, Rock, Electric and Grass per gender), and the client receives an avatar's
  abilities from the server as embryos, so only the official server holds the other three.
  Server-only data spec in `079#traveler-pyro-hydro-and-cryo-ability-groups`; until it lands those
  depots grant nothing. The skill rows' missing `abilityName` is normal and
  not part of the gap: Electric 10602 and 10605 and Dendro 10117 and 10118 lack it too, and
  official 3.4 adds no skill `abilityName` to the `SkillDepot` list.
- [11-20-2026] (01:37:55) `avatar/depot.rs` built for the `CHANGE_AVATAR_ELEMET` quest exec: the current avatar
  moves to the candidate depot of the asked element (official `Avatar::changeElemType`, `FAIL`
  when none matches as official's -1, `SKILL_DEPOT_IS_THE_SAME` (911) when already there) and the
  scene gets `AvatarSkillDepotChangeNotify`. Not built: the 7.2 `unlocked_skill_depot_id_list`.
  `trial.rs` is still unbuilt and now blocks Prologue mains 306 to 308, 20101 and 394.
- [11-20-2026] (02:31:16) `avatar/depot.rs`: `AvatarSkillDepotChangeNotify` goes to the avatar's scene, or to
  its owner off field (official `notifyAllPlayer` or `notifySelf`), through a new
  `WorldAvatarView::scene` reader; `DepotPlan::avatar` lets the game seam zero the old element's
  energy before `change_element`, so the energy reset is built.
- [11-20-2026] (02:40:00) Trial avatar design on `feat/player-core-trial-avatars`, official 3.4
  (`PlayerAvatarComp::setUpTrialAvatarInTeam`, `createTrialAvatar`, `addTrialAvatar`,
  `delTrialAvatar`, `TrialAvatar::initTrialConfig`, `toClient`, `toBin`), corrections to the
  Trial avatars section above:
  - 017 rows (`AvatarTables`): `TrialAvatarRow` (`trialAvatarId`, `trialAvatarParamList` as
    `[avatar_id, level]`, `isDynamicLevel`, `trialSkillDepotId`), `TrialAvatarTemplateRow` by
    `TrialAvatarLevel` (skill level, reliquary list, talent list; official
    `findTrialAvatarTemplateConfig` takes the highest level at or below the trial's) and
    `TrialReliquaryRow` (`ReliquaryId`, `Level`, `MainPropId`, `AppendPropList`).
  - `trial.rs`: `TrialId`, `TrialGrant::Quest(MainQuestId)` (official grant reason 1 with
    `from_parent_quest_id`; activity grants are not built), the `TrialAvatar { trial_id, grant }`
    component in place of `RosterKind::Trial` (formal avatars carry no `RosterKind` yet), and
    `grant(world, player, trial_id, grant) -> Result<Guid, Retcode>`, `remove(world, player,
    trial_id, notify) -> bool`, `remove_by_grant(world, player, grant, notify) -> u32`,
    `trial_guids`, `by_guid` (this player's trial avatar) and the pure `trial_level`,
    `dynamic_level` and `promote_level_for`.
  - Grant: `FAIL` without a row or avatar row, or while a trial avatar of the same avatar id
    exists (official `hasAvatar(AVATAR_TYPE_TRIAL)`). Level from the row, through
    `getDynamicLevelByWorldLevel` when dynamic: world level 0 keeps it, else official
    `PlayerWorld::getAdjustedLevel` over `WorldLevelExcelConfigData.monsterLevel` and
    `CONST_VALUE_WORLD_LEVEL_FORMULA` (min -15, max 15, city 60). Promote level is the first
    promote row whose `unlockMaxLevel` reaches the level (official
    `findPromoteLevelByAvatarIdAndLevel`), the level capped at it. Depot: `trialSkillDepotId`
    or the row's; opened as a formal one at that promote level. The template of the level gives
    every skill its level and the talents by 1-based index into the depot's; the weapon is the
    avatar row's `initialWeapon` at the trial level (its promote level found and capped the same
    way), the artifacts the template's trial reliquaries. Gear carries `TrialEquip` and is
    `ChildOf` the trial avatar, so the bag, its limits, its notifies and every wear or upgrade
    check skip it and the avatar's despawn takes it along. Sent in official order:
    `AvatarAddNotify` (`is_in_team` false), `AvatarTeamUpdateNotify { temp_avatar_guid_list }`,
    then the scene team (057's temp avatars) with the trial avatar current.
  - `avatar_info` of a trial avatar: `avatar_type` 2, `trial_avatar_info` with the trial id, its
    gear as `Item`s and the grant record. `AvatarDataNotify.avatar_list` lists trial avatars too.
  - Remove (official `delTrialAvatar`): despawn the avatar with its gear,
    `AvatarTeamUpdateNotify`, the scene team rewritten (the current avatar kept when it stays,
    else the team's first), then `AvatarDelNotify`, each notify only with `DelNotify::Send`.
  - Save: `AvatarCompBin.trials` (4, replacing the trial gear field) holds `TrialAvatarBin
    { guid, trial_id, grant_kind, grant_id }`, as official `TrialAvatar::toBin` saves only the
    id and the grant; `Spawned` rebuilds level, depot and gear from the rows, gear with fresh
    guids. `TrialGearBin` is dropped. A saved trial the pack lacks is dropped with a `warn!`.
  - Not built, each reported: the combat force comparison with a formal avatar of the same id
    on the field (official `calcAvatarCombatForce` and `calcCombatForceComparisonFactor`; 7.2
    adds `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM_V2` and
    `CONST_VALUE_QUEST_TRIAL_AVATAR_COMBAT_FORCE_CONVERT_RATIO`, so the 7.2 rule is unknown;
    the trial avatar is used as for a force grant), the lock team variants, the revive of a dead
    replacement on removal (world-combat), `is_inherit`, costumes, and the server-only trial
    columns (`079#trial-avatar-loadouts`).
  - Tests: `trial.rs` (levels, promote, template floor, grant, repeat refused, gear outside the
    bag, info, remove, remove by grant, save round trip rebuilding gear), `persist.rs` (trial
    avatars not saved as formal), item `persist.rs` (trial gear not saved), a real-pack test that
    trials 1, 2, 3, 5 and 11 grant with their weapon and artifacts. In-game: the trial
    character joins the party in 306 to 308's domains and leaves after.
- [11-20-2026] (02:51:05) Trial avatars built on `feat/player-core-trial-avatars` as designed
  above, with these names: `trial_avatars` (guid and entity, in place of `trial_guids`),
  `adjusted_level` (`getAdjustedLevel` over `[min, max, city]`) and `promote_at` (promote level
  and capped level, used for the weapon too); the dynamic level stays private. `TrialAvatarBin`
  is `{ guid, trial_id, grant_reason, grant_id }`, the wire's grant record.
  `DelNotify::{Send, Skip}`.
  Removal is two-phase: a private `Removing` marker drops the avatar from `trial_avatars` and the
  team at once, so world-scene takes it off the field first, then a `Phase::Player` react system
  despawns it with its gear and sends `AvatarDelNotify`. `by_guid_with_trials` finds either kind.
  The real-pack test in `trial.rs` grants and removes trials 1, 2, 3, 5 and 11. In-game checks
  are on `src/avatar/INDEX.md`, unticked.
- [11-20-2026] (03:29:43) Trial review fix design on `feat/player-core-trial-avatars`, official
  3.4 `setUpTrialAvatarInTeam` (human, 2026-11-20: the trial-or-owned rule is built from the
  sources, not assumed):
  - `grant` takes `GrantMode::{Compare, Force}` (official `is_force_grant`) and returns
    `Ok(None)` when the formal avatar stays. With `Compare`, a formal avatar of the same id in
    the field team is weighed against the built trial avatar; the trial avatar is added only
    when its weight is strictly greater, else it is despawned unsent and the formal one keeps
    its place (its revive when dead stays unbuilt with the removal's).
  - New `avatar/force.rs`: `ForceParams` from `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM`'s first
    value, nine `,` separated ratios in official `rewriteCombatForceParam` order (max HP, ATK,
    DEF, crit rate, crit damage, recharge, elemental mastery, then the highest elemental damage
    bonus and the highest elemental resistance); `combat_force` (official
    `calcAvatarCombatForce` over every prop source, the ability layer included, as official's
    `getPropValue(type, true)`); `comparison_factor` (official
    `calcCombatForceComparisonFactor`: `(avg - 4) * 0.06 + 1` over the current depot's skills
    and burst whose proud skill group has more than one level, constellation extra levels
    added, an average of 1 with none, times 1, 1.15, 1.35, 1.35, 1.45, 1.45, 1.8 by unlocked
    depot talents, 1 past six). The weight is force times factor. A pack without the row keeps
    the trial avatar, with a `warn!`.
  - 7.2: the pack's `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM` keeps 3.4's nine-value shape
    (`1,15,25,20000,10000,4000,40,14000,10000`) and is used. It adds
    `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM_V2` (ten values) and
    `CONST_VALUE_QUEST_TRIAL_AVATAR_COMBAT_FORCE_CONVERT_RATIO` (0.9); 3.4 defines the ratio but
    never reads it, no reference server reads either, and the 7.2 client has only their enum
    names. How the 7.2 server reads them is server-only: `079#trial-avatar-combat-force`.
  - Removal: when the removed trial avatar led, the preset's `last_current` takes the new lead
    (the team's first, official `delTrialAvatar`'s first formal avatar), not the gone guid.
    Official picks the first living formal avatar; life state is world-combat's, so the first
    is taken, with the revive.
  - `TrialGrant::Quest` gains the granting sub quest, saved as `TrialAvatarBin.grant_quest`
    (5), for 059's keep rule.
  - Team notifies: `AvatarTeamUpdateNotify` from `set_up_team` and `AvatarTeamAllDataNotify`
    carry `temp_avatar_guid_list`, as official `notifyAvatarTeam` and
    `notifyAvatarTeamAllData`; `set_up_team` finds a trial current avatar and skips the
    current-in-team check for it, as official `setUpAvatarTeam` with `temp_avatar_guid_set_`.
  - Tests: `force.rs` pins the 7.2 row parse, the force sum and the factor table; `trial.rs`
    keeps a stronger fielded formal avatar, grants over it with `Force`, grants when the formal
    one is off the field, and moves `last_current` off a removed lead.
- [11-20-2026] (03:38:02) Trial review fixes built as designed above on `feat/player-core-trial-avatars`,
  each new test seen failing first: `force.rs` with the official 3.4 formulas on the 7.2
  `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM` row (the 7.2 V2 row and convert ratio are
  `079#trial-avatar-combat-force`), `grant` with `GrantMode` returning `Ok(None)` when the
  formal avatar stays, the removed lead's `last_current` moved to the new lead, the granting
  sub quest saved as `TrialAvatarBin.grant_quest` (5), and the team notifies with
  `temp_avatar_guid_list`. Not built: the living-first pick and revive of the replacement lead
  (official `LIFE_ALIVE` find and `setLifeAlive`, world-combat's life state), the revive of a
  dead formal avatar that stays.
- [11-20-2026] (06:22:36) Built as the Obtaining section says (`feat/player-core-gain-avatar-on-use`):
  `gain_from_card` for `ITEM_USE_GAIN_AVATAR` cards, `raise_to_level` in `level.rs`, the card id
  in the duplicate's `AddNoGachaAvatarCardNotify`, and official `addAvatar`'s
  `enter_saved_team` for every sent `AvatarAddNotify` (team's `takes_new_avatar` and
  `append_to_current`). Not built: the card's initial promote level (every 7.2 card has 0) and
  the quest lock and lock team checks (no lock team exists). Tests, the new ones seen failing
  first: `a_new_avatar_joins_a_current_team_of_three_or_fewer_behind_the_lead`,
  `a_new_avatar_stays_out_of_a_current_team_of_four`, `a_new_avatar_stays_out_of_the_team_in_co_op`
  (the last two passed before the change, as guards); `a_new_avatar_has_level_one_...` now expects
  `is_in_team` true for a player with no team, as official counts an empty team as room.
- [11-20-2026] (06:36:32) Review fixes on `feat/player-core-gain-avatar-on-use`: a duplicate's
  `AddNoGachaAvatarCardNotify` leaves `avatar_id` unset, as official `internalUseItem` sets it
  only for a new avatar; the Obtaining section no longer claims a repeat count rise, which is not
  built (it only feeds the server-only repeat award, 079). Tests:
  `a_duplicate_card_becomes_the_constellation_material` and 055's
  `a_second_avatar_card_turns_into_the_constellation_material_and_names_the_card` assert
  `avatar_id` 0, seen failing first; `a_new_avatar_joins_a_current_team_of_exactly_three` pins
  the `enter_saved_team` boundary, seen failing against a `<= 1` threshold.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `AvatarExpeditionAllDataReq` 8434, `AvatarExpeditionCallBackReq` 6802 (`avatar_guid` 8)
  and `AvatarExpeditionGetRewardReq` 20594 (`avatar_guid` 14; its claim-all bool at 4 has no base
  field), and the pair `AvatarExtraLevelUpgradeReq` 25701 (`avatar_guid` 13) and `Rsp` 5936, now
  base commands 1738 and 1739. 6735 and 28743 are an avatar special state bitmask, the same value as
  `AvatarInfo` 29. Not recovered: `AvatarChangeElementTypeRsp` and `AvatarInfo` 30. The open
  questions are updated. The extra level design's `AvatarInfo` tier and max level fields are
  unidentified (29 is not the tier), so the `AvatarExtraLevelUpgradeReq` handler waits on 009's
  open question 3.
- [11-20-2026] (13:45:00) On `feat/player-core-weapon-awaken-skins`. Talent order: `talent_rows`
  now follows official `TalentComp::foreachMyTalent` (unlocked talents, inherent proud skills,
  then each skill's proud skill at its group and level, skill id order), and a skill upgrade
  rebuilds the talent source. The core proud skill has no 7.2 data and dynamic talents are not
  built. Tests `talent_sources_follow_the_walk_order_with_each_skill_s_level_proud_skill_last`
  and `a_skill_upgrade_swaps_its_proud_skill_in_the_talent_source`, seen failing first.
- [11-20-2026] (13:45:00) Weapon skins built in `skin.rs` as designed: `ADD_WEAPON_SKIN` items
  unlock their known skins on gain, `AvatarChangeWeaponSkinReq` wears one per avatar,
  `AvatarWeaponSkinDataNotify` follows `AvatarDataNotify` in the burst, and owned and worn skins
  persist (`weapon_skins` 6, `weapon_skin_id` 20). The excel key comes from the pack branch
  `feat/pack-weapon-skin-names` (018). Tests listed above, seen failing first. Agent picks:
  `expire_time` is AstaPS's year 9999 value; the check order puts an empty avatar list first.
  The scene weapon look is not refreshed, since base `SceneWeaponInfo` has no skin field.
- [11-20-2026] (13:45:00) Extra level not built: 6735/28743 are the special state pair, not
  `AvatarExtraLevelUpgradeReq`/`Rsp` (25701/5936), and no `AvatarInfo` field is known to carry
  the tier or caps, so it still waits on 009's open question 3 (Open questions updated).
- [11-20-2026] (15:44:36) Review fixes on `feat/player-core-weapon-awaken-skins`: each skill's
  level proud skill is now looked up at its level plus the group's `extra_levels`, as official
  `ProudSkill`, so a constellation's +3 picks the raised row's `openConfig` and `paramList`;
  `talent_sources` and `charge_deltas` take the depot id. Test
  `a_talent_s_extra_levels_pick_the_raised_level_proud_skill`, seen failing first. The weapon
  skin field look is reworded as unverified, and four weapon skin unknowns joined Open questions.
- [11-20-2026] (21:25:50) `feat/player-core-avatar-rest`: costumes (`fashion.rs`), friendship
  (`fetter.rs`), expeditions (`expedition.rs`), promote rewards with `AvatarPromoteGetRewardReq`,
  `add_talent_material` and the costume and talent material on-gain ops, mirror avatars
  (`mirror.rs`, `MirrorBin`), `unlocked_skill_depot_id_list` and the three persist tests, each
  seen failing first except the persist tests, which pin existing load code. Agent picks: a
  costume is worn only when chosen (official, not the design's `isDefault` on obtain); the
  default unlock costumes are owned silently at each login; the entry list reads all five fetter
  files; `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL` (not in 3.4) grants the avatar's constellation
  item, as the 7.2 item 6002 shows; the unlocked depot list is the avatar's saved depots;
  mirrors follow the trials in `AvatarDataNotify`. Official over the design: the expedition reward
  reason is `EXPEDITION`, a trial or unknown avatar is `FAIL` (not `TRIAL_FORBID`), the team does
  not block an expedition, and a call back after the finish keeps the reward. The expedition
  rewards roll the pack's drop seeds (079 drop trees), so a missing drop id answers `FAIL` and
  keeps the avatar waiting, as official. Not built: the expedition shorten ratio, extra output and
  dead avatar check, birthday fetter conds, the fetter refresh on quest or level changes,
  `ExpeditionFinished` and the other events (outside this run's scope), the mirror keep rules at
  login, flycloaks and the extra level. The 7.2 `AvatarExpeditionStartReq` has no mapped fields
  in v72, so the 7.2 client's start cannot decode yet. In-game checks recorded unticked, not run.
- [11-20-2026] (22:07:57) `feat/player-core-avatar-rest` review fixes: an owned costume leaves
  `Wardrobe` untouched, so a login no longer re-saves the avatars part; the default unlock
  costumes now go through `unlock_costume` and send `AvatarGainCostumeNotify` once, citing
  official `tryAddDefaultUnlockCostume` (no longer an agent pick); mirrors gain no friendship
  exp; a failed snapshot keeps the earlier mirror; the expedition reward answer fills the 7.2
  `item_data_list`. Each fix's test seen failing first. The design text now matches the code
  (expedition checks and call back, reason `EXPEDITION`, every untaken promote reward pending, no
  costume worn on obtain, `MirrorBin` gear, the save messages, the five fetter files), the file
  task is split into done and open parts, and the photograph pose cond joined Open questions.
  One in-game check added unticked, not run.
- [11-20-2026] (22:37:42) `feat/player-core-avatar-rest` second review fixes: the default unlock
  costume notify is reworded, since the game's login drops what the login hooks push and the
  burst's `owned_costume_list` carries them (sending it after the burst is a game login follow-up);
  `CostumeObtained`, `CostumeChanged`, `FetterLevelUp`, `ExpeditionStarted` and
  `ExpeditionFinished` are marked not emitted, and the missing variants joined the open file task.
  One doc comment and the docs change, no behaviour.
- [11-20-2026] (23:20:00) In-game on 7.2: the friendship claim failed with `NOT_FOUND_CONFIG`
  because the client's `AvatarFetterLevelRewardReq` carries no `fetter_level`. A claim naming no
  level now takes the lowest reached card not yet rewarded (agent pick; 3.4 always names it).
  Seen working: Kaeya at level 10 claimed, voice lines open, claimed after a relog; the costume
  picture check on `basic/profile.rs` passed too. The name card list check stays open.
- [11-21-2026] (14:58:18) Design for the 7.2 avatar requests (human answers 2026-11-21: 056 owns
  claim-all and the character screen recommendations):
  - `AvatarExpeditionGetRewardReq.is_claim_all` (base 2, 7.2 field 4, read from the 7.2 client's
    expedition view; Starlight-Protocol names it in v66 and v70). Official 3.4 has no claim-all.
    A pure `reward_targets(asked, claim_all, away) -> Vec<Guid>` picks the avatars: the asked one
    alone, or with the flag every formal avatar whose expedition waits for its reward (finished
    or called back), in guid order, ignoring the asked guid. `on_get_reward` takes each in turn
    with `take_reward`; a refusal goes into `retcode_list` and the rest are still taken, and the
    answer carries the first refusal's retcode only when nothing was taken (agent pick; 068
    answers 0 with the list instead). Claim-all with nothing waiting is `FAIL` (agent pick). The
    response holds one `item_data_list` entry per avatar taken and every item in `item_list`. Unit tests: `reward_targets`, and the handler taking two finished expeditions.
    In-game: the claim-all button collects every finished expedition.
  - `GetAvatarRecommendationReq` (9775) and `GetReliquaryRecommendationReq` (4111), new base
    commands with their responses (7342, and 9326 under the Open Shen name
    `GetReliquaryRecommendationRsp`). `avatar/recommend.rs` answers both empty: `SUCC` and no
    recommendation list, the reliquary answer echoing the avatar id and element type the client
    caches it under. The recommendation lists stay out of base. Wiring only, no unit test;
    in-game: the character screen drops no frame as undecodable.
- [11-21-2026] (15:30:48) Review fixes on `feat/player-avatar-7x-requests`: claim-all no longer
  stops at a refusal. Each refused avatar keeps its reward and its retcode goes into
  `AvatarExpeditionGetRewardRsp.retcode_list` (base 5000, was `unknown_01`; 7.2 field 5, 009);
  the answer is `SUCC` when anything was taken. New test
  `claim_all_takes_the_rest_past_a_refused_expedition`; the claim-all test checks `item_list`
  against every `item_data_list` entry. The Expeditions, Packets and Tests sections now carry the
  claim-all and recommendation design.
- [11-22-2026] (04:36:32) On `feat/script-multistage-char-amusement-bindings`:
  `TrialGrant::Activity` (reason 13) as designed under "Trial avatars", never saved and left
  alone by the quest cleanup. Tests seen failing first.
- [11-22-2026] (11:10:59) Task boxes synced with main: the 017 avatar rows and `OpenConfigTable`
  (`crates/open-shen-resources/src/excel/avatar.rs`, `binout/talent.rs`), the types and `props.rs`,
  `skill.rs`, `trial.rs`, `info.rs` and `persist.rs` ticked, each under
  `crates/open-shen-player-core/src/avatar/`. Left open: `equip/mod.rs` (trial equipment and the
  react system on 055 upgrades), the depot and fashion task (flycloaks, expedition extras,
  friendship refresh, the five events), levels 95 to 100 (the `AvatarInfo` field is unrecovered, 009
  open question 3), `mirror.rs` (no caller or 057 and 062 contract yet), and the in-game items and
  full gate task. Docs only.
- [11-22-2026] (17:42:19) From 057 (`feat/player-core-team-override-stack`): 057 has no team
  override stack, as official 3.4 has none, so a mirror reaches a team through 057's
  `specified::set_scene_team`, not `OverrideSource::Activity` or `Quest`; `write_active` does not
  resolve mirrors yet, which the first kind that fields one adds.
- [11-22-2026] (17:47:19) `feat/player-core-avatar-extra-level`: levels 95 to 100 built in
  `crates/open-shen-player-core/src/avatar/level.rs` on the rule 009 recovered from the 7.2 client
  (open question 3 settled: no `AvatarInfo` field, the level travels as `PROP_LEVEL`). The cost
  is paid with reason `AVATAR_EXTRA_LEVEL_UPGRADE` 1214, the client's action reason, added to base.
  The four tests above were seen failing on `todo!()` first. The in-game check stays unticked.
- [11-22-2026] (18:14:02) `fix/player-core-extra-level-review`: the test pack gains a 35 to 40
  step below the cap so the extra level cap check has a test of its own; the open question on
  `AvatarInfo` 30 and the M4 task box now match what was built.
- [11-22-2026] (21:43:22) From 059 (`feat/player-quest-mirror-avatar-team-execs`): the 7.2 client
  has no code that runs the mirror team execs, so `mirror.rs` still has no quest caller; 059's
  Progress 21:43:22 and 079's post-3.4 quest types entry hold the findings and the server-only data
  that would settle them.
- [11-23-2026] (05:42:07) From 059's M8 sweep batch 15 (`feat/player-quest-m8-leaf-rows`):
  `rename.rs` written as designed under "Renames", saved at `AvatarCompBin` field 8 and listed in
  `AvatarDataNotify`. Not compiled yet (no compile slot). `ItemRenameAvatarReq` and the audit are
  not built.
- [11-23-2026] (06:03:22) From 059's batch 15: `rename.rs` compiled; its four tests failed with the
  functions stubbed, then pass. The real-pack test first assumed `Jester` was refused only for
  rename 1, but the 7.2 list refuses it for renames 2 to 4 as well; it now checks `Venti`. Gate:
  `cargo fmt --all --check` and workspace clippy with `-D warnings` pass; tests of resources (with
  the 7.2 pack), player-core, player-quest, feature-activity and game with all features pass, the
  save schema lock tests among them.
- [11-23-2026] (07:45:48) Integration L review fix on `fix/game-integration-l-review`:
  `rename_by_quest` only stores, and `notify_renames` sends `AvatarRenameInfoNotify`, so 059 can
  move the quest first as official. Tests seen failing on `todo!()` stubs first; fmt, workspace
  clippy and the resources, feature-shop, player-core, player-quest, feature-activity and game (all
  features) tests pass.
- [11-23-2026] (11:36:37) `fix/player-core-expedition-start-list`: the 7.2 client sends
  `AvatarExpeditionStartReq` as a list (009 Progress 11-23-2026, client recovery batch 5), so a
  start never reached the old single fields. Base gains `AvatarExpeditionStartReq.basic_info_list`
  (4) and `AvatarExpeditionBasicInfo.avatar_guid` (5), mapped for 7.2 to 14 and 13, and the
  reply's `basic_info_list` maps to 10. `expedition.rs` reads the list (`requested_starts`) and
  starts each entry with the official checks (`start_all`), as designed under Expeditions. The
  three new tests failed on `todo!()` stubs first, then pass; the golden test failed before the
  regeneration. The in-game check stays unticked.
- [11-23-2026] (16:45:00) 009 remap from a runtime trace: the 7.2 client sends
  `AvatarExtraLevelUpgradeReq` as 3595 with `avatar_guid` at 12 (and the row's from-level at 7,
  which base lacks), not 25701 as the static read above said; 25701 belongs to the star-up page
  and is unmapped. The handler is unchanged: it reads the avatar's own level, not the sent one.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: an expedition started at a later
  admin clock starts again now on load or on its timer. Test written before the code; failed first
  and passed the gate.
- [11-23-2026] (17:32:59) `fix/game-ingame-r01-r03-fails-2`, lead in-game R01: the 7.2 expedition
  result rows showed `?` because the reward entries' `basic_info` lacked `avatar_guid` (mapped at
  13, never set), and Fischl's and Bennett's Mondstadt -25% was ignored because the shorten ratio
  was not built. Both built as designed under Expeditions (official `startExpedition` and
  `hourToSec`; `ExpeditionBin.shorten_ratio` 5, lock blessed). The extra output proud skills stay
  open. New tests failed on `todo!()` stubs first, then pass. The expedition in-game checks are
  unticked again, since the timer and reward code behind them changed.
- [11-23-2026] (18:05:15) on `feat/world-ability-special-energy`: `props.rs` gains
  `special_energy` and `rebuild_base` puts `MAX_SPECIAL_ENERGY` and `START_SPECIAL_ENERGY` into
  `Base` for a burst whose skill row names a special energy type (017's `AvatarSkillRow` reads
  the three 7.2 scrambled keys, 045). The saved energy (042's `cur_energy`) now holds the gauge for
  these avatars, as official `cur_elem_energy` holds an element's. Test
  `a_special_energy_burst_gives_the_gauge_size_and_the_burst_cost` added, not yet compiled.
- [11-23-2026] (18:55:41) In-game fix agent: an off-field costume change now gets
  `AvatarChangeCostumeNotify` like an on-field one (official `notifyCostumeChange`; the 7.2
  dressing room hung waiting for it), and `scene_weapon` fills the new
  `SceneWeaponInfo.weapon_skin_id` (7.2 field 11), so the field model can show a worn skin after
  scene entry. Tests first in world-scene's `info.rs` and `skin.rs`; the live refresh stays open.
- [11-24-2026] (01:30:00) Design for the handbook Training Guide on
  `fix/feature-achievement-handbook-domains-training` (7.2 client, human report): its button sends
  `BatchGetGameplayRecommendationReq` (7.2 23630, Open Shen name, base command 1791: the shown
  avatar, `reason`, a page value, a bool and one `GetGameplayRecommendationReq` per party avatar,
  each a `type` 3 skill request) and waits for `BatchGetGameplayRecommendationRsp` (9239, base
  1792); unanswered, it drops back to the Paimon menu. The 7.2 reply handler opens the guide only
  when the answer is `SUCC` and its list is not empty, and the echoed `reason` and page value match
  the page that asked; an entry with a retcode set or fewer than three skills falls back to the
  client's own skill order. Official 3.4 has only the single `GetGameplayRecommendationReq`, which
  answers `AVATAR_ID_ERROR` (115) for an avatar without the server's recommendation config
  (`079#gameplay-recommendation-config`). `recommend.rs` answers the batch `SUCC`, echoing the
  avatar, reason, page value and bool, with one entry per request in order: its avatar and `type`,
  `AVATAR_ID_ERROR`, no detail. Unit test on the pure `batch_answer`, seen failing on a `todo!()`
  first; in-game: the guide opens. The single `GetGameplayRecommendationReq` (3515) stays unhandled
  until a 7.2 page is seen sending it.
- [11-24-2026] (07:39:58) On `feat/world-ability-skill-cooldowns` (045 "Skill cooldowns"):
  `AvatarBin.skill_cds` (22) saves each skill cooldown with at least
  `CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME` left as `SkillCdBin { cd_start_ms,
  full_cd_time_list }`; `skill_map` lists the cooling skills from the seam component, and
  `AvatarChangeCostumeReq` success sends `AvatarSkillInfoNotify` with them (official
  `notifySkillInfo`). In-game checks on the `avatar/` entries, unticked.
- [11-24-2026] (09:18:29) On `fix/player-core-skill-info-on-enter`: `notify_skill_info` (official
  `SkillComp::notifySkillInfo`) sends `AvatarSkillInfoNotify` to the avatar's own player; the
  game seam runs it for each avatar joining a field, so a scene entry, relogin and team change
  carry the cooldowns the 7.2 client dropped from the login `AvatarDataNotify` (045 "Skill
  cooldowns"). In-game checks on the seam's `avatar.rs` entry, unticked.
- [11-24-2026] (10:22:11) On `fix/player-core-skill-charges-and-costume`: the
  `AvatarChangeCostumeReq` handler raises `PlayerEventKind::CostumeChanged { guid }` instead of
  sending the skill info, so the game sends it after the costume notify and the response (official
  `onAvatarChangeCostumeReq`); `skill_info_notify` is public for the scene init rows (045
  "Skill cooldowns"). In-game check on `fashion.rs`, unticked.
- [11-25-2026] (13:29:34) On `feat/player-avatar-leftovers`: the dead avatar expedition check
  (152, before the traveler refusal, as official) through `WorldAvatarView.life_state`, which the
  game seam fills from world-combat; and `ItemRenameAvatarReq` with official's item rename audit
  switch closed (`check_item_rename`, `rename_with_item`, 017's `renameItemID` and
  `renamePreQuestID`). The audit, its cooldown and the resets stay unbuilt: they need an operator
  channel for the verdict and reset ops and the rename mails of 079#avatar-rename-mails. Tests
  seen failing on `todo!()` stubs first; in-game checks on ACC-269 and ACC-175, unticked.
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: wind gliders (017's
  `AvatarFlycloakRow` and `ITEM_USE_GAIN_FLYCLOAK`, `unlock_flycloak`, `check_wear_flycloak`,
  `wear_flycloak`, the `AvatarWearFlycloakReq` handler, `Wardrobe.flycloaks` and
  `AvatarFashion.flycloak` saved at 3 and 12) with the base and v72 `avatar_guid_list` of the
  three flycloak messages; and the friendship refresh (`ShownFetters`, `refresh_related`, the
  game seam's quest listeners). The response's second 7.2 guid list (field 14) stays unmapped
  until a client run shows it matters. Tests seen failing on `todo!()` stubs first; in-game
  checks on ACC-154 and ACC-161, unticked.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `expedition::on_clock_rewound` moves a running expedition's
  `started` back by `WallClockRewound::back` (agent: keep the time it had left, never grant time;
  official cannot set its clock back) and resends `AvatarExpeditionDataNotify` per owner; the
  rewound timer then finishes it at the new end. Test seen failing first; in-game check under
  ACC-163, not run.
- [11-25-2026] (19:31:07) On `feat/combat-equip-affix-abilities` (CMB-153): `rebuild_equip` now
  writes `EquipAffix` into `GrantedAbilities` and `GrantedTalents` from `equip_affix_grants`, so
  wear, take-off, refinement, artifact upgrades, obtain, the `Spawned` rebuild, trial and mirror
  avatars all refresh it through the existing callers; world-ability's `sync_granted_abilities`
  adds and removes the embryos and sends `AbilityChangeNotify` as for any grant, and the affix
  abilities' `EquipAffixStart` and `GetTeamTotalMaxEnergyToOverridemap` now have something to
  run on. A team change needs nothing more: the grants live on the avatar entity. Not built:
  official `EquipComp::toClient`'s `AvatarInfo.equip_affix_list` (each affix's left cooldown).
  Tests seen failing on a `todo!()` stub first; in-game checks under CMB-153, unticked.
- [11-25-2026] (20:31:25) On `feat/world-env-animal-escape`: `AvatarInfo.equip_affix_list` (official
  `EquipComp::toClient`) is world-ability's new `equip_affix_list`, each affix of
  `AffixCooldowns` still cooling at the owner's player clock with its time left, filled by the
  seam's `world_avatar_fields` before the saved-state branch, so every `AvatarInfo` carries it.
  Not built: official saves the cooldowns (`AvatarBin.avatar_equip_affix_list`, id, passed time
  and cd); `AffixCooldowns` is runtime, so after a relog the list is empty. Tests seen failing on
  a `todo!()` stub first; in-game check under CMB-153, not run.
- [11-25-2026] (21:12:44) On `feat/world-weather-forecast-refresh`: the equip affix cooldowns
  are saved, official `AvatarBin.avatar_equip_affix_list` (`EquipComp::toBin` and `fromBin`):
  `AffixCooldowns` is now an ecs seam component, and `AvatarBin.equip_affix_cds` (23) holds each
  affix still cooling at the save as `EquipAffixCdBin { id, cd_ms, cd_start_ms }`, the start in
  player time as `SkillCdBin` does where official keeps the passed time (the player clock is
  saved and stops offline, so both give the same left time). A relog lists them again in
  `AvatarInfo.equip_affix_list`. Test
  `cooling_equip_affixes_round_trip_and_finished_ones_drop`, seen failing on a `todo!()` stub
  first; in-game check under CMB-153, not run.
- [11-25-2026] (22:23:28) `feat/proto-v72-combat-and-preview-leftovers`: the avatar burst ends with `AvatarPriorityListNotify` (7.2 only, 27330),
  both lists empty; without it the 7.2 crafting bench page never finished its set-up (L12-1).
  Client recovery still open: what the two avatar id lists hold. Burst test updated; in-game
  check under ACC-287, not run.
- [11-26-2026] (06:20:55) On `feat/feature-craft-unlocks-and-env-animal-codex`, ACC-132 checked
  against official 3.4: `onAvatarUpgradeReq` sends the level-up as `AvatarFightPropUpdateNotify`
  (the guarded diff, then `EntityFightPropUpdateNotify` to viewers), not `AvatarFightPropNotify`,
  before `AvatarUpgradeRsp`. Ours already does: the runtime pushes a response after the settle,
  and 042's recalc sends the diff in it. Pinned by the game test
  `a_level_up_settles_its_fight_prop_update_before_any_response` (it passed on the existing code,
  as nothing changed). One difference left to 042: `send_diff` sends the entity notify first,
  official `notifyDiffProp` the avatar notify first. In-game check under ACC-132, not run.
- [11-26-2026] (08:52:00) On `fix/feature-wardrobe-trace-effect-grant` (L16-2): `give 215006`
  answered -1 because 017's `ItemUseOp` had no `ITEM_USE_UNLOCK_AVATAR_TRACE`, so grant
  classified the item as unknown and `unlock_trace_effect` had no caller. All 25 7.2 trace effect
  materials (`MATERIAL_AVATAR_TRACE`) are `useOnGain` with that one op, param 0 their own item id,
  the row's trace effect; 3.4 has no trace effects, so the path is the one this plan designed:
  `ItemUseOp::UnlockAvatarTrace` is an on-gain op of 055's grant step 3, which calls
  `unlock_trace_effect` with param 0 (the wardrobe add and `AvatarGainTraceEffectNotify`); the
  item is never stored. Tests seen failing first; in-game checks under ACC-157 and WLD-38 (rerun),
  not run.
- [11-26-2026] (10:54:02) ACC-132 checked against official 3.4 `onAvatarUpgradeReq`
  (`feat/world-play-energy-charge-seals`): its fight prop update notifies precede
  `AvatarUpgradeRsp`, and ours already do (the runtime settles 042's recalc before queueing the
  response), so no code changed; covered by the existing player-core, world-combat and game
  dispatch tests. In-game check under ACC-132, not run.
- [11-26-2026] (21:02:26) `AvatarExpeditionStartRsp.retcode_list` (base 5000, was `unknown_01`;
  7.2 field 12) recovered from the 7.2 client on `fix/proto-v72-ida-queue-gcg-and-fields` (009).
  ACC-168 is unblocked; filling the list from the refused entries is not built.
- [11-26-2026] (21:24:05) ACC-168 on `feat/feature-gcg-tavern-duel-flags`: `start_all` returns the
  refusals with the started entries and `on_start` puts their retcodes in
  `AvatarExpeditionStartRsp.retcode_list` when any entry started (design under Expeditions).
  Test `a_partly_refused_start_lists_each_refused_entrys_retcode_in_order` seen failing first. In-game
  check under ACC-168, not run.
- [11-26-2026] (23:50:00) ACC-149 on `feat/player-core-avatar-element-change`:
  `AvatarChangeElementTypeReq` is handled as official 3.4 `onAvatarChangeElementTypeReq` (design
  under Traveler elements). `WorldAreaRow` reads `elementType` (Liyue's area 9 is `Rock`). The
  statue's change runs the quest path's `zero_energy` and `change_element`, so the depot notify,
  the ability refresh, the resonance and the watcher event follow as ACC-148. Not built: official
  `changeSkillDepotId` also clears the skill comp and resends `AvatarSkillInfoNotify`; ours keeps
  the old depot's cooldowns and sends no skill info on either path. Tests seen failing on a
  `todo!()` stub first; in-game checks under ACC-149 and QST-156, not run.
- [11-27-2026] (00:58:54) ACC-148 on `fix/player-core-depot-change-skill-reset`: a depot change
  now drops the avatar's `SkillCooldowns` (official `clearSkill`, every skill including the ones
  both depots share) and calls `notify_skill_info` after the depot notify (official
  `notifySkillInfo`, sent only when the new depot lists a cooldown or a charge delta), so the
  statue and quest paths both match official 3.4 `changeSkillDepotId`. Tests seen failing first;
  the in-game check under ACC-149, not run.
- [11-27-2026] (14:51:05) 018 located the special proud skill open keys (`LHFOOPMJHBN`, its
  entries' `FINHFCNILNN` condition type and `HGNPCIHMABD` sub quest ids); nothing reads them, since
  the grant is an open question. The glider pair stays on `FBBOPPGICOK`, the same id either way.
- [11-28-2026] (04:19:56) ACC-156 on `fix/proto-v72-drag-back-and-revise-level`: the use time
  type is `USE_TIME_TYPE_NONE` 0 or `USE_TIME_TYPE_LEY_LINE` 1, and the 7.2 client reads it only to
  pick the ban message of `AvatarChangeWeaponSkinRsp`'s `RET_BAN_WEAPON_SKIN` (0x1508008F0, the
  row's 0x6C equal to 1). It says when a skin may be banned, not when it expires, so the never
  expiring skins are right and no code changed. The notify handler (0x1507FE9B0, per skin
  0x153996660) copies only the low 32 bits of `expire_time` onto the skin's entry; its reader was
  not found (Open questions).
- [11-28-2026] (04:58:34) ACC-156 on `fix/player-avatar-weapon-skin-expire-unit`:
  `WeaponSkinInfo.expire_time` is now 0 instead of AstaPS's year 9999 milliseconds, which the 7.2
  client's 32-bit copy turned into 2081. Official 3.4 sends every expiry in seconds and has no
  weapon skins; 0 for no expiry is an agent pick (Open questions). Of our base `uint64` time
  fields, only this one is not an official 3.4 field. Test
  `the_weapon_skin_data_lists_each_skin_with_its_wearers_and_no_expiry`, seen failing first; the
  in-game check under ACC-156, not run.
- [11-28-2026] (07:40:34) Coverage sweep of the 27 open items against main
  (`docs/plan-sweep-056-033-032`). No item is a GAP, so no code changed.
  - STALE, the 19 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-126 to ACC-169, where their state lives. The list now names the catalogue
    features per file. Two had no catalogue copy and moved there unticked: the four-piece set
    (ACC-142) and five expeditions from rank 36 (ACC-162).
  - DONE, `equip/mod.rs`: trial gear in `trial.rs`
    (`trial_gear_stays_out_of_the_bag_and_off_other_avatars`); 055's upgrades rebuild the
    wearer's equip source directly (`item/weapon.rs` `changed`, `item/relic_upgrade.rs`,
    `refining_a_worn_weapon_grants_the_new_refinement_s_affix_params`; ACC-118's worn weapon
    check ticked), so the react system is dropped.
  - DONE, the depot, fashion, fetter and expedition task's events:
    `an_exp_add_that_moves_the_level_tells_the_watchers_once`,
    `a_costume_change_raises_costume_changed_and_sends_no_skill_info_itself`,
    `each_avatar_sent_out_tells_the_watchers`,
    `an_expedition_the_timer_finishes_tells_the_watchers`.
    STALE, `CostumeObtained` and `FlycloakObtained`: no watcher, quest or feature reads them.
  - DONE, the 11-23 in-game fixes: world-scene `an_off_field_costume_change_sends_one_notify_too`,
    player-core `the_worn_skin_rides_on_the_scene_weapon_until_taken_off` (ACC-153, ACC-266).
  - STALE, "Record the in-game items; run the full gate": the checks live in the catalogue and
    every change runs the gate.
  - BLOCKED, kept open: the platform-exclusive weapon affixes (079 "Platform exclusive weapon
    affixes") and gliders (079 "Platform exclusive gliders", ACC-285); `mirror.rs`'s first caller
    (059's unrecovered `LOCK_MIRROR_AVATAR_TEAM`, 079 "Post-3.4 quest, talk and watcher server
    types"); the rename audit and resets (079 "Avatar rename mails").
- [11-28-2026] (17:05:00) ACC-156 and ACC-158 on `feat/world-ability-client-recovery`, static
  only, nothing built.
  - ACC-158: the 7.2 `AvatarFetterInfo` (`AEKPCHHKBPF`) and `FetterData` (`OJPJBJECJJF`) keep
    3.4's six and three fields with no addition, and no 7.2 message name mentions a pose or a
    photograph, so no pose-only notify was found. The 212 `FETTER_COND_UNLOCK_PHOTOGRAPH_POSE`
    rows each name their own `fetterId` as the param, and each pose item (`useOnGain`) names one
    of them, which fits the fetter list carrying the unlock as any other fetter's state.
    Unproven: the pose page's reader of that state was not found (its rows have no dump token,
    and the 7.2 shop's `ShopGoodsDisablePhotographPoseUnlocked` reason comes from the server).
    Live trace wanted: on a test account, send `AvatarFetterDataNotify` with fetter 10304
    (Amber's `Photo01` pose) in `FETTER_STATE_FINISH`, then open Amber's photo mode pose list;
    if the pose shows unlocked, the fetter list is the whole notify and the human answer's build
    can go ahead.
  - ACC-156: no further trace beyond the 11-27 entry.
- [11-28-2026] (20:21:01) Live trace result, ACC-158 (a runtime trace of the 7.2 client on
  MAIN104-OPT): the server sends uid 12's Amber fetter 10304 in state 1. On the client, the
  avatar data object (`LOPOKBINJOP`) keeps the received `AvatarFetterInfo` at 0x1C8 as is, and
  its `fetter_list` held 10304 at state 1. With Amber on field, photo mode's pose tab (F2) showed
  "Warm Greeting" locked under "Obtained from the Imaginarium Theater". That list entry's state
  was then set to 3 (`FETTER_STATE_FINISH`) in client memory, standing in for an
  `AvatarFetterDataNotify` carrying it, and photo mode reopened: "Warm Greeting" moved into the
  unlocked poses with no lock, and no request was sent. The state was set back to 1 afterwards.
  Conclusion: the pose page reads the unlock straight from the avatar's fetter list; fetter 10304
  in `FETTER_STATE_FINISH` is the whole unlock, so no pose-only notify is needed and the human
  answer's build can go ahead. Shots (session scratch `agents/trace665/`): c1-p6.png (locked),
  c1-p7.png (unlocked after the state change).
- [11-28-2026] (20:03:00) The rename audit, its cooldown and the resets on
  `feat/player-avatar-rename-audit` (q131, "Build it"), as designed under "The rename audit, its
  cooldown and the resets": the item rename parks for a verdict while `[game.audit] url` is set
  and the row carries its fail mail, the cooldown from `CONST_VALUE_AVATAR_RENAME_COOL_DOWM`, the
  verdict, the login auto fail and inappropriate name reset, the operator reset, each mail as
  official, and the operator channel (two offline ops, `RunOp` and the CLI). Agent picks: the
  cooldown slot order (Open questions), the auto fail gated on the item switch, and no audit for
  a row without its fail mail. The mail ids wait on the pack seed (079#avatar-rename-mails).
- [11-28-2026] (23:25:00) Review fixes on `feat/player-avatar-rename-audit`: the login auto fail
  runs whatever the switch and fails at once without the const, the callout's `auto_fail_time`
  is the submit time plus the const's hours, a fail with its mail id gone grants the item back,
  the fail mail is keyed by the rename id and submit time, the login inappropriate name reset
  skips a row without its IP reset mail, and an op that changed nothing parks as rejected.
  Agent picks: the item granted back when the fail mail id is 0 (an audit kept parked would fail
  again at every login), non-applied ops rejected to the dead letters, the reset mails not keyed
  (the window is under the design).
- [11-30-2026] (03:55:00) ACC-150 ticked as built on `feat/ability-runtime-gaps` with CMB-99 (044's
  entry of the same time): `depot_abilities` grants the Cryo groups once the next pack's server
  group file lands; Pyro and Hydro stay without group abilities until
  `079#traveler-pyro-hydro-and-cryo-ability-groups` fills them. In-game check under ACC-150.
- [11-30-2026] (04:21:31) ACC-285 on `feat/account-items-mail`: official `ExclusiveRuleExcelConfig`
  ported as the optional `Server/ExclusiveRule.json` (resources `ExclusiveRuleRow`,
  `AvatarTables::exclusive_object_can_use`, official `isExclusiveObjectCanUse`: an unnamed object
  is usable everywhere, an `EXCLUSIVE_PSN` one only on a PS4 or PS5 login). The game writes the
  login's `PlayerLoginReq.platform_type` (7.2 field 10) as `basic::LoginPlatform` on every login
  and relogin. `check_wear_flycloak` refuses a glider the login's platform may not wear with 169
  after the ownership check, as official `wearFlycloak`, and a `Login` hook puts 140001 back on
  each avatar wearing one, with no notify, as official `FashionComp::onLogin` (the burst carries
  it). The 3.4 rows wait on the next pack (079#platform-exclusive-gliders); the weapon affix
  rows ride along, unread. Tests seen failing first: player-core
  `a_playstation_glider_is_refused_off_playstation_with_169_and_worn_on_it`,
  `a_login_off_playstation_puts_the_default_glider_back_on_silently`; resources
  `only_a_ps4_or_ps5_login_is_admitted_to_a_psn_object`,
  `a_ps_exclusive_glider_is_usable_only_on_a_ps_login_and_an_unruled_one_everywhere`.
- [11-30-2026] (04:28:39) ACC-172 on `feat/account-items-mail`: the trial loadout follows official
  `initTrialConfig` over the trial row's server columns (resources `TrialAvatarRow`'s
  `trialWeaponParamList` and the rest, `TrialAvatarRow::weapon`): the row's own weapon at the
  dynamic level and promote of that level, and per flag its own or the level template's
  artifacts, talents, inherent proud skills (depot open positions, `findProudSkillId(group, 1)`)
  and skill level. A row without the seeded weapon keeps the template path. Not read:
  `trialCoreProudSkillLevel`, which no 3.4 row sets. The seed waits on the next pack
  (079#trial-avatar-loadouts). Tests seen failing first: player-core
  `a_seeded_trial_takes_its_own_weapon_artifacts_talents_proud_skills_and_skill_level`,
  `a_seeded_trial_flagged_for_the_template_takes_it_but_keeps_its_weapon`.
- [11-30-2026] (04:48:41) `feat/account-items-mail` (ACC-156): a worn weapon skin refreshes
  the field weapon on a guess, the client path being unrecovered: `AvatarChangeWeaponSkinReq`
  emits `WeaponSkinChanged` per avatar, and the game's equip seam, deferred past the response,
  renews each field avatar's weapon entity id and sends the weapon slot's
  `AvatarEquipChangeNotify` to the world, as a weapon swap does. Tests seen failing first:
  player-core `a_worn_skin_tells_the_world_once_per_avatar_and_a_refusal_not_at_all`, game
  `a_worn_skin_respawns_the_field_weapon_after_the_response`.
- [11-30-2026] (05:25:02) `feat/account-items-mail` (ACC-158): photograph poses built on the
  human answer of 11-21, the 11-28 live trace having shown no pose notify is needed: the
  `ITEM_USE_UNLOCK_PHOTOGRAPH_POSE` use op (now an on-gain op, so the 212 pose items classify)
  adds the pose to `Wardrobe.photograph_poses`, saved in `AvatarCompBin` (10, lock blessed), and
  rechecks the avatars whose entries name it, so the entry goes to `FETTER_STATE_FINISH` in one
  `AvatarFetterDataNotify`; `FETTER_COND_UNLOCK_PHOTOGRAPH_POSE` is true for an owned pose. Test
  seen failing first: player-core `a_pose_item_unlocks_its_pose_and_finishes_its_entry_once`.
- [11-30-2026] (05:30:14) `feat/account-items-mail` (ACC-177): official 3.4
  `onGetGameplayRecommendationReq` ported over the optional `Server/GameplayRecommendation.json`
  (079#gameplay-recommendation-config): a skill request answers the depot's skill order (empty
  for a depot without one), a reliquary request a slot's main stats, an element reliquary
  request the element's slot, an avatar without a row `AVATAR_ID_ERROR` and a request without a
  detail -1. The single `GetGameplayRecommendationReq` (3515) is now answered as official, and the
  Training Guide batch answers each entry the same way. Not built: the 7.2-only artifact set and
  weapon answers, whose response fields are unknown in base (client recovery). Only the skill
  order reaches the 7.2 client: its reliquary responses map no main stat list, so the encode
  drops the main stats (client recovery). Tests seen failing
  first: player-core `the_batch_answer_echoes_the_request_and_answers_each_avatar_in_order`,
  `a_depot_or_slot_without_config_answers_succ_with_nothing`,
  `a_slot_answers_its_main_props_plain_or_for_its_element`,
  `a_request_without_a_detail_is_refused_with_minus_one`.
- [11-30-2026] `feat/account-items-mail` review fixes (ACC-156, ACC-172, ACC-177): a weapon skin
  request lists each avatar once, however often its guid repeats; the game test, renamed
  `a_worn_skin_respawns_the_field_weapon_after_the_response_and_not_off_the_field`, also pins
  that an avatar off the field gets no `AvatarEquipChangeNotify`. A trial avatar wears its row's
  `specifiedCostumeId` (7.2 client data), as official `initTrialAvatarDefaultWearCostume`; its
  `AvatarReplaceCostume` fallback is not built. New tests pin a templated trial above level 1 and
  a dynamic trial weapon's own level. Known gap: 7.2's traveler depots open two or three inherent
  proud skills where 3.4's open none, so a traveler trial row naming positions unlocks passives
  official 3.4 would not; matching 3.4 needs its depot rows, which the pack does not carry. Tests
  seen failing first: player-core
  `a_worn_skin_tells_the_world_once_per_avatar_and_a_refusal_not_at_all` (a guid listed twice),
  `a_trial_wears_its_rows_specified_costume_and_otherwise_the_default`; the templated, dynamic
  and off-field tests pin code already in and passed at once.
- [11-30-2026] `feat/proto-v72-gaps` (ACC-129): `AddNoGachaAvatarCardNotify`'s `initial_level` and
  `initial_promote_level` reach the 7.2 client at 12 and 2, an agent guess (009, same date); the
  card handler is unchanged and ACC-129 stays open, since the 7.2 card popup reads neither.
  In-game check under PRO-60, not run.
- [11-30-2026] (16:29:49) `feat/client-recovery-protocol-readers` (ACC-177): the 7.2 character
  screen's `GetReliquaryRecommendationReq` (4111) is answered from the avatar's
  `Server/GameplayRecommendation.json` row: with no element, an entry per plain slot in
  `reliquary_response_list` (5 on 9326), each with its main props in config order; with an
  element (the two travelers), an entry per slot of that element in
  `element_reliquary_response_list` (14). An avatar without a row gets the echo alone, `SUCC`, as
  before. The wire numbers are 009's static read of the same date, which also maps the main
  props of 28383's reliquary responses (12 and 13, `main_prop_id` at 9), so the single request's
  answer now carries them too. Sets and weapons stay empty: official 3.4 holds no data for them
  and their 7.2 fields are partly unread (079 "Gameplay recommendation config"). Tests
  `the_character_screen_gets_each_slots_main_props_plain_or_for_its_element` and
  `the_character_screen_gets_an_empty_answer_for_an_avatar_without_a_row`, seen failing on a
  `todo!()` stub. In-game check under ACC-177, not run.
- [12-01-2026] `feat/player-avatar-focus-anim-projector` (ACC-296, ACC-297): `FocusAvatarReq`
  (618) and `AvatarChangeAnimHashReq` (26420) are answered (7543, 22911) as official, as "Focus
  and anim hash" above says: the focus flag saved at `AvatarBin` 24 and sent in `AvatarInfo`, the
  anim hash runtime only in `AvatarInfo` and `SceneAvatarInfo`. Which 7.2 screens send the two
  requests is not recovered. Tests seen failing on `todo!()` stubs: player-core
  `a_focus_change_shows_in_the_avatar_info_and_is_echoed`,
  `an_unknown_guid_is_can_not_find_avatar_with_nothing_echoed`,
  `an_anim_hash_rides_in_the_avatar_info_and_the_scene_info`,
  `a_trial_avatar_takes_an_anim_hash_too`,
  `an_unknown_guid_is_can_not_find_avatar_with_the_guid_echoed`,
  `the_focus_mark_round_trips_and_the_anim_hash_does_not`. In-game checks under ACC-296 and
  ACC-297, not run.
- [12-01-2026] (14:02:11) Client recovery for ACC-177 on `docs/client-recovery-sweep` (009 12-01):
  the 7.2 sets and weapons are now partly placed, with no code change yet. Recovered: the
  request's set and weapon variants (`reliquary_set_request` 802, empty;
  `element_reliquary_set_request` 1929 and `element_weapon_request` 989, each `element_type` 6;
  `weapon_request` 1901, empty), the weapon entry (tier 13, status 11, base `unknown_1` 15) and
  the set entry's `permillage` (2). Still unread: the set entry's two uint32 lists (14, 6) and two
  maps (4, 5) and the reliquary responses' pairs (7 and 9 of two uint32s). The 9326 handler
  caches the sets and both per-slot lists, so the 7.2 pages do read them. Needed once the rest is
  read: base gains the four request variants and a set entry type for both set responses (base's
  element set response holds main prop shares instead), v72 maps them, and the handlers answer
  the variants instead of -1. Data stays 079 "Gameplay recommendation config".

- [12-01-2026] `feat/player-core-recommendation-variants` (ACC-177): `GetGameplayRecommendationReq`'s
  four 7.2 variants are in base and v72 (009, same date) and answered instead of -1. Official
  3.4 has none of them, so they keep its handler's shape (agent pick): an avatar without a row
  stays `AVATAR_ID_ERROR`, any other answer is `SUCC` and the element variants echo the element.
  The weapon requests list the row's new `weapons` in row order (plain: `elementType` 0; element:
  the asked element), each with its tier and `use_weapon_id` and availability left `NONE`, since
  what decides in-bag or forgeable is unread. The set requests answer an empty list: the set
  entry maps only `permillage`, and its set fields stay client recovery, so the pack's client
  table `AvatarRecommendDataExcelConfigData`, which lists set ids per avatar, has no field to
  fill. Data stays 079 "Gameplay recommendation config". Tests seen failing first on a `todo!()`
  stub: player-core `the_set_variants_answer_succ_with_no_sets_and_echo_the_element`,
  `the_weapon_variants_list_the_rows_weapons_plain_or_for_their_element`; resources
  `a_recommendation_row_reads_its_weapons_plain_and_per_element` was written with the serde row it
  reads. Which screen sends the 1901/989 weapon variants is unread (client recovery), so the
  weapons check names the page by its request. In-game checks under ACC-177, not run.
- [12-01-2026] `feat/player-core-team-passive-talents` (ACC-146): `AvatarSkillRow.need_store`
  (017) is read, and with `[game.player] official_cooldown_restore` on (`CooldownRestore`, off by
  default, as the human's CMB-154 decision keeps every cooldown across a relog)
  `skill_cds_from_bin` keeps a saved cooldown only on a skill whose row sets it, as official
  `SkillComp::init` applies its cached `AvatarSkillBin`s (the save still keeps every skill past
  the preserve time, as official `toBin`). 7.2 sets it on ten skills: the revives (Barbara, Qiqi)
  and the 60 s constellation and passive triggers (Hu Tao, Kuki Shinobu, Arlecchino). Tests:
  player-core `official_cooldown_restore_brings_a_saved_cooldown_back_only_on_a_need_store_skill`,
  seen failing on the default before the switch; resources
  `a_skill_row_reads_whether_its_cooldown_is_restored`. The Barbara check is unticked for the code
  change, and a second one runs it with the switch on. In-game checks under ACC-146, not run. Also
  on this branch: `talent_rows` marks official team talents and `team_talents` lists them for
  057's team passives (ACC-298).
- [12-01-2026] `feat/player-core-main-prop-guarantee` (ACC-172): a trial avatar whose row names
  no `specifiedCostumeId` wears its avatar's `AvatarReplaceCostumeExcelConfigData` costume, as
  official `initTrialAvatarDefaultWearCostume` does on every server (it has no internal server
  check); without a row it keeps the default outfit. The table is read optionally. The formal
  avatar's `isDomesticWearByDefault` wear stays unbuilt: official runs it on internal servers
  only. Test seen failing first: player-core
  `a_trial_wears_its_rows_costume_else_its_avatars_replace_costume_else_the_default` (renamed from
  `a_trial_wears_its_rows_specified_costume_and_otherwise_the_default`). In-game check under
  ACC-172, not run.
- [12-01-2026] `feat/player-core-main-prop-guarantee` (ACC-299): extra props are built as
  official `ExtraPropComp`. `UseTargets.player_avatar` (the seam fills it from `ChooseAvatar`,
  official `getPlayerAvatarPtr`) serves the `PLAYER_AVATAR` target, none being
  `CAN_NOT_FIND_AVATAR`; `ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY` raises the row's count on that
  avatar by the used count, capped at `maxCount` (an id without a row adds nothing, the item still
  taken). `AvatarExtraProps` is saved at `AvatarBin` 25 and feeds `PropSource::Extra`: each prop
  `trunc(count * value)` with the count capped at `maxCount`, rebuilt on `Spawned`. The 7.2 items
  121273 to 121275 name rows the 7.2 table lacks (`079#avatar-extra-props`). Tests seen failing
  first on `todo!()` stubs: player-core
  `each_prop_adds_its_value_times_the_count_truncated_and_capped_at_max_count`,
  `an_extra_prop_item_raises_the_hero_s_extra_props_up_to_the_rows_max_count`,
  `extra_props_round_trip_and_rebuild_the_extra_source`; resources
  `an_extra_prop_row_reads_its_props_and_cap_under_the_scrambled_keys`. In-game checks under
  ACC-299, not run.
- [12-01-2026] `feat/player-core-main-prop-guarantee` review fixes (ACC-299, ACC-173): the
  `useOnGain` extra prop items (7.2's 121273 to 121275) are used up on gain on the `ChooseAvatar`
  avatar, as official `autoUseItem`; with no such avatar official keeps them in the bag, here
  they are reported used and add nothing (no born screen skips it). A mirror copies the source's
  `AvatarExtraProps` and rebuilds its `Extra` source, as official `ExtraPropComp::toSnapshot`.
  Tests seen failing first: player-core
  `a_use_on_gain_extra_prop_item_raises_the_hero_s_extra_props_and_stores_nothing`,
  `a_snapshot_carries_the_source_s_extra_props`.
- [12-02-2026] `fix/player-core-promote-hp-team-talents` (ACC-307): a level-up or promotion fills
  a living avatar's current HP (game seam `hp_full_after_level_up`); tests
  `a_level_up_or_a_promotion_fills_a_living_avatar_s_hp`,
  `a_dead_avatar_s_level_up_leaves_it_at_zero_hp`. Extra levels now also count the avatar's
  inherent proud skills and the team talents lent to it (`extra_configs`, `extra_levels_of`), and
  a promotion that moves them sends `ProudSkillExtraLevelNotify` (057, ACC-298). In-game checks
  under ACC-307 and ACC-298, not run.
- [12-03-2026] (02:08:07) Stale line on `docs/stale-plan-and-blocker-lines`, docs only: the
  platform-exclusive glider rules are built in `avatar/fashion.rs` (ACC-285); the task is ticked.
- [12-03-2026] (02:21:04) `feat/player-avatar-exclusive-weapon-affix` (CMB-153): the weapon affix rules of
  `Server/ExclusiveRule.json` are applied as official `calcWeaponEquipAffix`: a weapon an
  `EXCLUSIVE_RULE_WEAPON_AFFIX` row names (11412, 15415) whose platform does not admit this
  login's `platform_type` gets no affixes, so neither their props nor their grants, and keeps its
  base stats (`props.rs` `weapon_affixes`, the platform read through the avatar's player).
  `refresh_weapon_affixes`, a `Login` hook as official `refreshWeaponAffixByLogin`, rebuilds every
  avatar's equipment so a login from another platform moves the passive; `Spawned` runs before
  the login's platform is known. The glider rules line is ticked: `fashion.rs` built them
  (ACC-285). Tests seen failing first on `todo!()` stubs: player-core
  `a_playstation_weapon_keeps_its_base_stats_but_grants_its_passive_only_on_playstation`,
  `a_login_from_another_platform_refreshes_a_playstation_weapon_s_passive`. In-game check under
  CMB-153, not run.
- [12-03-2026] (02:51:59) `feat/player-avatar-exclusive-weapon-affix` review fixes (CMB-153):
  `refresh_weapon_affixes` also rebuilds trial and mirror avatars, which `Spawned` built before
  the login's platform was known, so a PlayStation login restores their exclusive passive too.
  Test seen failing first: player-core
  `a_playstation_login_restores_a_mirror_s_playstation_passive`. In-game check under CMB-153,
  not run.
- [12-03-2026] (12:20:00) On `fix/proto-v72-cmd-id-recovery`, static reading of the 7.2 client
  (009 12-03): `FocusAvatarReq` is sent by the character screen's care toggle (`btnCareAvatar`)
  for the shown character, only when the new flag differs from its `is_focus`; ACC-296's check
  names it. `AvatarChangeAnimHashReq` comes from no screen but from the field avatar's animator
  (a state event and a move component's tick), so ACC-297's check waits on a runtime read of
  which avatar sends it. No server change.
- [12-03-2026] (b263, `feat/player-avatar-duplicate-conversion`, ACC-127, FEA-19) Duplicate
  conversion on official 3.4's `AvatarCardChangeExcelConfig`, as designed in Obtaining:
  `Server/AvatarCardChange.json` (official 3.4's rows and 4.0's one more, 10000082), loaded as
  `AvatarTables::card_changes`; `duplicate_item` became `duplicate_items`, the Stella Fortuna
  first, then the row's items by repeat, the rarity's lowest row standing in for a character
  newer than the table, 7.2's rule without the table. The repeat is counted from
  constellations, not stored (agent pick, above). Tests
  `the_repeat_award_picks_the_range_holding_the_repeat`,
  `a_repeat_past_the_last_range_takes_the_last_items`,
  `a_repeat_no_range_holds_gets_nothing` (resources) and the five `card_change` tests in
  `obtain.rs`; only 063's gacha tests ran against the `todo!()` stub and failed. ACC-127's three checks unticked, as the code behind them
  changed; on a pack with the table the four-star at six gets 5 starglitter. Not built:
  official `findGoodsDisableType`'s `last_talent_item_count`, which greys out a character card in
  a shop once its repeat count passes the constellation item ranges (064).
- [12-05-2026] (07:50:38) `fix/avatar-team-release-audit`: release audit against official 3.4. A
  new avatar stays out of a quest locked team; a costume change is refused in a dungeon (158) and
  while the current avatar fights (128; its `InCombat` stands in for official's monster alert
  count, agent pick); `FETTER_COND_PLAYER_BIRTHDAY` reads the saved `LoginOnBirthday`; team
  friendship and avatar exp go to `team_product_avatars`, trials getting no avatar exp. Each
  test failed against a `todo!()` stub first. Checks of ACC-126, ACC-159, ACC-265 and ACC-336
  recorded unticked, not run.
- [12-05-2026] `fix/avatar-team-release-audit` review fixes: a save from before the birthday
  mark loads it when its birthday mail year is above 0
  (`a_save_from_before_the_mark_with_a_birthday_mail_loads_marked`, failing first); the trial
  and mirror friendship tests put the avatar on the field so `add_team_exp` reaches it;
  `a_trial_avatar_on_the_field_gains_no_avatar_exp` covers the avatar exp filter. Official
  `onSetUpAvatarTeamReq` echoes `avatar_team_guid_list` in its response, so the echo stays.
- [12-06-2026] (11:20:00) Client recovery for ACC-177 on `docs/client-recovery-12-06-5` (static
  read of the 7.2 client; nothing for 079):
  - The set entry of the set responses: field 4 is a map of set id to piece count (4 for a
    one-set combo, 2 each for a two-set combo), field 5 a map of equip type to an entry whose
    field 3 maps each recommended main prop id to 1, field 6 the recommended sub-stat fight prop
    ids, field 2 the `permillage`. Field 14 is a list the client's own builder never fills.
  - The reliquary responses' pair (the lists at 7 and 9): field 7 a sub-stat fight prop id,
    field 12 its weight.
  - The client builds the same entries from its own `AvatarRecommendDataExcelConfigData` (28
    rows, in the pack), so the table fills them: sands (equip 3), goblet (4) and circlet (5) main
    props from their three columns, the flower fixed at prop 2 and the plume at 5; the set combos
    from the combo column; the sub-stat ids and weights (2000, 1500, 1000) from two columns,
    paired only when both lists are the same length. The skill order column (`talents`) is the
    same table's.
  - The 9326 handler caches the entries per avatar and element. Still unread: field 14, which of
    9326's lists at 2 and 8 holds the per-element sets, the weapon entry's availability rule and
    which screen sends the 1901 and 989 weapon variants.
  - Not built: mapping the set entry and pair fields needs base and v72 changes in the protocol
    repository, outside this task (build line in the checklist).
- [12-06-2026] `fix/game-avatar-level-gm` (C22 C-43): `set_level_by_gm` for 034's `avatar level`,
  official GM `BREAK` then `LEVEL` over the bodies `promote` and `extra_level` run after paying,
  now shared. Three tests, seen failing on `todo!()` first.
- [12-09-2026] (04:48:28) `feat/player-core-artifact-set-recommendations` (ACC-176, ACC-177):
  the 7.2 artifact set entry and sub stat weights mapped, the server's set answer left as it was.
  - Recovered (static read of the 7.2 client): 9326 carries the set entries at 8 and the element
    slots at 14 for the two travelers only, and the set entries at 2 and the plain slots at 5 for
    everyone else. The client builds its own set entries and sub stat weights from
    `AvatarRecommendDataExcelConfigData` when the set answer is refused or empty, so a server
    answer built from that table adds nothing, sends `permillage` 0 and may switch the page to its
    server label at 0% usage. Sets with usage figures need server data (079).
  - Set entry: each set id of a combo at 4 (4 pieces for one set, 2 each for two), equip types 1
    to 5 at 5 with their main stat fight prop types at 3 of the inner entry, the sub stat fight
    prop types at 6. Sub stat pair: prop at 7, weight at 12, only when the two columns have the
    same length.
  - Protocol: base gains `GameplayRecommendationEquipMainProps`,
    `GameplayRecommendationSubPropWeight` (`sub_prop_type`, guessed, apart from 7.2's other
    `prop_type`), the set entry's maps and list, the slot responses' `sub_prop_weight_list` and
    9326's two set responses; v72 pins them. Golden test
    `v72_reliquary_recommendation_carries_its_set_entry_and_sub_stat_weights`.
  - Design (orchestrator pick): the set variants and 9326 keep main's answer (no entries, the
    same retcodes), and no slot carries sub stat weights, since both come from the client's own
    table. 9326 now picks the element slots by traveler id instead of by the asked element.
    `the_character_screen_gets_the_plain_slots_for_anyone_but_a_traveler` failed against the old
    choice first. ACC-176's character screen check unticked, re-tickable by packet replay.
