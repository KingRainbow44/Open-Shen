# Human - Home

"In the host's world task"

"Official transfer"

"World / player / features"

"Equipment as entities, materials as a map"

"Own schema, modelled on official"

"Own resource pack repo"

"World first"

---

# Agent - Home

## Scope

Builds `crates/open-shen-feature-home`, the owner's player-side Serenitea Pot: unlocking the home
and choosing the first realm, unlocked realms (modules), furniture formulas, suites and music,
trust rank level rewards and the trust exp this side produces, realm currency and companionship
exp with wall-clock accrual, furniture making (timed slots, fast finish, friend help), the owner's
copy of the weekend merchant's schedule, companions (talks, reward events), the wood exchange,
the friend entry option, blueprints (saved layouts with share codes), and the `EnterHome` intent
with what crosses to the home world.

Left to other plans: the home world itself (scenes, arrangement and edit mode, comfort
calculation, plants, fish farming, custom furniture, picture frames, home galleries, kicking and
visitors, the merchant NPC gadget) is 052_WORLD_HOME, and so are trust rank level and exp and the
merchant's goods, bought counts and spot, which live in the home aggregate as officially
(`HomeBasicComp`, `HomeLimitedShopComp`); starting a home world task and moving a player into it
is 033_GAME_COOP_TRANSFER with 028 (node's home map). A home world keeps its visitors after its
owner logs out, as officially: the owner's logout is an ordinary leave, and the home stops only
after it has had no player for the server's no-player time (`Home::onTimer`, 033's "Home
visits"); nothing in this crate depends on the owner being inside. The global share-code
index behind blueprints is a multi service (036); furniture items and realm currency as
stackable items are 055.

## Depends on

- 020, 021: `Plugin`, `Registrar`, `HandlerCtx`, `Outbox`, `WallClock`, `Timers`, `TimerSpec`,
  `PersistEntry`, `PlayerPhase`, `emit`, `request`, `WorldOwner`, `WorldKind::Home`.
- 015_SAVE_FORMAT: offline ops (a friend's furniture help reaches an offline owner as a new
  `OfflineOp` kind defined here).
- 017_RESOURCES_TABLES: adds rows to `Area::Home`.
- 054_PLAYER_BASIC: `basic::is_open(&World, Entity, OpenStateId) -> bool` with this crate's
  `open::HOME` (`OpenStateId(1500)`); `PlayerEvent` with `PlayerEventKind::OpenStateChanged
  { id, value }`.
- 055_PLAYER_ITEM: `item::{Cost, check_cost, pay, grant, room_for}` (`check_cost(&World,
  Entity, &Cost, ActionReason) -> Result<CostToken, Retcode>`, `pay(&mut World, CostToken)`,
  `grant(.., ActionReason) -> GrantReport`, `room_for(&World, Entity, ItemId) -> u32`) with
  `ActionReason::{HOME_COIN_COLLECT, HOME_FETTER_COLLECT, GET_HOME_LEVELUP_REWARD,
  FURNITURE_MAKE_START, FURNITURE_MAKE_TAKE, FURNITURE_MAKE_CANCEL, FURNITURE_MAKE_FAST_FINISH,
  FURNITURE_MAKE_RETURN, HOME_LIMITED_SHOP_BUY, HOME_EVENT_REWARD, WOOD_EXCHANGE}`;
  `PlayerEventKind::ItemUsed { item_id, count, target }`, emitted by 055.
- 056_PLAYER_AVATAR: `avatar::by_id(&World, Entity, AvatarId) -> Option<Entity>`,
  `avatar::proud_skills(&World, Entity) -> impl Iterator<Item = ProudSkillId>`,
  `fetter::add_exp(&mut World, Entity, u32)` on the avatar entity.
- 052_WORLD_HOME (through 032 routes): `HomeArrangementChanged { owner, module_id, scene_id,
  furniture_counts, placed_avatars, suites_with_avatar, unlocked_blocks }` and `HomeComfortChanged {
  owner, modules }`, from which 032 calls `snapshot::on_arrangement` and `snapshot::on_comfort`;
  `HomeLevelChanged { owner, level, exp }` (the home aggregate's `HomeLevel`, `world-home/basic`;
  032 passes the level to `snapshot::on_level`); `HomeShopRefreshed { owner, refresh, djinn:
  Vec<(module_id, DjinnSpot { scene_id, block, index })> }` (032 flattens each pair into this
  crate's `shop::DjinnSpot` for `shop::on_refreshed`); `HomeSummonFinished { owner, avatar,
  event }`; executor of this crate's `AddHomeExp` intent (`add_home_exp`, in the owner's home
  world). 052 composes `HomeBasicInfoNotify` and owns the limited shop requests.
- 033_GAME_COOP_TRANSFER: executor for `EnterHome`, which sends every `TryEnterHomeRsp` once the
  intent is pushed; failure event `EnterHomeFailed { uid, owner, retcode }`.
- 036_MULTI_SERVICES: the blueprint share-code index (below), reached by intents the game
  executes with `ServerCalls`.
- 061_WATCHER: `player_watcher::report`.
- 003_TYPES: `Uid`, `ItemId`, `AvatarId`, `SceneId`, `Vec3`, `UnixMillis`, `Retcode`,
  `RewardId`.

## Design

### Module layout

```
crates/open-shen-feature-home/
  proto/save.proto     HomeCompBin
  src/lib.rs           PLUGIN
  src/open.rs          OpenStateId const HOME
  src/unlock.rs        HomeUnlock, modules, formulas, suites, bgm, choose module
  src/trust.rs         TrustRewards, level rewards, AddHomeExp
  src/resource.rs      Accrual, realm currency and companionship exp
  src/make.rs          FurnitureMaking: slots, start, take, cancel, fast finish, help
  src/shop.rs          LimitedShopInfo: the owner's copy of the merchant schedule
  src/companion.rs     Companions: talks, reward events
  src/wood.rs          WoodExchange
  src/snapshot.rs      HomeSnapshot (cached facts from the home world)
  src/blueprint.rs     Blueprints: slots, options, share-code requests
  src/enter.rs         TryEnterHomeReq, EnterHome intent
  src/offline.rs       the furniture help offline op
  src/persist.rs
```

### Unlock (`unlock.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeModuleId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FurnitureMakeId(pub u32);        // FurnitureMakeExcelConfigData configID
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FurnitureSuiteId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeBgmId(pub u32);

#[derive(Component, Debug, Default)]
pub struct HomeUnlock {
    pub state: HomeState,
    pub modules: BTreeSet<HomeModuleId>,
    pub seen_modules: BTreeSet<HomeModuleId>,
    pub formulas: BTreeSet<FurnitureMakeId>,
    pub suites: BTreeSet<FurnitureSuiteId>,
    pub bgms: BTreeSet<HomeBgmId>,
    pub friend_option: FriendEnterHomeOption,
    pub ever_entered: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeState { #[default] Locked, Open, Created { first_module: HomeModuleId } }
```

- `Locked` to `Open` on `PlayerEventKind::OpenStateChanged` for `open::HOME` (the Serenitea Pot
  quest opens it);
  `PlayerHomeCompInfoNotify` follows.
- `HomeChooseModuleReq { module_id }` while `Open`: the module row must be `isFree`
  (`HomeModuleNotUnlocked`); sets `Created`, inserts the module, emits `HomeCreated { uid,
  module }` so the game asks 052 to build the home aggregate from the default save; answers with
  the module id. In `Created` the request changes nothing (`HomeAlreadyInTargetHomeWorld`; agent).
- Further realms: `PlayerEventKind::ItemUsed` with `ITEM_USE_UNLOCK_HOME_MODULE`, sending
  `HomeModuleUnlockNotify`. Formulas (`ITEM_USE_UNLOCK_FURNITURE_FORMULA`), suites
  (`ITEM_USE_UNLOCK_FURNITURE_SUITE`) and music (`ITEM_USE_UNLOCK_HOME_BGM`) likewise, with
  `UnlockedFurnitureFormulaDataNotify`, `UnlockedFurnitureSuiteDataNotify`,
  `HomeNewUnlockedBgmIdListNotify`. Watcher `UnlockFurniture` on formulas.
- `HomeModuleSeenReq` adds to `seen_modules`. `SetFriendEnterHomeOptionReq` sets the option and
  emits `FriendEnterHomeOptionChanged { owner, option }` (copied into the home aggregate by the
  game, so a visitor's entry check works while the owner is offline).

### Trust rank (`trust.rs`)

Trust rank level and exp live in the home aggregate, as officially (`HomeBasicComp::addExp`,
`levelUp`): 052's `HomeLevel`, saved under `world-home/basic`. This crate keeps the level rewards
taken (the official player-side record), a player-side snapshot of the level (below), and
produces the exp of furniture making:

```rust
#[derive(Component, Debug, Default)]
pub struct TrustRewards { pub taken: BTreeSet<u32> }

#[derive(Debug)]
pub struct AddHomeExp { pub owner: Uid, pub exp: u32, pub reason: HomeExpReason }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeExpReason { FurnitureMake }
impl Intent for AddHomeExp {}
```

- Exp: collecting the first make of a furniture item (`FurnitureMake.exp`, `make.rs`) pushes
  `AddHomeExp`, as the official `FurnitureMake::addHomeExp` adds to the owner's home with
  `HOME_ADD_EXP_REASON_TAKE_FURNITURE_MAKE`. The seam runs it with 052's `add_home_exp` in the
  owner's home world; when no home world of that owner is loaded, it is logged with `warn!` and
  dropped, as the official call does when `findMyHome` finds no home. Making furniture is the
  only exp source: the official reasons are that one and GM, and 3.4 adds no exp on a first
  placement (`HomeBasicComp::addExp` has no other caller, and the furniture rows carry no exp).
- Level: 052's `HomeLevelChanged { owner, level, exp }` reaches `snapshot::on_level`, which stores
  the level in `HomeSnapshot.trust_level` (the official `HomeBasicCompSnapshotBin`, kept in the
  player bin for the same reason), accrues at the old caps first, sends `HomeResourceNotify` (store
  caps changed) and reports watcher `HomeLevel`.
- `GetHomeLevelUpRewardReq { level }`: `level <= HomeSnapshot.trust_level` (`Fail`), not in
  `taken` (`RewardHasTaken`), grants the level row's `rewardId` with
  `ActionReason::GET_HOME_LEVELUP_REWARD`.

### Realm currency and companionship exp (`resource.rs`)

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accrual { pub stored: u32, pub last: UnixMillis }

#[derive(Component, Debug, Default)]
pub struct RealmResources { pub coin: Accrual, pub fetter: Accrual }

pub fn accrue(acc: &mut Accrual, rate_per_interval: u32, interval: Duration, cap: u32,
    now: UnixMillis);
pub fn next_tick(acc: &Accrual, interval: Duration, now: UnixMillis) -> UnixMillis;
```

`accrue`: `n = (now - last) / interval` whole intervals; `stored = min(cap, stored + n * rate)`;
`last += n * interval` (so a partial interval carries over); when `stored == cap`, `last = now` (no
banked time while full, agent reading of the official `Resource::update`). Rates are the current
realm's comfort level row (`homeCoinProduceRate`, `companionshipExpProduceRate`), the level found
from `HomeSnapshot.comfort`; caps are the `HomeSnapshot.trust_level` row's `homeCoinStoreLimit`,
`homeFetterExpStoreLimit`; the interval is `CONST_VALUE_HOME_RESOURCE_PRODUCE_INTERVAL` (3600 s for
both in 7.2). Accrual runs lazily on login, on each take and on each snapshot or rank change (the
rate changes, so the old rate is applied up to now first), plus one wall timer at `next_tick` while
the owner is online to send `HomeResourceNotify` (agent).

- `HomeResourceTakeHomeCoinReq`: `take = min(stored, room_for(204))`; zero is
  `HomeCoinExceedLimit` when `stored > 0`, else success with nothing; grants realm currency (item
  204) and leaves the rest stored.
- `HomeResourceTakeFetterExpReq`: splits nothing; every avatar in `HomeSnapshot.deployed` gets the
  full stored amount through `avatar::by_id` then `fetter::add_exp(world, avatar_entity, amount)`,
  as officially (`addAvatarsFetter`); no deployed avatar is `HomeAvatarNotShow`. Watcher
  `HomeAvatarFetterGet`.

### Furniture making (`make.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct FurnitureMaking {
    pub slots: Vec<MakeSlot>,                  // ordered by index
    pub make_times: BTreeMap<ItemId, u32>,     // furniture item -> times made
    pub helped_by: Vec<HelpRecord>,            // friends who helped today
    pub helps_given: BTreeMap<Uid, u32>,       // friends this player helped today
    pub last_daily: UnixMillis,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MakeSlot { pub index: u32, pub make_id: FurnitureMakeId, pub avatar: Option<AvatarId>,
                      pub begin: UnixMillis, pub duration: Duration, pub accelerated: Duration }

pub fn finish_at(slot: &MakeSlot) -> UnixMillis;      // begin + duration - accelerated
pub fn max_slots(row: &HomeworldLevelRow, fallback: &[u32]) -> u32;
```

- `FurnitureMakeReq`: lists slots, help given and received (`FurnitureMakeRsp`).
- `max_slots`: the trust level row's `furnitureMakeSlotCount` (the 3.4 `furniture_make_slot_count`;
  in 7.2 the obfuscated `EMPOBPPEDJI`, 1 to 9 and 15 at level 10). It is located through the 3.4
  name: the row's two unnamed counts are `furniture_make_slot_count` and `deploy_npc_count`, and
  AstaPS-Resource names `deployNpcCount` with the values of the other field (`MOJLHFEFMBB`, 1 to 8).
  When 018's map lacks the name, `game.home.furniture_make_slots_fallback` (030's `[game.home]`, a
  count per level, filled from the 7.2 client's craft screen in-game) is used.
- `FurnitureMakeStartReq { make_id, avatar_id }`: formula unlocked (`FurnitureMakeLocked`), row
  exists (`FurnitureMakeConfigError`), a free slot below `max_slots` (`FurnitureMakeSlotFull`), pay
  `materialItems` (`check_cost` with `ActionReason::FURNITURE_MAKE_START`, then `pay`;
  `ItemCountNotEnough`); `duration = makeTime` seconds; next free index;
  response carries all slots. A wall timer at the earliest `finish_at` sends
  `FurnitureMakeFinishNotify`.
- `TakeFurnitureMakeReq { make_id, index, is_fast_finish }`: unknown slot
  `FurnitureMakeNoMakeData`; not finished and not fast: `FurnitureMakeUnfinish`; fast finish pays
  `quickFetchMaterialNum` of the item in `CONST_VALUE_HOME_ACCELERATE_PARAM[2]`. Grants
  `furnitureItemID * count` with `ActionReason::FURNITURE_MAKE_TAKE`; the avatar's
  `FurnitureMakeReturnMaterial` life effect, read from its `avatar::proud_skills` (068's
  `LifeEffect` reading of the same proud skill rows, duplicated here as a small parser since a
  leaf may not name another leaf), refunds part of the materials into `return_item_list` with
  `ActionReason::FURNITURE_MAKE_RETURN`. The first make of the item (`make_times` was 0) pushes
  `AddHomeExp { exp: row.exp, reason: FurnitureMake }` (above); the record exists officially only
  to tell first makes apart.
- `FurnitureMakeCancelReq`: refunds all materials, frees the slot.
- `FurnitureMakeHelpReq` (helping a friend while in their home, stage 2): one help per friend per
  day (`CONST_VALUE_HOME_ACCELERATE_PARAM[0]`); pushes `SendFurnitureHelp { helper, owner }`,
  executed by the game as an `OfflineOp::FurnitureMakeHelp { helper, name, icon }` to the owner.
  Applying it on the owner accelerates every unfinished slot by
  `CONST_VALUE_HOME_ACCELERATE_PARAM[1]` seconds, capped per slot at the row's
  `maxAccelerateTime`, records `helped_by` and sends `FurnitureMakeBeHelpedNotify`.
- Daily reset at the server day start (054) clears `helped_by` and `helps_given`.

### Limited shop (`shop.rs`)

The weekend merchant's goods, bought counts and spot are home aggregate state, as officially
(`HomeLimitedShopComp`), shared by the owner and visitors: 052 rolls and keeps them, and the shop
requests (`HomeLimitedShopInfoReq`, `HomeLimitedShopGoodsListReq`, `HomeLimitedShopBuyGoodsReq`)
run in the home world as crossings, so a visitor buys in another player's home with their own
items, as officially. The rules 052 follows, from the 3.4 code:

- Window (`HomeLimitedShopCommon::getShopTime`): from the week start, Monday 00:00 at 054's
  configured UTC offset (`getWeekTime(now, 0)`; the 04:00 hour is inside the offsets),
  `CONST_VALUE_HOME_WEEKEND_DJINN_PARAM` holds the merchant gadget (77015005) and then the open,
  close and guest open offsets: 360000 s (Friday 04:00), 14400 s (Monday 04:00, so the close falls
  in the next week) and 446400 s (Saturday 04:00). This order is the one the official
  `checkHomeLimitedShopTime` accepts: a guest open must lie between open and close after the
  week wrap, which the other reading (open, guest open, close) fails. A `now` at or past the
  close moves all three a week on; a `now` before close minus a week moves them a week back.
- Open (`HomeLimitedShopComp::isOpen`): the owner from the open time, a visitor from the guest
  open time, until the close; otherwise `HomeLimitedShopClose`.
- Buy (`buyGoods`): goods in this period's list, `num + count <= buyLimit` across every buyer of
  that home, the goods' condition met, pay `costItems * count` from the buyer, grant `itemID *
  count` to the buyer, goods notify to the buyer; watcher `HomeLimitedShopBuy` for the buyer.

This crate keeps the owner's copy, the official `PlayerHomeLimitedShopBin`, so the owner sees the
merchant's time and spot from anywhere:

```rust
#[derive(Component, Debug, Default)]
pub struct LimitedShopInfo { pub last_refresh: UnixMillis, pub djinn: Vec<DjinnSpot> }
/// Plain values 032 copies out of each `(module_id, DjinnSpot)` of 052's `HomeShopRefreshed`.
pub struct DjinnSpot { pub module: HomeModuleId, pub scene: SceneId, pub block: u32, pub index: u32 }

pub fn on_refreshed(world: &mut World, owner: Entity, refresh: UnixMillis, djinn: Vec<DjinnSpot>);
```

`on_refreshed` is 032's route of 052's `HomeShopRefreshed`; it stores both and sends the owner's
shop info in `PlayerHomeCompInfoNotify`'s shop part when online.

### Companions (`companion.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct Companions {
    pub talks: BTreeMap<AvatarId, BTreeSet<u32>>,       // finished talk ids
    pub finished_events: BTreeMap<AvatarId, BTreeSet<u32>>,
    pub pending_rewards: Vec<RewardEvent>,
    pub shown: BTreeSet<AvatarId>,
}
pub struct RewardEvent { pub order: u32, pub event_id: u32, pub random_position: u32, pub guid: u32 }
```

- `HomeAvatarTalkReq { avatar_id, talk_id }`: the talk belongs to the avatar's
  `HomeWorldNPCExcelConfigData.talkIDs` and the avatar is deployed (snapshot); records it
  (`HomeAvatarTalkFinishInfoNotify`); watcher `HomeAvatarTalk`.
- Reward events (`HOME_AVATAR_REWARD_EVENT` rows of `HomeWorldEventExcelConfigData`): on each
  snapshot change, for every deployed avatar whose next unfinished event (by `order`) names a
  `furnitureSuitID` that the snapshot shows the avatar placed in, a pending entry is added and
  `HomeAvatarRewardEventNotify` sent. `HomeAvatarRewardEventGetReq` grants `rewardID` once and
  moves the event to finished (`HomeEventCondNotSatisfied` otherwise).
- Summon events (`HOME_AVATAR_SUMMON_EVENT`) run in the home world (052), whose
  `HomeSummonFinished { owner, avatar, event }` 032 routes to `companion::on_summon_finished`,
  recorded here.

### Wood exchange (`wood.rs`)

`GetHomeExchangeWoodInfoReq`, `HomeExchangeWoodReq { wood_id, count }`: a daily per-wood limit
from `HomeWorldWoodExcelConfigData` (`materialList` triples, read as item, cost, gain; agent,
verify) with records reset at the day start.

### Snapshot (`snapshot.rs`), the cached facts from the home world

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeSnapshot {
    pub cur_module: Option<HomeModuleId>,
    pub comfort: u32,                          // current realm's comfort value
    pub trust_level: u32,                      // HomeBasicCompSnapshotBin: 052's HomeLevel
    pub deployed: Vec<AvatarId>,               // companions placed in the current realm
    pub suites_with_avatar: Vec<(u32, AvatarId)>,
    pub unlocked_blocks: Vec<(HomeModuleId, SceneId, u32)>,
}
```

```rust
/// Plain values 032 copies out of 052's `HomeArrangementChanged`; 052's type is never named.
pub struct ArrangementFacts {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub deployed: Vec<AvatarId>,
    pub suites_with_avatar: Vec<(u32, AvatarId)>,
    pub unlocked_blocks: Vec<(HomeModuleId, SceneId, u32)>,
}
pub fn on_arrangement(world: &mut World, owner: Entity, facts: ArrangementFacts);
/// The current realm's comfort, picked by 032 from `HomeComfortChanged.modules`.
pub fn on_comfort(world: &mut World, owner: Entity, module: HomeModuleId, comfort: u32);
/// The level of 052's `HomeLevelChanged`.
pub fn on_level(world: &mut World, owner: Entity, level: u32);
```

Mechanism 6 of 001, persisted (the official `HomeSnapshotBin` is in the player bin for the same
reason: currency accrual and companion events must work while the owner is outside the home).
Written only through `on_arrangement`, `on_comfort` and `on_level`, which 032 calls from its routes
of 052's `HomeArrangementChanged`, `HomeComfortChanged` and `HomeLevelChanged`; each first accrues
at the old rate or cap, then reruns the companion reward check. A level change while the owner is
offline reaches the owner through the same copy-on-load path the other home facts use.

### Blueprints (`blueprint.rs`, stage 2)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlueprintSlotId(pub u32);

#[derive(Component, Debug, Default)]
pub struct Blueprints {
    pub slots: BTreeMap<BlueprintSlotId, BlueprintSlot>,
    pub friend_copy: FriendCopy,
    pub owner_confirm: OwnerConfirm,
}
pub struct BlueprintSlot { pub share_code: String, pub module: HomeModuleId, pub scene: SceneId,
                           pub block: u32, pub created_at: UnixMillis, pub copy: CopyOption,
                           pub source: BlueprintSource }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FriendCopy { #[default] Denied, Allowed }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnerConfirm { #[default] NotNeeded, Needed }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOption { Allowed, Denied }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlueprintSource { Own, SavedFromOther }

#[derive(Debug)]
pub enum BlueprintCall {
    Publish { uid: Uid, slot: BlueprintSlotId, arrangement: Vec<u8> },
    Lookup { uid: Uid, share_code: String, purpose: LookupPurpose },
    Delete { uid: Uid, share_code: String },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupPurpose { Search, Preview, SaveToSlot }
impl Intent for BlueprintCall {}
pub fn on_blueprint_reply(world: &mut World, uid: Uid, reply: BlueprintReply);
```

The layout itself is the client's `HomeSceneArrangementInfo`, stored as bytes in the share-code
index (036), so this crate never reads 052's `SceneArrangement`; applying a previewed layout is
the client's ordinary arrangement save, which 052 validates. Handlers, all `on_notify` with
`Outbox::respond` after the reply when they call multi:

- `HomeGetBlueprintSlotInfoReq`: the slots (no call).
- `HomeSetBlueprintSlotOptionReq`, `HomeSetBlueprintFriendOptionReq`: set the option, send
  `HomeBlueprintInfoNotify` for the friend option (no call).
- `HomeCreateBlueprintReq { slot_id, scene_arrangement_info }`: slot empty
  (`HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE`), not in edit mode (from the snapshot); pushes
  `Publish`; the reply's share code fills the slot.
- `HomeDeleteBlueprintReq`: pushes `Delete`, clears the slot.
- `HomeSearchBlueprintReq`, `HomePreviewBlueprintReq`, `HomeSaveBlueprintToSlotReq`: push
  `Lookup` with the purpose; an unknown code answers `HOME_BLUEPRINT_NOT_EXIST`, a friend's
  layout that denies copies `HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY`. Save to slot stores the
  found layout under a new code as `SavedFromOther`.
- The owner-confirm flow for a friend's copy (`PlayerApplyCreateBlueprintNotify`,
  `PlayerApplyCreateBlueprintResultReq`) answers `HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY` until
  stage 3.

The slots are the rows of `HomeWorldBlueprintSlotExcelConfigData` (`slotId` 1 to 20 in 7.2; the
3.4 `blueprint_slot_excel_config_map`); a slot id outside the table is refused.

### Entering (`enter.rs`)

```rust
#[derive(Debug)]
pub struct EnterHome { pub uid: Uid, pub owner: Uid, pub target: EnterTarget }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterTarget { Default, MainHouse, SafePoint, Point(u32) }
impl Intent for EnterHome {}
```

`TryEnterHomeReq { target_uid, target_point, is_transfer_to_main_house,
is_transfer_to_safe_point }`, registered `on_notify`:

1. Own home (`target_uid` 0 or self): `HomeState::Created` (`HomeStateNotOpen` otherwise).
   Another's home: the player-side checks only (open state). A refusal here is the only
   `TryEnterHomeRsp` this crate sends, through `Outbox::respond`, and no intent is pushed.
2. Push `EnterHome`. From here 033 owns the answer: it finds or starts the owner's home world task
   (028 home map), sends `TryEnterHomeRsp` (at once for the own home; for a friend's home only
   after the home's verdict, with `RET_HOME_HOME_REFUSE_GUEST_ENTER`, `RET_HOME_OWNER_OFFLINE` or
   `RET_HOME_TARGE_PLAYER_HAS_NO_HOME` on a refusal and 0 otherwise, from the home aggregate's
   friend option), then saves and moves the player into it (same transfer as co-op). A failure
   arrives as `EnterHomeFailed` and is answered with `JoinHomeWorldFailNotify` only.
3. Scene, combat or dungeon refusals (`HomeInCombat`, `HomeInDungeon`, `HomeInMatch`) are the
   world side's, checked by 033 before transferring.

On arrival in the owner's own home world (`WorldOwner { kind: WorldKind::Home }` and owner ==
this uid), `ever_entered` is set and the home world receives the owner-side facts it needs as
events (below).

### What crosses to 052

Events published here, routed by the seam into the home world (or copied into the home aggregate
when the home is not loaded): `HomeCreated { uid, module }`,
`FriendEnterHomeOptionChanged { owner, option }`, `HomeUnlocksChanged { uid, modules, suites,
bgms }`; the intent `AddHomeExp`, run only in a loaded home world (dropped with `warn!` otherwise,
as above). Events consumed from 052, as plain calls from 032's routes:
`HomeArrangementChanged` and `HomeComfortChanged` (`snapshot::on_arrangement`, `on_comfort`),
`HomeLevelChanged` (`snapshot::on_level`), `HomeShopRefreshed` (`shop::on_refreshed`),
`HomeSummonFinished` (`companion::on_summon_finished`). The home world never writes a
component of this crate, and this crate never reads a home world component.

## Persistence

Tag `feature-home/home`, scope `Player`, schema 1, holding every component above:

```proto
message HomeCompBin {
  uint32 state = 1; uint32 first_module = 2;
  repeated uint32 modules = 3; repeated uint32 seen_modules = 4;
  repeated uint32 formulas = 5; repeated uint32 suites = 6; repeated uint32 bgms = 7;
  int32 friend_option = 8; bool ever_entered = 9;
  reserved 10, 11; repeated uint32 level_rewards_taken = 12;
  AccrualBin coin = 13; AccrualBin fetter = 14;
  repeated MakeSlotBin make_slots = 15; map<uint32, uint32> make_times = 16;
  repeated HelpRecordBin helped_by = 17; map<uint32, uint32> helps_given = 18;
  uint64 last_daily_ms = 19;
  LimitedShopInfoBin shop = 20;              // last_refresh_ms and djinn spots only
  repeated CompanionBin companions = 21; repeated RewardEventBin pending_rewards = 22;
  repeated uint32 shown_avatars = 23;
  repeated WoodExchangeBin wood = 24;
  HomeSnapshotBin snapshot = 25;
  BlueprintsBin blueprints = 26;
}
message AccrualBin { uint32 stored = 1; uint64 last_ms = 2; }
```

`HomeSnapshotBin` carries `trust_level`, the level of the official
`HomeSnapshotBin.basic_snapshot` (`HomeBasicCompSnapshotBin`, level and exp; exp is not needed on
this side). Official counterpart: `PlayerHomeCompBin` (48) with its
`furniture_make_bin`, `home_resource_bin`, `limited_shop_bin` (`PlayerHomeLimitedShopBin`),
`home_avatar_bin`, `snapshot`. The home aggregate's own parts (`HomeDataBin`: scenes, furniture,
plants, fish, trust rank level and exp, the limited shop's goods) are 052's, under the `Home`
scope (015).

Offline op: `OfflineOp.furniture_make_help = 3` and `OfflineOpKind::FurnitureMakeHelp = 3`
(`FurnitureMakeHelp { uint32 helper_uid = 1; string helper_name = 2; uint32 helper_icon = 3; }`),
the number 015's oneof registry holds for it (1 `GrantItems`, 2 `GcgSettle` from 074).

## Events and intents

- Published intents: `EnterHome` (033, which answers `TryEnterHomeReq` from then on),
  `SendFurnitureHelp` (game, as an offline op), `BlueprintCall` (game, 036's share-code index),
  `AddHomeExp` (052's home aggregate).
- Published events: `HomeCreated`, `FriendEnterHomeOptionChanged`, `HomeUnlocksChanged` (seam to
  052).
- Consumed: `PlayerEventKind::OpenStateChanged` and `ItemUsed` (`r.on_event::<PlayerEvent>`,
  emitted by 054 and 055); `HomeArrangementChanged`, `HomeComfortChanged`, `HomeLevelChanged`,
  `HomeShopRefreshed`, `HomeSummonFinished` (052, as calls from 032's routes); `EnterHomeFailed`
  (033).
- Watcher reports: `HomeLevel`, `UnlockFurniture`, `HomeAvatarTalk`, `HomeAvatarRewardGet`,
  `HomeAvatarFetterGet`, `AvatarShowInHome`. `HomeLimitedShopBuy` is reported by the shop crossing
  (052 through 032) for the buyer.

## Packets

`on_request` in this crate: `GetPlayerHomeCompInfoReq`, `HomeChooseModuleReq`,
`HomeModuleSeenReq`, `SetFriendEnterHomeOptionReq`, `GetHomeLevelUpRewardReq`,
`HomeResourceTakeHomeCoinReq`, `HomeResourceTakeFetterExpReq`, `FurnitureMakeReq`,
`FurnitureMakeStartReq`, `TakeFurnitureMakeReq`, `FurnitureMakeCancelReq`,
`FurnitureMakeHelpReq`, `HomeAvatarTalkReq`, `HomeAvatarRewardEventGetReq`,
`GetHomeExchangeWoodInfoReq`, `HomeExchangeWoodReq`, `HomeGetBlueprintSlotInfoReq`,
`HomeSetBlueprintSlotOptionReq`, `HomeSetBlueprintFriendOptionReq`,
`PlayerApplyCreateBlueprintResultReq`. `on_notify`: `TryEnterHomeReq` (`Outbox::respond` only for
a player-side refusal; 033 sends every other `TryEnterHomeRsp`). `on_notify` with
`Outbox::respond`: `HomeCreateBlueprintReq`, `HomeDeleteBlueprintReq`, `HomeSearchBlueprintReq`,
`HomePreviewBlueprintReq`, `HomeSaveBlueprintToSlotReq`. The limited shop requests are 052's
home world crossings (above).

Login burst (031, `login_notify` at rank 5300), in this order: `PlayerHomeCompInfoNotify`,
`UnlockedFurnitureFormulaDataNotify`, `UnlockedFurnitureSuiteDataNotify`,
`HomeAllUnlockedBgmIdListNotify`, `HomeResourceNotify`, `FurnitureMakeRsp`-shaped slot state through
`FunitureMakeMakeInfoChangeNotify`, `HomeAvatarTalkFinishInfoNotify`, `HomeAvatarRewardEventNotify`
(pending ones). `HomeBlueprintInfoNotify` goes in 052's after-init order (blueprint info).
`HomeBasicInfoNotify` is composed by the seam (052); the rest of `cmd_home.proto` is 052's.

## Data

| Table | Use | 7.2 status |
|---|---|---|
| `HomeworldModuleExcelConfigData` | `isFree`, scenes | present |
| `HomeworldLevelExcelConfigData` | `rewardId`, store limits, `furnitureMakeSlotCount` | present; `furnitureMakeSlotCount` is the obfuscated `EMPOBPPEDJI`, named through its 3.4 name in 018's map (`MOJLHFEFMBB` is `deployNpcCount`, 052's) |
| `HomeWorldBlueprintSlotExcelConfigData` | blueprint slot ids | present (20 rows) |
| `HomeWorldComfortLevelExcelConfigData` | `comfort`, produce rates | present |
| `FurnitureMakeExcelConfigData` | `makeTime`, `materialItems`, `exp`, `count`, `maxAccelerateTime`, `quickFetchMaterialNum` | present |
| `HomeWorldNPCExcelConfigData`, `HomeWorldEventExcelConfigData` | companions, events | present |
| `HomeWorldWoodExcelConfigData` | wood exchange | present; `materialList` triple meaning to verify |
| `ConstValueExcelConfigData` | `HOME_RESOURCE_PRODUCE_INTERVAL`, `HOME_ACCELERATE_PARAM`, `DEFAULT_HOME_WORLD_ID` | present |
| `ProudSkillExcelConfigData` | `PROUD_EFFECT_FURNITURE_MAKE_RETURN_MATERIAL` | present |

The shop tables (`HomeWorldLimitShopExcelConfigData`, `HomeWorldLeastShopExcelConfigData`,
`CONST_VALUE_HOME_WEEKEND_DJINN_PARAM`) are read by 052.
`game.home.furniture_make_slots_fallback` is read only when 018's map lacks `furnitureMakeSlotCount`.

## Tests

Unit tests:

- `unlock.rs`: `choosing_a_non_free_module_first_is_refused`,
  `choosing_the_first_module_creates_the_home_once`, `a_module_unlock_item_adds_the_module`.
- `trust.rs`: `a_level_reward_is_taken_once`, `an_unreached_level_reward_is_refused`,
  `the_first_make_of_an_item_pushes_add_home_exp`.
- `resource.rs`: `accrual_counts_only_whole_intervals`, `accrual_stops_at_the_store_cap`,
  `time_spent_full_is_not_banked`, `a_rate_change_applies_the_old_rate_up_to_now`,
  `taking_coin_leaves_what_does_not_fit_stored`.
- `make.rs`: `a_slot_finishes_at_begin_plus_duration_minus_acceleration`,
  `taking_an_unfinished_slot_without_fast_finish_is_refused`,
  `fast_finish_pays_the_accelerate_item`, `only_the_first_make_of_an_item_grants_trust_exp`,
  `max_slots_reads_the_level_rows_slot_count`, `max_slots_falls_back_to_config_without_the_name`,
  `help_acceleration_is_capped_per_slot`, `a_friend_can_help_once_per_day`.
- `shop.rs`: `a_refresh_stores_the_merchant_spots_for_the_owner`.
- `companion.rs`: `a_talk_of_an_undeployed_avatar_is_refused`,
  `a_reward_event_appears_when_its_suite_holds_the_avatar`, `a_reward_event_pays_once`.
- `snapshot.rs`: `arrangement_facts_replace_the_deployed_avatars`,
  `a_comfort_change_accrues_at_the_old_rate_first`,
  `a_level_change_accrues_at_the_old_cap_first`.
- `blueprint.rs`: `creating_into_a_filled_slot_is_refused`,
  `a_slot_id_outside_the_slot_table_is_refused`,
  `a_publish_reply_fills_the_slot_with_its_share_code`,
  `a_lookup_of_an_unknown_code_answers_not_exist`.
- `persist.rs`: `home_state_round_trips`, `the_help_offline_op_applies_once`,
  `the_furniture_help_kind_is_three`.

In-game checks, recorded in the crate's `INDEX.md` (need 052 and 033 for entry):

- [ ] **In-game:** finish the Serenitea Pot unlock, choose a realm; the realm choice closes and
  using the pot enters the realm.
- [ ] **In-game:** wait two hours with comfort above zero, open the realm currency jar; the stored
  amount matches rate times hours and claiming adds it to the currency.
- [ ] **In-game:** start a furniture craft, relog after its time, claim; the furniture arrives in
  the furnishing inventory and trust rank exp rises on the first craft only.
- [ ] **In-game:** reach a new trust rank and claim its reward from the Tubby menu; the reward
  arrives once.
- [ ] **In-game:** during the weekend window, buy from the traveling merchant; goods and costs
  match, and the bought count shows sold out at the limit. The merchant's countdown shows Friday
  04:00 to Monday 04:00 for the owner.
- [ ] **In-game:** on Saturday after 04:00, visit a friend's home and buy from their merchant;
  the goods arrive in the visitor's bag and the owner's remaining count drops.
- [ ] **In-game:** at each trust rank reached, open the furniture craft screen; the slot count
  matches the level row's `furnitureMakeSlotCount` (fill
  `game.home.furniture_make_slots_fallback` from what the client shows if the name map lacks it).
- [ ] **In-game:** with a friend visiting, log the owner out; the visitor stays in the home and
  can keep moving and buying.
- [ ] **In-game:** place a companion in a suite named by one of their events; the reward icon
  appears and claiming grants it once.

## References

- hk4e-sources: `gameserver/src/player/home/player_home_comp.cpp` (`tryEnterHome`,
  `checkEnterHome`, `onEnterMyHomeWorld`, `getHomeLevel`, `notifyAllData`),
  `gameserver/src/player/home/home_resource.cpp` (`Resource::update`, `takeAndRefresh`,
  `onHomeLevelChange`), `gameserver/src/player/home/furniture_make.cpp` (`startMake`,
  `takeFurnitureMake`, `addHomeExp`, `onHelpHomeOwner`, offline op),
  `gameserver/src/player/home/limited_shop.cpp` (the owner's copy),
  `gameserver/src/home/home_limited_shop_comp.cpp` (`HomeLimitedShopCommon::getShopTime`, `isOpen`,
  `buyGoods`), `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp`
  (`checkHomeLimitedShopTime`), `gameserver/src/player/home/home_avatar.cpp`,
  `gameserver/src/home/home_basic_comp.cpp` (`HomeBasicComp::addExp`, `levelUp`, the official owner
  of trust exp), `gameserver/src/home/home.cpp` (`Home::onTimer`: a home stops after its no-player
  time, never on the owner's logout), `hk4e_data/src/txt_data_auto/HomeWorldExcelConfig.gen.h`
  (`HomeworldLevelExcelConfig` field names), `hk4e_proto` `bin.server` `PlayerHomeCompBin`,
  `bin.home` `HomeDataBin`.
- Grasscutter: `src/main/java/emu/grasscutter/game/home/GameHome.java`,
  `game/managers/FurnitureManager.java`, `game/home/FurnitureMakeSlotItem.java`,
  `game/home/HomeWorld.java`.
- AstaPS-Resource: `ExcelBinOutput/HomeworldLevelExcelConfigData.json` (`deployNpcCount` by name).
- AstaPS: `src/main/java/emu/grasscutter/game/home/GameHome.java`,
  `server/packet/recv/HandlerHomeResourceTakeHomeCoinReq.java`,
  `HandlerFurnitureMakeStartReq.java`, `HandlerTakeFurnitureMakeReq.java`,
  `HandlerTryEnterHomeReq.java`, `data/excels/HomeWorldLevelData.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_home.proto`, `define.proto`
  (`FriendEnterHomeOption`), `retcode.proto`.
- animegamedata2: `ExcelBinOutput/HomeworldLevelExcelConfigData.json`, `HomeworldModule`,
  `HomeWorldComfortLevel`, `FurnitureMake`, `HomeWorldLimitShop`, `HomeWorldLeastShop`,
  `HomeWorldNPC`, `HomeWorldEvent`, `HomeWorldWood`, `ConstValueExcelConfigData.json`.

## Tasks

- [x] Create the crate and its `INDEX.md` entry; add the home rows to `Area::Home` with tests.
- [x] `trust.rs`, `resource.rs`: tests (paused clock), then implementation; report `AddHomeExp`
  (run in the owner's home world, dropped with `warn!` when none is loaded) and the
  `HomeLevelChanged` route to the lead for 052 and 032.
- [x] Add `furnitureMakeSlotCount` (`EMPOBPPEDJI`) to 018's name map (report to 018's owner).
- [x] `unlock.rs`: tests, then choose module, item unlocks, notifies.
- [x] `make.rs`: tests, then start, take, cancel, fast finish, finish timer.
- [x] `shop.rs`: the owner's copy and `on_refreshed`; hand the shop rules above (window, open,
  buy) to 052's owner, who builds the goods, the roll and the crossing.
- [x] `companion.rs`, `wood.rs`, `snapshot.rs`: tests, then handlers.
- [x] `enter.rs`: `TryEnterHomeReq` and `EnterHome`; report the executor and the event routes
  to the lead for 032 and 033.
- [ ] `offline.rs`: `FurnitureMakeHelp` as 015's oneof field 3, apply tests.
- [ ] `blueprint.rs` (stage 2): tests, then handlers; report the share-code index service and
  its subjects to the lead for 036.
- [x] Report to the lead for 032: the routes of 052's `HomeArrangementChanged`,
  `HomeComfortChanged`, `HomeLevelChanged`, `HomeShopRefreshed` and `HomeSummonFinished` into
  this crate's calls.
- [x] `persist.rs`; login burst; in-game items; full gate.

## Open questions

None.

## Progress

- [11-21-2026] (12:53:23) Stage 1 built on `feat/feature-home`: the crate (every module but
  `blueprint.rs`), the 7.2 home rows in `excel/home.rs`, the four unlock use ops, player-core
  `fetter::add_exp_for` (official `addMyAvatarFetterExpForIds`), and the game's `seam/home.rs`.
  Ports, from hk4e-sources `gameserver/src/player/home/`: `home_resource.cpp`
  (`Resource::update`, `takeAndRefresh`, `getNextRefreshTime`, `onHomeStateOpen`,
  `onHomeAvatarStateOpen`, `onTakeHomeCoin`, `onTakeFetterExp`, `onTimer`); `furniture_make.cpp`
  (`startMake`, `takeFurnitureMake`, `cancelFurnitureMake`, `checkAndNotifyFurnitureFinish`,
  `getMaxSlotSize`, `calcReturnItemRatioByProudSkill`, `onOfflineOpExec`); `home_avatar.cpp`
  (`recordHomeAvatarTalkIdFinish`, `updateRewardEventIdMapByAvatar`, `isEventCanReward`,
  `getEventReward`, `notifyAllData`); `player_home_comp.cpp` (`chooseModuleByClient`,
  `unlockModule`, `setSeenModuleId`, `checkEnterHome`, `notifyAllData`) and
  `handler/player_home_handler.cpp` (`onSetFriendEnterHomeOptionReq`, the wood exchange).
  Corrections to the design: formulas and make counts are keyed by furniture item id, as
  official; `HomeState` is `first_module: Option` with open states read live, so `ever_entered`,
  `shown`, `helps_given` and `last_daily` are gone; taking realm currency is all or nothing, as
  official `checkAddItem`; a take or cancel with a mismatched index is
  `FURNITURE_MAKE_INDEX_ERROR`; crafting needs the owner's own home world (9714); 7.2 event rows
  carry no conditions; `furnitureMakeSlotCount` was already named by 018's map in the 7.2.0-next
  pack. Agent picks: companionship exp with nobody deployed is refused with
  `HOME_AVATAR_NOT_SHOW` before the store is taken (official loses it); the wood exchange has no
  limit or record (7.2 rows carry none) and its info lists every wood row; a reward event's
  `guid` is 0 (052 names no suite guid); pending reward events that can no longer pay drop on
  each layout change; the first make counts even when no home world takes the exp; the talk id
  is not checked against the npc row, as official; `EnterTarget` prefers main house, then safe
  point, then a point; the game's `EnterHome` executor answers `HOME_NOT_SUPPORT` until home
  worlds are hosted. Skipped: `GetHomeLevelUpRewardReq` (`take_level_reward` built and tested,
  no 7.2 or base command id), `FurnitureMakeHelpReq` and the help offline op (stage 2; the
  apply side, `make::apply_help`, is built and tested), watcher reports (no home kinds in 061's
  table), `HomeSummonFinished` (052 has no such event), the `MakeSlotFallback` preset from
  config (the pack names the field), the start's pending obtain count check (617). TDD note:
  `unlock.rs` and the resource rows were written before their tests; every later module had its
  tests run red against `todo!()` stubs first.

