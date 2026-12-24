# Human - Player Items

"Equipment as entities, materials as a map"

"As proposed"

"World / player / features"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Own schema, modelled on official"

"Own resource pack repo"

"Seed server overlay from fan-made data"

"World first"

---

# Agent - Player Items

## Scope

Builds `crates/open-shen-player-core/src/item/`: the material map on the player entity (materials,
furniture and stored currencies), currency debt, weapon and artifact entities, virtual items,
the `grant` and `pay` primitives every feature and 032's transactions call, the official bag
limit checks and reward mail, the store notifies and their order, weapon upgrade, promotion and
refinement, artifact upgrade with its main and sub stat rolls (pure functions with golden tests),
item use as a plan returning `ItemEffect`s, locking, destroying materials with returns, expiring
materials with their delete returns, and the `player-core/items` save tag.

Left to other plans: who wears what and the props and abilities equipment gives
(056_PLAYER_AVATAR, `equip`); resin regeneration and the currency props view (054); applying
world effects of item use, the `UseItemReq` handler and food satiation (032, 042); drop tables and
`drop::roll` (017); the mailbox itself (065, 036); shops, gacha and crafting, which call `grant`
and `pay` (063, 064, 068).

## Depends on

- 054_PLAYER_BASIC: crate skeleton, `PlayerEvent`, `PlayerEventKind`, `emit_player`,
  `basic::next_guid`, `basic::set_prop`, `basic::add_exp`, `basic::add_stamina_limit`,
  `basic::resin::on_changed`, `profile::unlock_name_card`, `profile::unlock_picture`,
  `open_state::set`, `intent` module, `DailyRefresh`.
- 056_PLAYER_AVATAR: `avatar::obtain`, `avatar::add_exp`, `fetter::add_exp`,
  `avatar::add_talent_material`, `fashion::unlock_costume`, `fashion::unlock_flycloak`,
  `avatar::add_extra_prop`, `skin::unlock_weapon_skins`, `skin::unlock_trace_effect`, and
  `EquippedBy` handling in `equip`.
- 057_PLAYER_TEAM_PROGRESS: `ActiveTeam` readers (`team::active_avatars`), `WorldFacts`.
- 020_ECS_CORE: `ids::spawn_object`, `ObjectGuid`, `GuidIndex`, `EquippedBy`, `EquipSummary`,
  `Outbox`, `WorldRng`, `GameData`, `request`. 021: `PersistEntry`, `changed_on_root`,
  `changed_on_objects`, `LoadCx::claim`, `SaveCx::objects`. 015: string tag `player-core/items`.
- 017_RESOURCES_TABLES: `drop::roll`, `reward::items`, `ConstValues`; rows listed under Data.
- 003_TYPES: `ItemId`, `Guid`, `Uid`, `ItemCount { item: ItemId, count: u32 }`,
  `Retcode`, `UnixMillis`, `DropId`, `RewardId`, `FightProp`.
- 008: `open_shen_proto::game::ActionReasonType`, which `item::ActionReason` carries, and
  `check_add_item_exceed_limit_notify::ItemExceedLimitMsgType`.
- 032_GAME_SEAM uses `GrantReason::Interact`; the reason type is `ActionReason` and that value is
  `ActionReasonType::GADGET_INTERACT.into()`. 062, 067 and 069 assume `GrantReason` and a
  `Granted` result; the names here are `ActionReason` and `GrantReport`. 063, 064 and 069 assume
  `item::Cost(pub Vec<ItemCount>)`, defined here; `check_cost` also takes the bare
  `ActionReasonType`.
- 054's `intent.rs`: `SendOverflowMail { uid, items, reason }`, which 065 executes (it picks the
  template from the reason); 065 calls `check_grant` before a claim.
- 015_SAVE_FORMAT offline ops and 035_ADMIN: the `ChargeBack` op (this plan's) that 035's admin
  API appends to put a currency into debt: `player charge-back <uid> <currency item id> <amount>`
  (gRPC `RunOp` with `charge_back`, node `admin.player.chargeback`), appended through
  `R.multi.{part}.offline_op.add` as `ChargeBack { currency, amount, reason: 0 }`.

## Design

### Module layout

```
src/item/mod.rs        register, ItemClass, classify
src/item/stacks.rs     ItemStacks, Stack, Currency, CurrencyDebt, ItemHistory, charge_back
src/item/equipment.rs  Weapon, Reliquary, EquipLock, TrialEquip, spawn_equipment, EquipInit
src/item/grant.rs      grant, grant_or_mail, grant_with_stack_limit, check_grant, check_loose,
                       loose_exceeded
src/item/pay.rs        check_cost, check_equip_cost, CostToken, pay
src/item/limits.rs     BagLimits, capacity checks
src/item/output_limit.rs  ItemLimitRecords, the item output caps check and filter
src/item/notify.rs     StoreBatch, flush_store (react system), flush_item_notifies, item_proto,
                       notify_all
src/item/weapon.rs     weapon upgrade, promote, refine: pure math and handlers
src/item/relic.rs      artifact stat rolls: pure math
src/item/relic_upgrade.rs  artifact upgrade: exp walk and handler
src/item/use_item.rs   UsePlan, check_use, consume, ItemEffect, UseOpClaims, claim_use_op,
                       claim_checked_use_op
src/item/destroy.rs    DestroyMaterialReq, destroy returns
src/item/cooldown.rs   ItemCooldowns
src/item/expire.rs     MaterialDeletes, DeleteReturns, expiry timer, TakeMaterialDeleteReturnReq
src/item/persist.rs    ITEMS entry
```

### Item classes

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemClass {
    Currency(Currency),
    Applied(AppliedVirtual),
    Material,
    Furniture,
    Weapon,
    Reliquary,
    /// A `useOnGain` material: its ops run when it is granted and it is never stored.
    UsedOnGain,
}

/// Item ids 101, 102, 105, 121, 146; `TribeExp` ids are each `TribalReputation.virtualItemId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppliedVirtual { AvatarExp, AdventureExp, FetterExp, HomeExp, GcgExp, TribeExp }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Currency {
    Primogem, Mora, Genesis, RealmCurrency, Resin, LegendaryKey, GcgCoin, RoleCombatCoin,
    MusicGameBookCoin, BeyondCostumeGachaCoin, BeyondCostumeTransCoin,
}

impl Currency {
    pub const ALL: [Self; 11] = [/* ... */];
    /// 201, 202, 203, 204, 106, 107, and the 7.2 card game (205), pose shop (206), music game
    /// book (207) and Beyond exchange (232, 234) coins.
    pub const fn item_id(self) -> ItemId;
    /// Hcoin, Scoin, Mcoin, HomeCoin, Resin, LegendaryKey, GcgCoin, RoleCombatCoin,
    /// MusicGameBookCoin, BeyondCostumeGachaCoin, BeyondCostumeTransCoin.
    pub const fn prop(self) -> PlayerProp;
    pub const fn not_enough(self) -> Retcode;  // HCOIN_NOT_ENOUGH, SCOIN_NOT_ENOUGH, ...
    pub fn from_item(id: ItemId) -> Option<Self>;
    pub fn from_prop(prop: PlayerProp) -> Option<Self>;
}

pub fn classify(pack: &ResourcePack, id: ItemId) -> Option<ItemClass>;
```

`classify` reads `MaterialExcelConfigData.itemType` (`ITEM_VIRTUAL`, `ITEM_MATERIAL`), the weapon,
reliquary and home furniture tables, then the virtual id lists above. An id in no table is `None`.
The virtual id mapping is Grasscutter's `Inventory.addVirtualItem`, checked against the 7.2 rows
for 101 to 107 and 201 to 204 (agent); 146 (Invokation exp, `ITEM_VIRTUAL` in 7.2) is the official
`PlayerItemComp::addVirtualItem` case that hands the count to the card game's exp. 319 to 324
(`ITEM_VIRTUAL` in 7.2) are the six Natlan tribes' exp, each tribe's
`TribalReputationExcelConfigData.virtualItemId`; Natlan postdates 3.4, so the mapping is
recovered from the 7.2 data (069). `classify` reads those ids from the pack's `TribalReputation`
rows, which 069 declares, and never hard-codes 319 to 324; a pack without the rows classifies
them as `None`, reported as unknown (step 2 of `grant`). A material with `useOnGain` whose ops are
all `ITEM_USE_GAIN_NAME_CARD`, `ITEM_USE_UNLOCK_PROFILE_PICTURE`, `ITEM_USE_GAIN_AVATAR` or
`ITEM_USE_ADD_WEAPON_SKIN`, `ITEM_USE_UNLOCK_AVATAR_TRACE`, `ITEM_USE_UNLOCK_CODEX`,
`ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY` (on the `ChooseAvatar` avatar), `ITEM_USE_OPEN_RANDOM_CHEST`,
`ITEM_USE_ADD_PHLOGISTON` or one of the four
`ITEM_USE_GAIN_GCG_*` (card, face, back, field) is `UsedOnGain` (054, 056, 067, 074).
So is one of the 7.2-only unlock ops no feature here runs (`ITEM_USE_MUSIC_GAME_BOOK_UNLOCK_THEME`,
`ITEM_USE_UNLOCK_PROFILE_FRAME`, `ITEM_USE_ADD_ALCHEMY_SIM_ITEM`,
`ITEM_USE_UNLOCK_ICE_CREATURE_GADGET`): 3.4 has no handler for them, and its `autoUseItem` still
uses the item and sends `UseItemEvent` while `internalUseItem`'s default does nothing, so the
item is used, `ItemUsed` emitted and nothing stored in the bag (ACC-344). Its id joins the
player's saved `UsedUnlocks` set (orchestrator, 12-06), so the goods' buy limit 1 or a one-time
reward spent now is not lost: the feature that applies the unlock later reads the set (the item's
param 0 names the theme, frame or gadget). Nothing is sent. What each unlocks and the notify the
7.2 client reads it from is client recovery (none of their messages is in the 7.2 dump).
One with any other op still classifies as `None` (agent): the checks refuse it with `FAIL` and
`grant` reports it unknown, rather than storing what official applies. So does a chest whose
drop, param 0, no drop table has, so a buy or claim of it charges nothing (31 7.2 chests;
`079#on-gain-chest-drops`).

#### Virtual items by storage

Every `ITEM_VIRTUAL` row of the 7.2 pack falls in one of these groups, by how official stores it
(3.4 `PlayerItemComp::addVirtualItem` and `checkAddVirtualItem`; the 7.2 client's `PropType` for
the later ones). A pack test (`every_7_2_virtual_item_classifies_or_is_listed_as_unhandled`) pins
the refused ones to the lists below, so a new row or a new class shows.

- Player props (`Currency`): 106, 107 and 201 to 205, stored in the material map and sent as
  their prop. 207, the music game book coin (the 7.2 shop type `SHOP_TYPE_MUSIC_GAME_BOOK` 2200
  is priced in it alone), is `Currency::MusicGameBookCoin` on the 7.1 and 7.2 client's
  `PROP_PLAYER_MUSIC_GAME_BOOK_COIN` (10058), with `MUSIC_GAME_BOOK_COIN_NOT_ENOUGH` (1652) and
  `MUSIC_GAME_BOOK_COIN_EXCEED_LIMIT` (1651). The client's `PropType` has no wait-sub prop for
  it, so it carries no debt, as Resin; it has no cap below `u32` (client recovery, not 3.4).
  The Beyond exchange coins (they price shop 103000) are `Currency::BeyondCostumeGachaCoin` (232,
  `PROP_PLAYER_BEYOND_COSTUME_GACHA_COIN` 10065) and `Currency::BeyondCostumeTransCoin` (234,
  `PROP_PLAYER_BEYOND_COSTUME_TRANS_COIN` 10061), each owing on its `PROP_PLAYER_BEYOND_WAIT_SUB_*`
  prop (10066, 10062), with the 7.2 client's `RET_BEYOND_COSTUME_GACHA_COIN_*` (16013, 16014) and
  `RET_BEYOND_COSTUME_TRANS_COIN_*` (16019, 16020), which base `retcode.proto` lacks; no cap below
  `u32`. 206, the pose shop coin (shop type `SHOP_TYPE_NPC_WOLF_POSE` 2100 is priced in it alone;
  the Theater's season rewards 700111 to 700173, twelve rows, grant one each), is
  `Currency::RoleCombatCoin` on `PROP_PLAYER_ROLE_COMBAT_COIN` (10053), with
  `ROLE_COMBAT_COIN_NOT_ENOUGH` (1603) and `ROLE_COMBAT_COIN_EXCEED_LIMIT` (1602). The Theater's run
  coin is not on that prop (082 open question 5). Its neighbours 10052 and 10054 are other props, so
  there is no wait-sub prop and no debt; no cap below `u32`. The mapping is the 7.2 client's virtual
  item count lookup (below).
- Applied on gain (`AppliedVirtual`): the exps (101, 102, 105, 121, 146), the reputation exps
  (city rows' `virtualItemId`, 314 to 318) and the tribe exps (`TribeExp`, the
  `TribalReputation` rows' `virtualItemId`, 319 to 324 in 7.2), each emitting `ItemsObtained`
  for its feature.
- An activity's own counter (official `addActivityCoin`, `addActivityGeneralCoin` and each
  activity's `add*`): the ones a kind keeps (114, 119, 122, 129, 130, 132 to 134, 147 to 150,
  109, 110) and the `ActivityCoins` ones (062), 168 among them (assumption, below), and the
  Lantern Rite coins A to C (137 to 139, official `LanternRiteActivity`'s, owned by the 2402
  kind; 138 was refused until a bundle roll held it, 12-06). The rest
  stay refused: official refuses each while its activity is absent, and no kind on main keeps
  them: 111 to 113, 116, 118, 120, 124 to 126, 131, 135, 136, 140, 141, 143 to 145, 153,
  and 117 (the mechanicus comp's coin).
- Refused by official 3.4 itself, so refused here: 108 (aster progress), 123, 142, 155 and 156
  (no `addVirtualItem` case).
- Post-3.4 with no storage built, refused: 157 to 167, 169 to 189, 191 to 200, 231, 233, 235 to 245 (the other Beyond
  coins, below) and 401 to 407. 168, the coin of the treasure hunt V4 activity (5174's
  `activityCoinIdList`, priced by shop 1041), is an `ActivityCoins` coin: official 3.4 has no
  such activity, and the 7.2 client's lookup reads 168 through its activity module, as it reads
  190 (assumption banked 12-05).

The 7.2 client's virtual item count lookup (`JCADOHBKLOC.LHPFBPGDCLG`, 0x148450A90) reads a
`PropType` for 201 (10015), 202 (10016), 203 (10025), 204 (10042), 205 (10045), 106 (10020), 107
(10027), 206 (10053, `PROP_PLAYER_ROLE_COMBAT_COIN`), 207 (10058), 231 (10063, `BEYOND_MCOIN`),
232 (10065, `BEYOND_COSTUME_GACHA_COIN`), 233 (10069, `BEYOND_ATTENDANCE_COIN`), 234 (10061,
`BEYOND_COSTUME_TRANS_COIN`), 236 (10067, `BEYOND_COSTUME_GACHA_FREE_COIN`), 241 (10076,
`BEYOND_DLC_COIN`), 242 (10078, `BEYOND_DLC_FREE_COIN`) and 244 (10082, `BEYOND_FREE_MCOIN`);
the activity coins (122, 130, 137 to 139, 145, 153, 160 to 163, 166 to 168, 170, 171, 174, 176,
179, 182, 190, 197) through the activity module, the rest through a general count. Only 232 and
234 are built of the Beyond ones: the others price nothing the server sells yet.

### The material map (`stacks.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemStacks {
    stacks: BTreeMap<ItemId, Stack>,
    by_guid: HashMap<Guid, ItemId>,   // runtime index, rebuilt by load
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack { pub guid: Guid, pub count: u32 }

impl ItemStacks {
    pub fn count(&self, id: ItemId) -> u32;
    pub fn stack(&self, id: ItemId) -> Option<Stack>;
    pub fn item_by_guid(&self, guid: Guid) -> Option<ItemId>;
    pub fn iter(&self) -> impl Iterator<Item = (ItemId, Stack)> + '_;
    pub fn kinds(&self, class: StackClass, pack: &ResourcePack) -> usize;
    pub(crate) fn add(&mut self, id: ItemId, count: u32, guid: impl FnOnce() -> Guid) -> Change;
    pub(crate) fn sub(&mut self, id: ItemId, count: u32) -> Change;   // removes at 0
}

/// Shorthand for callers outside player-core: `ItemStacks::count` of the player.
pub fn count(world: &World, player: Entity, item: ItemId) -> u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change { Added { guid: Guid, new: bool }, Updated { guid: Guid }, Removed { guid: Guid } }

/// Every item id ever obtained; drives `ItemHint.is_new`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemHistory(BTreeSet<ItemId>);
```

- One map holds materials, furniture and the seven currencies (human: one map component). A stack
  gets a guid from 054's `next_guid` when it first appears and loses it at count 0, because the
  client addresses materials by guid (`UseItemReq.guid`, `DestroyMaterialReq`). Currencies get
  guids too, which are never sent (agent: one code path).
- Mutations are crate-private; everything outside goes through `grant` and `pay`.
- Counts are `u32`. A currency can still sit below zero, as the official server allows after a
  refund: the debt is kept apart (below), so the stored count never goes negative.

```rust
/// The official `wait_sub_*`: what is owed per currency. The real balance is `count - debt`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CurrencyDebt(BTreeMap<Currency, u32>);

impl Currency {
    /// Hcoin, Scoin, Mcoin, HomeCoin, GcgCoin carry debt; Resin and LegendaryKey never do.
    pub const fn debt_prop(self) -> Option<PlayerProp>;
}
/// Signed balance: stored count minus debt.
pub fn real_balance(world: &World, player: Entity, currency: Currency) -> i64;
/// Takes `amount` even past zero: the count drops to 0 and the rest becomes debt.
pub fn charge_back(world: &mut World, player: Entity, currency: Currency, amount: u32)
    -> Result<(), ChargeBackError>;
pub enum ChargeBackError { NoDebt(Currency), DebtOverflow(Currency) }
```

- `charge_back` is the official `subHcoinNegative` for each debt currency: a currency whose
  `Currency::debt_prop` is `None` is `NoDebt`, a debt that would pass `u32::MAX` is
  `DebtOverflow` and changes nothing (official logs "overflow" and returns -1); otherwise the held
  count pays first, the rest is added to the debt, and the currency prop and the debt prop are
  queued for the round's `PlayerPropNotify`. No event and no reason (agent: official sends only
  the prop notify, so the op's `reason` is not read and the signature takes none). It runs from
  the `ChargeBack { currency, amount, reason }` offline op (015), whose handler is the game's
  `save/offline.rs` `charge_back`, registered by `GameBuilder::stock` next to `AuditResult`: an
  item id that is no currency, or a currency that carries no debt (whatever the `amount`), or a
  refused `charge_back`, parks the op; otherwise an `amount` of 0 applies and changes nothing, as
  official `subCoinNegativeOp` skips a zero. 035's admin API
  appends it (refunds, and recharge reversals once 064 has any) with `reason` 0.
- A grant of a currency in debt repays the debt first and adds only the rest to the count
  (official `addHcoin`). The grant still reports and hints the whole count, and its cap check
  stays on the stored count before the repayment, as official checks `hcoin_ + add` first.
- `check_cost` refuses a currency with any debt, whatever count is held (official
  `checkSubScoin` and its kin), with the currency's not enough retcode.
- Every debt change queues the currency's debt prop (`WaitSubHcoin` and the rest, 054) next to
  the currency's own prop.

### Equipment entities (`equipment.rs`)

```rust
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Weapon { pub item_id: ItemId, pub level: u32, pub exp: u32, pub promote_level: u32,
    pub refinement: u32 }   // refinement 0..=4, shown as rank 1..=5

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Reliquary { pub item_id: ItemId, pub level: u32, pub exp: u32, pub main_prop: u32,
    pub append_props: Vec<u32> }   // level starts at 1 (+0); append ids repeat on upgrade

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipLock { #[default] Unlocked, Locked }

/// Trial gear spawned for a trial avatar: not in the bag, not saved by this tag (056 owns it).
#[derive(Component, Clone, Copy, Debug)]
pub struct TrialEquip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipInit {
    Weapon { level: u32, promote_level: u32, refinement: u32 },
    /// Main and sub stats rolled from the row's depots.
    Reliquary { level: u32 },
}
impl EquipInit {
    pub const NEW_WEAPON: Self;      // level 1, promote 0, refinement 0
    pub const NEW_RELIQUARY: Self;   // level 1
}

pub(super) fn spawn_equipment(world: &mut World, player: Entity, item_id: ItemId,
    init: EquipInit) -> Result<Entity, ItemError>;
```

Fixed main and sub stats (`Reliquary { level, main_prop: MainProp, append_props: AppendInit }`
with `MainProp { Roll, Fixed(u32) }` and `AppendInit { Roll, Fixed(Vec<u32>) }`, for trials,
admin and fixed-prop rewards) are not built: no caller exists before 056's trial gear (M4), which
adds them with its first use.

An equipment entity is `ChildOf(player)` through 020's `spawn_object` with a guid from
`next_guid`, plus `Weapon` or `Reliquary`, `EquipLock`, and 020's `EquipSummary`. On first
create, official `Equip::init` locks a weapon or relic whose `initialLockState` is 1, or 2 while
the player's `IS_AUTO_UNLOCK_SPECIFIC_EQUIP` prop is 0 (its default). A react system in
`Phase::Player` rewrites `EquipSummary` (item id, level, promote, refinement, affixes) on
`Changed<Weapon>` or `Changed<Reliquary>`; `EquippedBy` and `Equipment` are written only by 056.

```rust
#[derive(Debug, thiserror::Error)]
pub enum ItemError {
    #[error("item {0} has no weapon or artifact row")]
    Unknown(ItemId),
    /// `classify` refuses these first, so only a direct `grant_equipment` reaches it.
    #[error("artifact {0} cannot roll its stats from the pack's weights")]
    Unrollable(ItemId),
    #[error("no guid left")]
    NoGuid,
    #[error(transparent)]
    Id(#[from] IdError),
}
```

### Granting (`grant.rs`)

The official item component adds without checking and leaves the bag check to the caller
(`PlayerItemComp::addItemBatch`, `checkAddItemBatch`, `checkFrontLooseAddItemBatch`,
`grantRewardsOrSendMail`, `addItemBatchWithStackLimit`). The functions here are those, one to one.

```rust
/// Official `ActionReason`, the fields this crate reads; `new` takes the official defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionReason {
    pub reason_type: ActionReasonType,
    pub is_show_check_add_item_exceed_limit_notify: bool,
    pub item_exceed_msg_type: ItemExceedLimitMsgType,
    /// The output caps the grant counts against (output caps below); `NONE` caps nothing.
    pub item_limit: ItemLimitType,
}
impl ActionReason {
    /// Shown, with the default message type, as the official constructor sets them.
    pub const fn new(reason_type: ActionReasonType) -> Self;
    /// Official `ActionReason(reason, limit_type)`.
    pub const fn limited(reason_type: ActionReasonType, item_limit: ItemLimitType) -> Self;
}
impl From<ActionReasonType> for ActionReason;

/// Adds all but lines past an output cap; bag limits are not checked. Unknown ids are reported.
pub fn grant(world: &mut World, player: Entity, items: &[ItemCount], reason: ActionReason)
    -> GrantReport;
/// Past every bag limit; a weapon at its given level, or an artifact with rolled stats.
pub fn grant_equipment(world: &mut World, player: Entity, item_id: ItemId, init: EquipInit)
    -> GrantReport;
/// Strict: an exceed code when anything would pass a soft limit, stack limit or cap; else `FAIL`
/// for an id with no item row, Genesis, home exp or `VirtualFurnitrue` furniture.
pub fn check_grant(world: &mut World, player: Entity, items: &[ItemCount], reason: ActionReason)
    -> Result<(), Retcode>;
/// Loose: `ITEM_EXCEED_LIMIT` only when a store the batch needs is already at its soft limit;
/// `FAIL` for an id with no item row.
pub fn check_loose(world: &mut World, player: Entity, items: &[ItemCount], reason: ActionReason)
    -> Result<(), Retcode>;
/// `check_loose`'s sets with no notify, empty when the batch fits; `FAIL` for an unknown id.
pub fn loose_exceeded(world: &World, player: Entity, items: &[ItemCount])
    -> Result<Exceeded, Retcode>;
/// The notify's two sets: item ids past their `stackLimit`, full stores' `ItemType` codes.
pub struct Exceeded { pub items: BTreeSet<ItemId>, pub stores: BTreeSet<u32> }
/// Rewards: the whole batch to the bag when `check_grant` passes, else the whole batch to mail.
pub fn grant_or_mail(world: &mut World, player: Entity, items: &[ItemCount],
    reason: ActionReason) -> GrantOrMail;
/// Official `addMcoin`, recharge only: debt first, then the balance; props notify, no hint.
pub fn add_mcoin(world: &mut World, player: Entity, count: u32);
/// Clips each material and furniture line to its `stackLimit` left first; the excess is lost.
pub fn grant_with_stack_limit(world: &mut World, player: Entity, items: &[ItemCount],
    reason: ActionReason) -> GrantReport;
/// The count of `item` that still fits under its soft limit, stack limit or currency cap; 0 for an
/// id `check_grant` refuses.
pub fn room_for(world: &World, player: Entity, item: ItemId) -> u32;

#[derive(Debug, Default, PartialEq)]
pub struct GrantReport {
    pub obtained: Vec<ObtainedItem>,
    /// Past a hard limit: logged and gone, as the official store drops them.
    pub lost: Vec<ItemCount>,
    pub unknown: Vec<ItemId>,
}

#[derive(Debug, PartialEq)]
pub enum GrantOrMail { Granted(GrantReport), Mailed }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObtainedItem {
    pub item_id: ItemId,
    pub count: u32,
    pub guid: Option<Guid>,
    pub new: bool,
    /// Official `AddItemResult.is_by_overflow_transform`.
    pub by_overflow_transform: bool,
}
```

Which check a caller uses is the caller's choice, by the official call site of the same feature:
`check_grant` before anything the player pays for or claims (shops, crafting, exchanges, mail
claims, upgrade returns, gathering as official `GatherComp`), `grant_or_mail` for rewards that
already left their source (quests, dungeon passes, level and promote rewards, achievements),
`check_loose` for world pickups (monster and gadget drops, chests, statues and boss chests),
`grant_with_stack_limit` where the official code clips (the stack limit variants of drops and
rewards). It follows official `addItemBatchWithStackLimit` line by line against the held count:
a material with a nonzero `stackLimit` or any furniture (a `stackLimit` of 0 included) is cut to
the room left, a line with no room is dropped, the cut part goes into `GrantReport.lost`, and the
rest goes through `grant`. Official `Scene::dropItem` adds each chest bag line with it on its own,
so the seam calls it once per line. Each plan names its check at the call site; 032's transactions run the check before the pay step.

`grant`, per call:

1. Merge equal ids, keeping first-appearance order; drop zero counts. A sum past the `u32` range
   is split off and lost (`check_grant` refuses it, `check_cost` fails it, mail carries it whole).
   A target entity with no `PlayerUid` gets nothing and an `error!`.
2. `classify` each; `None` goes to `unknown` with a throttled `warn!`.
3. `UsedOnGain` is not stored: as official `autoUseItem`, each op runs once per line (name card,
   profile picture, avatar card through 056's `gain_from_card` with the grant's reason, weapon
   skins through 056's `skin::unlock_weapon_skins`; a book's `ITEM_USE_UNLOCK_CODEX` runs nothing
   here, since 067 records its `BooksCodex` entry, param 0, on the `ItemUsed` below, as official
   `internalUseItem` calls `recordBooksCodex`; the `ITEM_USE_GAIN_GCG_*` ops likewise run in
   074 on that `ItemUsed`, as official `internalUseItem` calls `GCGDeckSystem`;
   `ITEM_USE_OPEN_RANDOM_CHEST` rolls its drop, param 0, the used count times at the player's
   level under `ActionReason(reason, ITEM_LIMIT_RANDOM_CHEST)` and adds the roll, less what that
   limit's output cap forbids, to the same grant and report, as official `internalUseItem` runs
   `DropUtils::dropItems` then `addItemBatch` (a failed roll gives nothing, logged; 7.2's 101689
   and the other on-gain chests; a chest nested past 8 deep gives nothing, logged, so a pack drop
   cycle stops where official has no cap); `ITEM_USE_ADD_PHLOGISTON` adds param 0 times the used count to
   the `CurPhlogiston` prop, never past the 7.2 const `CONST_VALUE_PLAYER_PHLOGISTON_LIMIT` (100;
   0 without the row, so nothing is added), as 3.4 has no phlogiston: the 7.2 const is the
   source, the multiply by the count follows the energy ops; the game seam's `phlogiston.rs`
   shows the prop on the owner's team entity, where the 7.2 bar reads it; the client's spend,
   ability invoke argument 135 `AbilityMixinChangePhlogiston` with no payload field, runs the
   site's `ChangePhlogistonMixin`: `interval` (0.3 s unless set) times `speed` off under `Cost`,
   onto it under `Add`, `speed` itself under `Set`, clamped to 0..the limit, the prop rounded up
   and the exact value shown, never below 0; a `ChangePhlogiston` action site invoked moves it by
   its `value` the same way), and
   the line is used up to 1 for a `MATERIAL_AVATAR` card, then up to the row's `stackLimit`:
   `ItemUsed { item, count }` and the obtained report carry the used count. Official
   `autoUseItem` stores the remainder in the bag; here it is logged and reported lost (agent:
   nothing stores a `useOnGain` item yet, so the checks and `room_for` leave it no room). The
   other on-gain ops (costume, flycloak, trace effect, talent material) are unbuilt
   and their materials stay `None` (step 2); `UseOpOnGain { item_id, op, params, count }`, which 066 and 074
   assume for ops only a leaf understands, is not built either.
4. `Applied`: `AdventureExp` calls `basic::add_exp` with the grant's reason, as official
   `addVirtualItem` case 102 calls `PlayerBasicComp::addExp`. Its `ExpOutcome.converted` is
   added inside the same grant with `OVERFLOW_TRANSFORM`, so a transform result never transforms
   again, and marked `by_overflow_transform` (official `internalCheckAndModifyOverflowedExp`
   runs a nested `addItemBatch` that sends no hint of its own); then item 102 is reported with
   `ExpOutcome.absorbed`, or not at all when every point spilled. `AvatarExp` and `FetterExp` give the full
   amount to each avatar of the active team (`team::active_avatars`, official
   `getMyAvatarGuidSetForTeamProduct`) and report the whole count as obtained, as official
   `addVirtualItem` cases 101 and 105 do; avatar exp through 056's `avatar::add_exp`, fetter exp
   multiplied by `CONST_VALUE_MULTI_PLAY_FETTER_EXP_RATIO` while in co-op but not the host alone,
   with one or two of the player's avatars on the field (official `getCurMultiPlayFetterExpRatio`); `GcgExp` emits
   `ItemsObtained` only (074 applies it, as the official `addVirtualItem` case 146 calls
   `PlayerGCGComp::addExp`); `TribeExp` likewise emits `ItemsObtained` only (069's `tribal`
   adds it to the tribe whose `virtualItemId` it is). `HomeExp` (121) is lost with a `warn!`:
   official `addVirtualItem` refuses it ("cannot add home exp by virtual item"), so 052 gets home
   exp from its own sources, never through `grant`.
5. `Currency`: repays debt first, then adds; Resin is capped at `ResinRules.hard_max` and calls
   `resin::on_changed`; any other currency refuses only a `u32` overflow (official
   `checkAddScoin`, `SCOIN_EXCEED_LIMIT` and the like), which is reported as lost. Legendary Key
   (107) is added past its limit too: official `addLegendaryKey` refuses only a `u32` overflow,
   and only the checks read the limit (below). Genesis (203) is lost with a
   `warn!`, as official `addVirtualItem` refuses Mcoin, and `check_grant` refuses it first, so a
   reward holding it is mailed; recharge (064) adds it through `add_mcoin` (official `addMcoin`:
   debt repaid first, the rest added up to the `u32` range, the props notify only, no hint and no
   `ItemsObtained`).
6. `Material`, `Furniture`: a material is added whole and a count past `stackLimit` is kept and
   logged, as official `Material::addCount` does. Furniture added to a held stack is clipped at
   `stackLimit` with a `warn!`, as official `Furniture::merge` calls `addCount`, which sets
   `min(held + count, stackLimit)`. Only a single new line keeps a count past `stackLimit`, as
   official `createItemBatch` sets it unclipped: furniture lines are not merged, since official
   `addItemBatch` merges nothing, so a later line for the same id clips as a held stack. Either
   way the whole count is obtained (hint, event) and a store change is sent, as official
   `AddItemResult.add_count` is the unclipped request. A new kind past the hard kind limit is
   lost.
7. `Weapon`, `Reliquary`: one entity per count (`EquipInit` defaults: level 1, promote 0,
   refinement 0, rolled main and append props); past the hard limit the rest is lost.
8. Record the changes in the runtime `StoreBatch` component; emit `ItemsObtained { items, reason }`
   once; note any expiring material's batch (expire below).

`check_grant` is all or nothing over the batch: a material past `stackLimit`, a new material or
furniture kind past its soft kind limit or equipment past its soft count refuses the whole batch
with `ITEM_EXCEED_LIMIT`; a currency past its cap (Resin's `hard_max`, Legendary Key's
`LegendaryKeyLimit`, the `u32` range for the rest) refuses it with the currency's own code, as
official `checkAddVirtualItem` passes it up
(`Currency::exceed_limit`: `HCOIN_EXCEED_LIMIT` 626, `SCOIN_EXCEED_LIMIT` 627,
`MCOIN_EXCEED_LIMIT` 656, `HOME_COIN_EXCEED_LIMIT` 9724, `RESIN_EXCEED_LIMIT` 661,
`LEGENDARY_KEY_EXCEED_LIMIT` 8002, and the 7.2 `GCG_COIN_EXCEED_LIMIT` 12101 for the card game
coin, which 3.4 lacks); any other sum past the `u32` range refuses it with `ITEM_EXCEED_LIMIT`.
An id with no item row, Genesis (203), home exp (121) and furniture whose `specialFurnitureType`
is `VirtualFurnitrue` (46 rows in 7.2) are `FAIL`, as official `checkAddItemBatch`
("findItemConfig failed", "virtual furniture cannot add to bag") and `checkAddVirtualItem` answer
-1; `check_loose` does not ask, as official `checkFrontLooseAddItemBatch`, and refuses virtual
furniture only through its `stackLimit` of 0; an
item `classify` refuses (a `useOnGain` material, an artifact the pack cannot roll) answers the
same, so a batch holding one is refused (a reward is mailed) rather than paid for and lost.
`check_loose` refuses only when a needed store is already at its soft limit before the grant (a
new material kind with material kinds at the limit, any weapon with weapons at the limit, and so
on) or a material is already at its `stackLimit`; anything less is granted whole, even past the
soft limit. It fails an id with no item row (official `checkFrontLooseAddItemBatch` answers -1)
and passes every virtual item, Genesis included. A store refusal of either check (never a
currency code or `FAIL`) sends `CheckAddItemExceedLimitNotify { exceeded_item_list,
exceeded_item_type_list, is_drop, msg_type, reason }` at once, as official
`tryNotifyCheckAddItemExceedLimitNotify` does, when the reason's
`is_show_check_add_item_exceed_limit_notify` is set: `msg_type` is its `item_exceed_msg_type`,
`reason` its type, `is_drop` true only for `check_loose`. `exceeded_item_list` holds the
materials and furniture past their `stackLimit` in id order, never one with `useOnGain`;
`exceeded_item_type_list` the full stores' `ItemType` codes (material 2, reliquary 3, weapon 4,
furniture 6) in code order; nothing is sent when both are empty. Materials, furniture, weapons and
artifacts are the stores built; the 7.2 client's notify has no recovered field for either list. A
non-currency sum past the `u32` range (agent) refuses without the notify, except weapons and
artifacts, which official sums saturating into the equipment count.

`grant_or_mail` checks with the notify off, as official `grantRewardsOrSendMail` clears the flag
on its copy of the reason, and pushes one `SendOverflowMail { uid, items, reason }` (the bare
type) with the whole batch when `check_grant` fails, and nothing reaches the bag; 065 picks the
template from `reason`.

### Paying (`pay.rs`)

```rust
/// Built only by the check functions, so `pay` needs no second validation.
#[derive(Debug)]
pub struct CostToken { player: Entity, lines: Vec<CostLine>, reason: ActionReasonType }

#[derive(Debug)]
enum CostLine { Stack { item_id: ItemId, count: u32 }, Equipment { entity: Entity, guid: Guid } }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost(pub Vec<ItemCount>);

pub fn check_cost(world: &World, player: Entity, cost: &Cost, reason: ActionReasonType)
    -> Result<CostToken, Retcode>;
/// Weapons or artifacts fed or consumed: owned, unlocked, not worn.
pub fn check_equipment_cost(world: &World, player: Entity, guids: &[Guid],
    reason: ActionReasonType) -> Result<CostToken, Retcode>;
impl CostToken { pub fn and(self, other: CostToken) -> CostToken; }
pub fn pay(world: &mut World, token: CostToken);
```

- The reason is the bare type: official `SubItemReason` carries no exceed notify fields.
- Equal ids are summed before checking, so `Cost(vec![(202, 100), (202, 100)])` needs 200.
- A zero count, an applied virtual id or an unknown id is `FAIL`, as official `checkSubItemBatch`
  answers -1 for each (no skipping of zero lines).
- Retcodes: a currency short is `Currency::not_enough`; a material short is
  `ITEM_COUNT_NOT_ENOUGH`; a guid not owned is `ITEM_NOT_EXIST`; locked is `EQUIP_IS_LOCKED`;
  worn is `FAIL` (official `checkSubItemBatch` turns a failed `Equip::checkConsume` into -1); the
  same guid twice is `ITEM_INVALID_USE_COUNT`.
- `pay` subtracts and despawns. Nothing takes the items between check and pay in one world task
  (032; a caller may grant first, as official `GadgetGeneralRewardComp::interact` grants before
  its `subItem`), so a shortfall in `pay` is a bug: it saturates, logs `error!`, and continues.
- A sum past the `u32` range is `FAIL`.
- Emits `ItemsLost { items, reason }` once with what was actually taken (a shortfall lists the
  count held, a missing stack nothing, and nothing taken sends no event), and records removals in
  `StoreBatch`.

### Bag limits (`limits.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit { pub soft: u32, pub hard: u32 }

#[derive(Resource, Clone, Copy, Debug)]
pub struct BagLimits { pub weapons: Limit, pub relics: Limit, pub material_kinds: Limit,
    pub furniture_kinds: Limit, pub weight: u32 }

/// Official `getLegendaryKeyLimit`; `[game.player.bag] legendary_key_limit`, default 3.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegendaryKeyLimit(pub u32);
```

The 7.2 client's const values hold no Legendary Key limit, so it is a setting (answered: "Setting.
Default to 3"): the world preset inserts `LegendaryKeyLimit` from `[game.player.bag]
legendary_key_limit`, and a bare world gets 3. `check_grant` and `room_for` read it, as official
`checkAddLegendaryKey` refuses past it with `LEGENDARY_KEY_EXCEED_LIMIT`; `grant` does not.

The official limits are data, read by `ConstValueExcelConfigMgr`: the soft limit is value 0 of
`CONST_VALUE_MATERIAL_ITEM_LIMIT`, `CONST_VALUE_WEAPON_ITEM_LIMIT`,
`CONST_VALUE_RELIQUARY_ITEM_LIMIT` and `CONST_VALUE_FURNITURE_ITEM_LIMIT`, the hard limit value 1
(`getItemHardLimitByItemType`). The 7.2 values are material kinds 2600 and 3000, weapons 2000
and 2400, artifacts 2700 and 2900, furniture kinds 2600 and 3000; the material row's third value
(2400) has no known meaning and is not read. `[game.player.bag]` overrides any of them, and the
in-game check of the bag screen confirms the client shows the same numbers. Soft limits gate the
checks above; hard limits are where `grant` loses items. `weight` is
`CONST_VALUE_PACK_MAX_WEIGHT` (30000), sent for the bag screen only. Trial and mirror equipment
(`TrialEquip`) is not counted.

### Item output caps (`output_limit.rs`)

Official `ItemLimit`: each `ActionReason` names an `ItemLimitType` (`item_limit`, `NONE` by
default; `ActionReason::limited` is official's two-argument constructor), and the pack's
`ItemTables::item_limits` (the `Server/ItemLimit` and `Server/OutputControlLimit` overlays,
official 3.4 rows, 079 "Item output limits") gives that type its caps per `ItemLimitKey` (official
`ItemIndexKey`: the item type with the item id, or the rank for a weapon or an artifact) and its
refresh.

```rust
/// Official `item_limit_record_map_`: per limit type, what it handed out since its last refresh.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemLimitRecords(pub BTreeMap<ItemLimitType, ItemLimitRecord>);
pub struct ItemLimitRecord { pub last_refresh: UnixMillis, pub counts: HashMap<ItemLimitKey, u32> }
```

- `NONE`, `UNLIMITED`, `GM` and a type with no row are never capped or counted (official
  `isNeedCheckItemLimit`; official's `checkAddItemBatch` refuses an unset type with 649, which
  here is every source not yet given its type, so unset means uncapped (agent)).
- Before each use the record is refreshed as official `refreshItemLimitRecord`: a daily type
  starts again after the region's reset (`DailyRules`), a weekly one after Monday's, a monthly one
  after the first's; `PERSISTENT` and `NONE` never.
- A line is forbidden when its held count plus the line passes twice its cap and its row sets
  `isForbidOutput` (official `checkIsItemLimitValid` then `isCanForbidItemOutput`); a zero-count
  line never is, as official accepts a zero count outright. Past the cap alone official only
  alerts, which is not built.
- `check_grant` first answers `ITEM_EXCEED_OUTPUT_LIMIT` (649) when any line, each alone against
  the record, is forbidden, as official `checkOutputLimitBeforeCheckAddItemBatch`; it counts
  nothing. `check_loose` does not check, as official `checkFrontLooseAddItemBatch`.
- `grant` first runs official `checkOutputLimitAndModifyItemParams`: lines in order, before equal
  ids merge; a forbidden line goes whole to `GrantReport.lost`, every other line under a cap adds
  to the record. Only capped keys are counted, and a type capping nothing keeps no record (agent:
  official counts every key, which nothing reads).
- `grant_or_mail` mails the whole batch on any `check_grant` refusal, 649 included, as official
  `grantRewardsOrSendMail`; `SendOverflowMail` carries the reason's `item_limit`, as official
  `addMailById` stores it on the mail (`MailBody.item_limit_type`), a mail the cap itself
  refused included: official stamps it too, so such a mail is refused under the same cap until
  the type refreshes (never, for a persistent type, so it waits out its expiry). Its claim is
  checked and counted under that type, as official `takeMailAttachment`: 065's `check_claim`
  checks each type's items, summed by item id, strictly under it, then the whole claim under
  `UNLIMITED`, and multi's claim carries the type on its `GrantItems` op, whose executor checks
  the bag alone, then counts the items under the type with `count_output` (every capped line
  counted, none forbidden) and grants them whole, so nothing that passed the claim's check is
  lost (065, 036). The dungeon and tower first pass rewards and the rename audit fail's fallback
  pass theirs to `grant_or_mail`.
- Every drop roll goes through `roll_drop(world, player, drop, count, level, limit)`, official
  `DropUtils::dropItems`: 017's `drop::roll`, then `limit_drop(world, player, items, limit)`,
  official `checkOutputLimitAndModifyItemParamsOnDrop`: the record is refreshed, each line of the
  merged roll is checked alone against it and a forbidden one is left out of the drop, and
  nothing is counted (official counts only in the grant's filter above). A capped line is never
  dropped: no trifle and no bag line for it, the rest of the roll lands as before, and a strict
  bag check after the roll no longer sees it, so it no longer refuses the roll with 649. Each
  caller passes the limit type it grants under, as each official caller builds one reason for
  its `dropItems` and its grant. The daily score reward is the exception: official
  `takeScoreReward` runs `checkGrantDropItems` first, a strict check of the drop's most
  (017's `drop::max_items`, official `max_drop_item_map`), so a line that could be forbidden
  refuses the whole reward with 649 before any roll, and the reward stays taken. It is official
  3.4's only `checkGrantDropItems` caller, so no other grant checks the drop's most; the
  `checkFrontLooseGrantDropItems` callers check bag room by item id alone, never a cap. A trifle
  that dropped while under its cap still meets the grant's filter at its pickup, so one picked up
  after the cap filled is lost then.
- The gacha token items pass `limit_drop` under `GACHA_TOKEN_DROP` (20) before their grant, as
  official `doGacha` rolls the token drop under it and grants under the pull's own reason: the
  type filters and never counts, and `token_item_list` lists what is left. Here the tokens come
  from `Server/GachaTokenDrop` rows, not a drop roll (063).
- Drop row counts (`drop_count.rs`): `roll_drop` runs official `checkAndRecordBeforeDrop` after
  the roll and before `limit_drop`, under every limit type; a `GM` roll skips only the check and
  still counts (official `internalCheckBeforeDrop` passes `GM`, `internalRecordOutputControl`
  does not). The rolled row's
  `everydayLimit`, `historyLimit` and `activityLimit` (017's `DropRow::count_limits`, the pack's
  `Server/DropTable.json` columns, which match the official 3.4 drop trees; newer rows carry
  none, 079 "Item output limits") cap how often it rolls; 0 reads as no cap, since the pack
  writes official's empty column as 0 (agent: 3.4's explicit `0` sits only on inner rows no
  source rolls). A row with no cap is neither checked nor counted
  (`isAllOutputControlConfigUnlimited`).

  ```rust
  /// Official drop `OutputControlRecord` and `activity_output_control_record_map_`.
  #[derive(Component, Clone, Debug, Default, PartialEq)]
  pub struct DropCounts {
      pub daily_refresh: UnixMillis,
      pub daily: HashMap<DropId, u32>,
      pub history: HashMap<DropId, u32>,
      pub activities: HashMap<TypeName<NewActivityType>, ActivityDropCounts>,
  }
  pub struct ActivityDropCounts { pub last_refresh: UnixMillis, pub counts: HashMap<DropId, u32> }
  /// Official `activity_open_time_set_map`, filled by 062's calendar.
  #[derive(Resource)]
  pub struct ActivityBeginTimes(pub HashMap<TypeName<NewActivityType>, BTreeSet<UnixMillis>>);
  ```

  - The daily counts are cleared at the first roll after the region's reset (official
    `isSameDay` with the time offset); the history counts never.
  - The activity counts are kept per activity type: the type whose reward, drop or avatar limit
    type in `Server/NewActivityItemLimit` is the roll's (official
    `checkAndFindActivityTypeByItemLimitType`; a limit type named twice fails the pack), cleared
    at the first roll after one of that type's calendar entries begins (official
    `isCrossActivityBeginTime`: the first begin after the last refresh, reached). 062's
    `apply_calendar` writes every entry's begin into `ActivityBeginTimes`. A roll whose limit
    type names no activity has no activity count.
  - A roll is refused, dropping nothing and counting nothing, when the daily count plus the
    rolls passes twice `everydayLimit`, the history count passes `historyLimit`, or the activity
    count passes twice `activityLimit` (official `internalCheckOutputLimit`, doubled for daily
    and activity); past the single daily or activity cap official only alerts. Otherwise the
    rolls add to all three counts. A sum past `u32` refuses too. A refused roll is an error,
    `RollError::Refused`, beside a broken drop's `RollError::Drop`, as official `dropItems` fails
    with `RET_FAIL` for both, and every caller handles it as it handles a broken drop: a common
    chest refuses the interaction with `FAIL` before its key is paid and stays closed (official
    `ChestComp::interact`), as do statues, blossom, boss and ley line chests; expeditions, the
    forge, combining, compounds and the strongbox answer `FAIL` before anything is paid or taken;
    a used chest material is used up and adds nothing (official `internalUseItem`); monsters,
    trees, fishing, captures, daily tasks, blossom bags, group link bundles and activity drops
    grant nothing (official `getWidgetQuickHitTreeOutput` ignores `grantDropItems`'s result).
  - Refusing needs official `getIsOutputControlCanForbid`, `CONST_VALUE_OUTPUT_CONTROL_SWITCH`,
    1 in 3.4 and 7.2 (agent: the getter is inlined in the 3.4 sources; it pairs with that
    constant as `getIsOutputLimitCanForbid` with `CONST_VALUE_OUTPUT_LIMIT_SWITCH`). Its first
    slot is read on each check: when it is missing or 0, a drop roll, a reward or a limit type
    output that the counts or the source type refuse is kept and counted as a passing one, as
    official `checkAndRecordBeforeDrop`, `checkAndRecordBeforeReward` and
    `checkAndRecordItemLimitOutputCount` do, and a reward with no row is kept uncounted.
- Total obtain count (`obtain_total.rs`): official
  `checkAndModifyTotalObtainCountAndModifyItemCount`, first in both filters, under every limit
  type but `GM`. A material (`ITEM_MATERIAL`) or weapon whose row sets `globalItemLimit` (client
  excel; 1,761 7.2 materials and one weapon; no 3.4 or 7.2 furniture row sets one) is cut to
  what the limit leaves of `ObtainTotals` (official `item_total_obtain_count_map_`, item id to
  count), a line left with nothing dropped. `limit_output` adds what it keeps to the total before
  the caps filter, as official, and the cut part goes to `GrantReport.lost`; `limit_drop` cuts
  without counting (official `is_by_drop`), so a dropped item counts at its grant or pickup.
  Currencies and applied virtual items are never looked up, so a pack without the weapon tables
  still grants them. Saves from before the total start with no totals, so an item already owned
  can be obtained once more up to its limit (agent: no migration).
- GM grants: official `PlayerGmComp` builds every reason as (`ACTION_REASON_GM`,
  `ITEM_LIMIT_GM`), and `GM` skips the output caps and the total. The console `give` and
  currency `prop`, and an admin give queued for an offline player (its `GrantItems` op carries
  `item_limit_type` `GM`), grant under it; `give`'s reply names what each line lost, if any.
- Forbid-all switch (official `getIsOutputLimitCanForbid`, `CONST_VALUE_OUTPUT_LIMIT_SWITCH`,
  empty and so off in 7.2): when its first slot is non-zero every cap forbids past twice it,
  whatever `isForbidOutput` says. As official `rewriteOutputLimitConfig`, a key whose rows leave
  `isAllowUnspecifiedItemLimit` unset gets a cap of 0 under every limit type with an
  `OutputControlLimit` row it has no cap under, so with the switch on only its listed sources
  hand it out; rows of one key that disagree on the flag fail the pack load.
- Alerts (official `checkIsItemLimitValid`): a kept line that takes its count past the cap but
  not past twice it logs an `output alert` debug line, unless its row sets `isForbidAlert`.
- Limit type output counts (official `checkAndRecordItemLimitOutputCount` and
  `internalCheckItemLimitOutputCount`): `OutputControlLimit`'s `everydayLimit`, `historyLimit`
  and `activityLimit` (0 or absent caps nothing) count outputs under the limit type itself in
  `LimitTypeCounts` (official `OUTPUT_CONTROL_NONE` record), refused as the drop row counts are.
  A drop roll checks it first, then the source type and the row's counts, and records it only
  when all pass. Gathering and both env animal comps (the interaction's kind, not the limit
  type) check and record it once a pick, before the pay, the interaction failing with `FAIL`
  (official's -1) when refused. Saved beside the drop counts. Not official: a limit type with no
  `OutputControlLimit` row passes uncounted, where official `internalCheckItemLimitOutputCount`
  refuses it, as the sources ported without a type would lose every drop.
- Each `roll_drop` call counts once under its limit type, as official `checkAndRecordBeforeDrop`
  counts each call; with the 3.4 counts in the pack (type 32 refuses past 2000 calls a day, 33
  past 400), a monster kill rolls as many drops as official `dropDie`: one script roll and one
  kill drop roll per drop owner, one roll per HP threshold crossed (049, audited 12-01-2026).
- Not built: official `ItemLimitWhiteListData` (it only mutes alerts and lowers log levels; the
  pack lacks it); the mail claim's count, which official `takeMailAttachment` runs only for a
  rebate mail (limit type 41), as no rebate mail exists here. The pack's
  `OutputControlLimit` rows carry the count columns of the official 3.4 rows that set them (079
  "Item output limits" lists them), and no official 3.4 `ItemLimit` row sets `isForbidAlert`.
- Source type match (official `internalCheckOutputControl`, from `checkAndRecordBeforeDrop`):
  `DropRow.source_type` carries the row's `sourceType`, and a roll under another limit type is
  refused before the count caps, counting nothing, for every row with a type, capped or not.
  Official 3.4 sets no `isIgnoreItemLimitType`, so that flag is not read. Not official: a roll
  under none passes (official refuses it), as the sources ported without their type would lose
  every drop, and a source type with no `OutputControlLimit` row is not refused (official
  refuses; 3.4 has a row for every type its drop rows carry), so a pack without the overlay
  keeps dropping.
- Reward counts (official `checkAndRecordBeforeReward`, the first step of `grantRewards`,
  `grantRewardsOrSendMail` and `grantRewardsWithStackLimit`): `check_and_record_reward(world,
  player, reward, limit)` refuses a reward without a `RewardExcelConfigData` row; past that a
  `GM` reward passes, any other is checked as a drop roll is, against its limit type's output
  count, the source type match with the reward's `sourceType`, and the reward's own
  `everydayLimit`, `historyLimit` and `activityLimit` (`RewardCounts`, official
  `OUTPUT_CONTROL_REWARD` record, saved as `reward_counts`). A refused reward grants nothing and
  counts nothing, and its caller carries on as if granted: official filters it out of the list
  and answers success. A kept one adds one to its limit type's count and, when its row caps
  anything, to its own counts, `GM` included. The columns are official 3.4 `RewardExcelConfig`'s
  server-only ones, read from the optional `Server/RewardOutputControl.json` overlay
  (`rewardId`, `sourceType`, `everydayLimit`, `historyLimit`, `activityLimit`, 0 as none); a
  reward without a row passes with only its limit type counted (079 "Item output limits").
  Called right before the grant, after the bag check, by every grant official sends through
  `grantReward(s)`: achievement and goal rewards, player level, avatar promote and fetter
  rewards, dungeon first pass, quest finish and coop rewards, push tips, the general reward
  gadget, the exploration rewards through 069's `reward::pay` (city levels, reputation,
  investigations, offerings, hunting, bounties, snow mountain routines), activity score, watcher,
  echo shell, fleur fair, expedition, slab loop, trial avatar and vintage rewards, card game level
  and challenge rewards, trust rank and companion events, reunion, battle pass level and paid
  rewards, tower floor star chests and first pass rewards (whose settle notify still lists the
  reward), and the template reward of the activity cond and battle pass notify mails
  (`check_and_record_mail_reward`, official `addExcelMailAndTryAttachRewardWhenAvailable`, run by
  their senders before they mark the mail sent; 062, 064). Other template mails are not checked,
  as official `addExcelMail` runs no check. A multi-reward grant checks each reward in turn and
  grants the items of those kept. Not called where official grants a reward's items without it:
  fishing (`tryGrantFishReward`) and the birthday mail.
- Sources carrying their official type: gathering (`ITEM_LIMIT_GATHER`), both env animal comps
  (`ITEM_LIMIT_ENV_ANIMAL`), blossom chests (their `BlossomRefresh` row's `itemLimitType`, else
  `ITEM_LIMIT_BLOSSOM_CHEST_DROP`, as official `createBlossomChestByGroup`), the Realm Currency
  collect (`ITEM_LIMIT_HOME_RESOURCE`) and activity score and watcher rewards (the activity type's
  reward limit type, official `getRewardItemLimitType`, from the pack's
  `Server/NewActivityItemLimit`, official 3.4's 89 rows since pack format 2.23; 062).
- Common and boss chests: official `getGadgetItemLimitType`, resolved when the chest spawns
  (048's `item_limit::gadget_limit`, kept on `Chest::item_limit`, a boss chest's carried on its
  `BossChestClaim`): a script chest with a `drop_tag` takes the tag's `Server/ChestDrop` row at the
  script level (its `sourceType`, the official `ChestDropData` item limit column; none without a
  row), one without a tag the scene's; a chest a quest's `QuestCreateEntityReq` made (official
  `is_by_quest_`, `chest::set_by_quest`) the scene's as one-off; any other chest none (official
  gives a GM-made one `GM`, just as uncapped). The scene's: a dungeon `ONEOFF_DUNGEON_DROP` (16)
  or `DAILY_DUNGEON_DROP` (23), any other scene `ONEOFF_BIG_WORLD_DROP` (14) or
  `DAILY_BIG_WORLD_DROP` (22). A `Server/ChestDropFix` tag stands in for the script's (agent).
- Monster drops: the script drop under official `getMonsterItemLimitType`, resolved at spawn
  (`item_limit::monster_limit`, `Monster::drop_limit`, on `MonsterDied::drop_limit`): with a
  script `drop_id`, its script `drop_tag`'s limit, else the scene's by the script's `isOneoff`;
  without one, its `drop_tag`'s limit, none without a tag. A tag's limit is its
  `MonsterRelationshipExcelConfigData` rarity's (`MonsterTables::drop_tag_limits`, official
  `drop_tag_item_limit_type_map_`, a tag given two fails the pack): small 32, elite 33, boss 34,
  big boss 35, small env animal 36, else none; an unknown tag none. The excel kill drop and the HP
  drops: `MONSTER_EXCEL_DROP` (37). Official's poly drop tags (`getOverloadMonsterDropTag`) and a
  runtime `drop_tag_` are not built.
- A drop carries its limit type to the ground (`DropOrigin::item_limit`, `Trifle::item_limit`, as
  official `TrifleParam` copies the drop's `ActionReason`): its bag lines grant under it at once,
  a trifle's pickup under it. The drop itself only filters (`limit_drop`, above), so a trifle
  counts once, at its pickup, as official.
- Constant types, as official: dungeon reward statues (`StatueComp`) `NORMAL_DUNGEON` (27); city
  level rewards and the crystal return (the Statue of The Seven) `CITY_UPGRADE` (4); investigation
  and investigation target rewards `INVESTIGATION` (7); achievement rewards `ACHIEVEMENT_REWARD`
  (68) and goal rewards `ACHIEVEMENT_GOAL_REWARD` (69); push tips `PUSH_TIPS_REWARD` (9); the
  activity sign in `SIGN_IN` (46), expedition `ACTIVITY_EXPEDITION_REWARD` (99), trial avatar
  first pass `ACTIVITY_TRIAL_AVATAR` (62), treasure map bonus level `ACTIVITY_TREASURE_MAP_REWARD`
  (95), vintage present `ACTIVITY_VINTAGE` (3102) and winter camp snow drifts `WINTER_CAMP_DROP`
  (2302).
- More constant types, as official: player level rewards `PLAYER_LEVEL_UPGRADE` (8), avatar
  promote rewards `AVATAR_PROMOTE_REWARD` (93), fetter rewards `FETTER_LEVEL_REWARD` (73), dungeon
  first pass `DUNGEON_FIRST_PASS_REWARD` (74), avatar expeditions `EXPEDITION` (31), destroy
  returns `DESTROY_RETURN_MATERIAL` (70), weapon upgrade returns `UPGRADE_WEAPON_RETURN_MATERIAL`
  (79), artifact decompose `RELIQUARY_DECOMPOSE` (1603), the rename audit fail's item
  `AVATAR_RENAME` (3301); item use by op (`use_item::use_limit`, official `internalUseItem`):
  `ADD_ITEM` `USE_ITEM` (54), a used chest's roll `RANDOM_CHEST` (53), its checks under the same;
  compound output `COMPOUND_DROP` (3402), forge output `FORGE_DROP` (58); furniture make
  `FURNITURE_MAKE` (1508), its return `HOME_FURNITURE_MAKE_RETURN` (2008), the take's combined
  check `UNLIMITED`, cancel `FURNITURE_MAKE_CANCEL` (1506); trust rank `HOME_LEVELUP_REWARD`
  (1507), companion events `HOME_EVENT_REWARD` (1605), wood exchange `WOOD_EXCHANGE` (3002); daily
  task rewards `DAILY_TASK` (28) and the score reward `DAILY_TASK_SCORE` (29), random task drops
  `RAND_TASK_DROP` (30), coop rewards `COOP_TASK_REWARD` (1403), parent quest rewards the reward
  limit type of the activity the main's `activityId` names (`NONE` when its type has no
  `NewActivityItemLimit` row), else `QUEST` (3) or, for a repeatable main, `REPEATABLE_QUEST_REWARD`
  (38) (official `getParentQuestItemLimitType`, which reads the main's server-only activity type;
  agent: 7.2 mains lack that column, so the `activityId` stands in, and a main of an activity
  without one takes `QUEST`, 079 "Item output limits"), snow mountain routine
  rewards `SNOW_MOUNTAIN_TREE_TASK` (88, official `getLimitTypeFromRoutineType`; other routine
  types none), quest finish items `QUEST_ADD_ITEM` (42), a client quest item's trifle `QUEST`
  (3), giving take back `GIVING_TAKE_BACK` (2800); city reputation level, explore, quest and
  request rewards (77, 82, 78, 80), hunting `HUNTING_REWARD` (81); card game level rewards
  `GCG_LEVEL_REWARD` (3302); battle pass level rewards `BATTLE_PASS_LEVEL_REWARD` (45) on either
  track, as official's take, and paid rewards `BATTLE_PASS_PAID_REWARD` (13); the month card's daily
  primogems `MONTH_CARD` (65); tower first pass and floor star chests `TOWER_REWARD` (71) on an
  entrance floor, else `TOWER_MONTHLY` (44), as official `isIdEntranceFloor` picks; tree wood
  `HIT_TREE_DROP` (1501), fishing `FISH_REWARD` (2102). Item mails carry their sender's pair (065).
- Gadget death drops: official `Gadget::dropDie` under `GADGET_DIE` with `getGadgetItemLimitType`,
  resolved at spawn as for chests (`item_limit::gadget_limit`, kept on `DieDrop::item_limit`,
  carried by `GadgetDied::drop`): the script's `drop_tag` row's `sourceType` at the script level,
  else the scene's by the script's `isOneoff`. Only a script gadget has a `drop_id`, so no quest
  or console gadget drops on its death.
- The general reward gadget: its creator's type, official `GroupGadgetGeneralRewardParam`'s
  `item_limit_type` (`GeneralReward::item_limit`), not `getGadgetItemLimitType`: Aster mid
  rewards `ACTIVITY_ASTER_DROP` (85), slab camps `ACTIVITY_CHANNELLER_SLAB` (1503), treasure map
  spots `ACTIVITY_TREASURE_MAP_REWARD` (95). The take checks, grants and rolls its drops under
  `TAKE_GENERAL_REWARD` with it, and its drops carry it to the ground. Official's scene play
  battle creator (`getGeneralRewardItemLimitType`) is not built: no 7.2 player starts a battle.
- Subfield drops: the subfield row's `sourceType` (official `findSubfieldDropIdAndItemLimit`,
  `DropSubfieldExcelConfig`'s item limit column, read from `Server/DropSubfield`), under
  `SUBFIELD_DROP`; the 7.2.0 pack's rows lack it, so none until the pack carries it (079
  "Subfield drops").
- Capture drops: each under its tag's row in `CaptureTagsExcelConfigData` (official
  `checkAndGetDropResult` pairs each drop with `CaptureTagsExcelConfig.item_limit_type`; the 7.2
  rows give `CAPTURE_REWARD` (2300) or `CAPTURE_NONE_DROP` (2303)), and a tag without a row gives
  nothing, as official. Official reuses one reason across the drops, so the bag grant lands under
  the last drop's type, `CAPTURE_REWARD` when there is none. Each trifle drops under its own tag
  row's type (`CaptureTrifle::item_limit`), as official `tryCreateTrifleGadget` builds a
  `CAPTURE_ANIMAL_SUCC` reason per trifle.
- The group link bundle reward: its activity type's `dropItemLimitType` in
  `Server/NewActivityItemLimit` (official `getDropItemLimitTypeByActivityId`), `NONE` for an
  activity without one, under the activity's `getActivityBundleReason`: `LANTERN_RITE_GROUP_REWARD`
  (1131) for a Lantern Rite (`SEA_LAMP_2_4`, official 3.4's only override), else
  `GROUP_LINK_BUNDLE_FINISH`. A reward the bag refuses drops under the same reason
  (`DropBundleReward::reason`), as official `Scene::dropItems`. Official asks the activity the
  player holds (`findBaseActivity`); here the activity must be open (`GroupLinkReads`), which
  differs only for a bundle finished after its activity closed, before the login drop (agent).
- The card game challenge reward: `GCG_CHALLENGE_REWARD` (3303), or
  `GCG_REPEATABLE_CHALLENGE_REWARD` (3304) for a level some `GcgWeekLevel` row's `levelCondList`
  names (official `isRepeatableLevel`, its `repeatable_level_set_`), under `GCG_CHALLENGE_FINISH`.
  Official picks by the level's group redirect (`getGroupRedirectLevelId`), which is not built
  here, so by the settled level, the one its rewards are read from. The duel start's check of
  the unfinished challenges' rewards passes none: official builds the same reason there, but
  `checkFrontLooseGrantRewards` reads it only for the exceed notify, which that call turns off.
- Still none, though built here: tribal reputation rewards (post-3.4, no official type). Official's other typed sources are not built here: unlock point and player level limit up
  rewards, recharge card purchases, the sign in bonus activity, rebate, birthday and share
  rewards, reunion, home plant and fetter collects, the client trivial entity hit
  (`DAILY_SUBFIELD_DROP`), tower commemorative rewards and the event activities without a grant
  here.

### Store notifies and their order (`notify.rs`)

A react system `flush_store`, in `Phase::Player` and ordered after 054's prop flush, drains
`StoreBatch` once per settle round per player:

1. `PlayerPropNotify` for changed currencies (through 054's prop batch, so it goes first).
2. `StoreItemChangeNotify { item_list, store_type: STORE_PACK }` with every added or changed
   stack and equipment entity, in change order.
3. `StoreItemDelNotify { guid_list, store_type: STORE_PACK }` for removed stacks and entities.
4. `ItemAddHintNotify { item_list, overflow_transformed_item_list, reason }`, one per grant, for
   every reason but `AUTO_RECOVER` and `BUY_RESIN`: official `addItemBatch` always hints through
   `triggerItemAddEvent`, while regen and purchases call `addResin` directly. `is_new` comes from
   `ItemHistory`, the official `history_item_set_`. A `by_overflow_transform` item goes to
   `overflow_transformed_item_list` with `is_new` false, and its count is also added to the
   `item_list` entry of the same id, or appended there with `is_new` false (official
   `triggerItemAddEvent`).
   A used-on-gain item is left out unless its `MaterialRow.is_force_get_hint` is set (every name
   card row sets it, costume 340000 and book 100178 do not), and a grant whose `item_list` ends up
   empty sends nothing.

`flush_item_notifies(world, player)` sends one player's queued props and batch at once, in the
same order, for a caller whose next packets must follow the items, as official `addItemBatch`
sends them before it returns: the 032 seam calls it after the interact grant, so a gathered
point's drop hint and death come after the item notifies.

`auto_pick_drop_info(world, player, &obtained)` builds the `GadgetAutoPickDropInfoNotify` official
`triggerItemAddEvent` sends for a reason with `is_show_gadget_auto_pick_drop_info_notify` (050's
statue claim): equipment as its full item, a stack as its item with the added count, the rest
summed per item id as materials, last. The caller sends it after the flush.

`CheckAddItemExceedLimitNotify` is not batched: a refused check sends it at once, and the refusal
grants nothing, so no store notify of the same batch follows it.

An `ActivityCoins` coin sends no prop or store notify when it is granted or paid. Official keeps
it on its activity (`addActivityGeneralCoin`, `subActivityGeneralCoin`), whose
`notifyActivityCoinInfo` is the only notify, and the 7.2 client's virtual item count lookup
(0x148450A90) reads 190 and 168 from the coin map of the open activity of their type
(`NEW_ACTIVITY_LANTERN_RITE_V6` 6303, `NEW_ACTIVITY_TREASURE_HUNT_V4` 4302). The grant's
`ItemsObtained` and the payment's `ItemsLost` carry the coin to 062's `ActivityCoinInfoNotify`
("Activity coin map"). The same lookup has no activity branch for 115, 127, 128, 151 and 152:
it reads them through its general count, which no notify here fills (client recovery, not built).

`AvatarAddNotify` from a use-on-gain avatar is sent by 056 immediately, so it precedes all of
these. The order is the official one as far as the call sites show (store change inside
`addItemBatch`, the hint from `notifyDropHint` afterwards), to verify in-game. A new avatar's
initial weapon is the exception: official `forceAddEquipByAddAvatar` stores it with
`emplaceItem(.., is_notify)`, which sends its own `StoreItemChangeNotify` at once, before
`addAvatar` sends `AvatarAddNotify`; `grant_equipment` does the same and adds no hint, but still
records the id in `ItemHistory`, as official `triggerItemAddEvent(.., is_show_hint = 0, ..)`
inserts into `history_item_set_`. Equipment
in `item_list` is built by `item_proto(world, entity) -> Item` (weapon: level, exp, promote,
`affix_map` mapping each non-zero `skillAffix` to the refinement, as official `Weapon::toClient`
does; the `skillAffix * 10 + refinement` ids are the equip affix rows 056's props read;
reliquary: level, exp, main prop, append ids; `is_locked`). `notify_all` (031's burst, after
054) sends `StoreWeightLimitNotify { store_type, weight_limit, material_count_limit,
weapon_count_limit, reliquary_count_limit, furniture_count_limit }` (the soft limits, official
`notifyMaxWeight`), then `PlayerStoreNotify { item_list, store_type: STORE_PACK, weight_limit }`
with the items in guid order (official `notifyAllItem`), then an empty
`ReliquaryPendingDataNotify` (7.2 only, cmd 229, real name unrecovered), then
`ItemCdGroupTimeNotify`. Official `notifyAllData` then also sends `ClosedItemNotify` and
`ReliquaryFilterStateNotify`; neither is planned yet.

The 7.2 client's equip lock toggle checks, before an unlock, whether the guid is in a static
table keyed by artifact guid (each entry carries append prop ids) that only cmd 229's handler
creates; while 229 has never arrived the table is null, the copy throws, and no
`SetEquipLockStateReq` goes out (R03.25). The server has no such pending state, so the notify
goes out empty once per login (agent pick: the name and the empty body; what fills the table
officially is unrecovered).

### Weapon math (`weapon.rs`)

All pure, over table rows passed in, then the two checks and their applies:

```rust
/// A weapon or artifact fed to another: `weaponBaseExp` or `baseConvExp`, and its levelled exp.
pub struct FoodWeapon { pub base_exp: u32, pub total_exp: u32 }
/// `ceil(base_exp + total_exp * discount)`, one float epsilon off first, as official.
pub fn food_exp(food: FoodWeapon, discount: f32) -> u32;
/// Food exp plus ore exp times count, summed in `f32`; discount is
/// `CONST_VALUE_FOOD_WEAPON_EXP_DISCOUNT_PARAM` (0.8).
pub fn upgrade_exp(foods: &[FoodWeapon], ores: &[(u32, u32)], discount: f32) -> u32;
/// The exp Mora is charged on: each food weapon's `base_exp` only, plus ore exp times count.
pub fn mora_exp(foods: &[FoodWeapon], ores: &[(u32, u32)]) -> u32;
/// True when the gain passes the max by at least the largest single food's exp.
pub fn wastes_a_food(total_exp: u32, max_total_exp: u32, gain: u32, largest_food: u32) -> bool;
/// Official `Weapon::addExp`: walks the level table up to `max_level`, where the exp is zeroed.
pub fn apply_exp(required: &dyn Fn(u32) -> Option<u32>, level: u32, exp: u32, max_level: u32,
    gain: u32) -> ExpApplied;
pub struct ExpApplied { pub level: u32, pub exp: u32 }
/// `max(1, floor(mora_exp * CONST_VALUE_WEAPON_LEVELUP_COST[rank - 1]))`, 0.1 for every rank.
pub fn upgrade_mora(mora_exp: u32, rate: f32) -> u32;
/// Greedy largest first over `CONST_VALUE_UPGRADE_WEAPON_RETURN_MATERIAL_ID` (104013, 104012,
/// 104011 at 10000, 2000, 400 exp); exp below the smallest ore is lost.
pub fn return_ores(leftover: u32, ores: &[(ItemId, u32)]) -> Vec<ItemCount>;
pub fn total_exp(required: &dyn Fn(u32) -> Option<u32>, level: u32, exp: u32) -> u32;

/// `&mut` for the returned ores' bag check.
pub fn check_upgrade(world: &mut World, player: Entity, target: Guid, foods: &[Guid],
    items: &[ItemCount]) -> Result<UpgradePlan, Retcode>;
/// Answers the old level, the new level and the returned ores that fit.
pub fn upgrade(world: &mut World, plan: UpgradePlan) -> (u32, u32, Vec<ItemCount>);
pub fn check_promote(world: &World, player: Entity, target: Guid) -> Result<PromotePlan, Retcode>;
pub fn promote(world: &mut World, plan: PromotePlan) -> (u32, u32);
```

Handlers (player-core requests, registered by the game seam behind official
`isCurAvatarOnScene`, `AVATAR_NOT_ON_SCENE`), official 3.4 retcodes:

- `WeaponUpgradeReq`: a target not in the bag is `ITEM_NOT_EXIST` (the handler's `findItem`);
  then open state 10; a target at its max level (the `unlockMaxLevel` of its promote row) or an
  empty feed is `FAIL`. Each food in turn: the target itself, a repeat, a weapon not the
  player's, or one whose `enhanceRule` is not 0 (official `isCanFood`) is `FAIL`, and a locked
  one `EQUIP_IS_LOCKED` before the next food is looked at; then `check_equipment_cost` (worn
  `FAIL`). Ores: a 0 count
  or a material that is not one `ITEM_USE_ADD_WEAPON_EXP` use is `FAIL`, a short one its cost
  retcode. A feed that wastes a food is `FAIL` (official `getWeaponUpgradeExp`); Mora is
  `upgrade_mora(mora_exp)`, which counts the whole feed, the part past the cap included, but not
  the food weapons' own levelled exp. The returned ores are checked as official
  `checkGrantWeaponUpgradeReturnItems` does: reason `UNGRADE_WEAPON_RETURN_MATERIAL` with the
  exceed notify flag cleared, and `ITEM_EXCEED_LIMIT` is no refusal. `upgrade` pays, applies,
  then grants each returned ore cut to its stack room (official
  `addMaterialBatchWithStackLimit`; a full stack's line is dropped) and emits `WeaponUpgraded`.
  Response `{ target_weapon_guid, old_level, cur_level, item_param_list: the ores granted }`.
- `CalcWeaponUpgradeReturnItemsReq`: the same check with no change; the list is every computed
  ore, with retcode `ITEM_EXCEED_LIMIT` when they would not all fit.
- Activity sales (official `getActivitySaleWeaponUpgradeRatio`, 062 "Sales and the notify
  mail"): `WeaponSaleRatio(fn(&World, Entity, ItemId) -> f32)`, installed by feature-activity,
  absent reads 1.0. Each food weapon's ceiled exp and each ore's exp is multiplied by it before
  the `f32` sum, unrounded; the wasted food check uses the multiplied largest feed; the returned
  ores count the leftover divided by it; Mora stays on the plain exp.
- `WeaponPromoteReq`: a target not in the bag is `ITEM_NOT_EXIST`; open state 5; a level below the
  current cap and a missing next promote row are both `FAIL`; `requiredPlayerLevel`
  (`PLAYER_LEVEL_LESS_THAN`); pay `costItems` and `coinCost`; emit `WeaponPromoted`. Response
  `{ target_weapon_guid, old_promote_level, cur_promote_level }`.
- `WeaponAwakenReq` (`awaken.rs`), official 3.4 `onWeaponAwakenReq`, `checkWeaponAwaken` and
  `weaponAwaken`. Every supported client sends the 7.2 shape: the 7.2 client's sender (static
  analysis of its weapon refine page) puts each selected copy's guid in `item_guid_list` and the
  selected count of the weapon's `awakenMaterial` in `awaken_material_count`. Base's 3.4
  `item_guid` is ignored, since no supported client sends it. Each copy and each material is one
  official awaken step, applied in that order (copies in list order), and the request is checked
  whole before anything is paid:

  ```rust
  /// Official per-step rule: each step pays `costs[refinement]` and adds its delta up to `max`.
  pub fn refine(refinement: u32, max: u32, deltas: &[u32], costs: &[u32]) -> Result<Refined, Retcode>;
  pub struct Refined { pub refinement: u32, pub mora: u32 }
  pub fn check_awaken(world: &World, player: Entity, target: Guid, copies: &[Guid],
      materials: u32) -> Result<AwakenPlan, Retcode>;
  pub fn awaken(world: &mut World, plan: AwakenPlan) -> Awakened;
  pub struct Awakened { pub affixes: Vec<u32>, pub old: u32, pub new: u32 }
  ```

  Checks, in official order: the target owned (`ITEM_NOT_EXIST`) with a weapon row (`FAIL`); a
  weapon with `awakenMaterial` takes only that material (a copy, or a count of 0, `FAIL`), one
  without it only copies (a material count, or no copy, `FAIL`); each copy owned and `enhanceRule`
  0 (`FAIL`), then unlocked (`EQUIP_IS_LOCKED`), its delta its own refinement plus 1, a material
  step's delta 1; a weapon whose affixes are all at their max (`max` is the largest `level` of
  the `EquipAffixExcelConfigData` rows of each non-zero `skillAffix`, official
  `findEquipAffixMaxLevel`; no affix means none can rise) is `AWAKEN_LEVEL_MAX`; then open state
  6 (`OPEN_STATE_NOT_OPEN`), the target among the copies (`FAIL`), `refine` (a step at `max` is
  `AWAKEN_LEVEL_MAX`, a missing or zero `awakenCosts` entry `FAIL`), the Mora
  (`ITEM_COUNT_NOT_ENOUGH`, official's fixed retcode), each copy the target's id, named once and
  not worn (`FAIL`), and the material count (`check_cost`'s retcode). `awaken` pays, sets
  `Weapon.refinement` (official `upgradeAffixLevel`), rewrites the summary, queues the store
  change, rebuilds a wearer's equip props and scene info, and emits `WeaponRefined`. Response
  `{ target_weapon_guid, avatar_guid: the wearer's, old_affix_level_map and cur_affix_level_map:
  each non-zero skill affix to the old and new refinement, target_weapon_awaken_level }`. As
  official, the handler sets `target_weapon_guid` and `avatar_guid` only once the target is
  owned and keeps them on every later refusal, so `ITEM_NOT_EXIST` answers both 0. The seam's
  on-scene check answers `AVATAR_NOT_ON_SCENE` first, as for the other weapon requests.

### Artifact upgrade (`relic_upgrade.rs`)

Stat rolls stay in `relic.rs` (below); the upgrade is its own file:

```rust
/// Official `Reliquary::addExp`: levels, and one sub stat roll per `addPropLevels` entry crossed.
pub fn apply_exp(required: &dyn Fn(u32) -> Option<u32>, add_prop_levels: &[u32], level: u32,
    exp: u32, max_level: u32, gain: u32) -> RelicExp;
pub struct RelicExp { pub level: u32, pub exp: u32, pub append_rolls: u32 }
/// Official `randomPowerUpRate`: a weighted `powerupMultiple`, 1 when no row carries a weight.
pub fn roll_power_up(rows: &[ReliquaryPowerupRow], below: &mut dyn FnMut(u32) -> u32) -> u32;
pub fn check_upgrade(world: &World, player: Entity, target: Guid, foods: &[Guid],
    items: &[ItemCount]) -> Result<UpgradePlan, Retcode>;
pub fn upgrade(world: &mut World, plan: UpgradePlan) -> Upgraded;
pub struct Upgraded { pub old_level: u32, pub cur_level: u32, pub power_up_rate: u32,
    pub old_append_props: Vec<u32>, pub cur_append_props: Vec<u32> }
```

Food artifacts reuse `FoodWeapon` with `baseConvExp`, and their exp is weapon `food_exp`:
`ceil(baseConvExp + total_exp * CONST_VALUE_FOOD_RELIQUARY_EXP_DISCOUNT_PARAM)`, as official
`getReliquaryUpgradeExp`.

`ReliquaryUpgradeReq`: a target not in the bag is `FAIL` (official's handler answers -1 here); open
state 11; a target at `maxLevel` or an empty feed is `FAIL`. Each food: the target itself, an
artifact not the player's, or a repeat is `FAIL`; then `check_equipment_cost`. Materials are one
`ITEM_USE_ADD_RELIQUARY_EXP` use each. A feed that wastes a food is `FAIL`; Mora
(`max(1, floor(mora_exp * CONST_VALUE_RELIQUARY_LEVELUP_COST[rank - 1]))`, 1 in 7.2) is paid. The
gain is clamped to the exp left to the max, then multiplied by `roll_power_up` over
`ReliquaryPowerupExcelConfigData` and the optional weight overlay, then `apply_exp` against
`ReliquaryLevelExcelConfigData` (`rank`, `level`, `exp`) clamps it again; each roll appends one
id; emit `RelicUpgraded`. Response `{ target_reliquary_guid, old_level, cur_level,
power_up_rate, old_append_prop_list, cur_append_prop_list }`.

### Artifact stat rolls (`relic.rs`)

```rust
/// Up to three held: a new group by `weight`, excluding the main prop's type and held groups.
/// Past three: a held group's row by `upgradeWeight`. `None` when nothing qualifies.
pub(super) fn roll_append(depot: &[&ReliquaryAffixRow], main_prop: FightProp, held: &[u32],
    below: &mut dyn FnMut(u32) -> u32) -> Option<u32>;
pub(super) fn roll_main(depot: &[&ReliquaryMainPropRow], below: &mut dyn FnMut(u32) -> u32)
    -> Option<u32>;
/// `count` rolls, each seeing the ones before; `None` when one fails.
pub(super) fn initial_appends(depot: &[&ReliquaryAffixRow], main_prop: FightProp, count: u32,
    below: &mut dyn FnMut(u32) -> u32) -> Option<Vec<u32>>;
/// The main prop and the starting sub stats from the row's depots.
pub(super) fn roll_new(pack: &ResourcePack, row: &ReliquaryRow,
    below: &mut dyn FnMut(u32) -> u32) -> Option<(u32, Vec<u32>)>;
/// True when `roll_new` succeeds whatever it draws; `classify` asks it.
pub(super) fn rollable(pack: &ResourcePack, row: &ReliquaryRow) -> bool;
/// Official `weightSelectOne`: `below(total)` walked down the rows in order.
pub(super) fn pick<'a, T>(rows: &[&'a T], weight: impl Fn(&T) -> u32,
    below: &mut dyn FnMut(u32) -> u32) -> Option<&'a T>;
```

A new artifact (official `Reliquary::init`, first create) rolls its main prop with `roll_main`
over its `mainPropDepotId` rows, then exactly `appendPropNum` sub stats with `roll_append` over
its `appendPropDepotId` rows (official `generateAppendPropId`: "stat" is the affix `groupId`,
candidates are the rows of every group not yet held, in group order, the main prop's
`propType` excluded, weighted by `weight`; past three held, the held groups' rows by
`upgradeWeight`). The 7.2 rows carry the count per id (a 5-star set piece has a 3 and a 4
sub stat id), so there is no extra-affix chance. A failed roll fails the create, as official;
`classify` answers `None` for an artifact `rollable` refuses, so the bag checks refuse it and a
chest that can drop it stays closed rather than losing it (agent, as for `useOnGain`).
`rollable` takes the worst draw: the main depot has a weighted row, and for every weighted main
prop the append depot has at least `min(appendPropNum, 4)` groups with a weighted row of another
type; past four sub stats, fewer than four of those groups lack an `upgradeWeight` row of another
type, so any four drawn can be upgraded. Official
`PlayerItemComp::generateReliquaryMainPropId`'s per-set main prop guarantee is built in
`item/guarantee.rs` on the pack's `Server/ReliquaryMainPropGuarantee.json` and the sets' 3.4-seeded
`guaranteeDepotId` (the 12-01-2026 progress entry, `079#artifact-stat-weights`).

`below(n)` returns a uniform value in `0..n`; the caller passes `|n| world_rng.below(n)`, as 017's
`drop::roll` does, so tests script exact draws. A weighted pick walks main props in id order
and affixes in group order, then id, subtracting weights from `below(total)` (agent; the same
rule as 017). The excel file's order within a group is lost, so the odds match official but which
draw maps to which row may not. `roll_append` returns `None`
when no row qualifies (an exotic depot), and the level still rises. The algorithm is
Grasscutter's `GameItem.addAppendProp`, which matches the official structure
(`ReliquaryExcelConfigMgr::generateAppendPropId`, `randomPowerUpRate`); the official weights are
server-only.

`ReliquaryDecomposeReq` (strongbox, 7.2 24368) is this crate's (`strongbox.rs`), official
`processReliquaryDecomposeReq` check for check: open state 1600 closed `OPEN_STATE_NOT_OPEN`; an
unknown recipe `NOT_FOUND_CONFIG`; a zero `target_count`, a guid count other than
`needReliquaryCount` times it, or a guid named twice `FAIL`; then each guid in list order, one
not an artifact in the bag `ITEM_NOT_EXIST`, one below `needReliquaryRankLevel`
`RELIQUARY_DECOMPOSE_PARAM_ERROR`; then `check_equipment_cost` (official `checkSubItemBatch`: a
locked artifact `EQUIP_IS_LOCKED`, a worn one `FAIL`, not its `EQUIP_HAS_BEEN_WEARED`). The
recipe's `dropId` rolls `target_count` times; a failed roll (a recipe without a drop id
included), a rolled item that is not an artifact, or as many pieces rolled as taken is `FAIL`. Only then are the artifacts paid and the rolled ones granted unchecked
(official `addItemBatch`, reason `RELIQUARY_DECOMPOSE`); `guid_list` holds the new artifacts'
guids in guid order. Every refusal takes nothing. The drop id is 017's
`ReliquaryDecomposeRow.drop_id`, the pack's seeded column: recipes 1 to 14 carry their 3.4 ones,
the 7.2-only recipes 15, 18, 19, 21, 23, 24, 30 to 33 and 35 to 40 carry 3.4-shaped ones, and
recipes 16, 17, 20, 22, 25 to 29 and 34 read 0 and answer `FAIL` at the drop step
(`079#strongbox-output-pools`). 068 does not register it.

### Artifact crafting (`relic/offer.rs`, `relic/dust.rs`)

None of this is in official 3.4. The rules come from the 7.3 client's constants
(`CONST_VALUE_COMPOUND_SPE_RELIQUARY_PARAMS_1` to `_3`, `CONST_VALUE_PURCHASE_RELIQUARY_PARAM`,
`CONST_VALUE_RELIQUARY_DUST_PARAM_1` and `_2`), its `ReliquaryOfferPurchaseExcelConfigData` and the
code that reads them.

- **Extraction** (`ReliquaryOfferReq`): progress counts in half points, as a Sanctifying Unction
  gives 0.5. Every 100 points make an elixir while the cycle has one left; the rest is kept across
  cycles. A request with no elixir left is `RELIQUARY_OFFER_VERSION_TIMES_LIMIT`, an empty one
  short of 100 `RELIQUARY_OFFER_PROGRESS_NOT_ENOUGH`.
- **Definition** (`ReliquaryPurchaseReq`): names a row id of the table, the slot, the main affix's
  and the minor affixes' `FightProp` codes. The row's two pieces per slot start with three and four
  minor affixes and are drawn by `appendNumWeightList` (6600 and 3400). The picked affixes are rolled
  first, then the rest, and kept as `ChosenProps`, which `Reliquary.purchased_append_prop_id_list`
  shows the client (stat codes, despite the name). `add_rolls` gives them their two guaranteed enhancements by forcing the last
  rolls when they are still short.
- **Reshaping** (`ReliquaryDustReq`): keeps the first four rolls and draws the enhancements again
  with the same `add_rolls`. Progress (Hallowed Exegesis) grows by the slot's value; a reshape that
  reaches 6 or 12 guarantees three, 18 guarantees four and starts over. The client works out the
  same tier from `ReliquaryPendingDataNotify.cur_progress`.
- **Fast Equip** (`relic/plan.rs`): plans are stored as sent, since only the client's own search
  reads them. The preview is `fight_props_wearing` with the listed artifacts.

Assumed, as no reply of the official server was seen (agent):

- A cycle is 42 days from 2024-08-28, the day the transmuter came out, at the daily reset. That is
  the length of a client version, which the client says the limits follow.
- What is left past 18 progress is kept, so 17 plus 2 leaves 1.
- The enhancements a definition or a reshape guarantees are forced into the last rolls. Official
  may spread them differently; the total is the same.
- A picked affix's own value is drawn by the same weights as any other.
- Stats a slot cannot carry answer `RELIQUARY_DECOMPOSE_PARAM_ERROR`, a missing gadget
  `ITEM_NOT_EXIST`.
- A Fast Equip that lists one artifact which can't be worn wears none.

Not built: the fourth affix a three affix artifact will get, which the client can show ahead
(`Reliquary.definite_append_prop_id_list`); it is still rolled at level 4.

### Item use (`use_item.rs`)

```rust
/// One of the player's avatars as the world sees it; the seam fills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseTarget { pub guid: Guid, pub life: LifeState, pub satiation_full: bool }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UseTargets {
    /// Official `foreachMyAvatarInSceneTeam`: the player's field avatars in slot order.
    pub team: Vec<UseTarget>,
    pub current: Option<UseTarget>,
    /// `target_guid`'s avatar, when it is one of the player's.
    pub chosen: Option<UseTarget>,
}

/// Official `checkUseItem`; `&mut` for the bag checks' exceed notify.
pub fn check_use(world: &mut World, player: Entity, guid: Guid, count: u32, option_idx: u32,
    targets: &UseTargets, allowed: Result<(), Retcode>) -> Result<UsePlan, Retcode>;
/// Official `useItem`: pays, runs the player-side ops, emits `ItemUsed`, starts the cooldown.
pub fn consume(world: &mut World, plan: UsePlan) -> Vec<ItemEffect>;

#[derive(Clone, Debug, PartialEq)]
pub enum ItemEffect {
    ElemEnergy { element: u32, same: f32, other: f32 },   // times the count
    AllEnergy { value: f32 },                             // times the count
    Stamina { points: f32 },                              // not times the count, as official
    CurHp { hp: f32, avatars: Vec<Guid> },                // times the count
    Relive { avatars: Vec<Guid> },
    TeamBuff { buff: u32, duration_ms: u32 },             // 0 ms: the row's time
    AvatarBuff { buff: u32, duration_ms: u32, avatars: Vec<Guid> },
    Satiation { avatars: Vec<Guid>, param_a: f32, param_b: f32, count: u32 },
}

#[derive(Resource, Default)]
pub struct UseOpClaims(Vec<(ItemUseOp, Option<UseOpCheck>)>);
pub type UseOpCheck = fn(&mut World, Entity) -> Result<(), Retcode>;
pub fn claim_use_op(world: &mut World, op: ItemUseOp);
pub fn claim_checked_use_op(world: &mut World, op: ItemUseOp, check: UseOpCheck);
```

A claim made with a check keeps it when the op is claimed again without one, in either order;
two checks on one op fail a debug assertion.

The game seam handles `UseItemReq` (official `onUseItemReq`): `isCurAvatarOnScene`
(`AVATAR_NOT_ON_SCENE`), then echoes `guid`, `target_guid` and `option_idx`, builds `UseTargets`
from 041's field, world-combat's `Life` and `satiation_full`, runs `check_use` and `consume`, and
applies each effect through world-combat: `ElemEnergy` and `AllEnergy` as `EnergyGain::Ball` and
`EnergyGain::All` with `add_energy` on the current avatar (reason `ENERGY_BALL`, the item id as
param; world-combat picks the scene team), `Stamina` as `change_stamina(points * 100)`, `CurHp`
as `heal` (`HpReason::AddItem`) on each target, which skips the dead as official heals only
`LIFE_ALIVE` members, `Relive` as world-combat's `revive` with
`HpReason::AddRevive` (official `setLifeAlive` with revival type 103), `TeamBuff` and
`AvatarBuff` as `add_team_buff` and `add_avatar_buff`, `Satiation` as `add_satiation`. `item_id`
is set on success.

`check_use` rules, in official order, each with its retcode:

1. A count of 0 is `FAIL`; the guid must be a stack in the map whose row is an `ITEM_MATERIAL`
   (`ITEM_NOT_USABLE`). A guid that is no stack is `ITEM_NOT_USABLE` when it names one of the
   player's weapons or artifacts, as official `findItem` searches the whole pack, and
   `ITEM_NOT_EXIST` otherwise.
2. The count is at most `maxUseCount`, or `stackLimit` for a `useOnGain` row
   (`ITEM_INVALID_USE_COUNT`); `useLevel` against the player level (`ITEM_NEED_PLAYER_LEVEL`); the
   `cdGroup` cooldown (`ITEM_IN_COOLDOWN`); `allowed`, the seam's official `checkIsAllowUseItem`
   verdict (`IN_TOWER_LEVEL` inside a Spiral Abyss level); the held count
   (`ITEM_INVALID_USE_COUNT`, official `checkSubItem`).
3. Not built yet, `ITEM_NOT_USABLE` with the item kept: the `PLAYER_AVATAR` target and any op
   neither built nor claimed through `UseOpClaims` (agent, so an item whose feature is missing is
   never consumed for nothing).
4. The targets (official `getUseTarget`): none for no target, the field avatars for `CUR_TEAM`,
   the current avatar for `CUR_AVATAR`, the chosen one for the three specify targets; a missing
   one is `ITEM_INVALID_TARGET`, a chosen one not alive for `SPECIFY_ALIVE_AVATAR` is
   `AVATAR_NOT_ALIVE`, not dead for `SPECIFY_DEAD_AVATAR` is `AVATAR_NOT_DEAD`.
5. A row with `satiationParams` keeps only its living targets that are not full
   (`filterUseTarget`); none left is `ALL_TARGET_SATIATION_FULL`.
6. Each op's own check (official `checkItemUseConfig`): `ADD_ITEM` runs `check_grant` on the item
   times the count with reason `NONE` and the exceed notify flag cleared, `RESIN_EXCEED_LIMIT`
   answered as `RESIN_GAIN_FAILED`; `RELIVE_AVATAR` refuses a team with nobody alive
   (`AVATAR_IS_REVIVING`), a chosen avatar that is not the player's (`CAN_NOT_FIND_AVATAR`) and
   the current avatar (`CAN_NOT_USE_REVIVE_ITEM_FOR_CUR_AVATAR`); `OPEN_RANDOM_CHEST` needs its
   drop row (`FAIL`), refuses with `FAIL` when the drop can reach an item `classify` refuses
   (agent: official would grant it, here it would vanish), and runs `check_loose` on every
   reachable item, as official `checkFrontLooseGrantDropItems`; `UNLOCK_FURNITURE_SUITE` needs
   param 0 to name a `FurnitureSuiteExcelConfigData` row (`FAIL`). The selector chests pick
   from param 0's comma list with `UseItemReq.option_idx`, 1-based, 0 taking the first (official
   `getUseConfigSelectId` and `getUseConfigSelectIdAndCount`); an option past the list, or an
   entry that is no number (or no `item:count` pair for `CHEST_SELECT_ITEM`) or is 0, is `FAIL`.
   `CHEST_SELECT_ITEM` and `ADD_SELECT_ITEM` then check the pick as `ADD_ITEM` does (an item no
   table has is `FAIL`); `GRANT_SELECT_REWARD` needs the reward's row (`FAIL`) and checks its
   items with reason `NONE` under `USE_ITEM_REWARD` (official `checkGrantReward`).
   `COMBINE_ITEM` (`[count, item, made]`) takes exactly param 0 at once, fewer or more being
   `ITEM_COMBINE_COUNT_NOT_ENOUGH` (700), and checks its one line of `made` items as `ADD_ITEM`
   does, so an item the bag can't hold is refused before anything is paid.
7. A claimed op's own check, when its feature claimed it with `claim_checked_use_op` (agent: the
   Gnostic Hymn item's `ITEM_USE_UNLOCK_PAID_BATTLE_PASS_NORMAL` runs 064's purchase check, so a
   refused unlock keeps the item); its retcode is answered and nothing is paid.

Built ops, in row order inside `consume`, grants with reason `PLAYER_USE_ITEM`: `ADD_ITEM` (item
and per-use count), `OPEN_RANDOM_CHEST` (`drop::roll` with the used count and the player level,
then `grant`), and the world effects `ADD_ELEM_ENERGY` (`[element, same, other]`, blank is 0),
`ADD_ALL_ENERGY`, `ADD_CUR_STAMINA`, `ADD_PERSIST_STAMINA` (param 0 stamina times the count onto
the limit, never past the extra limit, reason `PROP_CHANGE_ITEM`, the prop sent even unchanged
and the reason only on a change; official `addPersistStaminaLimit`), `ADD_CUR_HP` (the HP times
the count, on the targets),
`RELIVE_AVATAR` (the targets), `ADD_SERVER_BUFF` (`[buff, seconds]`, not times the count; a team
buff for `CUR_TEAM`, else an avatar buff on each target; buff 0 adds nothing), and the selector
chests: `CHEST_SELECT_ITEM` (the picked `item:count`, the count times the uses) and
`ADD_SELECT_ITEM` (one of the picked item whatever the used count, as official) under the
`USE_ITEM` limit, `COMBINE_ITEM` (param 2 of param 1 whatever the used count, under `USE_ITEM`),
`GRANT_SELECT_REWARD` (the picked reward once whatever the used count, through
`check_and_record_reward` under `USE_ITEM_REWARD`, official `grantReward`). A row with two or
more `satiationParams` then fills the targets' satiation (official `afterUseItem`). Then
`ItemUsed { item, count }` and the cooldown (`ItemCooldowns`, official `item_cd_map_` in the
player's game time, `cdTime` seconds; one `ItemCdGroupTimeNotify` with the group at once, and all
live ones in the login burst).

After a used item with a `RELIVE_AVATAR` op, `UseItemReq.is_enter_mp_dungeon_team` and a
`target_guid`, the seam runs official `tryAddAvatarToTeamAfterUseReviveItem`: nothing when the
avatar is already in the player's co-op share or `checkIsInSafeStateForChangeTeam` refuses (a
dungeon included); else player-core's `revived_share` builds the share (room left: appended and
made the lead; full: the revived, the current avatar, then the old order up to the share, led by
the current avatar when kept) and `set_mp_team_after_revive` writes it, which refuses outside
co-op. That is `set_mp_team` without the switch cooldown check on the new lead, as official
`changeCurAvatar` there checks none; a moved lead starts the cooldown, as both do. The share is
the player's `getAllowAvatarNum`, capped at the team size.

Not built, so their items answer `ITEM_NOT_USABLE` until built or claimed:

- Not built for scope: the `useOnGain` rows of `ADD_CUR_HP` and `ADD_ALL_ENERGY` on particles,
  applied on gain, not through `UseItemReq`. Also `DEL_SERVER_BUFF` (no 7.2 row uses it),
  `ADD_TEMPORARY_STAMINA` (official `setTemporaryStamina` sets the param, not times the count,
  capped by the const `getMaxTemporaryStamina` reads; it needs that cap and a world-combat
  effect, 7.2's 106001 is its only row), and the 7.2-only `SET_OPEN_STATE` and `UPGRADE_ITEM`,
  which 3.4's `internalUseItem` lacks.
- Built since: `MAKE_GADGET` and `ADD_AVATAR_EXTRA_PROPERTY` through `UseItemReq` (`BUILT_OPS` in
  `item/use_item.rs`); `GAIN_NAME_CARD`, `GAIN_AVATAR`, `GAIN_AVATAR_TALENT_MATERIAL`,
  `GAIN_COSTUME`, `GAIN_FLYCLOAK`, `UNLOCK_AVATAR_TRACE`, `UNLOCK_PROFILE_PICTURE` and
  `ADD_AVATAR_EXTRA_PROPERTY` on gain (`ON_GAIN_OPS` in `item/mod.rs`, applied in
  `item/grant.rs`); `ADD_DUNGEON_COND_TIME` in the game seam's `dungeon.rs` and
  `ADD_REGIONAL_PLAY_VAR` in feature-exploration's `regional_play.rs`.
- The 7.2 selector chest 115047 (`MATERIAL_BEYOND_COSTUME_SELECTABLE_CHEST`) lists items 265188
  and 265189, which only `BydMaterialExcelConfigData` holds and our item tables don't read, so
  it answers `FAIL` and stays in the bag.
- Leaf ops, claimed by their features once they exist: furniture formulas and suites, card game
  cards, faces, backs and fields, cook recipes, codex (067; every 7.2 book is a `useOnGain`
  material, so its op runs on gain, grant step 3), home BGM and modules, forge and combine
  unlocks, photograph poses, battle pass, activity ops.

`ADD_WEAPON_EXP` and `ADD_RELIQUARY_EXP` items are not "used"; they are upgrade materials.

### Cooldowns, locks, destroy

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemCooldowns(BTreeMap<u32, UnixMillis>);   // cd group to ready time
```

- Cooldowns use the player's game time (`PausableClock`), as official `getPlayerTimeMs`; ended
  entries are dropped by the login notify. Setting one sends `ItemCdGroupTimeNotify`.
- `SetEquipLockStateReq { target_equip_guid, is_locked }` (the seam, behind
  `isCurAvatarOnScene`): `set_lock(world, player, guid, EquipLock)`, official
  `setEquipLockState`; an equip not in the bag is `ITEM_NOT_EXIST` and the response carries no
  guid; the same state again changes and sends nothing; otherwise the store change carries the
  new lock. The response echoes `target_equip_guid` and `is_locked`.
- `SetIsAutoUnlockSpecificEquipReq { is_auto_unlock_specific_equip }` (7.2 9706, answered on
  20116), official `onSetIsAutoUnlockSpecificEquipReq`, no on-scene check, so a player-core
  handler: the flag is saved as prop 10044 (`set_prop_and_notify`), its `PlayerPropNotify` goes
  out even unchanged, as official `notifyPlayerPropList`, then the response with `SUCC`. Read by
  `spawn_equipment` for the `initialLockState` 2 lock. Built in `equipment.rs`
  (`on_set_is_auto_unlock_specific_equip`).
- `DestroyMaterialReq { material_list }`, official `onDestroyMaterialReq` and
  `destroyItemAndReturnMaterial`, no on-scene check, so a player-core handler (7.2 command
  26446). `validDestroyMaterial`, per entry in order: a count of 0 is `ITEM_COUNT_IS_ZERO` (647),
  a guid not in the bag or held short of the count is `FAIL`, an item whose row lacks
  `destroyRule == DESTROY_RETURN_MATERIAL` (material, weapon or artifact row, by item type) or
  whose return lists differ in length is `FAIL` (not `ITEM_NOT_DROPABLE`); the returns
  `destroyReturnMaterialCount[i]` times the count are summed per item id (saturating). Then
  `checkSubItemBatch` on the materials, then on the equipment guids; pay both with `DESTROY_MATERIAL`; then each summed return, in item id order,
  through `checkAddItem` with `DESTROY_MATERIAL` and the exceed notify off, granted whole when it
  passes, else through `addMaterialBatchWithStackLimit`. The response lists each returned id and
  count with a non-zero count; a return whose add fails, such as an id no table holds, is left
  out. In 7.2 no material row carries return lists, so destroying a
  material returns nothing; weapons and artifacts do. Built in `src/item/destroy.rs` on 017's
  `DestroyRule` and return lists.
- `McoinExchangeHcoinReq` (7.2 6708, the cost at 15 and the Primogems at 11), official
  `mcoinExchangeHcoin`, built in `src/item/exchange.rs`: a zero count, a cost times
  `CONST_VALUE_PRODUCT_PARAM`'s third value (1 in 7.2) that overflows or differs from the
  Primogems is `FAIL`; then the Genesis check (`MCOIN_NOT_ENOUGH` when short or owing), then a
  Primogem count past u32 is `HCOIN_EXCEED_LIMIT`; then the crystals are paid with
  `MCOIN_EXCHANGE_HCOIN` and the Primogems added as official `addHcoin` (debt first, props notify,
  no add hint). The response echoes both counts with the retcode.
- `DropItemReq` answers `SUCC` and drops nothing, as official 3.4's `onDropItemReq` returns 0
  without reading the request; the bag and the scene are untouched (`destroy.rs`'s
  `on_drop_item`).

### Daily and auto conversions

Conversions the server does on its own: adventure exp overflow to Mora (054), weapon upgrade
leftover to ores (above), a duplicate avatar card to its constellation material or the
Masterless Stella Fortuna (056), material destroy returns (above), and expiring materials
(below).

### Expiring materials (`expire.rs`)

The official `MaterialDeleteExcelConfig` rule and `PlayerItemComp::checkMaterialDelete` flow:

```rust
/// One row per expiring material; the 3.4 columns: id, expire type, three time params,
/// return items, round type.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDeleteRow {
    pub item_id: ItemId,
    pub rule: ExpireRule,
    pub returns: Vec<(ItemId, f32)>,   // per expired unit
    pub round: RoundType,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpireRule {
    /// Each obtained batch expires `secs` after it was obtained.
    CountDown { secs: u32 },
    /// Each batch expires `secs` into the week `weeks` after the one it was obtained in.
    DelayWeekCountDown { weeks: u32, secs: u32 },
    /// Every unit expires at one time, server local.
    DateTime { at: LocalTime },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoundType { #[default] Floor, Round, Ceil }   // ratio first rounded to 1/1000

/// Per expiring stack: delete time in Unix seconds to count, the wire `delete_time_num_map`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MaterialDeletes(pub(crate) BTreeMap<ItemId, BTreeMap<u32, u32>>);
/// Deleted counts and owed returns waiting for `TakeMaterialDeleteReturnReq`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeleteReturns {
    pub(crate) deleted: BTreeMap<ItemId, u32>,
    pub(crate) returns: BTreeMap<ItemId, u32>,
}

/// Pure: return items for `count` expired units.
fn returns_for(row: &MaterialDeleteRow, count: u32) -> Vec<ItemCount>;
pub(crate) fn record_batch(world: &mut World, player: Entity, item: ItemId, count: u32);
pub(crate) fn take_batches(world: &mut World, player: Entity, item: ItemId, taken: u32);
pub(crate) fn check_material_delete(world: &mut World, player: Entity, items: &[ItemId]);
pub(crate) fn check_all(world: &mut World, player: Entity);
fn take_returns(world: &mut World, player: Entity, kind: MaterialDeleteReturnType);
pub fn on_take_material_delete_return(world: &mut World, ctx: &HandlerCtx,
    req: TakeMaterialDeleteReturnReq) -> TakeMaterialDeleteReturnRsp;
```

- `grant` records each batch of an expiring material under its delete time (official
  `tryAddDeleteCount`: count down `now + secs`; delay week the week start, Monday at the daily
  reset, plus `weeks` weeks and `secs`; a date time row no batch) and then checks the added ids
  (official `checkMaterialDelete` after `addItemBatch`); `pay` and destroy take the earliest
  batches first.
- A wall timer (020) sits at the earliest delete time and only moves earlier, as official; on
  fire, on `Spawned` and before `TakeMaterialDeleteReturnReq`, `check_all` removes every due unit
  (the due batches, or a date time stack whole) with reason `MATERIAL_DELETE_RETURN`, adds the
  units and `returns_for` (rounded once per material on its deleted count) to `DeleteReturns`,
  and reschedules (official `checkAllMaterialDelete`). `MaterialDeleteUpdateNotify` is not sent:
  the 7.2 client holds no such message.
- `TakeMaterialDeleteReturnReq { type }` (7.2 5678) moves the deleted materials of that type
  into `MaterialDeleteReturnNotify { delete_material_map, return_item_map, type }` (7.2 25858,
  the maps at 14 and 15); `BAG` also grants every owed return with `MATERIAL_DELETE_RETURN`,
  `SEED` never does (official `takeMaterialDeleteReturnItem`); the type is `SEED` for
  `MATERIAL_HOME_SEED` materials and `BAG` for the rest (official `getMaterialDeleteReturnType`).
  The grant uses `check_grant` with the exceed notify off; a refusal keeps the returns owed and
  sends nothing. The notify goes only when a map holds something; the response is always 0.
- `item_proto` fills `material.delete_info` (`CountDownDelete`, `DelayWeekCountDownDelete` or
  `DateTimeDelete`) for an expiring stack.

The rows: the 7.2 dump has no general material delete table (only the Beyond one, which UGC's
stub does not read), since the 3.4 table is server-side (`MaterialDeleteData.txt`), and the 7.2
client binary holds no general rows either (it reads the expiry from `delete_info`), so they are
server data: `079#expiring-material-delete-rows`. The optional `Server/MaterialDelete.json`
overlay (018 format, the 3.4 columns: `{"id", "expireType": "CountDown" | "DateTime" |
"DelayWeekCountDown", "expireTimeParam": [...], "returnItemMap": {"<item id>": <ratio>},
"roundType": "ROUND_TYPE_FLOOR" | "ROUND_TYPE_ROUND" | "ROUND_TYPE_CEIL"}`) holds recovered and
operator rows, checked as official `checkMaterialDeleteExcelConfig`. A material with no row never
expires. The 7.2 `MaterialDeleteInfo` and `Material.delete_info` numbering is base's (`define.proto`
is shared; checked against the 7.2 dump).

## Persistence

Tag `player-core/items`, scope `Player`, schema 1. `changed`:
`changed_on_root::<ItemStacks>`, `ItemHistory`, `ItemCooldowns`, `CurrencyDebt`,
`MaterialDeletes`, `DeleteReturns`, `ItemLimitRecords`, `DropCounts`, `ObtainTotals`,
`UsedUnlocks`, or
`changed_on_objects::<Weapon>`,
`Reliquary`, `EquipLock`. The tag claims every weapon and artifact entity it lists
(`LoadCx::claim`); `TrialEquip` entities are skipped on save.

```proto
message ItemCompBin {
  repeated StackBin stacks = 1;
  repeated WeaponBin weapons = 2;
  repeated ReliquaryBin reliquaries = 3;
  repeated uint32 history = 4;
  map<uint32, uint64> item_cd_map = 5;           // cd group to player time ms, official name
  map<uint32, uint32> currency_debt = 6;          // currency item id to debt
  map<uint32, DeleteBatchesBin> deletes = 7;      // expiring material id to its batches
  map<uint32, uint32> deleted_owed = 8;           // DeleteReturns.deleted
  map<uint32, uint32> returns_owed = 9;           // DeleteReturns.returns
  map<uint32, ItemLimitRecordBin> item_limits = 10;  // limit type code to its record
  DropCountsBin drop_counts = 11;
  map<uint32, uint32> obtain_totals = 12;         // item id to all ever obtained
  repeated uint32 used_unlocks = 17;              // 7.2-only unlock items used on gain
}
message ItemLimitRecordBin { fixed64 last_refresh_ms = 1; repeated ItemLimitCountBin counts = 2; }
message DropCountsBin { fixed64 daily_refresh_ms = 1; map<uint32, uint32> daily = 2;
  map<uint32, uint32> history = 3; map<string, ActivityDropCountsBin> activities = 4; }
message ActivityDropCountsBin { fixed64 last_refresh_ms = 1; map<uint32, uint32> counts = 2; }
message ItemLimitCountBin { uint32 item_type = 1; uint32 index_value = 2; uint32 count = 3; }
message DeleteBatchesBin { map<uint32, uint32> count_by_delete_time = 1; }  // Unix seconds
message StackBin { uint32 item_id = 1; fixed64 guid = 2; uint32 count = 3; }
message WeaponBin { fixed64 guid = 1; uint32 item_id = 2; uint32 level = 3; uint32 exp = 4;
  uint32 promote_level = 5; uint32 refinement = 6; bool locked = 7; }
message ReliquaryBin { fixed64 guid = 1; uint32 item_id = 2; uint32 level = 3; uint32 exp = 4;
  uint32 main_prop_id = 5; repeated uint32 append_prop_ids = 6; bool locked = 7; }
```

Load rules (agent):

- A stack or equipment whose item id is no longer in the pack is kept unchanged and not sent to the
  client (`warn!` once per id), so a pack rollback does not destroy items.
- A guid seen twice keeps the first and logs `error!`.
- A save without `used_unlocks` loads with no `UsedUnlocks`, the same as one that used none.
- Migrations follow 015: a meaning change bumps the schema and adds an `upgrade_v<n>` step with a
  saved payload test. New fields get their lines in the crate's lock file (007, 010).
- 021's one blob per tag (all equipment in this one) is measured here once a full account exists.

## Events and intents

Publishes `PlayerEvent` variants `ItemsObtained`, `ItemsLost`, `ItemUsed`, `WeaponUpgraded`,
`WeaponPromoted`, `WeaponRefined`, `RelicUpgraded` (mechanism 1; leaves subscribe directly).
Publishes `UseOpOnGain`. `grant_or_mail` pushes `SendOverflowMail { uid, items, reason, item_limit }` with
a whole reward batch (mechanism 2; executor in the game, 065). Applies the `ChargeBack` offline op
(015). Writes shared `EquipSummary`
(mechanism 3). `grant`, `check_cost`, `pay`, `check_use`, `consume` are the player-side steps of
032's transactions (mechanism 5). Reads 057's `WorldFacts` for co-op fetter exp (mechanism 6).

## Packets

Handled here: `WeaponUpgradeReq`, `CalcWeaponUpgradeReturnItemsReq`, `WeaponPromoteReq`,
`WeaponAwakenReq`, `ReliquaryUpgradeReq`, `ReliquaryDecomposeReq`,
`SetEquipLockStateReq`, `SetIsAutoUnlockSpecificEquipReq`, `DestroyMaterialReq`,
`McoinExchangeHcoinReq`, `DropItemReq`, `TakeMaterialDeleteReturnReq`. The game seam registers the upgrade handlers, `SetEquipLockStateReq`
and `UseItemReq`, each behind official `isCurAvatarOnScene`.

Sent: `PlayerStoreNotify`, `StoreWeightLimitNotify`, `StoreItemChangeNotify`, `StoreItemDelNotify`,
`ItemAddHintNotify`, `CheckAddItemExceedLimitNotify`, `ItemCdGroupTimeNotify`,
`MaterialDeleteUpdateNotify`, `MaterialDeleteReturnNotify`, and every response
above. Order inside one settle: currency props, store change, store delete, add hint, exceed
limit, then the response (above; to verify in-game).

## Data

Rows for 017 (`excel/item.rs`, `excel/weapon.rs`), all named in the 7.2 dump unless marked:

- `MaterialExcelConfigData` (10,679 rows): `id`, `itemType`, `materialType`, `stackLimit`,
  `maxUseCount`, `useTarget`, `itemUse[] { useOp, useParam[] }`, `useOnGain`, `useLevel`,
  `cdTime` (read as `cd_time_s`), `cdGroup`, `satiationParams`, `destroyRule`, `rankLevel`,
  `isForceGetHint`, `noFirstGetHint`. Enums `ItemUseOp`,
  `ItemUseTarget`, `MaterialType`, `DestroyRule` with `Unknown`.
- `WeaponExcelConfigData`: `id`, `gadgetId`, `rankLevel` (017's `WeaponRow.rank_level`, which
  024 adds; this plan only reads it), `weaponBaseExp`, `weaponPromoteId`, `skillAffix`,
  `awakenCosts`, `awakenMaterial`, `initialLockState`, `enhanceRule` (34 weapons carry 1 in
  7.2), `destroyReturnMaterial`, `weaponProp`.
- `WeaponLevelExcelConfigData` (`requiredExps` by rank), `WeaponPromoteExcelConfigData`
  (`costItems`, `coinCost`, `unlockMaxLevel`, `requiredPlayerLevel`, `addProps`).
- `ReliquaryExcelConfigData` (4,352 rows): `rankLevel`, `mainPropDepotId`, `appendPropDepotId`,
  `appendPropNum` (absent means 0), `addPropLevels`, `maxLevel`, `baseConvExp`, `setId`,
  `equipType`.
- `ReliquaryLevelExcelConfigData` (`rank`, `level`, `exp`, `addProps`),
  `ReliquaryMainPropExcelConfigData` (`id`, `propDepotId`, `propType`),
  `ReliquaryAffixExcelConfigData` (`id`, `depotId`, `propType`, `propValue`).
- `ReliquaryPowerupExcelConfigData`: multiples only (1, 2, 5 in 7.2), in excel order, as
  `ItemTables.reliquary_powerups`.
- `HomeWorldFurnitureExcelConfigData`: `id`, `itemType`, `stackLimit`, `specialFurnitureType`
  (only `VirtualFurnitrue` is read).
- `ConstValueExcelConfigData`: `CONST_VALUE_WEAPON_LEVELUP_COST`,
  `CONST_VALUE_RELIQUARY_LEVELUP_COST`, `CONST_VALUE_FOOD_WEAPON_EXP_DISCOUNT_PARAM`,
  `CONST_VALUE_FOOD_RELIQUARY_EXP_DISCOUNT_PARAM`, `CONST_VALUE_UPGRADE_WEAPON_RETURN_MATERIAL_ID`,
  `CONST_VALUE_PACK_MAX_WEIGHT`, `CONST_VALUE_MULTI_PLAY_FETTER_EXP_RATIO`,
  `CONST_VALUE_MATERIAL_ITEM_LIMIT`, `CONST_VALUE_WEAPON_ITEM_LIMIT`,
  `CONST_VALUE_RELIQUARY_ITEM_LIMIT`, `CONST_VALUE_FURNITURE_ITEM_LIMIT` (values 0 and 1).

Missing for 7.2, `Server/` overlay tables (018 format) seeded from fan-made data as the human
allowed:

- Sub stat `weight` and `upgradeWeight` per affix row: overlay `ReliquarySubStatWeight` (key
  `affixId`); AstaPS-Resource's `ExcelBinOutput/ReliquaryAffixExcelConfigData.json` carries both
  from an older client.
- Power-up weights for 1, 2, 5: optional overlay `Server/ReliquaryPowerupWeight.json` (key
  `multiple`, `[{"multiple": 2, "weight": 9}]`), to seed from Grasscutter's 90, 9, 1 per hundred;
  a multiple the excel lacks or one weighted twice fails the load, and without the file every
  weight is 0 and the rate is 1. The 7.2.0 pack does not carry it yet (018).
- Main stat weights: overlay `ReliquaryMainStatWeight` (key `mainPropId`, one weight per main
  prop row, as official `ReliquaryMainPropExcelConfig.weight`; agent, replacing `depotId`),
  seeded and marked fan-made, as the human allowed. AstaPS-Resource's
  `ExcelBinOutput/ReliquaryMainPropExcelConfigData.json` at `6cfecfb5` carries a `weight` on
  every row (0 on the flat HP, ATK and DEF of depot 1000, 1334 on its HP%), so the seed exists.
  Until the pack holds the table no artifact can be granted, since fixed stats are not built
  (M4).
- Row shapes, read with the `Item` area, both optional, a row naming an id the excel table lacks
  or a repeated id failing the load: `Server/ReliquaryMainStatWeight.json`
  `[{"mainPropId": 10002, "weight": 1334}]`, `Server/ReliquarySubStatWeight.json`
  `[{"affixId": 101021, "weight": 150, "upgradeWeight": 1000}]`. 017 writes the weights onto
  `ReliquaryMainPropRow.weight` and `ReliquaryAffixRow.weight`, `upgrade_weight` (0 without a
  row).
- Strongbox recipes: `ReliquaryDecomposeExcelConfigData` (017's `CraftTables::reliquary_decomposes`,
  `excel/craft.rs`): `id`, `needReliquaryCount`, `needReliquaryRankLevel` and `dropId`, which the
  7.2 data strips and the pack seeds from the official 3.4 rows (recipes 1 to 14, drops 23100000
  to 23100130 in steps of 10, whose trees `Server/DropTable.json` already holds); from pack
  `7.2.0-wave97` also recipes 15, 18, 19, 21, 23, 24, 30 to 33 and 35 to 40, on the same
  numbering; recipes 16, 17, 20, 22, 25 to 29 and 34 have none (`079#strongbox-output-pools`).
- Expiring materials: overlay `Server/MaterialDelete.json` (key `id`; `expireType`,
  `expireTimeParam[3]`, `returnItemMap`, `roundType`, the 3.4 columns), empty until server-only
  rows land (`079#expiring-material-delete-rows`).

## Tests

Unit tests, in the file they cover; table rows are built in memory from 7.2 values:

- `stacks.rs`: `a_new_stack_gets_a_guid_and_loses_it_at_zero`,
  `currency_ids_and_props_map_both_ways` (all seven, `GcgCoin` included),
  `guid_lookup_finds_the_stack_item`, `a_charge_back_past_zero_becomes_debt`,
  `a_charge_back_within_the_count_owes_nothing`, `a_charge_back_adds_to_what_is_already_owed`,
  `a_debt_past_u32_max_is_refused_and_changes_nothing`,
  `resin_and_legendary_keys_cannot_be_charged_back`,
  `a_grant_repays_debt_before_adding`, `a_player_in_debt_cannot_pay_even_with_the_count_held`,
  `resin_and_legendary_keys_carry_no_debt`; the game's `save/offline.rs`:
  `a_charge_back_op_owes_what_the_player_does_not_hold`,
  `a_charge_back_op_of_an_item_that_carries_no_debt_is_rejected`,
  `a_charge_back_op_of_nothing_applies_and_owes_nothing`.
- `grant.rs`: `granting_equal_ids_merges_them_into_one_change`,
  `an_unknown_item_id_is_reported_and_nothing_else_changes`,
  `grant_keeps_a_material_past_its_stack_limit`, `grant_loses_equipment_past_the_hard_limit`,
  `check_grant_refuses_the_whole_batch_when_one_item_passes_a_soft_limit`,
  `check_loose_passes_a_batch_that_goes_past_the_soft_limit`,
  `check_loose_refuses_a_weapon_when_weapons_are_already_at_the_soft_limit`,
  `check_loose_sets_is_drop_and_check_grant_does_not`,
  `loose_exceeded_names_the_full_store_without_a_notify`,
  `a_reason_that_hides_the_exceed_notify_refuses_without_sending_it`,
  `a_currency_past_its_cap_refuses_without_the_exceed_notify`,
  `grant_or_mail_refuses_without_the_exceed_notify`,
  `check_grant_refuses_legendary_keys_past_the_configured_limit`,
  `grant_adds_legendary_keys_past_the_limit`,
  `grant_or_mail_mails_the_whole_reward_when_any_part_does_not_fit`,
  `grant_with_stack_limit_drops_the_excess_and_skips_a_full_stack`,
  `grant_with_stack_limit_grants_nothing_when_every_line_is_full`,
  `the_soft_and_hard_limits_default_to_the_7_2_constants`,
  `a_use_on_gain_avatar_card_creates_the_avatar_and_stores_nothing`,
  `a_book_is_used_on_gain_up_to_its_stack_limit_and_not_stored`,
  `adventure_exp_goes_to_the_player_level`,
  `adventure_exp_at_rank_sixty_is_granted_as_mora_by_overflow_transform`,
  `adventure_exp_on_a_level_the_table_lacks_is_not_reported_obtained`,
  `avatar_exp_goes_to_every_active_team_avatar`,
  `invokation_exp_is_reported_as_obtained_and_not_stored`,
  `tribe_exp_is_reported_as_obtained_and_not_stored`,
  `resin_is_capped_at_the_hard_max`, `room_for_returns_the_count_left_under_the_item_cap`.
- `pay.rs`: `check_cost_sums_equal_ids_before_comparing`,
  `a_short_currency_reports_its_own_retcode`, `a_locked_food_weapon_is_rejected`,
  `a_worn_food_weapon_is_rejected`, `paying_removes_stacks_and_despawns_equipment`.
- `notify.rs`: `one_settle_round_sends_one_store_change_with_every_item`,
  `store_change_precedes_delete_and_hint`, `auto_recover_grants_send_no_hint`,
  `an_overflow_transform_is_hinted_apart_and_merged_into_the_item_list`,
  `a_transformed_item_alone_is_appended_to_the_item_list_as_not_new`,
  `item_proto_affix_map_maps_each_skill_affix_to_the_refinement`.
- `weapon.rs`: `one_mystic_ore_takes_a_five_star_weapon_from_level_1_to_7_with_50_exp`
  (7.2 golden), `three_mystic_ores_take_a_five_star_weapon_to_level_11_with_1675_exp`,
  `food_weapon_exp_is_base_plus_four_fifths_of_its_total_rounded_up`,
  `upgrade_mora_is_one_tenth_of_base_and_ore_exp_and_at_least_one`,
  `mora_is_charged_for_exp_past_the_cap`, `a_feed_that_wastes_a_whole_food_is_refused`,
  `leftover_exp_returns_the_largest_ores_first`,
  `exp_past_the_promote_cap_is_leftover`, `promotion_needs_the_level_at_the_current_cap`.
- `awaken.rs`: `refining_with_a_rank_two_fodder_adds_two_ranks`,
  `refinement_never_passes_rank_five`, `each_step_pays_the_cost_of_the_rank_it_starts_at`,
  `a_step_at_the_max_refuses_the_whole_request`, `a_missing_awaken_cost_is_fail`,
  `a_copy_refines_the_target_and_leaves_the_bag`,
  `two_copies_refine_twice_and_pay_both_steps`, `a_locked_copy_is_equip_is_locked`,
  `a_worn_or_other_weapon_copy_is_fail`, `the_target_as_its_own_copy_is_fail`,
  `a_material_weapon_refines_with_its_material_count`,
  `a_copy_for_a_material_weapon_is_fail`, `a_weapon_at_rank_five_is_awaken_level_max`,
  `short_mora_is_item_count_not_enough`,
  `the_awaken_handler_answers_the_affix_maps_and_the_wearer`,
  `an_awaken_refusal_echoes_the_guids_only_once_the_target_is_owned`.
- `relic.rs`: `sixteen_thousand_three_hundred_exp_takes_a_five_star_artifact_from_0_to_4`
  (3000 + 3725 + 4425 + 5150, one append roll at level 5),
  `a_new_sub_stat_never_repeats_the_main_or_an_existing_stat`,
  `with_four_stats_an_upgrade_picks_only_present_stats`,
  `weighted_picks_follow_the_scripted_draws`, `power_up_multiplies_the_gain`,
  `an_empty_qualifying_depot_rolls_nothing_and_still_levels`.
- `use_item.rs`: `a_weapon_guid_is_not_usable`,
  `a_team_hp_item_heals_its_param_times_the_count`,
  `a_dead_avatar_target_is_refused_for_a_healing_item`,
  `a_revive_item_needs_a_dead_target`, `an_item_in_cooldown_is_refused`,
  `a_healing_dish_buffs_its_chosen_avatar_and_fills_its_satiation`,
  `a_full_avatar_refuses_a_satiation_dish`, `a_team_dish_adds_a_team_buff_with_its_own_time`,
  `a_revive_dish_relives_then_buffs_its_dead_target`,
  `a_revive_dish_is_refused_for_the_current_avatar_or_a_dead_team`,
  `a_missing_target_is_an_invalid_target`,
  `an_op_nobody_claims_makes_the_item_unusable`, `a_blocked_world_op_makes_the_item_unusable`,
  `consume_returns_world_effects_in_row_order`,
  `opening_random_chests_rolls_the_drop_with_the_used_count_and_player_level`,
  `a_select_chest_grants_only_the_chosen_option`.
- `expire.rs`: `a_count_down_batch_expires_its_seconds_after_it_was_obtained`,
  `a_delay_week_batch_expires_in_the_later_week`, `a_date_time_material_expires_all_at_once`,
  `returns_round_by_the_round_type`, `spending_takes_the_earliest_batch_first`,
  `taking_returns_grants_only_the_requested_type`, `a_relog_after_the_delete_time_expires_on_spawn`.
- `persist.rs`: `item_comp_bin_encodes_to_the_golden_bytes`,
  `an_item_missing_from_the_pack_survives_a_load_and_save_unchanged`,
  `equipment_guids_round_trip_and_stay_claimed`, `trial_equipment_is_not_saved`,
  `currency_debt_round_trips_and_drops_a_currency_without_debt`.

In-game checks live in `docs/CATALOGUE.md` (1, Account, login and the player, and 4, World:
gadgets) under the feature each proves:

- Granting, the bag and its limits: ACC-87, ACC-88, ACC-89, ACC-94, ACC-95, ACC-97, ACC-104; the
  chest side WLD-229.
- Weapons: ACC-116, ACC-117, ACC-119, ACC-260.
- Artifacts and the strongbox: ACC-122, ACC-264.
- Item use: ACC-108, ACC-111.
- Expiring materials: ACC-124.
- Charge backs and currency debt: ACC-39, ACC-106.

## References

- hk4e-sources: `gameserver/src/player/item/player_item_comp.cpp` (`addItemBatch`,
  `grantRewardsOrSendMail`, `checkAddItemBatch`, `checkFrontLooseAddItemBatch`,
  `addItemBatchWithStackLimit`, `tryNotifyCheckAddItemExceedLimitNotify`, `addHcoin`,
  `subHcoinNegative`, `checkMaterialDelete`, `takeMaterialDeleteReturnItem`,
  `getMaterialDeleteReturnType`, `checkSubItemBatch`, `internalUseItem`, `filterUseTarget`,
  `weaponUpgrade`, `checkWeaponUpgradeAndReturnItems`, `getWeaponUpgradeExp`, `weaponPromote`,
  `weaponAwaken`,
  `reliquaryUpgrade`, `generateReliquaryMainPropId`, `setEquipLockState`,
  `destroyItemAndReturnMaterial`,
  `notifyDropHint`, `notifyAllData`), `gameserver/src/player/item/item_store.cpp`,
  `gameserver/src/player/item/pack_item_store.cpp` (`getMaxWeight`),
  `gameserver/src/player/item/item_store.cpp` (`checkAddItemBatch`, `addItemBatch`: hard limits),
  `gameserver/src/player/item/material.cpp` (`addCount`, delete info),
  `gameserver/src/player/player_offline_msg_comp.cpp` (`subCoinNegativeOp`), `weapon.cpp`,
  `reliquary.cpp`, `equip.cpp`,
  `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp` (`getItemHardLimitByItemType`,
  `checkItemLimitConfig`), `hk4e_data/src/txt_data_manual/MaterialExcelConfig.cpp`
  (`rewriteMaterialDeleteExcelConfig`), `hk4e_data/src/txt_data_auto/MaterialExcelConfig.gen.cpp`
  (`MaterialDeleteExcelConfig::init`), `hk4e_data/src/math_def.cpp` (`multiplyFloatToUInt`),
  `hk4e_data/src/txt_data_manual/ReliquaryExcelConfig.cpp` (`generateAppendPropId`,
  `generateMainPropId`, `randomPowerUpRate`), `hk4e_proto/src/server_only/bin.server.pb.cc`
  (`PlayerItemCompBin`, `ItemBin`, `WeaponBin`, `ReliquaryBin`, `MaterialBin`).
- Grasscutter: `src/main/java/emu/grasscutter/game/systems/InventorySystem.java` (`upgradeRelic`,
  `upgradeWeapon`, `calcWeaponUpgradeReturnItems`, `getLeftoverOres`, `refineWeapon`,
  `promoteWeapon`, `destroyMaterial`, `useItem`),
  `src/main/java/emu/grasscutter/game/inventory/Inventory.java` (`addVirtualItem`, `payItems`),
  `src/main/java/emu/grasscutter/game/inventory/GameItem.java` (`addAppendProp`,
  `upgradeRandomAppendProp`),
  `src/main/java/emu/grasscutter/game/props/ItemUseAction/` (one class per op).
- AstaPS: `src/main/java/emu/grasscutter/config/ConfigContainer.java` (`InventoryLimits`),
  `src/main/java/emu/grasscutter/server/packet/send/PacketStoreWeightLimitNotify.java`.
- AstaPS-Resource: `ExcelBinOutput/ReliquaryAffixExcelConfigData.json` (sub stat weights).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_item.proto`, `define.proto` (`ActionReasonType`,
  `StoreType`), `retcode.proto`.
- animegamedata2: `ExcelBinOutput/MaterialExcelConfigData.json`,
  `ExcelBinOutput/WeaponLevelExcelConfigData.json`,
  `ExcelBinOutput/ReliquaryLevelExcelConfigData.json`,
  `ExcelBinOutput/ConstValueExcelConfigData.json`.

## Tasks

- [x] 017 rows for materials, weapons, artifacts, furniture and the constants above, with
  `Unknown` enum variants; fixture rows for the tests.
- [x] 018 overlay entries `ReliquarySubStatWeight`, `ReliquaryPowerupWeight`,
  `ReliquaryMainStatWeight`, seeded from fan-made data, and `MaterialDelete`.
- [ ] Fill the material delete overlay past the official 3.4 server's 98 rows. Not client
  recovery: the 7.2 client holds only the Beyond table. Blocked: server data
  (`079#expiring-material-delete-rows`, ACC-124).
- [x] `stacks.rs`, `equipment.rs`: tests, then components and `spawn_equipment`. Built:
  `crates/open-shen-player-core/src/item/{stacks,equipment}.rs`.
  - [x] M2: `ItemStacks`, `Stack`, `ItemHistory`, `count`, `Currency`.
- [x] `weapon.rs` and `relic.rs` pure functions: golden tests red, then green. Built:
  `crates/open-shen-player-core/src/item/{weapon,relic,relic_upgrade}.rs`; refinement is `refine` in
  `awaken.rs`.
  - [x] M2: `roll_main`, `roll_append`, `initial_appends` for a new artifact.
  - [x] M4: weapon upgrade math, artifact `apply_exp` and `roll_power_up`
    (`relic_upgrade.rs`); not `refine_level`.
- [x] `pay.rs`: tests, then `check_cost`, `check_equipment_cost`, `pay`. Built:
  `crates/open-shen-player-core/src/item/pay.rs`.
  - [x] M2: `Cost`, `CostToken`, `check_cost` and `pay` for currencies.
- [x] `stacks.rs` debt: tests, then `CurrencyDebt`, `charge_back`, the `ChargeBack` offline op;
  hand 035 the command contract.
- [x] `limits.rs`, `grant.rs`: tests, then `grant`, `grant_equipment` (056 calls stubbed with
  `todo!()` until 056 lands), `check_grant`, `check_loose`, `grant_or_mail`,
  `grant_with_stack_limit`, `room_for`; hand each calling plan its check. Built:
  `crates/open-shen-player-core/src/item/{limits,grant}.rs`.
  - [x] M2: `BagLimits`, `classify`, `grant`, `check_grant`, `check_loose`, `grant_or_mail` and
    `room_for` for currencies, applied exp and weapons.
  - [x] M2: materials (no `useOnGain`) in `classify`, `grant`, both checks and `room_for`, their
    stacks in the store change and the login store.
  - [x] Adventure exp through 054's `add_exp`, with its overflow transform granted and hinted.
  - [x] Resin grants and payments call 054's `resin::on_changed`.
  - [x] M2: artifacts (rolled, `EquipInit::NEW_RELIQUARY`) and furniture in `classify`, `grant`,
    both checks, `room_for`, the store change, the login store and `ItemCompBin.reliquaries`.
  - [x] M2: avatar exp to each active-team avatar through 056's `avatar::add_exp`; fetter exp
    waits on 056's fetter exp.
  - [x] M2: `grant_with_stack_limit`, and the seam's chest bag lines through it.
  - [x] `ITEM_USE_UNLOCK_CODEX` in `ON_GAIN_OPS`: a book is used on gain and emits `ItemUsed`
    for 067's codex; test first.
- [x] `expire.rs`: tests, then batches, the timer, `TakeMaterialDeleteReturnReq` and
  `delete_info` in `item_proto`. Built: `crates/open-shen-player-core/src/item/expire.rs`, on 018's
  `Server/MaterialDelete.json` overlay (`crates/open-shen-resources/src/server/material_delete.rs`).
- [x] `notify.rs`: ordering tests, then `StoreBatch`, `flush_store`, `item_proto`, `notify_all`.
  Built: `crates/open-shen-player-core/src/item/notify.rs`.
  - [x] M2: `StoreBatch` and `flush_store` with the store change and the hints after the props.
- [x] Weapon and artifact handlers; lock, destroy and exchange handlers.
  - [x] `ReliquaryDecomposeReq` (7.2 24368): official's checks in order, the drop roll, the
    artifacts taken and the rolled ones given, in
    `crates/open-shen-player-core/src/item/strongbox.rs` (ACC-264).
  - [ ] The strongbox's artifacts for the 7.2-only recipes 15 to 40. Blocked: server data
    (`079#strongbox-output-pools`).
  - [x] `McoinExchangeHcoinReq` (7.2 6708, recovered from the client), in
    `crates/open-shen-player-core/src/item/exchange.rs`.
  - [x] `DropItemReq` (7.2 3858), the official no-op answer, in `destroy.rs`.
  - [x] M4: `WeaponUpgradeReq`, `CalcWeaponUpgradeReturnItemsReq`, `WeaponPromoteReq`,
    `ReliquaryUpgradeReq`, with `check_equipment_cost` and `CostToken::and`.
  - [x] M4: `SetEquipLockStateReq` (`set_lock`).
  - [x] `SetIsAutoUnlockSpecificEquipReq` (7.2 9706), in `equipment.rs`.
  - [x] M4: `DestroyMaterialReq`, in `crates/open-shen-player-core/src/item/destroy.rs`.
- [x] `use_item.rs`: tests, then `check_use`, `consume`, `UseOpClaims`; hand 032 the signatures.
  Built: `crates/open-shen-player-core/src/item/use_item.rs`.
  - [x] M4: the rules, `ADD_ITEM`, `OPEN_RANDOM_CHEST`, the energy and stamina effects, cooldowns,
    and the seam's `UseItemReq`; the other ops are listed under Item use.
  - [x] Use targets, the satiation filter, `RELIVE_AVATAR` and `ADD_SERVER_BUFF` with 043's buffs
    and satiation.
- [x] `persist.rs`: golden and round-trip tests, then `ITEMS`. Built:
  `crates/open-shen-player-core/src/item/persist.rs`.
  - [x] M2: stacks and history in `ItemCompBin`.
- [x] Record the in-game items.

## Open questions

1. Answered (12-05, client): virtual item 206 (the pose shop coin) is a kept count on
   `PROP_PLAYER_ROLE_COMBAT_COIN` (10053). The 7.2 client's virtual item count lookup
   (0x148450A90, case 206) reads it there, while the Theater module keeps its run coin from 312
   and 7853 and never reads 10053 (082 open question 5). Written into "Virtual items by storage".

Answered and written into the design above: the exceed notify (`ActionReason` is a
struct carrying the official show flag and message type, and the checks send the notify), and the
Legendary Key limit (a `[game.player.bag]` setting, default 3).

## Progress

- [11-17-2026] (22:01:52) 069 knock-on: the tribe exp items 319 to 324 are
  `AppliedVirtual::TribeExp` and emit `ItemsObtained` only, as `HomeExp` and `GcgExp` do; 069's
  `tribal` applies them.
- [11-17-2026] (22:14:11) Review fix: `classify` reads the tribe exp ids from the
  `TribalReputation` rows' `virtualItemId`, as 069 treats them, instead of a fixed 319 to 324.
- [11-17-2026] (23:53:49) Follow-up: `WeaponRow.rank_level` (`rankLevel`) is 024's to add to
  017; this plan only reads it.
- [11-18-2026] (04:11:55) 017 agent: `WeaponRow` carries `rank_level` and every weapon field under
  Data, plus `destroy_return_material_count`; 7.2 has no `initialLevel`. The material, reliquary,
  furniture and relic prop rows are not added yet: `ItemTables` cannot gain fields until
  world-scene's test pack builds it with `..ItemTables::default()`.
- [11-18-2026] (13:04:56) M1 slice built test-first in `src/item/`, written into the design above:
  `equipment.rs` (`Weapon`, `EquipLock`, `EquipInit::Weapon` with `NEW_WEAPON` at level 1,
  promote 0, refinement 0, `ItemError`, the weapon spawn with a `next_guid` guid and the
  `initialLockState` lock, `EquipSummary` written at spawn and on `Spawned`), `grant.rs`
  (`grant_equipment(world, player, item_id, init) -> GrantReport` with `obtained` and `unknown`;
  no `reason` and no `lost` until something reads them), `notify.rs` (`item_proto` for weapons,
  `notify_all` at burst rank 400 with `StoreWeightLimitNotify` then `PlayerStoreNotify`, and the
  immediate `StoreItemChangeNotify` of a grant), `persist.rs` (`ITEMS` with `ItemCompBin.weapons`
  only; field 1 is kept for the stacks; a weapon id the pack lacks is kept, gets no
  `EquipSummary` and is never sent; a guid saved twice keeps the first). 056's `obtain` grants
  and wears the initial weapon through `grant_equipment`. Corrections: the wire `affix_map` is
  `skillAffix -> refinement`, and the initial weapon's store change precedes `AvatarAddNotify`
  (both above). Not built: materials, currencies and debt, `classify`, `grant` and the bag
  checks, `pay`, bag limits as checks (the burst reads the four soft limits straight from
  `ConstValues`), artifacts, item use, cooldowns and `ItemCdGroupTimeNotify`, expiry, locking
  and destroy handlers, conversions, weapon upgrade math, `StoreBatch` and `flush_store`,
  `ItemHistory`, the `ItemsObtained` event, `ClosedItemNotify`, `ReliquaryFilterStateNotify`.
  In-game checks recorded unticked in `src/item/INDEX.md`.
- [11-18-2026] (13:24:04) Review fixes: a weapon with `initialLockState` 2 now starts locked
  unless `IS_AUTO_UNLOCK_SPECIFIC_EQUIP` is set, as official `Equip::init` does for weapons and
  relics alike (design text above corrected). `EquipSummary` is written by the avatars' `Spawned`
  hook before it reads them, instead of an items hook that had to be registered first.
- [11-18-2026] (13:45:52) The field weapon's `SceneWeaponInfo` now carries every field official
  `AvatarWeaponGadget::toClient` sets: `gadget_id` from 017's new `WeaponRow.gadget_id`, and
  `ability_info` and `renderer_changed_info` present and empty, as a born weapon's are (no applied
  ability, client not inited, no renderer change). `entity_id` stays world-scene's (041). Built in
  player-core's `avatar/info.rs` `scene_weapon`; `EquipSummary` is unchanged, the gadget id is
  read from the row.
- [11-18-2026] (14:02:58) M2 slice built test-first (`feat/player-core-grant`), written into the
  design above: `stacks.rs` (`ItemStacks` with a guid per stack, currencies included, `Stack`,
  `ItemHistory`, `count`, `Currency` with 205 as the 7.2 card game coin), `limits.rs`
  (`BagLimits` from the four limit constants and the pack weight, the world default unless the
  preset inserts one), `classify` (currencies, applied exp, weapons), `grant` (merge, the
  currency caps, weapons past the hard limit lost, `ItemHistory` for `is_new`, `ItemsObtained`),
  `check_grant`, `check_loose`, `grant_or_mail`, `room_for`, `pay.rs` (`check_cost` and `pay` for
  currencies, `ItemsLost`), `StoreBatch` and `flush_store` after 054's prop flush (store change,
  then one hint per grant), the burst's `StoreWeightLimitNotify` from `BagLimits`, `ItemCompBin`
  stacks and history, and 054's seam (`prop` and `all_props` read the currencies,
  `queue_currency_notify`, `raise_past_objects` counts stack guids). Deviations, official 3.4:
  Genesis and home exp are refused by `grant`; hints go out for every reason but `AUTO_RECOVER`
  and `BUY_RESIN`; a zero, applied or unknown cost line is `FAIL`; the checks drop `reason`
  until the exceed notify is settled (open question). Blocked on 017: `MaterialRow` and the
  furniture and reliquary rows do not exist (`ItemTables` holds only `ConstValues`), so
  materials, furniture and artifacts classify as `None`, and the stack limit checks,
  `grant_with_stack_limit`, use-on-gain, kind limits and `StoreItemDelNotify` (nothing sent is
  ever removed yet) are not built; `TribeExp` waits on 069's `TribalReputation` rows. Not built:
  `CurrencyDebt` and `charge_back` (debt props read 0), `check_equipment_cost`, `CostToken::and`,
  the exceed notify. Adventure, avatar and fetter exp are lost with a `warn!` until 054's
  `add_exp` and 056's avatar exp exist; resin grants and payments skip `resin::on_changed`,
  which 054 has not built. The initial weapon's store change still precedes `AvatarAddNotify`.
  In-game checks recorded unticked in `src/item/INDEX.md`.
- [11-18-2026] (15:07:39) Review fixes, official 3.4, written into the design above: `check_grant`
  fails an unclassified id, Genesis and home exp, and `check_loose` an unclassified id (`FAIL`),
  so `grant_or_mail` mails them and `room_for` answers 0; this replaces the earlier pick that let
  Genesis pass. A currency past its cap answers `Currency::exceed_limit` instead of
  `ITEM_EXCEED_LIMIT`. `merge` splits a sum past `u32` off: lost by `grant`, refused by the checks,
  mailed whole. `ItemsLost` lists what `pay` took. `grant` returns nothing for an entity with no
  `PlayerUid`. `grant_equipment` records the initial weapon in `ItemHistory`. Not built: the
  Legendary Key limit, whose 7.2 value is not recovered (open question).
- [11-18-2026] (16:18:39) Review fixes: `check_grant` refuses any non-currency sum past `u32`
  with `ITEM_EXCEED_LIMIT`, so `grant_or_mail` mails it whole instead of losing the excess. The
  grant in-game checks name a drop of only Mora and a weapon, with a control step, since a
  material is refused until 017's rows land.
- [11-18-2026] (17:14:33) Wiring slice (`feat/player-core-item-wiring`), written into the design
  above: `grant` sends adventure exp (102) to 054's `add_exp` with the grant's reason, adds the
  returned `ExpOutcome.converted` in the same grant with `OVERFLOW_TRANSFORM` and
  `ObtainedItem.by_overflow_transform`, and reports 102 with the exp kept, none when all of it
  spilled, as official `tryLevelUp`; the hint lists transform results in
  `overflow_transformed_item_list` and folds them into `item_list`. Avatar and fetter exp are
  still lost with a `warn!` until 056's avatar exp exists. Weapon `initialLockState` 2 (answered:
  follow the relic rule) needed no change: official `Equip::init` reads
  `PlayerBasicComp::getIsAutoUnlockSpecificEquip`, the saved basic flag sent as prop 10044, for
  relics and weapons alike, and `spawn_equipment` already reads that prop. Not built: the
  `resin::on_changed` call from resin grants and payments, since 054 has no `on_changed` yet;
  `SetIsAutoUnlockSpecificEquipReq`, which sets the flag, has no handler. In-game check recorded
  unticked in `src/item/INDEX.md`.
- [11-18-2026] (17:31:40) Review fix: `add_exp` reports nothing absorbed when the player's level
  has no row in the level table, so `grant` no longer lists item 102 as obtained while storing
  none of it.
- [11-18-2026] (18:26:20) Human answers built test-first (`feat/player-core-drain2`), written into
  the design above: `ActionReason` is a struct carrying `reason_type`,
  `is_show_check_add_item_exceed_limit_notify` (default true) and `item_exceed_msg_type` (default
  `DEFAULT`), built with `ActionReason::new` or `From<ActionReasonType>`; `check_grant` and
  `check_loose` take `&mut World` and the reason and send `CheckAddItemExceedLimitNotify` at once
  for a full weapon store (type 4, `is_drop` only for `check_loose`); `grant_or_mail` checks with
  the flag cleared, as official `grantRewardsOrSendMail`; `check_cost`, events and
  `SendOverflowMail` keep the bare type. `LegendaryKeyLimit` (default 3, `[game.player.bag]
  legendary_key_limit` through the world preset) caps Legendary Key in `check_grant` and
  `room_for`, not in `grant`. Not built: the official `is_by_overflow_transform` reason field,
  which 054's `add_exp` would read (the brief named only the two exceed fields), and the item id
  list of the notify, which waits on 017's material rows. In-game check recorded unticked in
  `src/item/INDEX.md`; it needs a world pickup that calls `check_loose`.
- [11-18-2026] (18:42:09) Review fixes (`feat/player-core-drain2`): the currency cap and `FAIL`
  tests now run with a full weapon store, so they catch an exceed notify sent before either code;
  `intent.rs` names `ActionReasonType` directly; 054 and 055 write the bare type where the code
  keeps it; 022 and 030 list `[game] region_id` and `[game.player.bag] legendary_key_limit`.
- [11-18-2026] (19:32:41) Material slice (`feat/game-gadget-interact`), on 017's new `MaterialRow`:
  `classify` answers `Material` for an `ITEM_MATERIAL` row without `useOnGain`. `grant` adds it
  whole, past `stackLimit` too (official `Material::addCount`), and loses only a new kind with
  material kinds at the hard limit. `check_loose` follows official `checkFrontLooseAddItemBatch`: a
  new kind with kinds at the soft limit names store type 2, a held count at `stackLimit` names the
  item; `check_grant` names an item whose held plus added count passes `stackLimit` and store type 2
  when the new kinds pass the soft limit. Both send one `CheckAddItemExceedLimitNotify` with every
  full stack and store. `room_for` answers the stack room, or 0 for a new kind at the soft limit.
  `material_kinds` counts material stacks only. Store changes and `PlayerStoreNotify` carry material
  stacks as `Item.material`. A row without `stackLimit` reads 0 and is refused by both checks, as
  the official comparisons do (7 `ITEM_MATERIAL` rows in 7.2). Not built: `useOnGain` (classified
  `None`, above), `grant_with_stack_limit`, `StoreItemDelNotify` (nothing removes a material yet),
  furniture and artifacts, output limits per `ItemLimit`. In-game check recorded unticked in
  `src/item/INDEX.md`.
- [11-18-2026] (20:01:17) From 032's interact review: gathering takes `check_grant`, as official
  `GatherComp::interact`, so the call site list above moves it out of `check_loose`. Until
  artifacts and furniture classify, a chest whose drop can reach one refuses with
  `GADGET_INTERACT_COND_NOT_MEET` before the roll (the seam checks `drop::reachable_items` against
  `classify`). 265 of the 763 7.2 gather rows give a `useOnGain` material (phlogiston, codex pages,
  converted items) and refuse with `FAIL` until item use exists.
- [11-18-2026] (20:48:02) From 054 (`feat/player-core-level-resin-debt`), test-first: `CurrencyDebt`
  with `Currency::debt_prop`, saved as `currency_debt` (field 6; a currency that carries no debt,
  or a 0, is dropped on load with a warning); a currency grant repays the debt first, reports the
  whole count, and queues the debt prop beside the currency prop; resin grants and payments call
  054's `resin::on_changed`, which sends `ResinChangeNotify`. Not built: `charge_back`, the
  `ChargeBack` offline op and `real_balance` (no caller in this slice), so debt only comes from a
  save for now.
- [11-18-2026] (21:43:01) Artifact and furniture grant
  (`feat/player-core-reliquary-furniture-grant`), test-first, written into the design above, so common chests can open: 017's `ReliquaryRow` reads
  its depots and `appendPropNum`, `FurnitureRow` its `stackLimit`, and the new
  `ReliquaryMainPropRow` and `ReliquaryAffixRow` carry the weights of the optional
  `Server/ReliquaryMainStatWeight.json` and `Server/ReliquarySubStatWeight.json` (row shapes under
  Data; the main stat key is `mainPropId`, agent). `relic.rs` rolls a new artifact as official
  `Reliquary::init`: main prop by weight, then exactly `appendPropNum` sub stats by `groupId`, the
  main prop's type excluded, a held stat upgraded past three (official `generateAppendPropId`);
  no extra-affix chance, since 7.2 ships a 3 and a 4 sub stat id per piece. `Reliquary` entities
  (level 1, unlocked: 7.2 rows have no `initialLockState`) count against the artifact limits in
  `grant`, both checks and `room_for` (store type 3), go out as `Equip.reliquary` in the store
  change and the login store, and save as `ReliquaryBin` (field 3; an id the pack lacks is kept
  and not sent). Furniture stacks in `ItemStacks` under its own `stackLimit` and furniture kind
  limit (store type 6) and goes out as `Item.furniture`. `classify` answers `None` for an artifact
  whose main depot has no weight, or whose append depot has none while `appendPropNum` is above
  0, so the seam's pre-roll check keeps such a chest closed. Blocked: the 7.2.0 pack has neither
  weight overlay, so on it every artifact still classifies `None` and Mondstadt common chests stay
  closed until 018 seeds both tables (AstaPS-Resource carries main and sub stat weights at
  `6cfecfb5`; the Data text that said it held none is corrected). Not built: the per-set main prop
  guarantee (server-only rows), `EquipSummary` for artifacts (nothing wears them yet), fixed main
  or sub stats in `EquipInit`, `ReliquaryLevelExcelConfigData` (upgrade only), level-up, set
  bonuses and locking. In-game checks recorded unticked in `src/item/INDEX.md`.
- [11-18-2026] (22:01:17) Review fixes on `feat/player-core-reliquary-furniture-grant`,
  test-first: furniture added to a held stack is clipped at `stackLimit` (official
  `Furniture::addCount`), the rest reported lost; `check_grant` and `room_for` refuse virtual
  furniture (`FAIL`, 0), and `check_loose` keeps official's `stackLimit` 0 refusal; `rollable`
  takes the worst draw, so a partial weight overlay keeps a chest closed rather than losing the
  artifact. The `equipment.rs`, `ItemError` and `relic.rs` blocks now match the built API; fixed
  main and sub stats are listed as not built.
- [11-18-2026] (22:15:47) Second review fixes, test-first: clipped furniture now reports its
  whole count as obtained with a store change, as official `AddItemResult.add_count`, and is no
  longer counted lost; `grant` keeps furniture lines apart, so a second line for the same id clips
  as a held stack. The `grant_equipment` and `check_grant` blocks and the weight overlay note match
  the code.
- [11-18-2026] (22:28:21) From 018 (`feat/resources-reliquary-weights`): the 7.2.0 pack now carries
  `Server/ReliquaryMainStatWeight.json` and `Server/ReliquarySubStatWeight.json`, seeded from
  AstaPS-Resource, so artifacts roll. New ignored `tests/pack.rs`
  (`every_item_a_common_mondstadt_chest_can_drop_classifies`): every item `drop::reachable_items`
  finds under every `解谜低级蒙德` row, levels 1 to 26, classifies, artifacts among them; seen
  failing on the pack without the two overlays. In scene 3, 428 of the 7,594 common chests with a
  drop still refuse (4,974 before the seed): 392 can reach the `useOnGain` material 2024 and 18
  each the virtual items 131 and 145, which `classify` does not know. 183 boss and blossom chests
  refuse as not built (048), 3,585 have no drop, and 14 name a drop id the drop tables lack.
- [11-19-2026] (00:09:40) From 048 (`feat/world-gadget-drop-items`), human answer on particles:
  a chest drop splits as official, so energy particles (2024, `ITEM_USE_ADD_ALL_ENERGY`) and the
  virtual items 131 and 145 drop as trifles and no longer refuse a chest. A picked particle dies
  and grants nothing: `classify` still answers `None` for `useOnGain`, and applying it waits on
  042's energy. 131 and 145 are official 3.4's LunaRite and Treasure Seelie activity coins
  (`checkAddVirtualItem` answers 860 while the activity is closed); a picked one refuses as
  `classify` does. Official adds bag drop lines with `addItemBatchWithStackLimit`, which this
  plan has not built; `grant` stands in. Nothing in player-core changed but a test row.

- [11-19-2026] (00:05:27) Sweep (`chore/m2-sweep-small-gaps`): the `[game.player.bag]` store limits
  were parsed and then ignored. The world preset now inserts them as player-core's `BagOverrides`,
  and `init_world` merges them onto `BagLimits::from_consts` with `BagLimits::overridden` (each set
  store replaces both its limits, `weight` stays the pack's); a world given `BagLimits` keeps them.
  Tests `an_override_replaces_only_its_own_store_and_never_the_weight`,
  `a_world_takes_the_pack_limits_under_the_preset_overrides` and the game's
  `a_preset_world_carries_the_bag_store_overrides`, seen failing first; in-game check on the game's
  `preset.rs` entry, not run. `tests/pack.rs` now skips with a line when `OPEN_SHEN_TEST_PACK` is
  unset instead of being `#[ignore]` (016 and 019 human answer).
- [11-19-2026] (01:03:18) 056 agent: `check_cost` now takes materials as well as currencies (a
  short material is `ITEM_COUNT_NOT_ENOUGH`, any other kind `FAIL`), and `pay` sends
  `StoreItemDelNotify` after the change notify for a stack paid to zero; artifacts get an
  `EquipSummary` like weapons, needed by 056's exp books, promotion and equip.
- [11-19-2026] (03:05:00) M2 re-sweep: `AvatarExp` (101) goes to 056's `avatar::add_exp` for each
  active-team avatar and is reported whole, as official `addMyAvatarExpForTeam`; `FetterExp` (105)
  is still lost until 056's fetter exp. `grant_with_stack_limit` built from official
  `addItemBatchWithStackLimit`, and the seam grants a chest's bag lines through it one at a time,
  as official `Scene::dropItem`; gathering and env animals keep `grant`. Tests
  `avatar_exp_goes_to_every_active_team_avatar`,
  `grant_with_stack_limit_drops_the_excess_and_skips_a_full_stack`,
  `grant_with_stack_limit_grants_nothing_when_every_line_is_full` and the seam's
  `a_chest_cuts_each_bag_line_at_its_stack_limit_where_gathering_keeps_it_all`, seen failing first.
- [11-19-2026] (03:31:00) 034 knock-on: `item::set_debt(world, player, currency, owed)` writes
  `CurrencyDebt` and queues the debt prop's notify, for the console's `PLAYER_WAIT_SUB_*` props;
  Resin and Legendary Key carry no debt and are left alone with a `warn!`. `charge_back` is still
  unbuilt.
- [11-19-2026] (05:10:00) M4 slice (`feat/player-item-upgrade-use`), test-first, official 3.4:
  017 reads `WeaponLevelExcelConfigData` (`WeaponTables.levels`), `WeaponPromoteRow` `costItems`,
  `coinCost`, `unlockMaxLevel`, `requiredPlayerLevel`, `ReliquaryRow` `maxLevel`, `baseConvExp`,
  `addPropLevels`, and the `ITEM_USE_ADD_WEAPON_EXP` and `ITEM_USE_ADD_RELIQUARY_EXP` ops.
  `pay.rs` gains `check_equipment_cost` (owned, unlocked, not worn, each guid once) and
  `CostToken::and`; `pay` despawns paid equipment with `StoreItemDelNotify`. `weapon.rs` is
  official `checkWeaponUpgradeAndReturnItems`, `getWeaponUpgradeExp` and `checkWeaponPromote`:
  open states 10 and 5, the food weapon itself `ITEM_INVALID_TARGET`, a repeated food or empty
  feed `FAIL`, ores read by their single `ITEM_USE_ADD_WEAPON_EXP` use (the material type check
  is dropped, every 7.2 ore passes it), food exp `ceil(base + total * 0.8)` summed in `f32`,
  Mora on base and ore exp only, the largest single item refusal, exp clamped to the cap with the
  rest returned greedily as the three return ores after a `check_grant`, then the level walk of
  `Weapon::addExp`. Promotion answers `WEAPON_PROMOTE_LEVEL_EXCEED_LIMIT`, `WEAPON_LEVEL_INVALID`,
  `PLAYER_LEVEL_LESS_THAN`, then the cost's retcode. `relic_upgrade.rs` (a new file beside
  `relic.rs`) is official `checkReliquaryUpgrade`, `getReliquaryUpgradeExp` and `reliquaryUpgrade`
  with open state 11, `baseConvExp` foods, Mora at the rank's cost ratio, and one `roll_append`
  per `addPropLevels` entry crossed. Both rewrite `EquipSummary`, queue the store change and
  rebuild a wearer's equip props and scene info; events `WeaponUpgraded`, `WeaponPromoted`,
  `RelicUpgraded`. The 7.2 `WeaponUpgradeReq` (5955), `CalcWeaponUpgradeReturnItemsReq` (20346)
  and `ReliquaryUpgradeReq` (27964) were recovered from the 7.2 client and mapped. Agent picks:
  power up is always 1, since no pack carries the `ReliquaryPowerupWeight` overlay; a target or
  food that is not the player's answers `FAIL`, as official's failed `findItem`. Not built:
  `WeaponAwakenReq` (the 7.2 request carries an item guid list and a material count that base
  lacks), `DestroyMaterialReq` (`MaterialInfo` unmapped in 7.2), the 7.2 append prop lists of
  `ReliquaryUpgradeRsp` (unmapped), item use, cooldowns, expiring materials, locking. Item use is
  blocked on 043: every 7.2 healing and revive dish carries `ITEM_USE_ADD_SERVER_BUFF`, and no
  server buff executor exists. In-game checks recorded unticked in `src/item/INDEX.md`.
- [11-19-2026] (12:40:00) Review fixes (`feat/player-item-upgrade-use`), official 3.4, written
  into the design above: weapon upgrades treat a full bag for the returned ores as official does
  (no refusal, no notify, the preview answers `ITEM_EXCEED_LIMIT`, the upgrade grants what fits
  each stack); the weapon handlers answer `ITEM_NOT_EXIST` for a missing target, `FAIL` for the
  target as food, a stranger's food and both promotion refusals; `enhanceRule` foods are refused;
  artifacts fed to themselves are `FAIL`; duplicate foods are found with a set; the upgrade,
  lock and use handlers sit in the game seam behind `isCurAvatarOnScene`. Built: the
  `ReliquaryPowerupExcelConfigData` table with its optional weight overlay and `roll_power_up`;
  `SetEquipLockStateReq`; item use for `ADD_ITEM`, `OPEN_RANDOM_CHEST`, `ADD_ELEM_ENERGY`,
  `ADD_ALL_ENERGY` and `ADD_CUR_STAMINA`, with cooldowns saved as `item_cd_map`; the 7.2
  `ReliquaryUpgradeRsp` sub stat lists (old 6, new 5) and `WeaponPromoteRsp` promote levels (old
  2, new 5), recovered from the 7.2 client. This replaces the earlier skip of all item use: only
  the server buff dishes (healing, and revive with its server buff) wait on 043; the other unbuilt
  ops are listed under Item use. Not built: `WeaponAwakenReq`, `DestroyMaterialReq`, expiring
  materials. In-game checks recorded unticked in `src/item/INDEX.md` and the seam's index.
- [11-19-2026] (06:10:00) Second review fixes (`feat/player-item-upgrade`): a weapon or artifact
  guid in `UseItemReq` answers `ITEM_NOT_USABLE`, as official; `ADD_CUR_HP` is built for the
  quest items that reach `UseItemReq`, healing the living scene team through world-combat's
  `heal`; the item index is sorted and carries the Sweet Madame heal check for 043. Kept as
  official: `ADD_ITEM`'s check clears the exceed notify flag (official writes 0 to it after the
  `ActionReason` constructor), and a chest count past the drop roll's bound is unreachable (every
  non-`useOnGain` 7.2 chest allows 99 at most and `classify` stores no `useOnGain` material).
- [11-19-2026] (06:50:49) Built on `feat/world-combat-server-buffs` as the Item use section says:
  `UseTargets` from the seam, official `getUseTarget` and `filterUseTarget`, the `RELIVE_AVATAR`
  checks, and the `RELIVE_AVATAR`, `ADD_SERVER_BUFF` and satiation effects applied through 043's
  `revive`, `add_team_buff`, `add_avatar_buff` and `add_satiation`. One difference from official:
  a revive dish revives at 1 HP, not 0, since world-combat's `revive` keeps at least 1; the dish's
  buff heals from there. The item index's Sweet Madame check now expects the heal, and the seam
  index carries the revive dish check.
- [11-19-2026] (21:48:50) From 054 (`fix/player-core-profile-pictures`): step 3 of `grant` is
  built for two ops only. `classify` answers `UsedOnGain` for a `useOnGain` material whose every
  op is `ITEM_USE_GAIN_NAME_CARD` or `ITEM_USE_UNLOCK_PROFILE_PICTURE` (017's `ItemUseOp` gains
  both); `grant` runs each op once (official `autoUseItem`: the name card is the item id, the
  picture its first param), reports the item obtained and stores nothing; the checks let it
  through and `room_for` has no cap. Every other `useOnGain` row still classifies as `None`.
  Tests: `a_name_card_item_unlocks_its_card_on_gain_and_is_not_stored`,
  `a_profile_picture_item_unlocks_its_picture_on_gain`. In-game check recorded unticked on
  `grant.rs` in `src/item/INDEX.md`.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#drop-trees`, `079#item-output-limits`, `079#artifact-stat-weights`,
  `079#strongbox-output-pools`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the artifact
  set of each strongbox recipe, named by its 7.2 `rewardPreviewId` row (40101 to 40140; only the
  drop tree is `079#strongbox-output-pools`), and the recovered `MaterialDelete` rows (018).
- [11-19-2026] (22:40:00) Review fixes from 054 (`fix/player-core-profile-pictures`): the
  `ItemClass` block, `classify` and grant step 3 describe `UsedOnGain` as built, and its grant
  emits `ItemUsed` with the count capped at `stackLimit`, as official `autoUseItem` sends
  `UseItemEvent`, so quest triggers and watchers count these uses. Test
  `a_use_on_gain_item_is_reported_used_up_to_its_stack_limit`, seen failing first.
- [11-20-2026] (06:22:36) Built on `feat/player-core-gain-avatar-on-use`: `ITEM_USE_GAIN_AVATAR` joins
  `ON_GAIN_OPS` (017's `ItemUseOp` gains `GainAvatar`), so an avatar card classifies as
  `UsedOnGain` and `grant` hands it to 056's `gain_from_card` with the grant's reason; the card is
  reported obtained and never stored. Main quest rewards reach it through `grant` (307's 1015
  Kaeya, 308's 1006 Lisa). Tests, each seen failing first:
  `a_use_on_gain_avatar_card_creates_the_avatar_and_stores_nothing`,
  `a_second_avatar_card_turns_into_the_constellation_material_and_names_the_card`,
  `a_card_with_an_initial_level_raises_the_new_avatar_to_it`, and the real-pack
  `the_act_one_avatar_cards_classify_and_name_their_avatars`.
- [11-20-2026] (06:36:32) Review fixes on `feat/player-core-gain-avatar-on-use`: grant step 3 uses
  an avatar card line once, as official `autoUseItem` caps a `MATERIAL_AVATAR` row's use count at
  1 (017's `MaterialType` gains `Avatar`), and step 3 names the dropped remainder as a known
  divergence. Test `an_avatar_card_line_of_two_is_used_once`, seen failing first.
- [11-20-2026] (06:47:38) Second review fixes on `feat/player-core-gain-avatar-on-use`: the unused
  remainder of a `useOnGain` line (past an avatar card's single use or the stack limit) is logged
  and reported lost, and the line is reported obtained at the used count (grant step 3). Tests
  `an_avatar_card_line_of_two_is_used_once` and
  `a_use_on_gain_item_is_reported_used_up_to_its_stack_limit`, seen failing first; the real pack
  card test asserts `MaterialType::Avatar`. The 017 body edit moved to a 017 progress line.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `WeaponAwakenReq` is 21900 (`target_weapon_guid` 3, `item_guid_list` 8,
  `awaken_material_count` 10); base keeps the old shape and gains the 7.2 fields as `item_guid_list`
  4 and `awaken_material_count` 5. `ReliquaryUpgradeRsp` `old_level` 7 and `cur_level` 15 are
  confirmed: the result screen plays the level up only when they differ and counts 15 minus 7. The
  7.2 shape's handler is not built.
- [11-20-2026] (13:45:00) On `feat/player-core-weapon-awaken-skins`: `WeaponAwakenReq` built in
  `awaken.rs` as official `onWeaponAwakenReq`. Both request shapes were already in base, so no
  proto change. The 7.2 sender puts each selected weapon copy's guid in `item_guid_list` and a
  material selection's count in `awaken_material_count`; each copy or material is one official
  awaken step charged `awakenCosts` at the rank it starts from. The 3.4 single `item_guid` is not
  read. Tests listed above, seen failing first. Agent pick: a target listed among its own copies
  is `RET_FAIL`. In-game checks recorded unticked on `item/INDEX.md`.
- [11-20-2026] (15:44:36) Review fixes on `feat/player-core-weapon-awaken-skins`: the awaken
  handler sets `target_weapon_guid` and the wearer's `avatar_guid` only once the target is owned,
  as official, so `ITEM_NOT_EXIST` answers both 0 and later refusals keep them; the material
  refusal test now funds the Mora so only the material is short. Item model, step 3 and the
  not-built list now count `ITEM_USE_ADD_WEAPON_SKIN` among the built on-gain ops.
- [11-20-2026] (16:35:59) `feat/player-core-level-reward-and-charge-back`, test-first, written
  into the design above. Built: `charge_back` (official `subHcoinNegative` and its kin, with
  `ChargeBackError` for a currency without debt and a debt past `u32::MAX`), `real_balance`, and
  the game's `ChargeBack` offline op handler, registered by `GameBuilder::stock` next to
  `AuditResult`. Agent picks: `charge_back` takes no reason, since official sends only the prop
  notify; an op naming an item that is no currency parks. Not built: `DestroyMaterialReq` (v72
  26446): official `destroyItemAndReturnMaterial` is written into the design above, and corrects
  it (an item that cannot be destroyed is `FAIL`, weapons and artifacts can be destroyed too), but
  017's material, weapon and artifact rows lack `destroyRule`, a 017 change outside this branch.
  The charge back in-game check moved to the dbgate append, since 035's command is not built;
  recorded unticked on the game's `save/INDEX.md`, not run.
- [11-20-2026] (17:21:07) Review fixes on the same branch: a `ChargeBack` op of Resin or the
  Legendary Key with `amount` 0 now parks like any other amount instead of applying (the test
  `a_charge_back_op_of_an_item_that_carries_no_debt_is_rejected` extended and seen failing first).
- [11-22-2026] (11:10:34) Task boxes synced with main: `stacks.rs` and `equipment.rs`, the weapon
  and artifact pure functions (refinement in `awaken.rs`), `pay.rs`, `limits.rs` and `grant.rs`,
  `notify.rs`, `use_item.rs` and `persist.rs` ticked, each under
  `crates/open-shen-player-core/src/item/`. Left open: the 017 rows, since they are built
  (`crates/open-shen-resources/src/excel/item.rs`) but nothing reads
  `CONST_VALUE_MULTI_PLAY_FETTER_EXP_RATIO`; the 018 overlays, since `MaterialDelete` is not in the
  pack (the three artifact weight overlays are); the 7.2 material delete recovery; `expire.rs`, not
  built; the handler task, since `DestroyMaterialReq` is not built; the in-game items and full gate
  task. Docs only.
- [11-22-2026] (12:03:01) Design on `feat/player-core-destroy-material`: 017 adds `DestroyRule`
  (`ReturnMaterial` for `DESTROY_RETURN_MATERIAL`, `None` when absent or anything else, since
  official returns only for the former) to `MaterialRow`, `WeaponRow` and `ReliquaryRow`, and
  the two return lists to `MaterialRow` and `ReliquaryRow`. `item/destroy.rs`:
  `check_destroy(world, player, &[(Guid, u32)]) -> Result<DestroyPlan, Retcode>` (official
  `validDestroyMaterial`: per entry a zero count, a guid not held or held short, an item whose row
  lacks the rule or whose lists differ; then `check_cost` on the materials, then
  `check_equipment_cost` on the gear), `destroy(world, DestroyPlan) -> Vec<ItemCount>` (pay with
  `DESTROY_MATERIAL`, then each summed return in id order through `check_grant` with the exceed
  notify off, whole when it passes, else `grant_with_stack_limit`), and `on_destroy_material`,
  registered by player-core. The 7.2 `DestroyMaterialRsp` (20672, ids at 10, counts at 9,
  retcode at 12) is checked in the client first (009). Unit tests through the harness: a weapon
  returning its ores, a material returning nothing, the refusals destroying nothing, a return
  cut at its stack limit; a real pack test for the rule counts; a v72 golden test. In-game:
  destroying a weapon and a material from the bag.
- [11-22-2026] (12:06:56) Built as designed on `feat/player-core-destroy-material`; the four
  `destroy.rs` tests and the real pack test were seen failing first. Agent pick: a guid naming a
  currency, a furniture or a use-on-gain material answers `FAIL`, as official's failed
  `findItemInPack` for items outside the pack. In-game checks recorded unticked in
  `src/item/INDEX.md`, not run.
- [11-22-2026] (17:11:41) Designed on `feat/player-core-codex-unlock-use` (M8 sweep gap): a book
  (`ITEM_USE_UNLOCK_CODEX`, all 282 7.2 rows `useOnGain` with that op alone, stack limit 1 or 5)
  classifies as `UsedOnGain`, so `grant` uses it up to its stack limit, stores nothing and emits
  `ItemUsed`; 067 records the `BooksCodex` entry named by param 0 on that event, with the
  notify, as official `internalUseItem` calls `recordBooksCodex`. 017's `ItemUseOp` gains
  `UnlockCodex`. Test `a_book_is_used_on_gain_up_to_its_stack_limit_and_not_stored`.
- [11-22-2026] (19:34:19) Review fixes on `feat/player-core-destroy-material`: a return id no
  table holds is left out of `DestroyMaterialRsp`, as official `returnMaterial` lists only a
  successful add (test seen failing first); a test destroys an artifact for Mora, and an unticked
  in-game check destroys the one-star artifact 51110 for 420 Mora.
- [11-23-2026] (04:59:41) `add_mcoin` (official `addMcoin`) for 064's recharge crystals: debt
  repaid first, the props notify only; `grant` still loses Genesis. `add_currency` keeps the
  Genesis refusal and hands the rest to `store_currency`. Test seen failing first.
- [11-23-2026] (05:37:02) Review of integration H, on `fix/game-integration-h-review`: `pay`'s
  contract reworded to "nothing may take the items after the check", since 048's general reward
  take grants between its check and its pay, as official `interact` does before `subItem`. Doc
  comment and plan only.
  Gate on the tree merged with `main`: `cargo fmt --all --check` and `cargo clippy --workspace
  --all-targets -- -D warnings` pass; `cargo test --workspace --no-fail-fast` passes (10116
  tests, 0 failed).
- [11-23-2026] (06:08:27) `loose_exceeded` for 074's `GCGStartChallengeByCheckRewardRsp`
  (official `FrontLooseCheckResult`): `check_loose`'s sets handed back with no notify, and
  `check_loose` now calls it; `Exceeded` is public. Test seen failing on a `todo!()` stub first;
  fmt, workspace clippy and the player-core tests pass.
- [11-23-2026] (16:10:12) Lead in-game R03.25: locking a weapon round-trips
  (`SetEquipLockStateReq` 27421, `StoreItemChangeNotify` with `equip.is_locked`, `Rsp` 28792, all
  numbered as the dump names them), but clicking the lock again sends nothing: the detail icon
  opens, the grid keeps the lock, and the next click sends a lock request again. The 7.2
  `StoreItemChangeNotify` carries a `reason` (`OTHERS`, `LOCK_OR_STAR`) that official 3.4 lacks
  and the server never sets; whether the client waits on it before an unlock, or gates the
  unlock some other way, is a client recovery question. Nothing built
  (`fix/game-ingame-r01-r03-fails`).
- [11-23-2026] (17:32:59) R03.25 recovered statically (`fix/game-ingame-r01-r03-fails-2`): the
  7.2 unlock waits on cmd 229, which creates the client's pending-artifact table, as designed
  under "Store notifies and their order"; `notify_all` now sends an empty
  `ReliquaryPendingDataNotify` after `PlayerStoreNotify` (009 maps it). The burst test failed
  without the send first. R03.28 (no pickup popup for a GM Mora grant): reason 38 is not
  filtered by the 7.2 hint handler; a per-item skip check drops the Mora line for a reason not
  read statically, so it is left for a runtime trace. Nothing built for it.
- [11-23-2026] (23:47:43) `fix/game-ingame-t2-r14-fails`: a city's reputation exp item
  (`ReputationCityExcelConfigData.virtualItemId`, 314 to 318 in 7.2, `ITEM_VIRTUAL`) classifies as
  `AppliedVirtual::CityReputationExp(id)`, read from the pack's city rows (none without them), and
  emits `ItemsObtained` only, as official `addVirtualItem` cases 314 to 317 hand the count to
  `PlayerReputationComp::addExpItem`; 069 applies it. So `give 315` and any reward granting it pay
  Mondstadt's exp instead of failing `check_grant`. The `TribeExp` class described above is not in
  the code (319 still classifies as `None`); left as is.
- [11-24-2026] (00:25:38) On `fix/player-core-gcg-use-on-gain`: the four `ITEM_USE_GAIN_GCG_*`
  ops (card, face, back, field; 1,958 7.2 rows, all `useOnGain` with that op alone) join
  `ON_GAIN_OPS`, so card game items classify as `UsedOnGain` instead of `None`; every bag check
  (074's reward-checked duel start, the console `give`, shops, mail, drops) stopped refusing them
  with `FAIL`, and `grant` uses them up to their stack limit and emits `ItemUsed` for 074. Tests
  `every_card_game_gain_op_is_used_on_gain` and
  `a_card_game_card_passes_both_bag_checks_and_is_used_on_gain`, seen failing first; the pack
  test `every_7_2_card_game_gain_item_is_used_on_gain`.
- [11-24-2026] (03:50:00) On `fix/world-dungeon-claim-and-rechallenge`: `notify.rs` gains
  `auto_pick_drop_info` for 050's statue claim. Test
  `an_auto_pick_list_carries_equipment_and_stacks_by_guid_and_sums_the_rest_per_id`, seen failing
  first. Whether the 7.2 reward panel opens on it is an in-game check on the seam's `interact.rs`.
- [11-24-2026] (21:55:00) Main stat guarantee, read for `feat/resources-extracted-overlays` and
  not built: the pack now carries `Server/ReliquaryMainPropGuarantee.json` (26 rows, a server-only
  overlay table: `{"mainPropId", "propType", "baseGuaranteeCount", "baseGuaranteeCountRange"}`),
  but official 3.4 `generateReliquaryMainPropId` only guarantees for an artifact whose set row
  carries a guarantee depot id (1 or 2), a server-only `ReliquarySetExcelConfig` column that
  neither the 7.2 set table nor the pack holds (`079#artifact-stat-weights`). Without it every
  artifact keeps its rolled main prop, so the table has no reader yet. The official rule, for when
  the column lands:
  - Load: each row's depot is its main prop's `propDepotId`; `min = ceil(range[0] * base)`,
    `max = ceil(range[1] * base)`; the guaranteed depots are those depots.
  - Generate: roll the main prop as now first. Only a rank 5 artifact whose main depot is
    guaranteed and whose set has guarantee depot 1 or 2 goes on. Per player and guarantee depot, a
    map of main prop id to `(miss, guarantee)`. For every guarantee row: a held entry with
    `min <= guarantee <= max` becomes `(miss + 1, guarantee)`, and is a trigger when its depot is
    the artifact's and its held `miss >= guarantee`; anything else becomes `(1, rand(min, max))`.
    The best trigger (largest `miss - guarantee`, then largest guarantee, then smallest id)
    replaces the rolled prop. The result's entry gets `miss = 0`, and a new
    `guarantee = rand(min, max)` when a trigger chose it. The new map replaces the old one and is
    saved with the player.
- [11-25-2026] (11:45:51) `WeaponSaleRatio` and the sale ratio in the weapon upgrade exp, for 062's activity sales
  (`feat/feature-activity-sale-and-mail-exec`). Tests seen failing on `todo!()` stubs first.
- [11-25-2026] (13:29:34) `DropItemReq` answers `SUCC` and leaves the item, as official 3.4's
  `onDropItemReq` (the earlier `ITEM_NOT_DROPABLE` agent pick dropped); no ground drop exists to
  build (`feat/player-avatar-leftovers`). The test was seen failing on a `todo!()` stub first.
  `expire.rs` stays unbuilt: the 7.2 pack still holds no general material delete rows (only
  `BydMaterialDeleteExcelConfigData`) and no `Server/MaterialDelete` overlay.
- [11-25-2026] (19:17:45) For 057's chain items (`feat/world-gadget-chain-items`): the 7.2-only
  `ITEM_USE_ADD_GADGET_CHAIN_LEVEL` is a built op (`AddGadgetChainLevel`): param 0 the chain,
  param 1 the levels each use adds, through 057's `set_chain_level`. 3.4's `internalUseItem`
  has no such op. Its only 7.2 rows (121615 to 121620) also carry the unbuilt
  `ITEM_USE_UPGRADE_ITEM` and no `maxUseCount`, so none is usable yet.
- [11-25-2026] (19:40:09) `McoinExchangeHcoinReq` built on its recovered 7.2 numbering (6708;
  cost 15, Primogems 11), as official `mcoinExchangeHcoin`; `expire.rs` built as official
  `checkMaterialDelete` and `takeMaterialDeleteReturnItem` on the `Server/MaterialDelete.json`
  overlay, which ships empty (the rows are server data, `079#expiring-material-delete-rows`);
  batches are kept in Unix seconds as the wire and official keep them, not the millis this plan
  first named; `MaterialDeleteUpdateNotify` has no 7.2 message and is not sent
  (`feat/proto-v72-item-recoveries`). The exchange and resources overlay tests were seen failing
  on `todo!()` stubs first; the `expire.rs` tests were written before its code but not run
  against stubs.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries`: `ITEM_USE_UPGRADE_ITEM` and `ITEM_USE_NOTIFY_UPGRADE_ITEM` are
  server-driven: no 7.2 request uses an access card, so they stay unbuilt
  (`079#access-card-upgrades`, owned by 057).
- [11-25-2026] (22:23:28) `feat/proto-v72-combat-and-preview-leftovers`: `SetEquipLockStateBatchReq` (7.2 only) runs `equipment::set_locks`:
  the single lock's on-scene check, then every guid must be owned before any lock changes (agent
  pick; 3.4 has no batch). Test written with the implementation; in-game check under ACC-288,
  not run.
- [11-26-2026] (00:18:12) `feat/proto-v72-page-close-and-refine-batch`: the MAIN27 failure of
  ACC-288 (slots empty after the batch unlock) traced in the 7.2 client (009, 11-26 entry): the
  refine page fills its pending materials from the 26917 reply when its retcode is 0 and
  `is_locked` false, which the server already sends after the store change, so `set_locks` and
  the handler are unchanged. The check stays open under ACC-288 with its `FAIL` line.
- [11-26-2026] (08:51:59) `fix/game-quest-reward-hint-flag`, in-game failure L15-5 (ACC-76): the
  7.2 hint handler fires its per-reason reward popup, for reason 2 the centre Obtained popup that
  draws only the Primogem, whenever the hint's `is_general_reward_hidden` is false, and with that
  popup skipped the side Quest Reward panel lists Primogem 20 and Mora 5000. Official 3.4's
  `triggerItemAddEvent` copies the flag from `ActionReason`, whose constructor clears it, and only
  a gadget's general reward config (048) sets it; `ParentQuest::finish` grants the reward with a
  plain `QUEST_REWARD` reason, so a quest hint goes out with it false, as `queue_hint` sends it.
  Nothing changed here: the quest reward test now pins the flag false, and 009 maps it at 7.
  Whether quest rewards should set it against 3.4 is left to a human (L15-5).
- [11-27-2026] (02:54:16) `fix/proto-v72-undecided-cmd-ids` (009): the 7.2
  `SetIsAutoUnlockSpecificEquipReq` maps on 9706 with `is_auto_unlock_specific_equip` at 5, so
  ACC-262 is no longer blocked on client recovery. The handler that saves the flag into prop 10044
  is still not built. The settings toggle sends the inverse of what it shows: on means the prop is
  0, and turning it on sends false.
- [11-27-2026] (03:07:48) `feat/player-item-auto-unlock-specific-equip`, ACC-262, built
  test-first and written into the design above: `on_set_is_auto_unlock_specific_equip` saves the
  flag as prop 10044 and sends its `PlayerPropNotify` even unchanged before the `SUCC` response
  (7.2 20116), as official `onSetIsAutoUnlockSpecificEquipReq`; `spawn_equipment` already reads
  the prop. In-game checks recorded unticked under ACC-262.
- [11-27-2026] (04:26:14) `fix/player-core-force-get-hint`: `MaterialRow` reads `isForceGetHint`
  and `queue_hint` skips a used-on-gain item without it, as official `triggerItemAddEvent`
  (`!is_auto_used || is_force_get_hint`); the notify is dropped when `item_list` is left empty.
  `noFirstGetHint` is not read by that branch and stays unread. In-game checks recorded
  unticked under ACC-103.
- [11-27-2026] (19:20:29) ACC-88's Windwheel Aster check (no pick prompt at 3827 236 -300) checked
  on `fix/game-waverider-summon-and-aster-prompt`. No server change: the pack places no aster
  there (its only gather points are group 133009391's near 3039 -145 and the 3.4 groups' point
  type 2013, such as 133001807 at 1875 -1280, picked on 11-19), and the server sent none in that
  sight. The nearest gather points were group 133009440's gadget 70510004 (item 100055), which the
  avatar came no closer than 2.3 m to. The check now names group 133001807; still not run.
- [11-27-2026] (22:32:05) `fix/player-core-refine-auto-add-refill`, L12-6 (ACC-288): the 11-26
  trace was wrong. The 7.2 refine page refills its slots on the reply to 26018 it waits for, 8244,
  not on 26917, whose handler only shows a toast (009, 11-27 entry). The protocol now maps
  `SetEquipLockStateBatchRsp` to 8244; `set_locks` and the handler are unchanged. In-game check
  added under ACC-288, not run.
- [11-28-2026] (08:31:42) Coverage sweep of the 19 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`).
  - STALE, the 13 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-39 to ACC-260 and WLD-229, where their state lives (most are ticked there).
    The list now names the catalogue features.
  - DONE: the 017 rows (`MaterialRow`, `ReliquaryRow`, `FurnitureRow`, the relic prop rows and
    `ItemType::Unknown` in `open-shen-resources` `excel/item.rs`); the 018 overlays
    (`server/reliquary_weight.rs`, `server/material_delete.rs`); `ITEM_USE_UNLOCK_CODEX` on gain
    (`a_book_is_used_on_gain_up_to_its_stack_limit_and_not_stored` in `grant.rs`); the in-game
    items, recorded in the catalogue.
  - STALE, reworded: the material delete rows are not client recovery (the 7.2 client holds only
    the Beyond table), so the task is now the overlay past 3.4's rows, BLOCKED on
    `079#expiring-material-delete-rows`. "Run the full gate" dropped: every branch runs it before
    it merges.
  - GAP, built: `ReliquaryDecomposeReq` now has its 7.2 id (24368), so `strongbox.rs` answers it
    as designed: `OPEN_STATE_NOT_OPEN` below open state 1600 (official's first check), else
    `RELIQUARY_DECOMPOSE_PARAM_ERROR`, nothing taken. Tests
    `a_closed_strongbox_answers_open_state_not_open` and
    `an_open_strongbox_refuses_every_recipe_and_keeps_the_artifacts`, seen failing on `todo!()`
    first. The artifacts it makes stay BLOCKED (`079#strongbox-output-pools`). In-game check
    under ACC-264, not run.
- [11-28-2026] (09:22:22) The strongbox built (`feat/player-core-reliquary-decompose`), replacing the blocked
  refusal after two reviews found it wrong: 699 only means an artifact below the recipe's rank,
  and recipes 1 to 14 have official 3.4 drops. `strongbox.rs` now runs official
  `processReliquaryDecomposeReq`'s checks in order (the Design paragraph under artifact stat
  rolls), rolls the recipe's `dropId` `target_count` times through 017's `drop::roll`, pays the
  artifacts and grants the rolled ones, listing their guids. The pack seeds `dropId` on recipes 1
  to 14 (018, pack `7.2.0-wave55`); 15 to 40 answer `FAIL` at the drop step
  (`079#strongbox-output-pools`). Thirteen tests, each seen failing on `todo!()` first; the
  in-game check under ACC-264 is reworded for recipe 1 and a 7.2-only recipe, not run.
- [11-28-2026] (10:19:31) The strongbox's review fixes: a worn artifact answers `FAIL` as official
  `checkSubItemBatch` (a locked one keeps `EQUIP_IS_LOCKED`), refusals log at debug, and the
  real-pack strongbox test skips a pack without the seeded `dropId`. Two tests added
  (`a_worn_artifact_fails_the_batch_check`, seen failing on 652 first, and
  `a_weapon_guid_answers_item_not_exist`, which pins the existing 601 path).
- [11-28-2026] (10:24:51) `fix/player-core-equip-cost-retcodes`: worn and locked cost pieces
  checked against official 3.4 per request. Every equipment cost goes through official
  `ItemStore::checkSubItemBatch` on the guids, which per guid in order answers locked 691 and a
  failed `Equip::checkConsume` (worn, 653) -1, so `check_equipment_cost` now answers `FAIL` for a
  worn piece. Per request: `WeaponUpgradeReq` checks each food's lock in its own food loop (691,
  before the next food is looked at), then the batch (worn -1); `food_weapons` now does the same,
  which changes `[locked, unfeedable]` from `FAIL` to `EQUIP_IS_LOCKED`. `ReliquaryUpgradeReq`
  has no lock check in its food loop, so the batch answers both (691, worn -1) after every food
  passed; unchanged apart from worn. `DestroyMaterialReq` batches the materials, then the
  equipment guids (691, worn -1); unchanged apart from worn. `WeaponAwakenReq`'s handler checks
  the copy's lock (691) and its `checkSubItem` maps any failure to -1, as `awaken.rs` already
  did. `WeaponPromoteReq` pays no equipment. No client message changes visibly, so no in-game
  check.
- [11-28-2026] ACC-101: the item output caps (`output_limit.rs`, section above): `ActionReason`
  carries `item_limit`, `check_grant` answers 649 and `grant` cuts forbidden lines, the counts
  save in `ItemCompBin.item_limits`; the caps are official 3.4 rows in the pack.
- [11-28-2026] ACC-101 follow-ups (`feat/feature-mail-item-limit-types`): mail claims check and
  count the mail's item limit type (065's `check_claim`, multi's per-type `GrantItems`, the
  game's executor counting and granting it whole through the new `count_output`, seen failing
  on a `todo!()` stub first), and activity score rewards pass their activity type's reward limit
  type (062), both as official 3.4. In-game checks under FEA-72 and FEA-234, not run.
- [11-29-2026] (00:06:44) ACC-101 rest (`feat/player-item-limit-type-sources`): common and boss
  chests, monster script, kill and HP drops (and the trifles they leave), reward statues, city
  levels, investigations, achievements, push tips, activity watchers and six activity grants pass
  their official 3.4 limit types (the sources bullets under output caps); a mail claim grants
  under the mail's `reason_type` (036). The resources and world-gadget mapping tests were seen
  failing on `todo!()` stubs first; the constant sites carry no test of their own. In-game checks
  under ACC-101, not run.
- [11-29-2026] (01:44:39) ACC-101 fixes (`feat/player-item-limit-type-sources`): every other grant
  site official 3.4 passes a constant type for now passes it (the "More constant types" bullet),
  diffed against every `ITEM_LIMIT_*` use in the 3.4 sources; what is left is the "Still none"
  bullet. The op choice for item use (`use_limit`) and the tower's entrance floor choice were seen
  failing on `todo!()` stubs first; the constant sites carry no test of their own. Item mails
  carry their sender's reason and limit type (065). No wired type has a forbidding 3.4 row
  (only 7 and 1512 forbid), so every new type only counts, and the ticked in-game checks over
  these paths (common, boss and co-op chests among them) stay ticked: nothing the client sees
  changed.
- [11-29-2026] ACC-101 leftovers (`feat/player-item-limit-drops`): every drop roll goes through
  `roll_drop`, which leaves out a line past twice its cap on a forbidding row and counts nothing,
  as official `dropItems` (the gacha tokens through `limit_drop` under `GACHA_TOKEN_DROP`);
  gadget death drops, the general reward gadget, subfield drops and the card game challenge
  reward pass their official 3.4 types (the sources bullets above). Official counts nothing at
  the drop, so the brief's drop time count is the filter alone. The general reward's type is its
  creator's, not `getGadgetItemLimitType`. Tests were seen failing on `todo!()` stubs or the old
  behaviour first. In-game checks under ACC-101, not run.
- [11-29-2026] ACC-101 follow-ups (`feat/player-item-limit-drop-followups`): a captured animal's
  trifles drop under their tag row's type, and the group link bundle reward pays under a Lantern
  Rite's own reason (the sources bullets above). No other grant moves its check before the roll:
  official 3.4 calls `checkGrantDropItems` from `takeScoreReward` alone. The loot pairing and the
  reason choice were seen failing on the old behaviour and a `todo!()` stub first. In-game checks
  under ACC-101, not run.
- [11-29-2026] ACC-101 rest (`feat/player-core-drop-row-counts`): the drop row counts and the
  total obtain count are built from official 3.4 (the "Drop row counts" and "Total obtain count"
  bullets under output caps): `roll_drop` refuses a roll past its row's `everydayLimit`,
  `historyLimit` or `activityLimit`, and both output filters first cut a `globalItemLimit` item to
  what its lifetime cap leaves. The pack's `Server/DropTable.json` already carries the 3.4
  columns row for row, so no seeding was needed; rows newer than 3.4 carry none (079 "Item output
  limits", dated line). 062's calendar fills `ActivityBeginTimes`. Left out: the forbid-all
  switch, the alerts and white lists, `OutputControlLimitData`'s count columns and the drop
  roll's `sourceType` check (the "Not built" bullet). Tests were seen failing on `todo!()` stubs
  first. In-game checks under ACC-101, not run.
- [11-29-2026] ACC-101 review fixes (`feat/player-core-drop-row-counts`): a refused drop roll is
  `RollError::Refused`, so a chest its row refuses stays closed and uncharged as official; a
  `GM` roll still counts; the console and offline admin gives grant under `ItemLimitType::GM`;
  the total skips currencies and applied virtual items before any table lookup. Tests were seen
  failing first. In-game checks under ACC-101, not run.
- [11-30-2026] (05:35:58) `feat/account-items-mail` (ACC-101): the source type match built
  (Design, "Source type match"): `DropRow` keeps `sourceType`, and `drop_count::check_and_record`
  refuses a roll under another limit type, GM and none excepted. Test seen failing first:
  player-core `a_roll_under_another_limit_type_than_its_row_s_source_type_is_refused`. Still not
  built: the forbid-all switch, the alerts and the output control counts.
- [11-30-2026] (12:50:07) `feat/player-core-limits-and-vehicles` (ACC-101): the forbid-all
  switch with the `isAllowUnspecifiedItemLimit` zero caps, the alerts with `isForbidAlert`, and
  the limit type output counts from `OutputControlLimit`'s count columns, checked on drop rolls,
  gathering and env animals and saved (`limit_type_counts`). Tests were seen failing on `todo!()`
  stubs first. In-game checks under ACC-101, not run.
- [11-30-2026] Review fixes on `feat/player-core-limits-and-vehicles` (ACC-101): the gather and
  env animal count keys on the interaction's kind; the real-pack load test asserts the zero caps
  (primogems under `HOME_RESOURCE`) and their total; the refused-roll test first records a
  passing roll, seen failing on a stub that never records. ACC-101 is unticked again: the reward
  side and the mail claim's count are not built, and its pack-edit check is no longer marked
  blocked, as the missing counts are 3.4 data the pack overlay omits.
- [12-01-2026] ACC-101 reward side (`feat/world-drop-output-limits`): official
  `checkAndRecordBeforeReward` built (the "Reward counts" bullet), with `RewardCounts` saved and
  the reward rows' limit type and counts read from the optional `Server/RewardOutputControl.json`
  (official 3.4 `RewardData`'s source type and three count columns; the 7.2.0 pack lacks the
  file, so until it carries it a reward passes with only its limit type counted). Wired before
  the grant of every reward official grants through `grantReward(s)`. The mail claim's count is
  official's only for rebate mails (limit type 41), none of which exist here, so nothing was
  left to build there. Tests seen failing on a `todo!()` stub first: resources
  `a_reward_control_row_reads_its_source_type_and_counts_and_0_as_none`; player-core
  `a_reward_s_history_limit_refuses_its_second_grant_and_counts_nothing`,
  `a_reward_under_another_limit_type_than_its_source_type_is_refused`,
  `a_reward_counts_once_under_its_limit_type_and_is_refused_past_twice_the_daily_cap`,
  `a_gm_reward_skips_the_check_but_counts_and_an_unknown_one_is_refused`,
  `the_reward_counts_survive_a_save`; the grant sites carry no test of their own. In-game checks
  under ACC-101, not run.
- [12-01-2026] ACC-101 review fixes (`feat/world-drop-output-limits`): official
  `takeCoopReward` grants through `grantReward`, so the coop reward now runs
  `check_and_record_reward` (a refused one is still marked taken, as official); the output
  control switch is read on the drop, reward and limit type count checks, off meaning counted but
  never refused (official `getIsOutputControlCanForbid` gates all three); parent quest rewards
  pass `QUEST` or `REPEATABLE_QUEST_REWARD` and snow mountain routine rewards
  `SNOW_MOUNTAIN_TREE_TASK` as official, neither type refusing anything on the live pack (no
  counts on their `OutputControlLimit` rows, no forbidding `ItemLimit` row). Settle and claim
  replies still list a refused reward's items: official builds the tower settle and city
  reputation replies from the reward rows, not from what was granted. Tests seen failing first:
  player-core `with_the_output_control_switch_off_a_refused_roll_or_output_drops_and_counts`,
  `with_the_output_control_switch_off_a_refused_reward_is_kept_and_counted`; player-quest
  `a_coop_reward_its_counts_refuse_is_taken_without_its_items`,
  `a_parent_quest_rewards_under_the_quest_type_or_the_repeatable_one`; feature-exploration
  `only_a_snow_mountain_routine_rewards_under_a_limit_type`. In-game checks under ACC-101, not
  run.
- [12-01-2026] b67 (`fix/player-core-reward-output-sites`): every `check_and_record_reward` site
  audited against the official 3.4 `RewardOutputControl` rows. Only the parent quest reward
  refused rewards official grants: official passes the main's activity type's reward limit type,
  and the rows of activity mains carry that type, not `QUEST`. Design: `MainQuestRow` reads the
  7.2 `activityId`; `item_limit(activity tables, row)` returns the reward limit type of that
  activity's type (official `getRewardItemLimitType`, `NONE` without a row) when the activity has
  a `NewActivityExcelConfigData` row, else `QUEST` or `REPEATABLE_QUEST_REWARD` as before.
  Not official: 3.4 keeps the activity id and activity type in separate columns, and a few 3.4
  mains name an activity but no type (official `QUEST` there); with only the id in 7.2 those take
  the activity's type. Mains that name a 7.2 activity but had none in 3.4 (40089-40091 and
  72728-72729 under 3300, 72730-72731 and 73686-73688 under `NONE`) take it too; their rewards
  have no control row, so nothing is refused. The pack's rows for the rewards this still refuses
  (activity mains whose 7.2 row has no `activityId`, and such a main naming an activity) keep
  their daily, history and activity caps with no source type (`sourceType` 0 admits every limit
  type) (079 "Item output limits"). Tests seen failing on a `todo!()` stub first: player-quest
  `a_parent_quest_of_an_activity_rewards_under_its_types_reward_limit_even_repeatable`,
  `an_activity_type_without_a_reward_limit_type_rewards_under_none`,
  `a_parent_quest_naming_an_activity_without_a_row_keeps_the_quest_types`, and the reworked
  `a_parent_quest_rewards_under_the_quest_type_or_the_repeatable_one`; resources
  `a_7_2_main_quest_row_parses_with_its_defaults` reads `activityId`. In-game check under ACC-101,
  not run.
- [12-01-2026] The pack carries `Server/RewardOutputControl.json`, official 3.4's rows (5,882; the
  110 with `sourceType` 0 are the activity mains' rows the entry above names), so every reward with
  a 3.4 row is checked against its source type and counts; rewards newer than 3.4 have no row (079
  "Item output limits"). ACC-101's Hachi check needs no pack edit now, and its Adventure Rank 2
  check edits one row.
- [12-01-2026] `feat/player-core-main-prop-guarantee` (ACC-121): the main stat guarantee is built
  as the 11-24 entry's official rule. Resources reads `Server/ReliquaryMainPropGuarantee.json`
  into `ItemTables::main_prop_guarantees` (each row's depot its main prop's, the count range
  `ceil(range * base)`; an unknown main prop or a range without two ends fails the load) and
  `ReliquarySetRow::guarantee_depot_id` from a `guaranteeDepotId` column. Every new artifact goes
  through `guarantee::main_prop` after its plain main roll, whatever gave it (drop, strongbox,
  reward, grant), as official `Reliquary::init` does on first create; the counts sit on the player
  as `MainPropGuarantees` and are saved in `ItemCompBin.guarantee_depots` (15). Official's
  `ReliquaryGuarantee` feature switch is an operator kill switch, open by default, and is not
  built. Data: official 3.4's `ReliquarySetData` names the depot (1 or 2) of each 3.4 domain set;
  the 7.2 set table has no such column, so until the pack seeds it from 3.4 every set reads 0
  and no artifact is guaranteed; sets newer than 3.4 have no official value (079 "Artifact stat
  weights"). Tests seen failing first on `todo!()` stubs: resources
  `each_count_end_is_the_base_times_its_range_end_rounded_up`,
  `an_unknown_main_prop_or_a_range_without_two_ends_fails_naming_the_row`; player-core
  `a_first_guaranteed_drop_starts_every_count_and_keeps_the_roll`,
  `a_main_prop_missed_its_guarantee_count_times_replaces_the_roll_and_starts_over`,
  `the_most_overdue_then_the_larger_count_then_the_lower_id_is_forced`,
  `a_due_main_prop_of_another_slot_only_counts_another_miss`,
  `a_count_outside_its_rows_range_restarts_at_one_miss`,
  `a_roll_no_guarantee_row_names_leaves_the_counts_alone`,
  `only_a_five_star_of_a_guaranteed_set_and_main_depot_is_guaranteed`,
  `main_prop_guarantees_round_trip`. In-game check under ACC-121, not run.
- [12-01-2026] `feat/player-core-main-prop-guarantee` review fix (ACC-121): the counts are saved
  only once the artifact holds its guid and entity, and only for one whose set and slot have a
  guarantee depot. Test seen failing first: player-core
  `an_artifact_of_a_set_without_a_guarantee_depot_saves_no_guarantee_counts`.
- [12-02-2026] `feat/player-core-world-pickup-loose-check` (ACC-95): nothing left to build. World
  pickups already take `check_loose` in the seam: chests (`act`), blossom and boss chests and
  statues (official `checkFrontLooseGrantDropItems`), monster drops, hit trees, capture nets and
  fish pools; trifle pickups check strictly, as official `TrifleComp::interact`'s `checkAddItem`.
  ACC-95's weapon chest check now names its config, place and chest, and leaves the waiting list.
- [12-02-2026] `feat/player-core-gain-chest-phlogiston` (ACC-303, ACC-304, WLD-416):
  `ITEM_USE_OPEN_RANDOM_CHEST` and `ITEM_USE_ADD_PHLOGISTON` join `ON_GAIN_OPS` (grant step 3).
  An on-gain chest (7.2's 101689 and the other on-gain bundles) rolls its drop the used count
  times under `ITEM_LIMIT_RANDOM_CHEST` with the grant's reason and adds the roll to the same
  grant, as official `internalUseItem`'s `DropUtils::dropItems` then `addItemBatch`. Phlogiston
  has no 3.4 code: param 0 times the used count is added to `CurPhlogiston` up to the 7.2 const
  `CONST_VALUE_PLAYER_PHLOGISTON_LIMIT`; the unit and whether the 7.2 bar reads the prop or the
  team SGV `SGV_PlayerTeam_Phlogiston` wait on client recovery. Tests seen failing first:
  player-core `a_gained_random_chest_rolls_its_drop_as_a_random_chest_in_the_same_grant`,
  `a_gained_phlogiston_item_adds_its_param_times_the_count_up_to_the_limit`. In-game checks
  under ACC-303, ACC-304 and WLD-416, not run.
- [12-02-2026] `feat/player-core-gain-chest-phlogiston` review fixes (ACC-303): a chest whose
  drop no table has stays unclassified, so its buy or claim refuses with `FAIL` again
  (`079#on-gain-chest-drops`); on-gain chests nested past 8 deep give nothing. Tests seen failing
  first: player-core `a_gained_chest_whose_drop_no_table_has_is_refused_and_never_used`,
  `a_gained_chest_cycle_stops_after_eight_nested_chests`.
- [12-02-2026] `feat/player-core-phlogiston-team-sgv` (ACC-304, ACC-305, WLD-416): static read
  of the 7.2 client. The team phlogiston bar reads no prop: its value comes from a per-entity
  phlogiston component whose holder reads its own entity's ability global value under the key
  in `CONST_VALUE_PLAYER_PHLOGISTON_TEAM_SGV_KEY` (`SGV_PlayerTeam_Phlogiston`); the client's
  getter of prop 10054 has no caller. That holder serves targets `Self` and `Team`, so the
  avatar abilities' `ChangePhlogiston` on target `Team` land on it; vehicles keep their own value
  under `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT` and link to the rider's. The value is in the prop's
  units, capped by `CONST_VALUE_PLAYER_PHLOGISTON_LIMIT`. As with the Snezhnaya bar and official
  `setServerGlobalValue` on the avatar team entity, the server owns it on the team entity: the
  game seam sets it on each change of `CurPhlogiston` (`ServerGlobalValueChangeNotify`) and seeds
  a new team entity from the prop (its `team_ability_info` at scene entry); no const row, no
  value. The client's spend of it (`AbilityMixinChangePhlogiston`) waits on client recovery
  (review fixes below). Tests seen failing first: game
  `a_phlogiston_change_shows_on_the_owners_team_entity`,
  `a_new_team_entity_starts_with_the_held_phlogiston`. In-game checks under ACC-304, ACC-305 and
  WLD-416, not run.
- [12-02-2026] `feat/player-core-phlogiston-team-sgv` review fixes (ACC-305): the drain side is
  not built. The 7.2 client reports its spend (`ChangePhlogistonMixin`'s `speed`, the
  `ChangePhlogiston` actions on target `Team`) as ability invoke argument 135,
  `AbilityMixinChangePhlogiston`; 3.4 has no phlogiston, the protocol has no message for its
  payload and the data does not say how often it is sent or what the server takes from it, nor
  how `CONST_VALUE_PHLOGISTON_MAX_CLIENT_PRE_COST_RATIO` (0.5) bounds the client's own spend.
  Until a static read of the 7.2 client settles the payload, prop 10054 keeps what was gained,
  and a scene entry shows that again (ACC-305 partial, `docs/CHECKLIST.md` waiting). The seam now
  reads world-ability's `teams_of` (made `pub`) instead of a copy, and the seeded value is tested
  through a real login entry (`begin_login_enter`, then `EnterSceneReadyReq` and
  `SceneInitFinishReq`): game `a_scene_entry_spawns_the_team_entity_with_the_held_phlogiston`,
  seen failing with the spawned hook left out, replaces
  `a_new_team_entity_starts_with_the_held_phlogiston`.
- [12-02-2026] `feat/player-core-phlogiston-spend` (ACC-305): static read of the 7.2 client.
  `ChangePhlogistonMixin` (`COEBIMEKIEF`: `speed`, the `Cost`/`Add`/`Set` type at
  `MEMACNMBBDG`, the tick `interval` at `NCLCCLKGFMH`, 0.3 s by its constructor, and `targetType`
  `Auto`/`Self`/`Team`/`Vehicle`) starts a repeating timer of `interval` on add; each tick sends
  ability invoke argument 135 with an empty `DLABLMMMBBC` (`AbilityMixinChangePhlogiston`, mapped
  on 135 in base and v72) and, under `Cost` only, pre-spends `interval * speed` locally. The
  pre-spend lowers a predicted value, not the client's copy of `SGV_PlayerTeam_Phlogiston`: each
  server value resets the prediction, and the client zeroes its own copy only when the prediction
  passes 0 by more than `CONST_VALUE_PHLOGISTON_MAX_CLIENT_PRE_COST_RATIO` (0.5) of the limit.
  So the server owns the drain: world-ability's `ChangePhlogistonMixin` executor emits
  `PhlogistonChanged` for the tick's player (an avatar's, a team entity's owner, else the
  modifier's applier or the sender, as the frigid tick), `By(-interval * speed)` under `Cost`,
  `By(interval * speed)` under `Add`, `To(speed)` under `Set`, and none for target `Vehicle`
  (vehicle phlogiston is not held). The game seam applies it to `CurPhlogiston` clamped to
  0..`CONST_VALUE_PLAYER_PHLOGISTON_LIMIT` (dropped without the row): the prop is the exact value
  rounded up, the owed fraction is held runtime only, and the team entity shows the exact value.
  The server needs no pre-cost rule: its clamp at 0 is the value the client's overshoot zeroes to.
  `Add` and `Set` are built on the assumed answer (`Add` per second like `Cost`, `Set` the speed
  as is): the client applies neither, so their server side is a guess. `Auto` on a rider whose
  saurian holds phlogiston is spent from the vehicle on the client and from the player here.
  Tests seen failing first: resources
  `the_change_phlogiston_mixin_reads_its_speed_cost_type_interval_and_target`; world-ability
  `a_cost_tick_on_an_avatar_spends_its_players_interval_times_speed`,
  `an_add_tick_on_the_team_entity_adds_and_a_set_tick_sets_the_speed`,
  `a_vehicle_target_moves_no_players_phlogiston`; game
  `a_spend_lowers_the_prop_by_whole_units_and_shows_the_exact_value`,
  `a_change_stays_between_zero_and_the_limit`; v72 golden
  `v72_change_phlogiston_takes_its_empty_payload_on_135`. In-game checks under ACC-305, not run.
- [12-02-2026] `feat/player-core-phlogiston-spend` review fixes (ACC-305). The seam's `changed`
  drops a change whose amount is not finite (a client-set special can make `speed` infinite, and
  infinity times 0 is NaN) and one that moves neither the prop nor the owed fraction (a zero
  speed, a refill at the limit, a spend at 0), so no `ServerGlobalValueChangeNotify` goes to the
  scene for nothing; team entities still take invokes from anyone, as official. The shown value
  is clamped at 0 (a prop set to 0 while a fraction is owed), and a change for a player despawned
  before the event settles is dropped. `speed` already reads the global values the client sets
  on the caster (`AbilityMetaGlobalFloatValue`, so Mavuika's `NyxFreeze`, Iansan's
  `_ABILITY_Iansan_NyxCostRatio` and Xilonen's `CostRatio_Constellation_6`); a test pins it. The
  `ChangePhlogiston` action (Mualani, Ifa, Chasca and the saurians; `value`, the `Cost`/`Add`/`Set`
  type at `MEMACNMBBDG` and `targetType`) runs as 045's S3 executor: one `value` per invoke, off
  under `Cost`, onto it under `Add`, to it under `Set`, nothing for `Vehicle`, emitting
  `PhlogistonChanged` for the same player as the mixin; whether the 7.2 client sends its invoke
  is unconfirmed (ACC-305 test, waiting). Which bar a saurian's `Auto` spend lowers is unconfirmed
  too: the pack only shows the phlogiston wind's `Team` refill applying while the team's
  `Natsaurus_Curent_Vehicle_Type` is 4, so here it lowers the sender's (ACC-305 partial). Kept as
  is: two changes in one settle can show one value off by under 1 until the next notify, a refill
  item leaves the owed fraction as it is, and a relog drops it (under 1 unit back). Tests seen
  failing first: game `a_change_that_moves_nothing_or_is_not_finite_is_dropped`,
  `the_shown_value_never_drops_below_zero`, `a_change_for_a_despawned_player_is_dropped`;
  world-ability `a_cost_action_spends_its_value_from_the_avatars_player`,
  `an_add_action_adds_its_value_and_a_set_action_sets_it`,
  `a_vehicle_target_action_moves_no_players_phlogiston`; resources
  `the_change_phlogiston_action_reads_its_value_cost_type_and_target`. World-ability
  `a_tick_reads_the_global_value_the_client_set_on_the_caster` passed from the start, as the
  lookup existed. In-game checks under ACC-305, not run.
- [12-02-2026] `feat/proto-v72-batch-r94` (ACC-305): static read of the 7.2 client. Every run of
  a `ChangePhlogiston` action reaches the server as one `ONLY_SERVER` ability invoke with no
  argument or payload (009 12-02 r94), which 045's executor takes; the Mualani check's waiting
  line is dropped. No code changed beyond the executor's doc comment.
- [12-02-2026] `feat/game-vehicle-phlogiston` (ACC-305): a vehicle's own phlogiston. Design:
  world-ability's `ChangePhlogistonMixin` tick and `ChangePhlogiston` action on target `Vehicle`
  emit `VehiclePhlogistonChanged { vehicle, change }` for the site's holder (the pack puts every
  `Vehicle` site on the saurian's own abilities: `Vehicle_Natsaurus_Drillhead_Small_ElementalArt_01`
  on the `Natsaurus_Drillhead_Vehicle_HumanDragonCollaboration_01` gadgets), with the same
  `By`/`To` amounts as the player's spend and no `PhlogistonChanged`. World-gadget's `Vehicle`
  holds `cur_phlogiston`, clamped to 0..`CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT` (50 in 7.2, read
  into `VehicleLimits`; a change that is not finite moves nothing, and without the row nothing
  moves). A player vehicle starts at the limit, a documented guess (official's start value is
  server data, 079#vehicle-phlogiston-start-value); a group vehicle holds none, as it holds no
  stamina. Nothing goes on the wire: the protocol has neither `VehiclePhlogistonNotify` nor
  `VehicleInfo.cur_phlogiston`, though the version dump settles both (client recovery line in
  CHECKLIST). `Auto` stays on the player: the pack does not say which saurians hold their own
  bar (only the collaboration drillhead's abilities name `Vehicle`, and its
  `PhlogistonAreaMixin` is unread). Tests seen failing first: world-ability
  `a_vehicle_target_tick_moves_its_holders_phlogiston_not_a_players`,
  `a_vehicle_target_action_moves_its_holders_phlogiston_not_a_players`; world-gadget
  `vehicle_phlogiston_stays_between_zero_and_its_limit_and_a_set_takes_the_value`,
  `a_phlogiston_change_that_is_not_finite_leaves_the_vehicles_value`,
  `a_player_vehicle_starts_with_its_phlogiston_at_the_limit`,
  `a_vehicle_phlogiston_change_moves_only_its_vehicles_value`. World-gadget
  `vehicle_limits_read_each_getter_from_its_slot` passed from the start, as the const read went
  in with the field. In-game check under ACC-305, not run.
- [12-02-2026] `feat/game-vehicle-phlogiston` (ACC-305): the vehicle phlogiston goes on the wire.
  The protocol gains `VehiclePhlogistonNotify` (base command 2019, 7.2 cmd 24894 with `entity_id`
  at 4 and `cur_phlogiston` at 5, read from the version dump, 009) and `VehicleInfo.cur_phlogiston`
  (shared number 5). World-gadget tells the driver alone on each change that moves the value, as
  official `notifyStamina` tells it the stamina; nothing goes out while the driver seat is free.
  Who else the 7.2 client expects it from is not settled by the dump, so the driver alone is an
  agent pick. The appear's vehicle info carries the held value. Boarding sends no notify: only
  the driver's own ticks move the value, and the appear already shows it. Argument 136
  (`AbilityMixinHumanDragonCollabPickPhlogistonBall`, a uint32 at 12 in the dump) stays unhandled:
  the field's meaning and the refill amount are unread (CHECKLIST client recovery). Tests seen
  failing first: proto-v72
  `v72_vehicle_phlogiston_notify_is_24894_with_the_entity_at_4_and_the_value_at_5`; world-gadget
  `a_phlogiston_change_tells_only_the_driver_and_only_when_it_moves`,
  `a_player_vehicle_appears_owned_with_its_config_stamina`. Proto-v72
  `v72_vehicle_info_carries_the_phlogiston_at_5` passed once base had the field, as the shared
  type keeps base numbering. In-game check under ACC-305, not run.
- [12-02-2026] `feat/game-vehicle-phlogiston` (ACC-305): only a vehicle that spends its own bar
  holds one. World-gadget's `PhlogistonVehicles`, built once per world from the pack, lists the
  excel type `Vehicle` gadgets whose config abilities hold a `ChangePhlogistonMixin` or
  `ChangePhlogiston` site on target `Vehicle` (the collaboration drillheads in 7.2).
  `Vehicle::cur_phlogiston` is `None` on every other vehicle, which keeps 0 on the wire as before
  and ignores changes; a listed one, player or group, starts at the limit (the same guess, 079
  "Vehicle phlogiston start value"). Boarding a holder now tells the new driver its value, so a
  driver who takes over a drained saurian does not wait for the next change. Tests seen failing
  first: world-gadget `a_vehicle_holding_no_phlogiston_takes_no_change`,
  `only_a_vehicle_target_phlogiston_site_marks_its_vehicle`,
  `a_player_vehicle_with_a_vehicle_phlogiston_site_starts_at_the_limit_and_others_hold_none`,
  `a_group_drillhead_appears_with_its_phlogiston_at_the_limit`,
  `a_vehicle_phlogiston_change_moves_only_a_holding_vehicles_value`,
  `boarding_tells_the_new_driver_its_vehicles_phlogiston_only_if_it_holds_some`.
  `a_player_vehicle_appears_owned_with_its_config_stamina` is back to no phlogiston on the skiff.
  The pack test `the_collaboration_drillheads_hold_their_own_phlogiston_and_the_skiff_does_not`
  went in with the lookup and passed against the live pack.
- [12-02-2026] (18:48:00) `ITEM_USE_UNLOCK_FURNITURE_SUITE` joins the craft unlocks in
  `checkItemUseConfig`'s step: its param 0 must name a `FurnitureSuiteExcelConfigData` row, else
  `FAIL` before the item is paid (HOM-110, `feat/world-home-play-table-readers`). Test
  `a_suite_unlock_item_needs_its_suite_row`, seen failing first. Not run in game.
- [12-02-2026] (23:58:00) Selector chests (ACC-308, `feat/player-core-selector-chests`):
  `CHEST_SELECT_ITEM`, `ADD_SELECT_ITEM` and `GRANT_SELECT_REWARD` are built after official
  `checkItemUseConfig` and `internalUseItem`; `UseItemReq.option_idx` reaches `check_use`, which
  now takes it, and `ItemLimitType::USE_ITEM_REWARD` (55) joins the 3.4 codes. Tests
  `an_option_picks_its_entry_one_based_and_0_picks_the_first`,
  `an_option_past_the_list_or_an_entry_of_the_wrong_form_picks_nothing`,
  `a_selector_chest_grants_its_chosen_item_times_the_count`,
  `a_selector_chest_refuses_an_option_out_of_range_or_naming_no_item_and_keeps_the_chest`,
  `an_item_selector_grants_one_of_its_pick_whatever_the_count`,
  `a_reward_selector_grants_its_chosen_reward_and_refuses_one_without_a_row` and the resources
  `selector_chests_read_their_ops_and_keep_their_option_lists`, seen failing first. Not run in
  game.
- [12-03-2026] (00:15:00) `ADD_PERSIST_STAMINA` (ACC-309): official `internalUseItem` adds param
  0 times the count to the stamina limit through `addPersistStaminaLimit`, so
  `add_stamina_limit` now takes the reason (`CITY_LEVELUP` for the city, `ITEM` here). Tests
  `a_stamina_limit_item_raises_the_limit_by_its_param_times_the_count` and the resources
  `a_stamina_limit_material_reads_its_persist_stamina_op`, seen failing first. Not run in game.
- [12-03-2026] (01:03:00) Selector chest and stamina limit review fixes: `add_stamina_limit` now
  sends `PlayerPropNotify` even at the extra limit, and the reason only on a change, as official
  `addPersistStaminaLimit` and `notifyPlayerPropChange` do. Tests
  `add_stamina_limit_at_the_extra_limit_still_sends_the_prop_but_no_reason`,
  `a_reward_selector_grants_once_per_request_and_a_once_reward_never_again` and
  `a_reward_selector_is_refused_at_check_time_by_the_used_item_reward_limit` (replacing the
  `use_limit` mirror), seen failing first. Official `getUseConfigSelectId` splits with
  auto-trim on; whether it drops empty entries is not in the 3.4 source, so `option_entry`
  keeps them. Not run in game.
- [12-03-2026] (02:10:00) ACC-310 on `feat/game-mp-apply-host-in-match`: official
  `tryAddAvatarToTeamAfterUseReviveItem` built as written above, the pure share and lead in
  `team::active::revived_share`, the glue in the game seam's `team.rs` behind `UseItemReq`. Tests,
  seen failing on a `todo!()` stub: `a_share_with_room_takes_the_revived_avatar_as_its_lead`,
  `a_full_share_puts_the_revived_first_then_the_current_and_keeps_the_current_lead`,
  `a_full_share_without_a_current_avatar_fills_from_the_old_order`. Which 7.2 screen sends the
  flag is client recovery.
- [12-03-2026] (03:20:00) ACC-310 review fixes: the revive writes the share through
  `set_mp_team_after_revive`, so a revive inside the switch cooldown still adds the avatar and
  makes it current, and a moved lead starts the cooldown on both paths. Tests seen failing first:
  player-core `a_revive_moves_the_co_op_lead_inside_the_switch_cooldown`,
  `a_revive_still_refuses_a_dead_lead`, `a_co_op_team_moving_the_lead_starts_the_switch_cooldown`;
  game `a_revive_inside_the_switch_cooldown_joins_the_share_as_its_lead`. The ACC-310 in-game
  check now revives an owned avatar outside the share, outside a domain, with the current avatar
  alive.
- [12-03-2026] `fix/feature-natlan-official-values` (ACC-264): pack `7.2.0-wave97` is
  `7.2.0-gacha-next` with only `ExcelBinOutput/ReliquaryDecomposeExcelConfigData.json` and
  `Server/DropTable.json` changed (and `Server/DailyAttendanceConfig.json` added, 060). Sixteen of
  the 7.2-only strongbox recipes (15, 18, 19, 21, 23, 24, 30 to 33, 35 to 40) take the next ids
  of the 3.4 numbering (`23100000 + 10 * (id - 1)`), each a 3.4-shaped tree: the recipe's set,
  6600 to the five three-substat pieces and 3400 to the five four-substat ones, each sub-drop's
  slots equal, as every 3.4 recipe's tree is. The sub-drops are the pack's existing rows of each
  set. The set of each recipe is the official one; the 6600 and 3400 and the equal slots are 3.4's,
  which the 7.2 behaviour keeps. No code changed; resources
  `the_real_pack_seeds_the_3_4_strongbox_drops_and_the_known_7_2_ones` pins the seeded ids and
  skips them on an older pack. The other ten recipes stay blocked (`079#strongbox-output-pools`).
- [12-05-2026] (fix for B-57, `fix/player-core-virtual-shop-currencies`): every `ITEM_VIRTUAL`
  row of the 7.2 pack is grouped by its storage ("Virtual items by storage"). 207, the music game
  book coin, is `Currency::MusicGameBookCoin` on prop `MusicGameBookCoin` (10058, the 7.1 and 7.2
  client's `PROP_PLAYER_MUSIC_GAME_BOOK_COIN`), with no debt; the console `give`, rewards 4120001
  on and the music game book shop (2200) take it. The `TribeExp` class designed above is built:
  `classify` reads the tribe rows' `virtualItemId` (319 to 324), so a reward granting it through
  the bag pays the tribe as a city's exp item does. 206 (the pose shop 2100 coin) stays refused:
  its client read is open question 1. Tests: player-core
  `the_music_game_book_coin_is_granted_and_spent_as_its_prop`,
  `a_tribe_s_virtual_item_is_applied_as_that_tribe_s_exp`, the golden lists of
  `currency_ids_and_props_map_both_ways`, `each_currency_past_its_cap_answers_its_own_retcode`,
  `resin_and_legendary_keys_carry_no_debt` and `prop_ids_match_the_client_prop_type_numbers`, and
  `tests/pack.rs` `every_7_2_virtual_item_classifies_or_is_listed_as_unhandled`; feature-shop
  `music_game_book_goods_are_bought_with_its_coin`. In-game checks under ACC-337 and FEA-40, not
  run.
- [12-05-2026] (review fixes, `fix/player-core-virtual-shop-currencies`): the 7.2 client's
  virtual item count lookup (above) confirms 207 on 10058 and names the Beyond coins' props, so
  232 and 234 are currencies on 10065 and 10061, owing on 10066 and 10062. 168 is an
  `ActivityCoins` coin. 206 is read from 10053, which the Theater run coin already writes, so it
  stays refused (open question 1). Tests: player-core
  `the_beyond_exchange_coins_are_granted_onto_their_7_2_props`,
  `the_treasure_hunt_coin_is_kept_on_the_activity_coins`, the currency golden lists, and the pack
  test pinning 232, 234, 168 and the `TribeExp` class of 319 to 324. In-game checks under ACC-337,
  not run.
- [12-05-2026] (open question 1, `fix/player-core-role-combat-coin-prop`): the Theater run coin
  left prop 10053 (082 open question 5), so 206 is `Currency::RoleCombatCoin` on it, with no
  debt; the console `give`, the Theater's season rewards and the pose shop (2100) take it. Tests:
  player-core `the_pose_shop_coin_is_granted_and_spent_as_the_role_combat_coin_prop`, the
  currency golden lists, the classify test and the pack test pinning 206; feature-shop
  `pose_shop_goods_are_bought_with_the_pose_shop_coin`. In-game checks under ACC-337 and FEA-40,
  not run.
- [12-05-2026] `fix/player-core-activity-coin-notify`: an `ActivityCoins` coin's grant or payment
  sends no prop or store notify, as official, and the 7.2 client reads 190 and 168 from their
  activity's coin map ("Store notifies and their order"). No code changed; player-core
  `an_activity_coin_change_sends_no_bag_or_prop_notify_and_reports_the_coin` and feature-activity
  `every_activity_coin_has_a_7_2_owner_and_the_client_s_lookup_owners_hold_theirs` pin it. In-game:
  FEA-339, not run.
- [12-06-2026] (08:20:00) On `docs/client-recovery-12-06-4`, ACC-305: the `Add` tick's amount
  is server data, not client recovery. The 12-02 static read already shows the 7.2 client
  applies nothing under `Add` or `Set`, so no runtime read of it can tell what official adds;
  the guess stays and the packets that settle it are in 079 "Phlogiston wind refill"
  (`079#phlogiston-wind-refill`).
- [12-06-2026] (03:11:32) Built on `fix/player-core-music-theme-grant` (B-61): the music game
  book themes (319001 to 319026, shop 2200) were refused with `FAIL` because `classify` answered
  `None` for their `ITEM_USE_MUSIC_GAME_BOOK_UNLOCK_THEME`, an op `ON_GAIN_OPS` lacked, so the
  shop's grant check refused the buy. 017's `ItemUseOp` gains it and the other 7.2-only unlock
  ops of `useOnGain` rows granted by a shop or reward (`UNLOCK_PROFILE_FRAME` 216001 to 216011,
  `ADD_ALCHEMY_SIM_ITEM` 120815 on, `UNLOCK_ICE_CREATURE_GADGET` 121713 and 223301 to 223307);
  all four join `ON_GAIN_OPS` and are used with no effect, as 3.4's `autoUseItem` and
  `internalUseItem` default (Item classes). Left as they were, still `None`: the 3.4 ops grant
  cannot apply on gain yet (`ADD_CUR_HP`, `ADD_SERVER_BUFF`, `ADD_ITEM`, and `ADD_ITEM` with the
  7.2 `SET_OPEN_STATE` on 121657 and 121737), the particles the seam's pickup applies (energy,
  and the 7.2 `ADD_MAGNET_POWER` and `ADD_SNEZHNAYA_*` adsorbates), and the 38 `useOnGain` rows
  with no op, whose 7.2 `itemUse` may be stripped. Tests, seen failing first: resources
  `the_7_2_only_unlock_ops_read_as_their_own_ops`, player-core
  `the_7_2_only_unlock_ops_are_used_on_gain`,
  `a_music_game_book_theme_is_granted_used_and_never_stored` and the real-pack
  `every_7_2_item_of_a_7_2_only_unlock_op_is_used_on_gain`. In-game: FEA-40's theme buy, ACC-344,
  not run.
- [12-06-2026] (05:30:00) Fixed on `fix/player-core-music-theme-grant` after review: a buy (limit
  1) or one-time reward of a 7.2-only unlock item spent its cost and kept nothing, so the unlock
  could never be replayed. The used item id now joins the player's `UsedUnlocks`, saved as
  `ItemCompBin.used_unlocks` (17) in `player-core/items` (Item classes, Persistence); no notify.
  Tests, seen failing first: player-core `a_7_2_only_unlock_used_on_gain_is_recorded`,
  `used_unlocks_survive_a_relog` and
  `a_save_from_before_used_unlocks_loads_with_none_and_records_the_next`. In-game: ACC-344, not
  run.
- [12-09-2026] (03:01:21) `feat/player-core-item-use-ops` (ACC-380, FEA-430): `UseOpClaims`
  carries an optional check per op, `claim_checked_use_op` adds one and `check_use` runs it after
  each op's own check (rule 7); a re-claim keeps a check. `COMBINE_ITEM` is built (rule 6 and
  `consume`). Tests: player-core `a_claimed_op_whose_check_refuses_keeps_the_item`,
  `a_check_survives_unchecked_claims_of_its_op_on_either_side`,
  `a_combine_item_takes_exactly_its_count_and_makes_its_item` and
  `a_combine_whose_item_the_bag_cannot_hold_keeps_its_pieces`. In-game: ACC-380, not run.
- [12-23-2026] (15:10:00) On `fix/client-7-3-server`: `ADD_SERVER_BUFF`, `ADD_CUR_HP`, `ADD_ITEM`,
  `ADD_ELEM_ENERGY` and `ADD_ALL_ENERGY` join `ON_GAIN_OPS`. `consume` and the gain share one
  `world_effect` per op: a grant pushes `UseGainedItem`, and the seam asks `gained_effects` for the
  same `ItemEffect`s a used item gives. `ADD_ITEM` joins the grant like an on-gain chest's roll,
  under the use item limit and the same nesting cap; `check_grant` and `loose_exceeded` count what
  it adds, so an item whose output has no room is refused, not used up. Picked energy particles now
  go through the grant. Still `None`: 121657 and 121737 (their `SET_OPEN_STATE`), the 7.2
  `ADD_MAGNET_POWER` and `ADD_SNEZHNAYA_*` adsorbates. Tests written with the code, not seen failing
  first. In-game: ACC-393, WLD-255 and WLD-256, not run.
- [12-23-2026] `feat/unanswered-requests`: artifact definition, extraction, reshaping and Fast
  Equip, designed under "Artifact crafting" from the 7.3 client. The messages were unnamed; their
  names are Open Shen's, after the client's `RET_RELIQUARY_OFFER_*`, `RET_RELIQUARY_PURCHASE_*` and
  `RET_RELIQUARY_DUST_*` codes. The guaranteed rolls also run in the upgrade. The save part gains
  the transmuter's counts, the dust progress, the plans, and on an artifact its picked affixes and
  waiting reshape. Features ACC-398 to ACC-401; in-game checks not run.
