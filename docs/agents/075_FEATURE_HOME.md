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
  crate's `shop::DjinnSpot` for `shop::on_refreshed`); executor of this crate's `AddHomeExp` intent (`add_home_exp`, in the owner's home
  world). 052 composes `HomeBasicInfoNotify` and owns the limited shop requests.
- 033_GAME_COOP_TRANSFER: executor for `EnterHome`, which sends every `TryEnterHomeRsp` once the
  intent is pushed; a transfer that fails falls back to the own world with
  `JoinHomeWorldFailNotify`.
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
  src/watchers.rs      the watcher reports
  src/persist.rs
```

### Unlock (`unlock.rs`)

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeModuleId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeUnlock {
    pub first_module: Option<HomeModuleId>,   // official init_home_module_id_; the home exists
    pub modules: BTreeSet<HomeModuleId>,
    pub seen_modules: BTreeSet<HomeModuleId>,
    pub formulas: BTreeSet<ItemId>,           // furniture item ids, as official
    pub suites: BTreeSet<u32>,
    pub bgms: BTreeSet<u32>,
    pub friend_option: FriendEnterHomeOption,
    /// Official `PlayerHomeModule` scenes: each scene entered, with its granted blocks (052).
    pub scenes: BTreeMap<(HomeModuleId, SceneId), BTreeSet<u32>>,
}
```

`scenes` is what 052's default furniture rule (`defaults.rs`) reads and fills through the seam:
the first entry into a scene of the owner's home, and each block unlocked later, grants that
scene's default pieces as furniture items, and 052's count check counts only those blocks.

The open states are read live (`basic::is_open`), so there is no stored home state.

- `HomeChooseModuleReq { module_id }` (official `chooseModuleByClient`): `OPEN_STATE_ENTER`
  (1502) open, the module row `isFree`, and while realms are held, fewer free realms than the
  trust rank's `freeUnlockModuleCount`; the first choice sets `first_module` and emits
  `HomeCreated { uid, module }`. A held module answers success and changes nothing.
- Further realms: `PlayerEventKind::ItemUsed` with `ITEM_USE_UNLOCK_HOME_MODULE`, sending
  `HomeModuleUnlockNotify`. Formulas (`ITEM_USE_UNLOCK_FURNITURE_FORMULA`), suites
  (`ITEM_USE_UNLOCK_FURNITURE_SUITE`) and music (`ITEM_USE_UNLOCK_HOME_BGM`) likewise, with
  `UnlockedFurnitureFormulaDataNotify`, `UnlockedFurnitureSuiteDataNotify`,
  `HomeNewUnlockedBgmIdListNotify`; each module, suite or music unlock emits `HomeUnlocksChanged`.
  `HomeAllUnlockedBgmIdListNotify` lists every `HomeWorldBgmExcelConfigData` row that is
  `isDefaultUnlock` or item unlocked, in table order (official `sendAllUnlockedBgmIdListNotify`);
  an unlocked id without a row is left out.
  Watchers `UNLOCK_FURNITURE_COUNT` and `HOME_UNLOCK_BGM_COUNT` follow the unlocked counts.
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
- Level: 052's `HomeLevelChanged { owner, level, exp }` reaches `snapshot::on_level`, which drops
  an event whose `(level, exp)` is not above the snapshot's (the seam's deferred runs have no order;
  034's `home level` lowers a rank through `on_level_by_gm`, which skips that check)
  and stores the level in `HomeSnapshot.trust_level` (the official `HomeBasicCompSnapshotBin`, kept in the
  player bin for the same reason), accrues at the old caps first, sends `HomeResourceNotify` (store
  caps changed) and reports watcher `HomeLevel`.
- `GetHomeLevelUpRewardReq { level }`: `level <= HomeSnapshot.trust_level` (`Fail`), not in
  `taken` (`RewardHasTaken`), grants the level row's `rewardId` with
  `ActionReason::GET_HOME_LEVELUP_REWARD`.

### Realm currency and companionship exp (`resource.rs`)

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accrual { pub stored: u32, pub last_secs: u32, pub started: bool }

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RealmResources { pub coin: Accrual, pub fetter: Accrual }

pub struct Terms { pub rate: u32, pub interval: u32, pub cap: u32 }
pub fn accrue(acc: &mut Accrual, terms: Terms, now: u32);
pub fn next_refresh(acc: &Accrual, terms: Terms) -> u32;     // u32::MAX while full
```

`accrue` (official `Resource::update`): nothing before its open state starts it (`OPEN_STATE`
for the coin, with `CONST_VALUE_HOME_RESOURCE_BASE_VALUE` stored; `OPEN_STATE_AVATAR` for
companionship exp); `n = (now - last_secs) / interval` whole intervals; `stored = min(cap, stored
+ n * rate)`; `last_secs += n * interval`; a full store keeps no time (`last_secs = now`). Rates
are the comfort level row (`homeCoinProduceRate`, `companionshipExpProduceRate`) of the highest
module comfort in `HomeSnapshot.comfort`, as official `getHomeComfortLevel` through
`getMaxModuleComfortValue`; caps are the `HomeSnapshot.trust_level` row's `homeCoinStoreLimit`,
`homeFetterExpStoreLimit`; the interval is `CONST_VALUE_HOME_RESOURCE_PRODUCE_INTERVAL` (3600 s
for both in 7.2). Accrual runs on login, on each take and on each snapshot or rank change (the
old rate applied up to now first), plus one wall timer at the next refresh while the owner is
online, armed only while that time is still ahead (official `checkAndSetNextTimer`). A pot
whose open state is already open when this plugin first sees the player starts its store on
spawn.

- `HomeResourceTakeHomeCoinReq` (official `onTakeHomeCoin`): the whole store or nothing, as
  `checkAddItem` refuses a partial grant; an empty store is `FAIL`, and so is a take from outside
  every home world (official `isInHomeWorld`, a friend's home included). Not official: each
  successful take (coin and fetter exp) sends `HomeResourceNotify` before its reply, because the
  7.2 Trust Rank page ignores the reply's resource and redraws from the last notify it stored. Watcher `HOME_COIN` counts
  every realm currency obtained, from any grant.
- The realm currency wallet cap is official (human ruling, 11-21-2026): 3.4
  `PlayerItemComp::checkAddHomeCoin` refuses only a `u32` overflow (`HOME_COIN_EXCEED_LIMIT`), and
  the 7.2 row of item 204 has no `stackLimit`. player-core's grant (`currency_room`) already
  enforces it, so this crate adds no cap.
- `HomeResourceTakeFetterExpReq` (official `onTakeFetterExp`, the same home world check): takes
  the whole store and gives
  every avatar in `HomeSnapshot.deployed` the full amount (`fetter::add_exp_for`, official
  `addAvatarsFetter`); with nobody deployed the store is taken and lost, as official. Watcher
  `HOME_AVATAR_FETTER_GET`.

### Furniture making (`make.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct FurnitureMaking {
    pub slots: Vec<MakeSlot>,                  // official make_slot_vec_: index is position
    pub make_times: BTreeMap<ItemId, u32>,     // furniture item -> times made
    pub helped_by: Vec<HelpRecord>,            // official helped_data_deq_, the last 20
    pub unlocked_slots: u32,                   // 7.2: the slot count the client has shown
    pub helps_given: BTreeMap<Uid, u32>,       // official player_help_map_: owner -> helps today
}
#[derive(Component)]                           // on the home root, official HomeFurnitureMakeComp
pub struct HomeMakeCopy { pub slots: Vec<MakeSlot> }
pub struct MakeSlotsChanged { pub owner: Uid, pub slots: Vec<MakeSlot> }   // Event
pub struct SendFurnitureHelp { pub ctx: HandlerCtx, pub owner: Uid, pub helper: HelpRecord } // Intent
struct HelpInFlight { owner: Uid }             // on the helper until multi answers, not saved
pub struct TakeEntry { pub make_id: u32, pub index: u32, pub fast: bool }
pub struct MakeSlot { pub make_id: u32, pub avatar_id: AvatarId, pub begin_secs: u32,
                      pub duration_secs: u32, pub accelerated_secs: u32 }
pub struct HelpRecord { pub uid: Uid, pub name: String, pub icon: u32, pub time_secs: u32 }

impl MakeSlot { pub fn finish_at(&self) -> u32; }   // begin + duration - accelerated
pub fn max_slots(row_count: Option<u32>, level: u32, fallback: &[u32]) -> u32;
```

Crafting runs only in the owner's own home world (official `isInMyHome`,
`HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`).

- `FurnitureMakeReq`: the slots, who helped and the make counts (`FurnitureMakeRsp`).
- `max_slots`: the trust level row's `furnitureMakeSlotCount` (the 3.4
  `furniture_make_slot_count`), which the 7.2.0-next pack names; `MakeSlotFallback` (a count per
  level) is read only for a pack without the name.
- `FurnitureMakeStartReq { make_id, avatar_id }` (official `startMake`): pot open, row exists
  (`NOT_FOUND_CONFIG`), avatar given, formula unlocked (`FURNITURE_MAKE_LOCKED`), a free slot
  below `max_slots` (`FURNITURE_MAKE_SLOT_FULL`), pay `materialItems` (`check_cost` with
  `FURNITURE_MAKE_START`); `duration_secs = makeTime`. A wall timer at the earliest `finish_at`
  sends `FurnitureMakeFinishNotify`.
- `TakeFurnitureMakeReq { make_id, index, is_fast_finish }` (official `takeFurnitureMake`): an
  index or make id off its slot is `FURNITURE_MAKE_INDEX_ERROR`; unfinished and not fast is
  `FURNITURE_MAKE_UNFINISH`, finished and fast `FURNITURE_MAKE_IS_FINISH`; fast finish pays
  `quickFetchMaterialNum` of the item in `CONST_VALUE_HOME_ACCELERATE_PARAM[2]`. Grants
  `furnitureItemID * count` with `FURNITURE_MAKE_TAKE`; the avatar's
  `FurnitureMakeReturnMaterial` life effect refunds part of the materials with
  `FURNITURE_MAKE_RETURN` (`return_share.rs`). The first make of the item (`make_times` was 0)
  pushes `AddHomeExp { exp: row.exp, reason: FurnitureMake }`. Watcher `FURNITURE_MAKE`.
  The reply carries the output and the returned materials (7.2: output at 1, return at 7).
- `TakeFurnitureMakeAllReq { take_info_list }` (7.2 only, `take_all(entries: &[TakeEntry])`):
  the 7.2 client's claim-all button sends every finished slot, and its Get Now dialog one running
  slot with `is_fast_finish`; 3.4 has no batch. Each entry runs the take above, from the highest
  index down so an earlier take never shifts a later entry's slot. The first refusal stops the
  batch and is the retcode; `TakeFurnitureMakeAllRsp` carries the items of the takes done, the
  slots and `make_id_list` (7.2 field 5, one make id per take done, in take order; the 7.2 client
  stores it and never reads it, so its content is an agent pick).
- `FurnitureMakeCancelReq` (official `cancelFurnitureMake`): an unfinished slot; the refund of
  every material passes `check_grant` with `FURNITURE_MAKE_CANCEL` before the slot is freed, as
  official `checkAddItemBatch`. Official sends no `FunitureMakeMakeInfoChangeNotify` after a
  cancel; only a take changes a make count.
- `FurnitureMakeSlotUnlockReq { furniture_make_slot_num }` (7.2 only): the 7.2 craft queue plays
  its slot unlock effect when it shows more slots than the count the client recorded, then sends
  the count it shows. `unlocked_slots` stores it as given, `FurnitureMakeSlotUnlockRsp` echoes it,
  and `FurnitureMakeRsp.furniture_make_slot_num` returns it, so the effect plays once per new
  slot instead of after every take and cancel.
- `FurnitureMakeHelpReq` (7.2 2237, empty; the visitor's Tubby speed up option, live trace
  11-28): official `onHelpHomeOwner`, `make::help_owner(world, ctx, root)`, called by the game
  seam (`seam/home_world.rs`) with the home root of the world the visitor stands in. The checks,
  in official order (`check_help`, pure): not in a home 9713, the own home 9757, then
  `check_can_accelerate` over the root's `HomeMakeCopy` (no slots 9760, no running slot 9756,
  every running slot of a known row at its `maxAccelerateTime` 9759; a slot of an unknown row is
  skipped), then the helps this visitor gave this owner today at
  `CONST_VALUE_HOME_ACCELERATE_PARAM[0]` 9758, a help still waiting on multi counted with them.
  A refusal answers the retcode at once. Otherwise it marks `HelpInFlight` and requests
  `SendFurnitureHelp { ctx, owner, helper }` (the visitor's nickname, head picture id as the
  icon, now as the time); the reply waits for multi. `make::help_sent` takes multi's answer:
  only a queued op counts the help in `helps_given` and speeds the copy (`speed_up`, pure: each
  running slot of a known row gains `min(CONST_VALUE_HOME_ACCELERATE_PARAM[1], max -
  accelerated)`); queued or not, it clears `HelpInFlight` and answers `FurnitureMakeHelpRsp` with
  retcode 0 and `helps_given` as `help_data_list`. Official counts and speeds before the send and
  only logs a failed one (`onSendOfflineOpRsp`), so its visitor also sees success (agent: a lost
  help is not counted, so the visitor may help again that day; a visitor who left the world
  before multi answered gets no reply and the help, sent, is not counted).
- The game sends `SendFurnitureHelp` to the owner as an `OfflineOp::FurnitureMakeHelp { helper_uid,
  helper_name, helper_icon, time_secs }` through multi's `offline_op.add`, as the visitor
  (`request_as`), which pushes it to the owner's game when online. Official caps the help ops
  queued for one owner at 10 (`OfflineOpData.max_length`); ours has only dbgate's whole-queue cap,
  since multi cannot count one kind of queued op without a store query (Open questions 2). Applying it (`apply_help`, the game's offline op handler) runs the same
  `speed_up` over the owner's slots, records `helped_by` and sends `FurnitureMakeBeHelpedNotify`.
- The owner's slots reach a visitor's game as official `syncHomeCompData` does: start, take,
  cancel, an applied help and a live clock rewind emit `MakeSlotsChanged` when the player is in
  the own home (`in_own_home`), and the seam stores it as `HomeMakeCopy` on that home's root
  (`make::store_copy`, which leaves an equal copy untouched so the home is not saved again),
  saved with the home (Persistence). A dev clock rewind (`WallClockRewound`) moves only the slots
  of players in the rewinding world, so a copy in a home its owner is not in keeps its old begin
  times until the owner's next craft change there or first home scene; a visitor's help then
  reads the slots as running longer, for that dev-only window. The seam also copies the slots on the owner's first home
  scene of a home world, so a home saved before the copy existed gets one (agent; official copies
  only on a craft change).
- `FurnitureMakeReq` answers the player's own slots and `help_data_list`, the owners it helped
  today and how often, as official.
- The day start clears only `helps_given`, as official `clearPlayerHelpData`, and leaves an empty
  one untouched so the part is not saved again; `helped_by` is never cleared, only capped at 20.

### Limited shop (`shop.rs`)

The weekend merchant's goods, bought counts and spot are home aggregate state, as officially
(`HomeLimitedShopComp`), shared by the owner and visitors: 052 rolls and keeps them, and the shop
requests (`HomeLimitedShopInfoReq`, `HomeLimitedShopGoodsListReq`, `HomeLimitedShopBuyGoodsReq`)
run in the home world as crossings, so a visitor buys in another player's home with their own
items, as officially. The rules 052 follows, from the 3.4 code:

- Window (`HomeLimitedShopCommon::getShopTime`): from the week start, Monday 00:00 in 054's
  configured time zone (`getWeekTime(now, 0)`; the 04:00 hour is inside the offsets),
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

Outside a home, 032's login burst hands 052's `owner_shop_info` the copy's spot for the current
realm, its `last_refresh` and the snapshot's trust rank; when 052 rolls a spot (missing, or
dropped as a newer week opened), the seam stores it with `on_spot_rolled` (human decision to roll
as official `LimitedShop::getWeekendDjinnInfo` does):

```rust
/// A roll in a newer week replaces every realm's spot, as official `checkRefreshTime` clears
/// them; in the same week it replaces only that realm's.
pub fn on_spot_rolled(world: &mut World, owner: Entity, refresh: UnixMillis, spot: DjinnSpot);
```

### Companions (`companion.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Companions {
    pub talks: BTreeMap<AvatarId, BTreeSet<u32>>,            // finished talk ids
    pub finished_events: BTreeMap<AvatarId, BTreeSet<u32>>,
    pub pending: BTreeMap<u32, RewardEvent>,                 // by order, served highest first
}
pub struct RewardEvent { pub event_id: u32, pub random_position: u32, pub guid: u32 }
```

- `HomeAvatarTalkReq { avatar_id, talk_id }` (official `recordHomeAvatarTalkIdFinish`): the
  avatar is deployed (`HOME_AVATAR_NOT_SHOW`); the talk id is not checked against the npc row, as
  official; records it. A new talk reports watchers `HOME_AVATAR_TALK_FINISH_COUNT` and
  `HOME_AVATAR_TALK_FINISH_ALL_COUNT`.
- Reward events (`HOME_AVATAR_REWARD_EVENT` rows of `HomeWorldEventExcelConfigData`, official
  `updateAllRewardEventIdMap`): on each layout change, every unfinished row whose avatar is
  deployed and whose `furnitureSuitID` is a placed summon suite of the current realm enters
  `pending` by its `order`, with the placed suite's guid (official
  `getSuiteGuidCanSummonAvatar`); entries that can no longer pay drop (agent), a kept entry
  takes its suite's current guid (official rebuilds the map on each update), and
  `HomeAvatarRewardEventNotify` follows a change. Official `isEventCanReward` also checks two
  conditions from server-only event columns (`079#home-reward-event-conditions`); they are not
  checked. `HomeAvatarRewardEventGetReq` (official `getEventReward`) pays the head event only,
  once (`HOME_EVENT_COND_NOT_SATISFIED` otherwise), and reports watchers
  `HOME_AVATAR_REWARD_EVENT_COUNT` and `HOME_AVATAR_REWARD_EVENT_ALL_COUNT`.
- The owner's `HomeSceneInitFinishReq` resends the event data (`notify_event_data`), as official
  `notifyHomeDataAftereSceneInitFinish`.
- Summon events (`HOME_AVATAR_SUMMON_EVENT`) run in the home world and end there (052,
  `summon.rs`): official records nothing when one finishes, so this crate keeps nothing for them.

### Wood exchange (`wood.rs`)

`GetHomeExchangeWoodInfoReq`, `HomeExchangeWoodReq { wood_id, material_list }` (official
`onHomeExchangeWoodReq`): exchange materials (`MATERIAL_EXCHANGE` ores such as 101001) traded
for a wood by the `HomeWorldWoodExcelConfigData` `materialList` triples (item, cost, gain).
Official enforces a per-wood exchange limit with a weekly count; its values are server-only
(`079#home-wood-exchange-limit`) and come from the optional overlay `Server/HomeWorldWood.json`
(018), merged onto the wood rows:

```rust
// open-shen-resources, excel/home.rs
pub struct HomeWoodRow { pub wood_id: ItemId, pub material_list: Vec<WoodMaterial>,
    /// Server-only; 50 (official 3.4's value) for a wood the overlay lacks.
    pub exchange_limit: u32 }
// server/home_wood.rs: `{"woodId", "exchangeLimit", "refreshType", "materialList"}`
pub(crate) fn apply_wood_server_rows(path: &str, woods: &mut [HomeWoodRow],
    rows: Vec<HomeWoodServerRow>) -> Result<(), PackError>;

// open-shen-feature-home, wood.rs
/// Official `HomeWorldWoodExchangeData`.
pub struct WoodRecord { pub exchanged: u32, pub last_refresh_secs: u32 }
#[derive(Component)] pub struct WoodExchanges(pub BTreeMap<ItemId, WoodRecord>);
/// Official `refreshWoodExchangeData`: an earlier week's record restarts at 0, a later one holds.
pub fn refreshed(record: WoodRecord, now_secs: u32, rules: DailyRules) -> WoodRecord;
/// Official `getWeekTime(now + 604800)`: next Monday's daily reset, unix seconds.
pub fn next_refresh_secs(now_secs: u32, rules: DailyRules) -> u32;
pub struct Exchanged { pub gained: u32, pub exchanged: u32 }
pub fn exchange(world, player, wood, materials) -> Result<Exchanged, Retcode>;
```

- Load: each overlay row writes `exchange_limit` onto its wood; every wood without one keeps the
  seed 50. A row whose wood the excel lacks, a repeated wood, a limit of 0 or a refresh type
  other than `HOME_WORLD_WOOD_REFRESH_WEEKLY` fails the load (official
  `checkHomeWoodExcelConfig` refuses the last two). The excel's `materialList` wins; the
  overlay's fills only a row whose list is empty (7.2 rows list more materials than 3.4's).
- `refreshed` is official `isSameWeek` on 054's daily reset clock (weeks start Monday at the
  reset hour), but a record stamped in a later week, which only a clock rewind leaves, holds
  through its own week.
- Exchange, in official order: unknown wood `NOT_FOUND_CONFIG`, empty map `MATERIAL_EMPTY`, then
  per line the wood itself `FAIL`, a material off the row `MATERIAL_NOT_FOUND`, 0 lots or more
  lots than the limit `MATERIAL_COUNT_INVALID`; then the refreshed count plus the wood gained
  above the limit `EXCHANGE_EXCEED_LIMIT`, then the cost and grant checks. A success stores the
  refreshed record plus the gain (a new record starts now) and replies `wood_count` and
  `exchanged_count`.
- Info: every wood row (agent pick kept, 7.2 keeps no once-got record), each with
  `exchange_limit`, the refreshed `exchanged_count` (0 with no record) and `next_refresh_time`.
- Saved as `repeated WoodExchangeBin wood_exchanges = 20` in `HomeCompBin` (`wood_id = 1`,
  `exchanged = 2`, `fixed32 last_refresh_secs = 3`), official `HomeWorldWoodExchangeDataBin`.
- Tests: resources `server/home_wood.rs` (the merge, the seed, each refusal) and a load test;
  `wood.rs` (`refreshed`, `next_refresh_secs`, the lot cap, the limit across exchanges and its
  weekly reset, the info fields); the persist round trip; the 7.2 pack test that every wood
  has a limit and a material. In-game: the Convert Wood page shows each wood's limit and a conversion
  raises its count.

### Snapshot (`snapshot.rs`), the cached facts from the home world

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeSnapshot {
    pub cur_module: Option<HomeModuleId>,
    pub comfort: BTreeMap<HomeModuleId, u32>,           // every module 052 reported
    pub trust_level: u32,                               // HomeBasicCompSnapshotBin: 052's HomeLevel
    pub deployed: Vec<AvatarId>,                        // companions placed in the current realm
    pub suites: BTreeMap<SceneId, Vec<(u32, u32)>>,     // summon suites by scene: id, guid
    pub furniture_counts: BTreeMap<ItemId, u32>,        // the current module's placed furniture
    pub mark_points: Vec<u8>,                           // encoded HomeMarkPointNotify, last leave
}

/// Plain values 032 copies out of 052's `HomeArrangementChanged`; 052's type is never named.
pub struct ArrangementFacts {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub deployed: Vec<AvatarId>,
    pub suites: Vec<(u32, u32)>,                        // suite id, guid
    pub furniture_counts: BTreeMap<ItemId, u32>,        // across the module's scenes
}
pub fn on_arrangement(world: &mut World, owner: Entity, facts: ArrangementFacts);
/// Every module of 052's `HomeComfortChanged`.
pub fn on_comfort(world: &mut World, owner: Entity, modules: Vec<(HomeModuleId, u32)>);
/// The level and exp of 052's `HomeLevelChanged`; an older or repeated one is dropped.
pub fn on_level(world: &mut World, owner: Entity, level: u32, exp: u64);
/// Official `setLevelByGm` lowers a rank, which `on_level` would take for a late event.
pub fn on_level_by_gm(world: &mut World, owner: Entity, level: u32, exp: u64);
/// Official `Home::onOwnerPlayerLeave`: keeps 052's realm map and sends it.
pub fn on_owner_left(world: &mut World, owner: Entity, marks: HomeMarkPointNotify);
/// Official `sendHomeMarkPointNotify` outside the home: the kept map, empty when none.
pub fn mark_points(world: &World, owner: Entity) -> HomeMarkPointNotify;
/// Official `modifySnapShotAvatarCostume` in the kept realm map, then the map to the owner.
pub fn on_companion_costume(world: &mut World, owner: Entity, avatar: AvatarId, costume_id: u32);
```

Mechanism 6 of 001, persisted (the official `HomeSnapshotBin` is in the player bin for the same
reason: currency accrual and companion events must work while the owner is outside the home).
Written only through `on_arrangement`, `on_comfort` and `on_level`, which 032 calls from its
routes of 052's `HomeArrangementChanged`, `HomeComfortChanged` and `HomeLevelChanged`. 052
announces the current module's live scenes and its comfort when a module is chosen or changed,
so `cur_module`, `deployed` and `suites` follow a realm change; a new main house announces the
emptied old room and the new room, so no suite of a removed room is kept. Each call accrues at
the old rate or cap first; `on_arrangement` stores `furniture_counts`, sends
`FurnitureCurModuleArrangeCountNotify` (official `sendFurnitureCurModuleArrangeCountNotify` after
an arrangement update) and reruns the reward check; a level up reports watcher `HOME_LEVEL`.

### Blueprints (`blueprint.rs`, stage 2)

From 3.4 `player_home_comp.cpp` (`handle*BlueprintReq`, `onServerHome*BlueprintDataRsp`),
`player_home_handler.cpp` (`onHome*BlueprintReq`, `checkBlueprintArrangementInfo`) and
`home_blueprint_comp.cpp` (`onSearchBlueprintReq`, `onPreviewBlueprintReq` and their replies).
Officially the slot's brief (realm, scene, block, time, copy option) lives in multiserver and the
player keeps only slot to share code; here the slot keeps its brief, since only its owner writes
it, so the slot list needs no call and never has slots to drop (`delete_slot_id_list` stays
empty).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlueprintSlotId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Blueprints { pub slots: BTreeMap<BlueprintSlotId, BlueprintSlot>,   // filled slots only
                        pub friend_copy: FriendCopyOption }
/// Official `is_allow_friend_copy_` (off), and 7.2's `is_need_owner_confirm` beside it.
pub struct FriendCopyOption { pub allow_copy: bool, pub owner_confirms: bool }

pub struct BlueprintSlot { pub share_code: String, pub placement: Placement, pub created_secs: u32,
                           pub copy: CopyOption }
/// The realm, its scene, and the exterior block (0 for a room).
pub struct Placement { pub module: HomeModuleId, pub scene: SceneId, pub block: u32 }
pub enum CopyOption { #[default] Allowed, Denied }   // a new slot is Allowed, as official

/// Runtime only: the last code a search found, which a preview may then name.
#[derive(Component)] struct LastSearch { share_code: String, placement: Placement }

pub struct BlueprintCall { pub uid: Uid, pub ctx: HandlerCtx, pub request: BlueprintRequest }
impl Intent for BlueprintCall {}
pub enum BlueprintRequest {
    Publish { slot: BlueprintSlotId, placement: Placement, arrangement: Vec<u8> },
    Lookup { share_code: String, purpose: LookupPurpose },
    SetCopy { slot: BlueprintSlotId, share_code: String, copy: CopyOption },
    Delete { slot: BlueprintSlotId, share_code: String },
}
pub enum LookupPurpose { Search, Preview }
pub enum BlueprintReply { Published { share_code: String }, Found(Found), Done }
pub struct Found { pub owner: Uid, pub placement: Placement, pub copy: CopyOption,
                   pub arrangement: Vec<u8> }
/// What a preview checks that only the home world knows; the game's seam reads it from 052.
pub struct PreviewHome { pub editing: bool, pub scene: SceneId, pub module: Option<HomeModuleId>,
                         pub exterior_unlocked: BTreeSet<u32> }
pub fn on_blueprint_reply(world: &mut World, player: Entity, ctx: HandlerCtx,
                          request: BlueprintRequest, reply: Result<BlueprintReply, Retcode>);
pub fn preview(world: &mut World, ctx: &HandlerCtx, req: HomePreviewBlueprintReq,
               home: &PreviewHome);
/// What a create reads off the home itself; the game's seam fills it from 052's root.
pub struct CreateHome { pub module: Option<HomeModuleId>, pub room: SceneId }
pub fn on_create(world: &mut World, ctx: &HandlerCtx, req: HomeCreateBlueprintReq,
                 home: &CreateHome);
/// Runtime only, in a home world: the owner's friend option, there while the owner is away.
#[derive(Resource)] struct HomeFriendCopy(FriendCopyOption);
pub fn keep_home_option(world: &mut World, option: FriendCopyOption);
/// The game reaches an owner outside its home on this server, which the home cannot.
pub struct AwayOwnerCall { pub owner: Uid, pub requester: Uid,
                           pub ask: PlayerApplyCreateBlueprintNotify }
impl Intent for AwayOwnerCall {}
pub fn owner_unreachable(world: &mut World, requester: Uid);
pub fn on_apply_result(world: &mut World, ctx: &HandlerCtx,
                       req: PlayerApplyCreateBlueprintResultReq)
    -> PlayerApplyCreateBlueprintResultRsp;
pub fn on_apply_result_away(world: &mut World, owner: Uid,
                            req: PlayerApplyCreateBlueprintResultReq)
    -> PlayerApplyCreateBlueprintResultRsp;
pub fn notify_info(world: &mut World, player: Entity);
```

The layout is the client's `HomeSceneArrangementInfo` in base encoding, stored in the share-code
index (036) and decoded again only for the preview answer; applying a previewed layout is the
client's ordinary arrangement save, which 052 validates. Each call answers its request through
`Outbox::respond` once the game hands back the reply, so the requests are `on_notify`.

- "In a home" is any home world (`HOME_PLAYER_NOT_IN_HOME_WORLD` otherwise, official
  `getCurHomeWorldAndHome`); "in the own home" is the player's own home world
  (`HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`).
- `HomeGetBlueprintSlotInfoReq` (in a home): every row of `HomeWorldBlueprintSlotExcelConfigData`
  in slot order, a filled one with its brief (official `tryInitBlueprintData` and
  `fillBlueprintSlotInfo`). Answered at once.
- `HomeCreateBlueprintReq` (in a home), registered by the game's seam with `CreateHome` (052's
  current realm and room), in official order: in
  another player's realm the home's friend option must allow copies
  (`HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY` otherwise); the layout check (below); a slot outside the
  table `FAIL`; a filled or held slot `HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE`; an exterior
  layout with other than one block `FAIL`. Official reads the option (`getIsAllowFriendCopy`) and
  the realm (`getCurModuleId`) off the home, which stays loaded while the owner is online, so
  both are the home's here too and a friend may copy while the owner is elsewhere: the option is
  `HomeFriendCopy`, a runtime resource of the home world that the owner's option setter writes
  and the owner's facts (the owner entering, or a home started for a visitor) bring in
  (`keep_home_option`; `HomeOwnerFacts` carries it between games); a home started with the owner
  offline keeps it off. The slot is the requester's. Official checks no friendship here: standing
  in the realm already passed the friend entry. Pushes `Publish` with that realm, the layout's
  scene and its block (0 for a room). The reply fills the slot (now, `Allowed`) and answers its
  slot info; a slot filled meanwhile answers `HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE` and leaves
  the published record, as official `onServerHomeSaveBlueprintDataRsp`. In another player's realm
  every create answer, the reply to its publish or a refusal by the checks above, is followed by
  `PlayerApplyCreateBlueprintResultNotify` (7.2 1537) agreed, naming the realm owner (its nickname
  off the owner's card in the home, empty for an owner elsewhere); the one exception is a create
  refused while the requester's own apply waits. The stock 7.2 client drops every 1537 (Client
  recovery), so this agreed one does nothing there; it stays until the human settles whether an
  agreed 1537 is sent at all (official 3.4 has no 1537).
- The owner-confirm apply (7.2 only; 3.4 copies without asking): when the home's option also has
  `owner_confirms`, a create that passes the checks holds its slot, keeps the request as
  `WaitingApply` on the requester (runtime only, with a 10 s wall timer, the 7.2 page's own
  countdown) and asks the owner with `PlayerApplyCreateBlueprintNotify` (7.2 9827), the
  requester's `PlayerCard` as `src_player_info` (`src_app_id` left 0: no 7.2 reader of it is
  known). An owner in the home hears it directly; an owner elsewhere is asked through the game
  (`AwayOwnerCall`), which hands it to the owner's world on this game server. No path carries it
  to an owner on another game yet (co-op's cross-game apply relay, `mp.apply`, is not wired for
  it), so the game answers `owner_unreachable` then, also for an offline owner. A second
  create while one waits answers `FAIL` on another slot, `HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE`
  on the same slot, which the held slot meets first (agent pick; the 7.2 page locks its button
  meanwhile). The owner's `PlayerApplyCreateBlueprintResultReq` (7.2 25479) answers it, in the
  home or relayed by the game into the home from wherever the owner is on this game: agreed
  pushes the held `Publish` under the requester's create context, so its reply and the agreed
  1537 follow as above. Every other end frees the slot and answers the requester's create with a
  `HomeCreateBlueprintRsp` retcode alone, no 1537 (the stock 7.2 client drops it; the retcode is
  what toasts, Client recovery): the owner refusing `HOME_BLUEPRINT_OWNER_REJECT_COPY` (9817);
  the 10 s running out `HOME_BLUEPRINT_REPLY_TIMEOUT` (9819), as the 7.x retcode names say (3.4
  has neither, nor any owner confirmation); an owner offline or on another game when asked
  `HOME_OWNER_OFFLINE` (9719, as official 3.4's co-op home apply answers an offline target); an
  agree after the home's option stopped allowing copies `HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY`
  (9810, agent pick: the create as if sent now). The owner leaving the home ends nothing: an
  online owner may still answer from elsewhere, and the run-out ends it otherwise. An owner
  logging out once asked ends nothing either, so the apply runs out as 9819: official 3.4's co-op
  applies (home and world) end only on the answer or the applicant's own 10 s timer, and the
  host's logout touches no pending apply. The requester leaving the world drops
  its apply and frees the slot without a reply, since its create page is gone with the world; the
  owner's later answer gets `FAIL`. The 7.2 page's button comes back only at its own 10 s
  whatever the server sends (Client recovery).
- The layout check, the part of official `checkBlueprintArrangementInfo` this side can read:
  the scene is the current realm's exterior (its module row's `worldSceneId`) or the snapshot's
  room, no block id twice, and no deployed furniture that is an animal or of special type `NPC`
  or `Paimon`, each else `HOME_INVALID_CLIENT_PARAM`. Its die-height, parse and no-player checks
  need 052's arrangement and the scene script config and are not built.
- `HomeSetBlueprintSlotOptionReq` (in a home): a slot outside the table `FAIL`, an empty one
  `HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE`; pushes `SetCopy`; the reply sets the slot's option
  and answers it.
- `HomeDeleteBlueprintReq` (in a home): the same two refusals; pushes `Delete`; the reply clears
  the slot when it still holds that code (`FAIL` otherwise) and answers the slot id.
- `HomeSearchBlueprintReq` (in the own home): a code that does not parse as multi's ten-digit
  `ShareCode` `HOME_BLUEPRINT_SHARE_CODE_INVALID` (official's zero-`guid_idx` check is not
  ported, see 036), one of the player's own slots `HOME_BLUEPRINT_SEARCH_SELF`; pushes `Lookup`
  (`Search`). An unknown code (`HOME_BLUEPRINT_NOT_EXIST` from multi) or one whose slot denies
  copies answers `HOME_BLUEPRINT_SHARE_CODE_INVALID`; a found one is kept as `LastSearch` and
  answers its realm, scene and block.
- `HomePreviewBlueprintReq`, registered by the game's seam (it reads 052's edit mode), in
  official order: in the own home, in edit mode (`HOME_NOT_IN_EDIT_MODE`), a non-empty code
  (`FAIL`); the code is `LastSearch`'s, else one of the player's slots, else
  `HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE`; the player stands in the layout's scene, and for an
  exterior layout the home's current realm is the layout's (`HOME_BLUEPRINT_PREVIEW_SCENE_NOT_MATCH`
  for either) and its block is unlocked (`HOME_BLOCK_NOT_UNLOCKED`). Pushes `Lookup` (`Preview`);
  the reply answers the code and the decoded layout, or the lookup's retcode
  (`HOME_BLUEPRINT_NOT_EXIST` for a deleted code).
- `HomeBlueprintInfoNotify` goes in 052's after-init order (`notify_info`) with the home's
  friend option (official `notifyBlueprintInfo`, the home's option), kept while the owner is
  elsewhere.
- `HomeSetBlueprintFriendOptionReq` (7.2 28739), official `onHomeSetBlueprintFriendOptionReq`:
  the reply echoes `is_allow_friend_copy` even refused (official sets it first) and 7.2's
  `is_need_owner_confirm` beside it; in the own home (`in_own_home`'s two refusals) the option is
  stored on `Blueprints`, saved, kept by the home, and `HomeBlueprintInfoNotify` goes to every
  player in the world (official `notifyBlueprintInfoToAll`) before the reply. 3.4 has no owner
  confirmation; it is stored and echoed as the client sends it.
- `PlayerApplyCreateBlueprintResultReq` (7.2 25479), the owner's answer to a friend's copy
  apply (above), registered by the game's seam: in the own home `on_apply_result`, elsewhere
  relayed into the owner's home on this game (`on_apply_result_away`) and its reply sent back to
  the owner, `FAIL` when no home of the owner runs here. The reply echoes `apply_uid` and
  `is_agreed`, and is `FAIL` when no apply from `apply_uid` waits on this owner (answered late,
  or the requester left).
- `HomeSaveBlueprintToSlotReq` (7.2 2900, reply 22291; 3.4 has none, built from open question
  1's answer): in the own home (`in_own_home`'s two refusals); a code that does not parse as a
  share code `HOME_BLUEPRINT_SHARE_CODE_INVALID`, one of the player's own published codes
  `HOME_BLUEPRINT_SEARCH_SELF`, one already saved `HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE`
  (9804; agent pick, no 7.2 retcode names a duplicate save), no free row of the slot table
  `HOME_BLUEPRINT_SLOT_FULL` (9816, the 7.2 client's slot full dialog). The slot is picked now:
  the first empty one in table order that no pending save or create holds. It stays held until
  the reply, so a create into it is refused with 9804 and never publishes a code no slot can
  name, and a create holds its own slot the same way. Pushes `Lookup` (`Save { slot }`); an
  unknown code or one whose slot denies copies answers `HOME_BLUEPRINT_SHARE_CODE_INVALID`, as
  search does. The reply checks the duplicate again (two saves of one code in flight fill one
  slot), then fills the held slot with the searched code itself, the found layout's realm, scene
  and block, the time, and `saved_from_other`, and answers its slot info. The mark stays on the
  server: the 7.2 slot's field 4 is the copy approval flag (Client recovery), so a saved slot
  goes out with it unset. The author's record
  stays the author's: deleting a saved slot clears it without `blueprint.delete`, and a copy
  option change on it is refused by multi's owner check. A search answers
  `HOME_BLUEPRINT_SEARCH_SELF` only for the player's own published codes; a saved one is looked
  up as any other code.
  The save cooldown (9818) waits on 079 "Home blueprint cooldown slots": 3.4 has no save, so
  whether it waits at all is not known, and it waits none.
- The cooldowns (`HOME_BLUEPRINT_CREATE_CD` 9808, `_SET_OPTION_CD` 9809, `_SEARCH_CD` 9813,
  `_PREVIEW_CD` 9814), official `isInBlueprintCreateCD`, `isInBlueprintSetOptionCD` and
  `HomeBlueprintComp`'s search and preview checks: a request is refused while `now < last + cd` in
  whole wall seconds, and `last` (runtime `LastGoneOn` on the player) is stamped only when the
  request goes on, so a refusal never restarts the wait. Official keeps the create and option
  times on `PlayerHomeComp` and the search and preview times on the home's `HomeBlueprintComp`;
  both of those need the own home, so per player is the same. The create waits after the friend
  option (before the layout check) and is stamped as its layout goes to multi, so an apply waiting
  on its owner stamps nothing until the owner agrees; the slot option waits after "in a home"
  (before the slot checks); the search after "in the own home" (before the code checks; the save
  to slot reads none); the preview after edit mode (before the empty code check). Which slot of
  `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` (5, 10, 1, 3 in 7.2) each reads is server data (079 "Home
  blueprint cooldown slots"); until server-only data names them, each reads the smallest filled slot
  (1 s), never longer than the one official reads (built on the equal fallback).
- Not built: the audit refusal (`HOME_BLUEPRINT_CAN_NOT_CREATE_IN_AUDIT`), which needs an audit
  service.

The game executes `BlueprintCall` in its multi glue (`multi/blueprint.rs`) on partition 0:
`Publish` is `blueprint.publish` with the block, `Lookup` is `blueprint.lookup`, `SetCopy` is
036's `blueprint.update` and `Delete` is `blueprint.delete`; a call that fails in transport answers
`FAIL`. A reply for a player who left is dropped.

The slots are the rows of `HomeWorldBlueprintSlotExcelConfigData` (`slotId` 1 to 20 in 7.2; the
3.4 `blueprint_slot_excel_config_map`), read into 017's `HomeTables::blueprint_slots`.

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

1. Own home (`target_uid` 0 or self): `OPEN_STATE_ENTER` open and a first realm chosen
   (`HOME_MODULE_NOT_UNLOCKED` otherwise, official `checkEnterHome`).
   Another's home: the player-side checks only (open state). A refusal here is the only
   `TryEnterHomeRsp` this crate sends, through `Outbox::respond`, and no intent is pushed.
2. Push `EnterHome`. From here 033 owns the answer: it finds or starts the owner's home world task
   (028 home map), sends `TryEnterHomeRsp` (at once for the own home; for a friend's home only
   after the home's verdict, with `RET_HOME_HOME_REFUSE_GUEST_ENTER`, `RET_HOME_OWNER_OFFLINE` or
   `RET_HOME_TARGE_PLAYER_HAS_NO_HOME` on a refusal and 0 otherwise, from the home aggregate's
   friend option), then saves and moves the player into it (same transfer as co-op). A transfer
   that fails lands in the own world, where the login sends `JoinHomeWorldFailNotify`.
3. Combat, match, dungeon, gallery and mp-blocking quest refusals (`HOME_IN_COMBAT`,
   `HOME_IN_MATCH`, `HOME_IN_DUNGEON`, `HOME_ANY_GALLERY_STARTED`, `HOME_QUEST_BLOCK_HOME`) are the
   world side's, checked by 033 before the verdict and again before transferring.

On arrival in the owner's own home world the game copies the owner-side facts it needs into the
home (below). 033's `EnterHome` executor (`coop/home_entry.rs`) answers past step 1.

### What crosses to 052

Events published here, routed by the seam into the owner's loaded home world, or queued in the
game's `RuntimeEnv::home_pending` and run after the home is next restored (`seam::home::
apply_pending`, which 033's `start_home` calls; the queue keeps only the latest call per owner
and fact, in memory, so a restart drops it): `HomeCreated { uid, module }`,
`FriendEnterHomeOptionChanged { owner, option }`, `HomeUnlocksChanged { uid, modules, suites,
bgms }`. The owner's first home scene of a world copies the unlocks and the friend option from
its player side again, and chooses `first_module` when the home has no current module, so a
restored home that missed them has them while the owner is in. The intent `AddHomeExp` runs only in a loaded home world
(dropped with `warn!` otherwise, as above). Events consumed from 052, as plain calls from 032's
routes: `HomeArrangementChanged` and `HomeComfortChanged` (`snapshot::on_arrangement`,
`on_comfort`), `HomeLevelChanged` (`snapshot::on_level`), `HomeShopRefreshed`
(`shop::on_refreshed`). The home world never writes a component of this crate, and this crate
never reads a home world component.

## Persistence

Tag `feature-home/home`, scope `Player`, schema 1, holding every component above
(`proto/save.proto`, pinned by `proto/schema.lock`):

```proto
message HomeCompBin {
  uint32 first_module = 1; repeated uint32 modules = 2; repeated uint32 seen_modules = 3;
  repeated uint32 formulas = 4; repeated uint32 suites = 5; repeated uint32 bgms = 6;
  int32 friend_option = 7; repeated uint32 level_rewards_taken = 8;
  AccrualBin coin = 9; AccrualBin fetter = 10;
  repeated MakeSlotBin make_slots = 11; map<uint32, uint32> make_times = 12;
  repeated HelpRecordBin helped_by = 13;
  LimitedShopInfoBin shop = 14;
  repeated CompanionBin companions = 15; repeated RewardEventBin pending_rewards = 16;
  HomeSnapshotBin snapshot = 17;
}
message AccrualBin { uint32 stored = 1; fixed32 last_secs = 2; bool started = 3; }
message HomeSnapshotBin { uint32 cur_module = 1; reserved 2; uint32 trust_level = 3;
  repeated uint32 deployed = 4; repeated SceneSuitesBin suites = 5;
  map<uint32, uint32> module_comfort = 6; map<uint32, uint32> furniture_counts = 7;
  uint64 exp = 8; uint32 room_scene = 9; repeated uint32 block_comfort = 10;
  uint32 room_comfort = 11; repeated uint32 arranged_suites = 12; bytes mark_points = 13; }
message SceneSuitesBin { uint32 scene = 1; reserved 2; repeated SuiteBin summon_suites = 3; }
message SuiteBin { uint32 suite_id = 1; uint32 guid = 2; }
```

Stage 2's blueprints are `repeated BlueprintSlotBin blueprint_slots = 18` (`slot_id = 1`,
`share_code = 2`, `module = 3`, `scene = 4`, `block = 5`, `fixed32 created_secs = 6`,
`bool deny_copy = 7`, so an absent flag reads as official's default, allowed). `HomeUnlock::scenes` is
`repeated PlayerHomeSceneBin entered_scenes = 19` (`module = 1`, `scene = 2`,
`repeated uint32 granted_blocks = 3`). `WoodExchanges` is `repeated WoodExchangeBin
wood_exchanges = 20` (`wood_id = 1`, `exchanged = 2`, `fixed32 last_refresh_secs = 3`).
`FurnitureMaking::unlocked_slots` is `uint32 unlocked_make_slots = 21`, its `helps_given`
`map<uint32, uint32> helps_given = 24` (official `player_help_map_` is saved too). `HomeMakeCopy`
is its own part, tag `feature-home/make-copy`, scope `Home`, schema 1, on the home root:
`HomeMakeCopyBin { repeated MakeSlotBin slots = 1; }` (official `HomeDataBin`'s furniture make
part). `HomeSnapshotBin` carries
`trust_level`, the level of the official `HomeSnapshotBin.basic_snapshot`
(`HomeBasicCompSnapshotBin`, level and exp; exp is not needed on this side). Official
counterpart: `PlayerHomeCompBin` (48) with its `furniture_make_bin`, `home_resource_bin`,
`limited_shop_bin` (`PlayerHomeLimitedShopBin`), `home_avatar_bin`, `snapshot`. The home
aggregate's own parts (`HomeDataBin`: scenes, furniture, plants, fish, trust rank level and exp,
the limited shop's goods) are 052's, under the `Home` scope (015).

Offline op: `OfflineOp.furniture_make_help = 3` and `OfflineOpKind::FurnitureMakeHelp = 3`
(`FurnitureMakeHelp { uint32 helper_uid = 1; string helper_name = 2; uint32 helper_icon = 3;
fixed32 time_secs = 4; }` in the transport crate's `offline_op.proto`), the number 015's oneof
registry holds for it (1 `GrantItems`, 2 `GcgSettle` from 074); the game's handler
(`seam::home::on_furniture_help`) calls `make::apply_help` with the help's own time (the apply
time when it is 0), and accelerates from the apply time, as official
`FurnitureMake::onOfflineOpExec`.

## Events and intents

- Published intents: `EnterHome` (033, which answers `TryEnterHomeReq` from then on),
  `SendFurnitureHelp` (game, as an offline op), `BlueprintCall` (game, 036's share-code index),
  `AwayOwnerCall` (game, the copy apply to an owner outside its home), `AddHomeExp` (052's home
  aggregate).
- Published events: `HomeCreated`, `FriendEnterHomeOptionChanged`, `HomeUnlocksChanged` (seam to
  052), `MakeSlotsChanged` (seam to the home root's `HomeMakeCopy`).
- Consumed: `PlayerEventKind::OpenStateChanged`, `ItemUsed` and `DailyRefresh` (`r.on_event::<PlayerEvent>`,
  emitted by 054 and 055); `HomeArrangementChanged`, `HomeComfortChanged`, `HomeLevelChanged`,
  `HomeShopRefreshed` (052, as calls from 032's routes).
- Watcher reports (`watchers.rs`, player-watcher leaves, the 3.4 `PlayerWatcherComp::trigger*`
  points): `UNLOCK_FURNITURE_COUNT`, `HOME_UNLOCK_BGM_COUNT`, `FURNITURE_MAKE`, `HOME_LEVEL`,
  `HOME_COIN`, `HOME_AVATAR_TALK_FINISH_COUNT` and `_ALL_COUNT`,
  `HOME_AVATAR_REWARD_EVENT_COUNT` and `_ALL_COUNT`, `HOME_AVATAR_FETTER_GET`.
  `HOME_LIMITED_SHOP_BUY` is reported by the shop crossing (032) for a buyer in another's home.
  The leaves move only on a report, so the refresh on add of the count and level watchers
  (official `refreshProgressImpl`) is not run (agent).
- Layout, entry and room reports (official `HomeArrangementFurnitureEvent`,
  `HomeAvatarShowInEvent`, `PlayerEnterHomeEvent`, `EnterHomeRoomEvent`):
  - `snapshot::on_layout(world, owner, LayoutChange)`, called by 032's seam once per successful
    `HomeUpdateArrangementInfoReq` (`LayoutChange::Arranged { suites }`, every suite id of the
    saved scene) or `HomeChangeModuleReq` (`LayoutChange::ModuleChanged`). The seam emits its own
    event after 052's apply, so it runs behind the `HomeArrangementChanged` and
    `HomeComfortChanged` facts in the signal queue and reads a current snapshot.
  - `Arranged` first adds the suites to `HomeSnapshot::arranged_suites` (official
    `updateArrangementFurnitureSuite`, saved as `HomeSnapshotBin` field 12), then reports
    `HOME_AVATAR_IN` and `HOME_AVATAR_IN_COUNT` for each distinct placed companion (official
    `homeAvatarShownIn`), then the arrangement watchers (official `triggerArrangementFurniture`).
    `ModuleChanged` reports only the companions, as official `onHomeChangeModuleReq`.
  - The arrangement watchers, each from 3.4 `watcher.cpp`: `HOME_COMFORT_LEVEL` adds 1 while the
    comfort level of the best realm (official `getComfortLevelByValue`) is at least param 0;
    `FURNITURE_SUITE_TYPE` raises to the arranged suite count; `ARRANGEMENT_FURNITURE_COUNT`
    raises to the placed pieces of the `;` or `,` separated types in param 0 (a piece's type is its
    first non-zero `furnType`; type 0 counts every piece, official `getFurnitureCountByType`);
    `HOME_MODULE_COMFORT_VALUE` is set to the realms whose comfort is at least param 0;
    `ARRANGEMENT_FURNITURE` raises to the placed pieces of the furniture ids in param 0.
    Counts come from the snapshot, which holds the current realm's live scenes only, so
    `ARRANGEMENT_FURNITURE_COUNT` takes the current realm rather than official's best realm;
    another realm counts once it is current and saved again (agent).
  - The five arrangement watchers also recount on add (official `refreshProgressImpl`):
    `watchers::install_refreshes` installs each one's step as its player-watcher leaf refresh at
    world init. `HOME_COMFORT_LEVEL`'s refresh adds 1 only while the progress is 0, since the add
    also runs on every login while the watcher is unfinished (agent).
  - `watchers::self_home_entered` (official `HomeEnterSelfHomeWatcher`): 032's
    `entered_home_scene`, the owner's first home scene of the home world (official
    `HomeWorld::playerEnter`). `watchers::home_room_entered` (official
    `HomeEnterHomeRoomWatcher`): every `EnteredScene` of kind `HomeRoom`, a friend's home
    included (official `triggerEnterSceneEvent` checks the room kind outside its own home check).
  - `watchers::plant_gathered` (official `HomeGatherCountWatcher` and
    `HomeFieldGatherCountWatcher`): 032 calls it on 052's `HomePlantGathered` for the harvester.
    Each adds 1 when param 0 lists the crop's `home_gather_id` or the field's furniture id.
    Official also reads an `is_check_all` flag whose parse is unrecovered; no 7.2 row leaves the
    list empty, so only listed ids count (agent).
  - `watchers::wood_obtained` (official `triggerObtainWood` from `PlayerSceneComp::hitTree`):
    032's `seam/tree.rs` calls it with the drop's `MATERIAL_WOOD` count after a hit drops wood;
    nothing at 0. `OBTAIN_WOOD_COUNT` adds the count (official `ObtainWoodWatcher`);
    `OBTAIN_WOOD_TYPE` takes the number of tree types that ever dropped wood (player-core's saved
    `ObtainedWoodTypes`, official `ObtainWoodTypeWatcher`), also as its refresh on add. The quick
    hit tree widget's call is not built (072).
  - Not built: `HOME_DO_PLANT` (no 7.2 row).

## Packets

`on_request` in this crate: `GetPlayerHomeCompInfoReq`, `HomeChooseModuleReq`,
`HomeModuleSeenReq`, `SetFriendEnterHomeOptionReq`, `GetHomeLevelUpRewardReq`,
`HomeResourceTakeHomeCoinReq`, `HomeResourceTakeFetterExpReq`, `FurnitureMakeReq`,
`FurnitureMakeStartReq`, `TakeFurnitureMakeReq`, `TakeFurnitureMakeAllReq`,
`FurnitureMakeCancelReq`, `FurnitureMakeSlotUnlockReq`, `HomeAvatarTalkReq`, `HomeAvatarRewardEventGetReq`,
`GetHomeExchangeWoodInfoReq`, `HomeExchangeWoodReq`, `HomeGetBlueprintSlotInfoReq`,
`HomeSetBlueprintFriendOptionReq`, `PlayerApplyCreateBlueprintResultReq`. `on_notify`: `TryEnterHomeReq` (`Outbox::respond` only for
a player-side refusal; 033 sends every other `TryEnterHomeRsp`) and
`GetFurnitureCurModuleArrangeCountReq` (no response type; official
`onGetFurnitureCurModuleArrangeCountReq` only sends `FurnitureCurModuleArrangeCountNotify`, here
from the snapshot; the 7.2 client sends it on realm entry). `on_notify` with
`Outbox::respond`: `HomeSetBlueprintSlotOptionReq`, `HomeCreateBlueprintReq`,
`HomeDeleteBlueprintReq`, `HomeSearchBlueprintReq`; `HomePreviewBlueprintReq` is the game seam's
(`seam/home_world.rs`), which calls `blueprint::preview` with 052's facts. The limited shop requests are 052's
home world crossings (above).

Login burst (031), in this order: `PlayerHomeCompInfoNotify` (rank 5300), outside a home 032's
`HomeBasicInfoNotify` and `HomeComfortInfoNotify` (also 5300, registered after), then from rank
5350 `FurnitureCurModuleArrangeCountNotify` (from the snapshot), `UnlockedFurnitureFormulaDataNotify`, `UnlockedFurnitureSuiteDataNotify`,
`HomeAllUnlockedBgmIdListNotify`, `HomeResourceNotify`, `FurnitureMakeRsp`-shaped slot state through
`FunitureMakeMakeInfoChangeNotify`, `HomeAvatarTalkFinishInfoNotify`, `HomeAvatarRewardEventNotify`
(pending ones). `HomeBlueprintInfoNotify` goes in 052's after-init order (blueprint info).
`HomeBasicInfoNotify` is 052's; the rest of `cmd_home.proto` is 052's too. Outside a home world
official `PlayerHomeComp::notifyAllData` sends `sendHomeBasicInfoNotify` and
`sendHomeComfortInfoNotify` (`player_home_comp.cpp`) right after the comp info, built from
`HomeSnapshotBin` (current module, room scene, level and exp, the current module's block and room
comfort) and `LimitedShop::fillShopInfo` (the owner copy's merchant times and pose); the seam
builds them from `snapshot::basic_info`, `snapshot::comfort_info` and 052's `owner_shop_info`.
In a home world (a relogin inside a realm) the same slot sends that home's own pair, 052's
`notify_basic_info` and `comfort::info_notify`, as official `notifyAllData` ends with
`Home::notifyAllDataToPlayer` whenever the player's current world is a home (L18-4). Agent
pick: official sends it after the companion notifies; ours keeps the outside pair's slot.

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
  `choosing_the_first_module_creates_the_home_once`,
  `a_second_free_module_needs_a_trust_rank_with_room_for_it`,
  `choosing_before_the_entry_open_state_is_refused`, `a_module_unlock_item_adds_the_module`,
  `formula_suite_and_bgm_items_unlock_by_their_param`,
  `the_all_unlocked_bgm_list_adds_every_default_row_and_drops_unknown_ids`,
  `a_module_is_seen_once_and_only_when_unlocked`,
  `the_friend_option_needs_the_home_and_announces_a_change`.
- `trust.rs`: `a_level_reward_is_taken_once`, `an_unreached_level_reward_is_refused`.
- `resource.rs`: `accrual_counts_only_whole_intervals`, `accrual_stops_at_the_store_cap`,
  `time_spent_full_is_not_banked`, `an_unstarted_store_never_accrues`,
  `a_rate_change_applies_the_old_rate_up_to_now`,
  `opening_the_pot_seeds_the_jar_with_the_base_value`,
  `taking_coin_grants_the_whole_store_and_empties_it`,
  `obtained_realm_currency_moves_the_home_coin_watcher`,
  `taking_coin_before_the_pot_opens_is_refused`,
  `taking_fetter_exp_gives_each_deployed_companion_the_whole_store`,
  `taking_fetter_exp_with_nobody_deployed_loses_the_store`,
  `a_pot_opened_without_its_jar_starts_it_on_spawn`, `a_refresh_already_due_arms_no_timer`.
- `make.rs`: `a_slot_finishes_at_begin_plus_duration_minus_acceleration`,
  `max_slots_reads_the_level_rows_slot_count`, `max_slots_falls_back_to_config_without_the_name`,
  `starting_pays_the_materials_and_fills_a_slot`, `starting_outside_the_own_home_is_refused`,
  `starting_needs_the_formula_and_a_free_slot`,
  `taking_an_unfinished_slot_without_fast_finish_is_refused`,
  `a_finished_slot_grants_the_furniture_and_frees_the_slot`,
  `fast_finish_pays_the_accelerate_item`, `fast_finishing_a_finished_slot_is_refused`,
  `a_wrong_make_id_for_the_index_is_refused`, `only_the_first_make_of_an_item_grants_trust_exp`,
  `a_returner_gets_half_the_materials_back_on_matching_furniture`,
  `cancelling_refunds_every_material`,
  `cancelling_into_a_full_stack_is_refused_and_keeps_the_slot`,
  `a_new_day_keeps_the_friends_who_helped`, `help_acceleration_is_capped_per_slot`,
  `taking_all_runs_each_take_from_the_highest_index_down`,
  `get_now_through_take_all_pays_the_accelerate_item`,
  `a_refused_take_stops_the_batch_and_keeps_the_takes_before_it`,
  `the_unlocked_slot_count_is_kept_and_sent_with_the_slots`,
  `accelerating_needs_a_slot_then_a_running_one_then_one_below_its_cap`,
  `a_speed_up_adds_the_help_to_each_running_slot_up_to_its_cap`,
  `help_checks_run_in_the_official_order`,
  `a_help_asks_the_owner_and_waits_for_multi_before_counting`,
  `a_queued_help_is_counted_speeds_the_copy_and_is_answered`,
  `a_help_multi_did_not_queue_is_answered_but_neither_counted_nor_applied`,
  `a_lost_help_leaves_the_copy_alone`, `a_help_asked_again_before_multi_answers_is_refused`,
  `a_help_past_the_daily_count_is_refused_until_a_new_day`,
  `a_day_start_with_no_helps_given_marks_nothing`, `an_unchanged_copy_is_not_stored_again`,
  `a_first_copy_is_stored_on_a_bare_root`,
  `the_craft_page_lists_the_helps_given_today`,
  `a_craft_change_in_the_own_home_is_announced_for_the_copy`,
  `a_help_applied_outside_the_own_home_announces_nothing`; `persist.rs`'s round trip carries
  `unlocked_slots` and `helps_given`, and `the_home_craft_copy_round_trips` the
  `feature-home/make-copy` part; the game's `a_sent_help_applies_as_the_owner_s_offline_op`. In-game: claim-all, Get Now and the slot unlock effect (`docs/CATALOGUE.md`).
- `return_share.rs`: `the_talent_reads_probability_categories_and_ratio`,
  `a_share_below_one_unit_still_returns_one`.
- `shop.rs`: `a_refresh_stores_the_merchant_spots_for_the_owner`,
  `a_spot_rolled_in_a_newer_week_replaces_every_realms_spot`,
  `a_spot_rolled_in_the_same_week_replaces_only_its_realms_spot`.
- `companion.rs`: `a_talk_of_an_undeployed_avatar_is_refused`,
  `a_reward_event_appears_when_its_suite_holds_the_avatar`, `a_reward_event_pays_once`,
  `only_the_head_event_pays`, `a_pending_event_follows_its_suite_to_a_new_guid`,
  `removing_the_suite_drops_its_pending_events`.
- `wood.rs`: `an_exchange_pays_cost_per_lot_and_grants_gain_per_lot`,
  `exchange_refusals_follow_the_official_order`.
- `enter.rs`: `entering_needs_the_entry_open_state_and_a_chosen_realm`,
  `a_friends_home_needs_the_pot_open_state_too`, `entering_the_home_already_stood_in_is_refused`.
- `snapshot.rs`: `arrangement_facts_replace_the_deployed_avatars`,
  `arrangement_facts_send_the_realms_furniture_counts`,
  `another_realm_drops_the_old_realms_suites`, `a_comfort_change_accrues_at_the_old_rate_first`,
  `the_rates_follow_the_most_comfortable_realm`, `a_level_change_accrues_at_the_old_cap_first`.
- `watchers.rs`: `counts_follow_the_unlocked_total`,
  `a_level_counts_once_it_reaches_the_watchers_level`,
  `coin_adds_its_count_and_crafts_add_one_each`,
  `a_talk_moves_the_all_watcher_and_only_its_own_avatars_watcher`,
  `a_type_counts_by_its_first_type_and_type_zero_counts_every_piece`,
  `listed_furniture_only_raises_the_progress`,
  `the_comfort_level_watcher_adds_one_per_save_at_its_level`,
  `module_comfort_sets_the_count_of_realms_at_the_value`,
  `arranged_suites_count_every_suite_ever_saved`,
  `each_placed_companion_counts_once_per_save`,
  `a_realm_change_reports_the_companions_only`,
  `a_comfort_level_reached_before_the_add_counts_once`, `suites_saved_before_the_add_count`,
  `pieces_placed_before_the_add_count_by_type`, `realm_comfort_reached_before_the_add_counts`,
  `listed_furniture_placed_before_the_add_counts`,
  `wood_adds_its_count_and_sets_the_types_obtained`, `wood_types_obtained_before_the_add_count`.
- `blueprint.rs` (stage 2): `the_slot_list_names_every_table_slot_and_fills_the_saved_ones`,
  `blueprint_requests_outside_a_home_are_refused`,
  `creating_in_a_friends_home_is_refused_while_friends_may_not_copy`,
  `a_layout_the_current_realm_cannot_hold_is_refused`,
  `a_slot_id_outside_the_slot_table_is_refused`, `creating_into_a_filled_slot_is_refused`,
  `an_exterior_layout_publishes_its_one_block_and_a_room_block_zero`,
  `a_publish_reply_fills_the_slot_with_its_share_code`,
  `a_publish_reply_for_a_slot_filled_meanwhile_is_refused`,
  `a_failed_publish_answers_its_retcode_and_leaves_the_slot_empty`,
  `an_empty_slot_has_no_option_and_nothing_to_delete`,
  `an_option_reply_sets_the_slot_option`, `a_delete_reply_clears_the_slot`,
  `searching_needs_the_own_home_and_a_well_formed_code`,
  `searching_an_own_code_answers_search_self`,
  `a_lookup_of_an_unknown_or_uncopyable_code_answers_share_code_invalid`,
  `a_found_code_answers_its_search_info`, `previewing_needs_edit_mode_and_a_known_code`,
  `previewing_needs_the_layouts_scene_realm_and_block`, `a_preview_reply_answers_the_layout`,
  `a_preview_of_a_deleted_code_answers_not_exist`,
  `the_friend_option_is_kept_and_told_to_the_whole_home`,
  `the_friend_option_outside_the_own_home_is_refused_and_still_echoed`,
  `the_info_notify_carries_the_home_owners_friend_option`,
  `a_visitor_with_the_owner_away_hears_the_option_off`,
  `an_apply_answer_with_no_apply_waiting_fails_and_echoes_it`,
  `a_friends_create_fits_the_owners_realm_not_the_requesters`,
  `a_friends_create_reply_is_followed_by_the_agreed_result`,
  `an_own_realm_create_is_answered_by_its_reply_alone`,
  `with_owner_confirmation_a_friends_create_asks_the_owner_and_waits`,
  `a_create_refused_in_another_realm_is_followed_by_the_agreed_result`,
  `the_owners_agreement_publishes_the_held_create`,
  `an_agreement_after_copies_were_turned_off_refuses_the_apply`,
  `the_owners_refusal_frees_the_slot_and_answers_the_create_rejected`,
  `an_unanswered_apply_runs_out_after_ten_seconds`,
  `the_owner_leaving_the_home_keeps_the_apply_for_its_answer_from_elsewhere`,
  `the_requester_leaving_drops_its_apply_without_a_word`,
  `an_apply_answer_outside_the_own_home_is_refused`,
  `a_friend_copies_by_the_homes_option_with_the_owner_elsewhere`,
  `with_the_owner_elsewhere_the_apply_is_asked_through_the_game`,
  `an_unreachable_owner_ends_the_apply_as_owner_offline`,
  `the_owners_answer_from_elsewhere_reaches_its_apply`,
  `a_run_out_with_the_owner_elsewhere_answers_the_create_here`; the game's
  `the_requested_spot_and_the_owners_facts_survive_home_enter` carries the option between games.
  In-game only (HOM-77, two clients): the owner's prompt for 9827 in the home and elsewhere, the
  seam's relay of the owner's answer, and the 9817 and 9819 toasts the refused and run out
  applies show.
- multi's `blueprint/service.rs`: `a_publish_keeps_the_layouts_block`,
  `an_update_by_its_owner_sets_the_copy_flag`,
  `an_update_of_an_unknown_or_unowned_code_is_refused`.
- `persist.rs`: `home_state_round_trips`, `an_empty_save_loads_as_no_home`; `proto.rs`:
  `schema_matches_the_lock_file`; `lib.rs`: `the_burst_rank_matches_the_game_table`;
  `tests/pack.rs` (real pack): `the_home_open_states_exist_in_7_2`,
  `every_trust_rank_names_its_craft_slot_count`,
  `the_currency_and_craft_constants_have_their_slots`.
- The game's `seam/home.rs`: `a_fact_sent_while_the_home_is_unloaded_reaches_the_restored_home`,
  `a_fact_changed_twice_while_the_home_is_unloaded_is_kept_once`,
  `add_home_exp_without_a_loaded_home_is_dropped`,
  `home_level_changed_reaches_the_owner_in_another_world`, `the_furniture_help_kind_is_three`,
  `the_help_offline_op_applies_once`. `seam/home_world.rs`:
  `a_move_between_home_scenes_resends_only_the_basic_info`,
  `the_owner_entering_a_home_without_a_realm_gets_the_first_one` (real pack),
  `a_limited_shop_buy_past_the_buy_limit_is_refused_and_charges_nothing`,
  `a_limited_shop_buy_reports_the_watcher_for_the_buyer`,
  `an_arrangement_update_needs_the_owners_furniture_then_applies` (real pack).

In-game checks live in `docs/CATALOGUE.md` (11, Serenitea Pot) under the feature each proves:

- `unlock.rs`, `enter.rs`: HOM-4.
- `resource.rs`: HOM-37, HOM-38.
- `make.rs`: HOM-40, HOM-41.
- `trust.rs`: HOM-36.
- `shop.rs`: HOM-60, HOM-99.
- `companion.rs`: HOM-45.
- Visitors staying past the owner's logout: HOM-68.
- The layout, entry and room watcher reports: HOM-82, HOM-83, HOM-84, HOM-18.
- `blueprint.rs`: HOM-71, HOM-72, HOM-73, HOM-74, HOM-75.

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
- [x] `HomeAllUnlockedBgmIdListNotify` with the default-unlocked rows, as official; tests first.
- [x] `make.rs`: tests, then start, take, cancel, fast finish, finish timer.
- [x] `shop.rs`: the owner's copy and `on_refreshed`; hand the shop rules above (window, open,
  buy) to 052's owner, who builds the goods, the roll and the crossing.
- [x] `companion.rs`, `wood.rs`, `snapshot.rs`: tests, then handlers.
- [x] `enter.rs`: `TryEnterHomeReq` and `EnterHome`; report the executor and the event routes
  to the lead for 032 and 033.
- [x] The `FurnitureMakeHelp` offline op as 015's oneof field 3, applied by the game's handler,
  with its tests (no `offline.rs`: the handler is game glue in `seam/home.rs`).
- [x] `blueprint.rs` (stage 2): tests, then handlers; report the share-code index service and
  its subjects to the lead for 036. Built with 036's `blueprint.update` and the game's executor;
  save to slot is open question 1.
  The 7.2 ids are recovered (009, 11-24-2026): `HomeSearchBlueprintReq` 1311,
  `HomePreviewBlueprintReq` 21622, `HomeSaveBlueprintToSlotReq` 2900 and its reply 22291 (base
  commands 1793 and 1794) and `HomeGetBlueprintSlotInfoReq` 1177 (009, R2).
- [x] `blueprint.rs`: `HomeSaveBlueprintToSlotReq` as open question 1's answer, tests first; the
  slot's `saved_from_other` saved as `BlueprintSlotBin` field 8.
- [x] The blueprint create, slot option, search and preview cooldowns, tests first, on the
  smallest slot of `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` until 079 "Home blueprint cooldown
  slots" names each request's slot.
- [x] Report to the lead for 032: the routes of 052's `HomeArrangementChanged`,
  `HomeComfortChanged`, `HomeLevelChanged`, `HomeShopRefreshed` and `HomeSummonFinished` into
  this crate's calls.
- [x] `persist.rs`; login burst; in-game items; full gate.
- [x] The layout, entry and room watcher reports (Events and intents above): tests, then
  `snapshot::on_layout`, the arrangement and companion watchers, the 061 leaves and 032's
  routes; in-game items; full gate.
- [x] `shop::on_spot_rolled` for 052's roll outside the home, tests first, and the seam storing
  it after `owner_shop_info` (human decision to roll the merchant spot as official).
- [x] `FurnitureMakeHelpReq` (7.2 2237) as official `onHelpHomeOwner`, tests first: the checks and
  the speed-up as pure functions, the help count, the home root's `HomeMakeCopy` and its
  `feature-home/make-copy` part, the seam's request and copy, the help offline op to the owner.

## Client recovery

The maintainer-supplied 7.2 version dump has no command id for these requests, so the 7.2 client
cannot reach their handlers until the ids are recovered from the client and verified in-game
(human ruling, 11-21-2026: an id is mapped only after client verification, never from the
single-file export):

- `GetPlayerHomeCompInfoReq` (`unlock.rs`), `FurnitureMakeReq`, `FurnitureMakeStartReq`,
  `TakeFurnitureMakeReq` (`make.rs`), `HomeExchangeWoodReq` (`wood.rs`),
  `GetHomeLevelUpRewardReq` (`trust.rs`, unregistered: the base has no id either).
- The game seam's `HomeSceneInitFinishReq`, `HomePlantSeedReq`, `HomeLimitedShopGoodsListReq`
  and `HomeLimitedShopInfoReq` (the last has no base id either, so it is not registered).

The slot order of `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` (7.2: 5, 10, 1, 3) between the blueprint
create, option, search and preview cooldowns is server data, not a client value: 3.4 reads it
through getters whose bodies are not in the sources, and the 7.2 client never reads the constant
for these requests (its search sender 0x14CB63A40 and save sender 0x14F093BC0 send without a time
check). [079 "Home blueprint cooldown slots"](079_SERVER_DATA.md#home-blueprint-cooldown-slots)
says how server-only data settles it; until then the cooldowns read the smallest slot (Handlers).
`PlayerApplyCreateBlueprintNotify` is
7.2 9827 (009 11-28), sent to the owner by the owner-confirm apply (Handlers).

Saving a searched blueprint (`HomeSaveBlueprintToSlotReq` 2900, reply 22291), read from the 7.2
client:

- The slot set is whatever `HomeGetBlueprintSlotInfoRsp` lists: its handler (0x14EBE37B0) keys
  each entry by `slot_id`, takes the list's length as the capacity and counts the entries with a
  share code as filled.
- The save button (0x14F093BC0) shows the slot full dialog when filled reaches the capacity and
  sends nothing; otherwise it sends the searched code (0x151B8C730).
- The reply handler (0x151B84DE0) shows the same dialog for `HOME_BLUEPRINT_SLOT_FULL` (9816),
  a toast for any other nonzero retcode, and on success hands `slot_info` to the slot store
  (0x14C240F50, 0x14EBE33D0), which fills the entry of that `slot_id` only while it is empty, then
  raises client event 1492 with the slot id.
- So the server names the slot: any listed slot still empty is accepted, and a full set answers
  9816. Which empty slot official picks is not shown.
- The slot info's 7.2 field 4 (offset 0x34) turns a slot's shown state to 2 ahead of
  `is_allow_copy` (15); the slot row (0x1511220D0) then hides the copy button and shows a fixed
  text in place of the share code. It was mapped (11-28) as base's `is_save_from_other` (7) and
  is corrected (11-28, review) to `is_copy_need_approval`: the 7.0 tree of Starlight-Protocol
  names field 4 so in its schema and in its name translation, a review found the 3.8 message
  with the same eight fields and that bool beside `is_allow_copy`, and a 6.7 name translation
  with `_is_copy_need_approval`; the 6.5 and 6.6 messages hold the same eight fields, that bool
  at 13 and 9 under Starlight-Protocol's old base name `is_save_from_other`. Nothing here sets
  it: official 3.4 has no per-slot approval, and 7.2's `HomeSetBlueprintSlotOptionReq` sends only
  `slot_id` and `is_allow_copy`. Base, v65, v66 and the generated v72 field now carry
  `is_copy_need_approval` (protocol `0420f7b`), and the save to slot keeps its mark server-side
  only (`BlueprintSlotBin.saved_from_other`).

Live trace wanted, the save to slot (HOM-76, open question 1's note): on account B, search a
code account A published, press save on the search result, then open the slot list. Trace the
save reply handler (0x151B84DE0) and the slot store (0x14C240F50) for the `slot_info` the server
answered, and the slot row (0x1511220D0) for the shown state; note what B's slot row shows for
the saved slot, whose field 4 is unset. The trace checks only how the 7.2 client
takes our answer: which empty slot official fills and whether official kept the searched code
are not on the client, and [079 "Home blueprint save to slot"](079_SERVER_DATA.md#home-blueprint-save-to-slot)
says how server-only data settles them. The same trace shows whether the slot row offers a copy
toggle on a saved slot: the slot answers `is_allow_copy` true whatever the author sets later,
and a toggle sent for it is refused by multi's owner check (`FAIL`). The copy option stays as
built until the trace shows that toggle.

A friend's copy with owner confirmation, read from the 7.2 client (HOM-77):

- The create sender (0x151B72100, `HomeCreateBlueprintReq` 21734, slot at 0x2C and layout at
  0x20) raises client event 1493 with true only when the blueprint manager's state (+54064,
  +176, +36) is 2, probably the "owner confirms" state (not proven; corrected 11-29, L28-2, from
  "in another player's realm"), then sends the request as always: the page waits.
- The wait lives on the create page (event handler 0x14CB32DB0): 1493 with true (0x14CB330F0)
  locks the create button and counts down from 10 s, which the page's update (0x14CB329B0) ends
  on its own; 1493 with false ends it at once (0x14CB32CA0).
- `PlayerApplyCreateBlueprintResultNotify` is 1537, and the stock 7.2 client drops it (corrected
  11-29, L28-2; the earlier reading had the home module route it). The packet registry
  (`NBOJKDMGIEF`, 0x1532FB630) keeps one listener per command; the home module's registration
  (0x151B93500) leaves 1537 out, and `GEJJFABBMBL` (0x148DD1BC0) registers it next to 9827 and
  26914, but its dispatcher (0x148DD4A90) has no case for it and returns. The home handler
  0x151B74D90, which would raise 1493 with false and toast the refusal by reason (0, 9, 11 and
  12 their own text, any other a generic one), has no caller but the home dispatcher, so it never
  runs. 7.2's `Reason` enum is base's with 10 to 12 added; the v72 schema's enum stops at 9, as
  the generator keeps base's values.
- The create reply's handler (0x151B6DEB0) has no waiting path: a nonzero retcode toasts through
  the generic retcode toast (0x14CD33EA0: the retcode's text, none when the text is empty),
  success fills the slot and raises 1490, which the create page answers (0x14CB33030) without
  touching the wait. Nothing the server sends ends the wait early: the button comes back at the
  page's own 10 s. So a refused or run out apply answers its create with a retcode, which toasts
  at once; whether 9817 and 9819 have text in the 7.2 TextMap is an in-game check (HOM-77).
- The 1537 toast's four texts (0, 9, 11, 12) are four adjacent string literal slots
  (0x145B4ECD8 to 0x145B4ECF0); the 6.7 client holds four adjacent literals in the same place of
  its table, `UI_HOMEWORLD_BLUEPRINT_CREATE_APPLY_REFUSE_REMIND`, `..._OFFLINE_REMIND`,
  `..._OTHER_BAN_CROSS_PLATFORM` and `..._SELF_BAN_CROSS_PLATFORM` (inferred to be the same keys,
  not read from 7.2). So 11 and 12 are cross-platform bans, which nothing here sends, and the v72
  enum needs no 10 to 12 yet.

`FurnitureMakeHelpReq` (HOM-42, PRO-158) is 7.2 2237, empty (live trace 11-28 20:02): the
visitor's Tubby speed up option (talk 6890112, action `open_homeworld_build_page_visitor`, sender
0x151B6E1A0) sends it about 0.1 s after the `NpcTalkReq` reply whenever the realm is another
player's, and opens no page; the class's cmd id getter (0x1490510B0) returns 2237. Neither 5161
nor 7994 is involved. Its reply is 2044, whose handler toasts 9756 to 9760 or the success.

`TakeFurnitureMakeRsp`'s output and return item lists are in 7.2 at 1 and 7, under the
obfuscated names `TakeAllForgeOutputRsp`'s lists carry, and are mapped now. `HomeExchangeWoodInfo`'s `wood_id`, `exchange_limit` and `exchanged_count` are
in 7.2 under obfuscated names (13, 14 and 2) and are mapped now. `PlayerHomeCompInfo` does carry
`friend_enter_home_option` in 7.2 (field 14). The in-game checks that need these requests are
marked blocked in the crate's `INDEX.md`.

## Open questions

1. `HomeSaveBlueprintToSlotReq` (7.2 2900, base 1793) carries only a share code and has no 3.4
   counterpart: which slot the saved layout fills (the first free slot id of
   `HomeWorldBlueprintSlotExcelConfigData`, or another rule), and what a full set of slots
   answers, are not decided. The client checks the capacity before sending (009). The 3.4 game and multi servers
   neither handle the request nor answer 9816 (`HOME_BLUEPRINT_SLOT_FULL`, base enum) anywhere,
   so stage 2 does not build it. Answered (human, 11-24-2026): reverse engineer the 7.2 client
   and build only what it shows. Read (11-27-2026, Client recovery above): the reply names the
   slot, any empty listed slot is taken, a full set answers 9816. Not shown: which empty slot,
   and what a saved slot holds (the searched code itself, or the layout published again under a
   new code), which decides how delete (multi deletes only an owner's code) and the copy option
   treat it.
   Answered (human, 11-28-2026): "First empty slot, keep the searched code (recommended)", with
   the note "Note to verify with a client trace (and potentially capture)". Built as Handlers
   describes; the trace is under Client recovery ("Live trace wanted, the save to slot") and the
   server-only data is
   [079 "Home blueprint save to slot"](079_SERVER_DATA.md#home-blueprint-save-to-slot).
   Both still to run.
2. Official caps the `FurnitureMakeHelp` ops queued for one owner at 10 (`onHelpPlayer` sets
   `OfflineOpData.max_length`), so a crowd of visitors cannot fill the owner's queue. Ours queues
   through dbgate's whole-queue cap only: neither multi nor dbgate counts one kind of queued op,
   and adding it means a per-kind count in both stores. Not built; the visitor's reply would not
   change either way (official only logs the refused send).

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
- [11-21-2026] (13:48:33) First review fixes on `feat/feature-home`: realm currency and
  companionship exp read the most comfortable realm (every module's comfort kept); reward events
  carry the placed suite's guid; the day start keeps who helped; a cancel checks its refund fits
  first; an already open pot starts its jar on spawn and no timer is armed for a refresh already
  due; companionship exp with nobody deployed is taken and lost, as official; the home watcher
  leaves and reports (`watchers.rs`); the `FurnitureMakeHelp` offline op (field 3) and its game
  handler; the seam's home requests (`seam/home_world.rs`: arrangement transaction, module
  change, sowing, scene init, the merchant's goods and buy, `HomeBasicInfoNotify` and the
  comfort notify on entry); 075's facts queued for an unloaded home; the stand-in `EnterHome`
  executor dropped (033 owns it). Docs: the Unlock, Furniture making, Companions, Snapshot and
  Persistence sections follow the code; the client recovery list above; server-side entries
  `079#home-reward-event-conditions` and `079#home-wood-exchange-limit`. Agent picks dropped:
  the refused companionship exp take, the reward guid 0, the `HOME_NOT_SUPPORT` executor and
  "the wood exchange has no limit" (official has one, its data is server-side; none is enforced
  until recovered). New agent picks: a help's record time is its apply time; the merchant info in
  `HomeBasicInfoNotify` comes from 052's own shop (`shop::shop_info`), not the owner's copy.
- [11-21-2026] (14:21:29) Second review fixes on `feat/feature-home`: a kept reward event takes
  its suite's current guid; the snapshot keeps `furniture_counts` (`HomeSnapshotBin` field 7) and
  sends `FurnitureCurModuleArrangeCountNotify` on each arrangement and in the login burst after
  the comp info; the help offline op carries its time (`time_secs`, field 4), recorded as
  official `onOfflineOpExec` does, so the agent pick "a help's record time is its apply time" is
  dropped; the seam's pending facts keep the latest per owner and fact, and the owner's first
  home scene chooses `first_module` when the home has none; 052 sends `HomeBasicInfoNotify`.
  Realm currency's cap is official `checkAddHomeCoin` (human ruling), already in player-core, so
  the excel-cap pick and its follow-up are dropped. Not built: the basic and comfort notifies at
  login outside the home (Packets above). The Tests list names the current tests.
- [11-21-2026] (21:17:39) On `fix/game-home-follow-ups`, the login burst outside the home
  (Packets above) is built. Design: `HomeSnapshot` keeps the trust exp (from `HomeLevelChanged`)
  and the current realm's room scene, exterior block comfort and room comfort (from 052's
  `HomeArrangementChanged`), saved as `HomeSnapshotBin` fields 8 to 11; `snapshot::basic_info`
  and `snapshot::comfort_info` build official `sendHomeBasicInfoNotify` (less the shop part) and
  `sendHomeComfortInfoNotify` (the current realm only, none without one); 032's seam adds 052's
  `owner_shop_info` and sends both outside a home world. Agent picks: they go after this crate's
  own burst, not between the comp info and the arrange counts, since the shop times are 052's;
  a home never levelled shows trust rank 1, not the raw 0; `HomeMarkPointNotify` outside the
  home is still not sent. Tests `arrangement_facts_keep_the_realms_room_and_comfort_parts`,
  `the_basic_info_outside_the_home_comes_from_the_snapshot`,
  `a_home_never_levelled_shows_trust_rank_one`,
  `the_comfort_info_outside_the_home_names_only_the_current_realm` and the extended
  `home_state_round_trips`, seen failing first. Not run in-game.
- [11-21-2026] (22:59:02) Review fixes on `fix/game-home-follow-ups`: `snapshot::on_level` drops a
  `HomeLevelChanged` whose `(level, exp)` is below the snapshot's, since the seam's deferred runs
  to an owner in another world have no order. The burst is split: the comp info stays at
  `RANK_HOME` and the rest moves to `RANK_HOME_DATA` (5350), so the seam's basic and comfort info
  land between them as official `notifyAllData` sends them; the order pick above is withdrawn.
  Tests `a_level_change_older_than_the_snapshot_is_ignored` and the extended
  `the_login_burst_outside_the_home_sends_the_basic_and_comfort_info`, seen failing first. Not
  run in-game.
- [11-22-2026] (00:05:12) `TryEnterHomeReq` is mapped in 7.2 (1084, `target_uid` 10, `target_point`
  8, from the client; its two flags at 2 and 14 stay unmapped, so `EnterTarget` is `Default` or
  `Point` from a 7.2 client), and 033's `EnterHome` executor answers every `TryEnterHomeRsp` past
  the player-side checks on `feat/game-home-entry`. Not run in-game.
- [11-22-2026] (01:18:14) Steps 2 and 3 and the 033 dependency now describe the built executor:
  no `EnterHomeFailed` event (a failed transfer's own-world login sends `JoinHomeWorldFailNotify`),
  and 033 checks combat, match, dungeon, gallery and mp-blocking quests before the verdict and
  again before the move.
- [11-22-2026] (04:35:02) Design on `feat/game-quest-npc-spawn`: `unlock_module` takes the first
  realm role as official `unlockModule` does (`init_home_module_id_` set when 0, logged "choose
  init_home_module_id_"), so the unlock item and 034's `home unlock_module` create the home like
  `choose_module`, which keeps only its checks. Test
  `unlocking_a_module_without_a_realm_makes_it_the_first_and_creates_the_home`.
- [11-22-2026] (04:43:07) `unlock_module` sets the first realm and emits `HomeCreated` after its
  notifies; `choose_module` calls it after its checks. The new test failed on the old code first.
  Not run in-game.
- [11-22-2026] (11:10:40) Design on `fix/feature-home-realm-choice`: with no realm chosen the pot
  sent `TryEnterHomeReq` and got `HOME_MODULE_NOT_UNLOCKED` instead of opening the realm choice.
  What the crate sends matches official 3.4 (`PlayerHomeComp::notifyAllData`: an empty comp info
  and a `HomeBasicInfo` with `cur_module_id` 0 and the owner's uid); the 7.2 numbering is wrong.
  The 7.2 client's home module keeps the last `HomeBasicInfo` and answers "has a home" with
  `cur_module_id != 0`, read at field 3, and compares field 13 with the local uid; v72 had the two
  swapped, so the owner's uid arrived as the realm and the pot skipped the choice.
  `PlayerHomeCompInfo` is swapped the same way: the client filters field 2 by the module row's
  `isFree` (the unlocked realms) and checks level rewards against field 15 (the taken levels).
  Fix in 009's v72 numbering only (`HomeBasicInfo` `cur_module_id` 3, `home_owner_uid` 13;
  `PlayerHomeCompInfo` `unlocked_module_id_list` 2, `levelup_reward_got_level_list` 15), with
  golden tests; no crate code changes. `HomeChooseModuleReq` (8792, `module_id` 3),
  `HomeChooseModuleRsp` (3766, `module_id` 1, `retcode` 3) and `TryEnterHomeRsp` (`param_list`
  4, `retcode` 7, `target_uid` 11) were checked in the client and are right. The realm choice
  page itself is opened by client script, not read; the "has a home" check is the only gate seen.
- [11-22-2026] (19:38:22) On `docs/m8-plan-tidy`, docs only: `TryEnterHomeReq` leaves the client
  recovery list, since it is mapped in 7.2 on 1084 (entry above, 00:05:12). Every other request
  on the list still has no 7.2 command id.
- [11-22-2026] (20:18:41) On `feat/feature-home-watcher-reports`, the layout, entry and room
  watcher reports (Events and intents above). From 3.4 `watcher.cpp`,
  `player_watcher_comp.cpp`, `player_home_handler.cpp` (`onHomeUpdateArrangementInfoReq`,
  `onHomeChangeModuleReq`), `home_avatar.cpp` (`homeAvatarShownIn`), `home_world.cpp`
  (`playerEnter`) and `player.cpp` (`triggerEnterSceneEvent`): `snapshot::on_layout` with
  `LayoutChange`, `HomeSnapshot::arranged_suites` (`HomeSnapshotBin` field 12), the five
  arrangement watchers and the two companion shown watchers, `watchers::self_home_entered` and
  `own_room_entered`, nine new 061 leaves, and 032's `LayoutSaved` event and room route. Agent
  pick: `ARRANGEMENT_FURNITURE_COUNT` counts the current realm, not the best realm. Not built
  (no driver on main): the home and field gather counts (052 harvest) and the wood counts (tree
  hitting). The seven new tests were seen failing on a `todo!()` `on_layout` first.
- [11-22-2026] (21:00:38) Review fixes on `feat/feature-home-watcher-reports`:
  `HOME_ENTER_ROOM` counts any home's room, a friend's included, as 3.4 `triggerEnterSceneEvent`
  (`own_room_entered` renamed `home_room_entered`); the five arrangement watchers recount on add
  through `install_refreshes`; their param ids come from player-watcher's `table::id_set` (`;` or
  `,`, a repeated id counted once). The five new tests were seen failing on an empty
  `install_refreshes` first. The watcher items joined the in-game list above. Not run in-game.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009):
  `FurnitureMakeStartReq` is 7.2 23474 (`make_id` 5, `avatar_id` 3) and `TakeFurnitureMakeReq` 22440
  (`make_id` 10, `index` 4, `is_fast_finish` 15). `FurnitureMakeReq`, `GetPlayerHomeCompInfoReq` and
  `GetFurnitureCurModuleArrangeCountReq` stay unmapped: the home module sends three empty requests
  together on init and the client does not tell them apart. `HomeResourceTakeHomeCoinReq` and
  `HomeResourceTakeFetterExpReq` were not looked at. The in-game check is recorded in the v72
  `INDEX.md`, not run.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009): the 7.2 `TryEnterHomeReq` carries
  `is_transfer_to_main_house` at 14 and `is_transfer_to_safe_point` at 2 (the obfuscated names of
  `HomeTransferReq`'s pair), so `check_enter` now sees a 7.2 main house or safe point entry. In-game
  check recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (19:20:37) `shop::on_spot_rolled` stores 052's roll outside the home (a newer week replaces every
  realm's spot, else only that realm's), called by the seam's login burst after `owner_shop_info`.
  Tests `a_spot_rolled_in_a_newer_week_replaces_every_realms_spot` and
  `a_spot_rolled_in_the_same_week_replaces_only_its_realms_spot`, seen failing on a `todo!()`
  first. In-game check on 052's `shop.rs` entry, not run.
- [11-23-2026] (21:11:08) On `feat/world-home-garden-and-ponds`: `watchers::plant_gathered`
  reports `HOME_GATHER_COUNT` and `HOME_FIELD_GATHER_COUNT` on 052's harvest; test
  `a_harvest_counts_for_the_watchers_listing_its_gather_or_field`, seen failing first.
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: `watchers::wood_obtained` reports
  `OBTAIN_WOOD_COUNT` and `OBTAIN_WOOD_TYPE` (with the type refresh on add) for 032's open-world
  tree drops; tests `wood_adds_its_count_and_sets_the_types_obtained` and
  `wood_types_obtained_before_the_add_count`, seen failing on a `todo!()` first. In-game check on
  032's `tree.rs` entry, not run.
- [11-24-2026] (02:53:13) Client recovery batch R2 on `feat/proto-v72-m8-recovery-r2` (009): the
  home module's realm entry routine sends `GetPlayerHomeCompInfoReq` 9546,
  `GetFurnitureCurModuleArrangeCountReq` 498 and `FurnitureMakeReq` 28799, in that order (likely:
  their replies share the module and AstaPS agrees), and `HomeGetBlueprintSlotInfoReq` 1177, whose
  sender sets the flag the 9551 reply clears. `unlock.rs` and `make.rs` already answer the first
  and third; `GetFurnitureCurModuleArrangeCountReq` and `HomeGetBlueprintSlotInfoReq` have no
  handler yet (the latter is `blueprint.rs` stage 2). In-game check in the v72 `INDEX.md`, not run.
- [11-24-2026] (03:26:00) On `fix/game-ingame-lead3-fails-2`: `snapshot::on_get_arrange_count`
  answers `GetFurnitureCurModuleArrangeCountReq` (7.2 498, mapped by the protocol repository's
  realm entry recovery; the submodule is bumped to it) with the snapshot's
  `FurnitureCurModuleArrangeCountNotify`, as official 3.4. A one-line handler, so no unit test;
  in-game check on the crate's `snapshot.rs` entry, not run.
- [11-24-2026] (04:32:10) Stage 2 blueprints on `feat/feature-home-blueprints` (Blueprints above),
  from 3.4 `player_home_comp.cpp`, `player_home_handler.cpp` and `home_blueprint_comp.cpp`:
  `blueprint.rs` (slot list, create, slot option, delete, search, preview, `HomeBlueprintInfoNotify`
  after the home's scene init), `HomeCompBin.blueprint_slots` (18), 017's
  `HomeTables::blueprint_slots`, 036's `blueprint.update` and the layout's block on
  `BlueprintBin`, the game's `multi/blueprint.rs` executor and the seam's preview handler. Agent
  picks: the slot keeps its brief here (official caches multiserver's), so the slot list needs no
  call and `delete_slot_id_list` stays empty; the copy option lives in multi's record as
  `deny_copy` so a search sees it; a reply that does not match its call, or a call lost in
  transport, answers `FAIL`; a preview counts entering edit mode as edit mode (052's reading of
  official `is_in_edit_mode`). Not built: save to slot (open question 1), the friend option and
  owner confirm (no 7.2 ids), the cooldowns (client recovery above), the audit refusal, and the
  die-height, parse and no-player parts of `checkBlueprintArrangementInfo` (052's). The 21
  blueprint tests, the extended `home_state_round_trips` and multi's three new tests were seen
  failing on `todo!()` first. In-game checks on the crate's `blueprint.rs` entry, not run.
- [11-24-2026] (20:32:25) In-game lead's B-4 on `fix/world-home-interior-and-fields`: Convert Wood
  listed one "?" card. The 7.2 `HomeExchangeWoodInfo` had only `next_refresh_time`, so every
  entry went out empty and read as wood 0. The version dump's 25452 info holds three more
  unnamed uint32s; their obfuscated names match the 25790 request's `wood_id` and the 5942
  reply's fields, which gives `wood_id` 13, `exchanged_count` 2 and `exchange_limit` 14, and the
  reply's `wood_id` 8, `exchanged_count` 7 and `wood_count` 15 (Open-Shen-Protocol overrides,
  golden test seen failing first). `wood.rs` already fills `wood_id` and `wood_count`; the limit
  and count stay 0 until `079#home-wood-exchange-limit` is recovered.
- [11-24-2026] (22:30:00) In-game failure L6-6 on `fix/feature-home-wood-exchange-limit`: Convert
  Wood listed every wood as "Weekly Conversions 0/0, limit reached". The resources crate reads
  the optional `Server/HomeWorldWood.json` overlay onto `HomeWoodRow::exchange_limit` (seed 50
  for a wood without a row, `079#home-wood-exchange-limit`); `wood.rs` keeps `WoodExchanges`
  (`HomeCompBin` field 20), refreshes each count weekly, caps lots and the week's total, and the
  info and reply carry the limit, count and next refresh, as designed above. Tests
  `a_server_row_writes_its_limit_and_other_woods_take_the_seed`,
  `the_excel_materials_win_and_the_overlay_fills_only_an_empty_list`,
  `a_wood_the_excel_lacks_a_repeated_wood_or_a_zero_limit_fails`,
  `a_record_of_an_earlier_week_restarts_at_zero_now`,
  `the_next_refresh_is_the_next_mondays_daily_reset`,
  `the_weekly_limit_refuses_an_exchange_past_it_until_the_week_turns`,
  `the_info_reports_each_woods_limit_count_and_next_refresh` and the extended round trip were
  seen failing first; the load test
  `the_home_wood_overlay_sets_its_woods_limit_and_the_rest_keep_the_seed` and the pack test
  `every_wood_has_an_exchange_limit_and_a_material` were first run after the code. In-game check
  on the crate's `wood.rs` entry, not run.
- [11-25-2026] (09:06:48) `fix/feature-home-default-bgm-list`: `HomeAllUnlockedBgmIdListNotify`
  now lists the six `isDefaultUnlock` tunes of the 7.2 table (105, 110, 121, 201, 202, 225) with
  the item unlocks, from 017's `HomeWorldBgmExcelConfigData` rows, as official
  `sendAllUnlockedBgmIdListNotify`. Tests seen failing on `todo!()` first. In-game check in
  `docs/CATALOGUE.md` (HOM-34), unticked.
- [11-25-2026] (09:33:06) On `fix/proto-v72-home-resource-take`: Tubby's Trust Rank page sent
  the jar take as an empty 3464 and the companionship exp take as an empty 1980, both undecodable.
  The version dump's empty classes at those ids are sent from the same page class; the replies are
  3653 (`home_coin` 10, `retcode` 3) and 1322 (`fetter_exp` 9, `retcode` 11), whose fields carry
  the obfuscated names of `HomeResourceNotify`'s pair (Open-Shen-Protocol overrides, golden tests
  seen failing first). Both takes now refuse a player outside every home world with `FAIL`, as
  official `isInHomeWorld`; `taking_either_store_outside_a_home_world_is_refused` was seen failing
  on a `todo!()` first. In-game checks under HOM-38, HOM-39, PRO-155 and PRO-156, not run.
- [11-25-2026] (10:09:43) In-game failures B-22 and B-23 on
  `fix/proto-v72-furniture-make-speedup`: Get Now sent the unmapped 29927, so the vial was never
  spent, and the craft queue sent the unmapped 3084 after every take and cancel. Both are mapped
  (009); `take_all` and `on_take_all` run 29927 through the official take from the last slot
  down, and `on_slot_unlock` keeps the client's slot unlock count (`unlocked_slots`, `HomeCompBin`
  field 21) for `FurnitureMakeRsp`. The missing 894 after a cancel was the check's mistake: official
  `cancelFurnitureMake` sends none (PRO-280's check reworded). Tests seen failing on `todo!()`
  first. In-game checks HOM-103, HOM-104 and PRO-291 in `docs/CATALOGUE.md`, unticked.
- [11-25-2026] (10:16:14) In-game failure B-24 on `fix/feature-home-coin-take-refresh`: the jar take
  granted 300 and the 3653 reply carried the emptied jar, but the page kept "Already full". In the
  7.2 client the page's 3653 handler only checks `retcode` and redraws from the home module's
  stored `HomeResourceNotify`, which only the 26107 handler replaces; the reply's resource is never
  read. Both takes now send `HomeResourceNotify` before the reply (official 3.4 sends none). Test
  `each_take_resends_the_emptied_store_in_a_resource_notify`, seen failing first. In-game check
  under HOM-38 reworded, not run.
- [11-25-2026] (11:39:26) In-game failure B-26 on `fix/proto-v72-home-resource-fields`: the jar
  label read the companionship exp store with its value and limit swapped ("50/3" for 3 of 50).
  The 7.2 client keeps the realm currency store at `HomeResourceNotify` field 2 and companionship
  exp at 6, and each `HomeResource` holds its value at 1 and its limit at 7; the coin take is
  answered on 1322 (`home_coin` 9, `retcode` 11) and the exp take on 3653 (`fetter_exp` 10,
  `retcode` 3). The B-24 entry's "3653 handler" is the companionship exp one. Mapping fixed in
  009, `src/resource.rs` unchanged. Golden tests seen failing first. HOM-38 and PRO-155 stay
  unticked for a rerun: the label should read 16/300 before the take and 0/300 after.
- [11-25-2026] (11:49:00) On `fix/proto-v72-gcg-unlock-and-make-help`:
  - `TakeFurnitureMakeAllRsp.make_id_list` (7.2 field 5) filled with each take's make id, in take
    order (`Taken.make_ids`); tests seen failing first.
  - `HomeSnapshot.mark_points` (`HomeSnapshotBin` field 13, bytes): the encoded
    `HomeMarkPointNotify` of the owner's last leave, official `toSnapshotBin`'s mark data, kept
    and sent by `snapshot::on_owner_left` and read back by `snapshot::mark_points` (an unreadable
    one sends an empty notify with a `warn!`). Called from 032's leave hook and login burst. Test
    `leaving_the_home_keeps_the_realm_map_and_sends_it`, seen failing first.
  - `FurnitureMakeHelpReq` stays unbuilt: neither of its 7.2 ids was recovered (client recovery,
    candidates in plan 009). `FurnitureMakeBeHelpedNotify` already has 9956.
- [11-25-2026] (14:40:00) On `fix/feature-home-companion-costume`: `snapshot::on_companion_costume`
  (official `PlayerHomeComp::modifySnapShotAvatarCostume`, then `sendHomeMarkPointNotify`): the
  first companion mark of the avatar in the kept realm map takes the costume and the map goes to
  the owner, sent unchanged when the avatar has no mark, as official. 032 calls it for a placed
  companion's costume change made in another player's home (plan 052 has the routing). Test
  `a_companion_costume_change_dresses_the_kept_map_and_sends_it`, seen failing first; in-game
  checks under HOM-106, not run.
- [11-25-2026] (16:37:17) On `feat/world-home-companion-summon`: summon events run and end in 052's
  `summon.rs`; official records nothing when one finishes, so `HomeSummonFinished` is dropped from
  this plan's inputs and nothing is kept here (052 has the design).
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: on `WallClockRewound`, `resource::on_clock_rewound` moves
  both stores' `last_secs` back by `back_secs`, refreshes, re-arms and resends
  `HomeResourceNotify`; `make::on_clock_rewound` moves every craft's `begin_secs` back and runs
  `check_finish` (official sends no slot notify; the page's next `FurnitureMakeReq` shows it).
  Agent: keep the time left, never grant time. Tests seen failing first; in-game checks under
  HOM-37 and HOM-41, not run.
- [11-25-2026] (21:30:00) on `fix/clock-rewind-weekly-boss-and-wood`: `wood::refreshed` restarted
  a record whenever its week differed from now's, so a `time reset` after a `time shift` into a
  later week let a wood's weekly limit be converted twice. A record stamped in this week or a later
  one now holds through its own week, the rule 057's weekly boss discount follows. Test
  `a_record_at_a_later_clock_holds_through_its_own_week_after_a_rewind`, seen failing first.
  In-game check under HOM-91, not run.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries`: `GetHomeLevelUpRewardReq` registered (`trust::on_level_reward`) on its
  recovered 7.2 numbering (009); the reply echoes the asked level with the retcode, as official
  `onGetHomeLevelUpRewardReq`, and `take_level_reward` now refuses before the home opens
  (`HOME_STATE_NOT_OPEN`, official `getHomeLevelUpReward`). Test seen failing first; in-game
  checks under HOM-36 and PRO-300, not run.
- [11-26-2026] (00:16:23) on `fix/world-home-furniture-make-after-clock-rewind`: B-31 showed the
  7.2 client sends `FurnitureMakeReq` once a session, so a rebased craft stayed on its shifted
  finish time until a relog. `make::on_clock_rewound` now pushes the slots as an unasked
  `FurnitureMakeRsp` (built by `make_rsp`, shared with `on_make`) before `check_finish`. Official
  has no slot notify (its only other carrier, `FurnitureMakeBeHelpedNotify`, adds a helper entry),
  so the reply shape is the agent's pick. Tests
  `a_clock_set_back_pushes_the_rebased_slots_to_the_open_page` and
  `a_clock_set_back_pushes_nothing_without_a_craft`, the first seen failing first; in-game check
  under HOM-41, not run.
- [11-26-2026] (17:56:11) HOM-77 on `feat/feature-gcg-invite-answer-and-blueprint-options`, on the recovered
  ids: `HomeSetBlueprintFriendOptionReq` (28739) as official `onHomeSetBlueprintFriendOptionReq`
  (own home, stored on `Blueprints::friend_copy`, saved as `HomeCompBin` 22 and 23,
  `HomeBlueprintInfoNotify` to the whole world first), `notify_info` carrying the home owner's
  option, and `PlayerApplyCreateBlueprintResultReq` (25479) answered `FAIL` with its fields
  echoed. Agent picks: 7.2's `is_need_owner_confirm` is stored, echoed and notified as sent (3.4
  has no such field); the apply answer's `FAIL`. Still blocked: the cooldowns (the slot order of
  `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT`) and the owner-confirm apply
  (`PlayerApplyCreateBlueprintNotify` had no 7.2 command id then; it is 9827, 009 11-28). Not built: a friend's create in a
  home allowing copies (the layout check reads the requester's snapshot). Tests seen failing on
  `todo!()` first. In-game checks on HOM-77, not run.
- [11-27-2026] (02:55:37) Client recovery on `fix/proto-v72-undecided-cmd-ids` (009):
  `FurnitureMakeHelpReq` is still 5161 or 7994. 5161 is a button send from two pages, 7994 an
  automatic send on opening the craft page with an empty list; neither sender is placed in a
  friend's realm. HOM-42 and PRO-158 stay blocked.
- [11-27-2026] (13:25:42) Home client recovery on `feat/world-home-client-recovery`, from static
  reading of the 7.2 client:
  - HOM-76: the save to slot flow is read (Client recovery above): the reply names the slot, any
    empty listed slot is taken, a full set answers 9816, and the slot info's 7.2 field 4 is
    base's `is_save_from_other`, unmapped in v72. Which empty slot and what a saved slot holds
    are not shown, so open question 1 stays open and nothing is built.
  - HOM-77: the 7.2 client never reads `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` for the blueprint
    requests, so the slot order is server data (079 "Home blueprint cooldown slots").
- [11-28-2026] (00:32:02) `fix/proto-v72-command-id-recovery` (009): `PlayerApplyCreateBlueprintNotify`
  is 7.2 9827 (`src_player_info` 3, `src_app_id` 8; the bool at 6, as in `PlayerApplyEnterHomeNotify`,
  stays unmapped), base command 1879. The owner-confirm apply is now unbuilt work rather than
  blocked (HOM-77); `FurnitureMakeHelpReq` stays unplaced (HOM-42).
- [11-28-2026] On `feat/recovered-id-behaviours`: the owner-confirm apply (HOM-77) is not built.
  3.4 has no such flow, a friend's create in a home allowing copies is still refused by
  `check_create`, and the visitor's side of the answer is not recovered (Blueprints, "Not
  built"). Nothing changed in `blueprint.rs`.
- [11-28-2026] (08:12:20) Coverage sweep of the 23 open items against main
  (`docs/plan-sweep-062-068-075-061-043`). No GAP, so no code changed.
  - STALE, the 23 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under HOM-4 to HOM-99, where their state lives (most are ticked there, none here, as
    none was run in this task). The list now names the catalogue features per file.
- [11-28-2026] (15:51:18) Client recovery on `feat/feature-home-coop-client-recovery` (section 4:
  HOM-42, HOM-76, HOM-77, PRO-158), static, 7.2 client:
  - HOM-77: `PlayerApplyCreateBlueprintResultNotify` is 7.2 1537, base command 1901 (PRO-315). The
    create sender waits in another player's realm until that notify, and the create reply has no
    waiting path (Client recovery above). Its success event 1490 leaves the wait running, so
    every create in another player's realm needs a 1537, even with no owner confirmation.
    Nothing sends it: the owner-confirm apply still waits on a friend's create in a home allowing
    copies, and 3.4 has no owner confirmation to follow.
  - HOM-76: the slot's field 4 is mapped as `is_save_from_other` (PRO-316); nothing sets it, and
    the save handler still waits on open question 1.
  - HOM-42, PRO-158: not settled; the live trace that settles `FurnitureMakeHelpReq` is written
    into Client recovery.
  - Golden tests seen failing first (009 11-28). In-game: PRO-315, PRO-316, unticked and blocked
    on their prerequisites; not run.
- [11-28-2026] (18:16:00) Live trace result, HOM-42 and PRO-158 (a runtime trace of the 7.2 client
  on MAIN101-OPT): uid 12 started a craft (make 43, 14 h) in its realm, then uid 9, its friend,
  visited through "Request to visit Serenitea Pot" and chose Tubby's "Improve friendship to make
  creation quicker". Hooked on both clients: the senders `OCLJIFKMBII.FFIEGKFFMPA` (5161) and
  `OCLJIFKMBII.GODLGPILAOB` (7994), their callers (the craft page `JPNAGICMOIJ.GOFCCMBCEOJ` and
  `IMEHHNNIAPK`, the quick get page `CCBNHLLNEDP.EIKDGOMCFFF`) and 2044's handler. The visitor's
  option sends only `NpcTalkReq` 6890111 then 6890112 and the dialog closes with no page; no hook
  fires. The owner opening Create Furnishing (`JPNAGICMOIJ.SetupView`), the queue, Guest Assistance
  and Get Now fires none either. Conclusion: not settled. Official `onFurnitureMakeHelpReq` calls
  `FurnitureMake::onHelpHomeOwner`, so the request is the visitor's; the 7.2 visitor is never
  offered a help page here, likely because it waits on the owner's craft state, which this server
  does not send to a visitor. Both candidates are sent only from the craft and quick get pages, and
  neither page opened for the visitor. Shots (session scratch `agents/trace632/`): c2-14.png,
  c2-16a.png, c1-29.png.
- [11-28-2026] (18:00:44) On `feat/feature-home-answered-decisions` (HOM-76), open question 1
  answered (human): "First empty slot, keep the searched code (recommended)", note "Note to
  verify with a client trace (and potentially capture)". Built `HomeSaveBlueprintToSlotReq` as
  Handlers describes: `LookupPurpose::Save`, `first_empty_slot`, `SlotOrigin` (saved as
  `BlueprintSlotBin.saved_from_other`, field 8, lock blessed) sent as `is_save_from_other`, and a
  saved slot's delete kept local. The verification is recorded, not run: the client trace is
  "Live trace wanted, the save to slot" (a HOM-76 in-game check), the server-only data is 079 "Home
  blueprint save to slot". Nothing the 7.2 client shows contradicts the answer: its reply handler
  fills whichever empty slot the reply names and its slot row hides the code of a saved slot.
  Tests `saving_needs_the_own_home_a_well_formed_new_code_and_an_empty_slot`,
  `a_saved_code_fills_the_first_empty_slot_as_another_players`,
  `a_save_of_an_unknown_or_uncopyable_code_or_into_a_full_set_is_refused` and
  `deleting_a_saved_slot_clears_it_without_touching_the_authors_code`, seen failing on `todo!()`
  stubs first; `home_state_round_trips` now carries a saved slot. In-game: two HOM-76 checks and
  PRO-316's, not run.
- [11-28-2026] (19:27:24) On `feat/feature-home-answered-decisions`, review fixes (HOM-76): a
  search answers `HOME_BLUEPRINT_SEARCH_SELF` only for the player's own published codes; a save
  of a code already saved answers 9804 (agent pick), checked again at the reply; a save picks
  its slot at the request and holds it (`HeldSlots`, runtime only) until the reply, as a create
  now holds its own, so neither can take the other's slot and no published code is left without
  one. The 7.2 slot's field 4 is corrected to `is_copy_need_approval` (Client recovery), so a
  saved slot no longer sets it; the mark stays in `BlueprintSlotBin.saved_from_other`. The copy
  option of a saved slot stays as built, noted under the pending client trace. Tests
  `searching_a_code_saved_from_another_player_looks_it_up`,
  `saving_a_code_already_saved_is_refused_as_a_filled_slot`,
  `two_saves_of_one_code_in_flight_fill_one_slot` and
  `a_pending_save_and_a_pending_create_each_keep_their_slot_from_the_other`, seen failing first;
  `a_refused_save_gives_its_slot_back`.
- [11-28-2026] (19:36:25) HOM-42 and PRO-158 on `feat/feature-home-craft-state-for-visitors`
  (official 3.4 read end to end, static 7.2). Nothing built: the hypothesis of the live trace
  above does not hold for official 3.4.
  - Official 3.4 sends a visitor nothing about the owner's crafts. The owner's slots are mirrored
    server side on the home (`HomeFurnitureMakeComp`, refreshed by `syncHomeCompData`) and read only
    by `onHelpHomeOwner` when a visitor's empty `FurnitureMakeHelpReq` arrives. No home message
    carries another player's `FurnitureMakeSlot`: every message holding one (`FurnitureMakeRsp`,
    `FurnitureMakeStartRsp`, `FurnitureMakeCancelRsp`, `TakeFurnitureMakeRsp`,
    `FurnitureMakeBeHelpedNotify`) goes to the slots' own player. A visitor's `FurnitureMakeReq`
    answers the visitor's own slots plus `help_data_list`, the owners it helped today and how often.
  - `onHelpHomeOwner` checks, in order: not in a home 9713, own home 9757, no owner slots 9760,
    every running slot at `maxAccelerateTime` 9759 (9756 when none runs), the visitor's helps to
    this owner at `getFurnitureMakeHelpCount` 9758; then counts the help, sends the help offline op
    to the owner (`onHelpPlayer`), speeds every running mirrored slot by
    `min(getFurnitureMakeHelpSecond, max - accelerated)` and answers the visitor's help list.
  - 7.2 client: 2044's handler (0x151B82110) toasts 9756 to 9760, sends any other failure to the
    shared retcode toast and, on success, toasts and plays an effect. It fills no page: the help is
    a request answered by a toast, matching 3.4's reply, which carries only the retcode and the
    visitor's help list.
  - 7.2 client's talk data: talk 6890112's only dialog (689011201, the speed up option) runs
    `actionAfter` `UI/open_homeworld_build_page_visitor`. Some `UI/` actions are code string
    literals (`UI/open_namepage`); this one is not (the disassembly holds no string literals, and
    the 7.1 and 6.7 symbol dumps do not list it), so it is resolved by name from data and static
    reading does not reach its handler or what gates it. The live trace saw the craft page's
    `SetupView` stay silent, so the action either opened nothing or opened another page.
  - Not settled: `FurnitureMakeHelpReq`'s 7.2 id. The next live trace hooks the UI action
    dispatcher for `open_homeworld_build_page_visitor` (the method that takes the `UI/` prefixed
    `actionAfter`) and records what it calls, plus every unmapped command the visitor sends after
    `NpcTalkReq` 6890112. HOM-42 and PRO-158 stay blocked.
  - In-game checks added under HOM-42 (catalogue), unticked, not run.
- [11-28-2026] (20:07:25) `fix/proto-v72-blueprint-copy-approval-flag` (HOM-76, PRO-316): the
  slot info's field 4 is `is_copy_need_approval` in base and every version (009). The save to slot
  test now asserts that flag stays unset; nothing else in `blueprint.rs` changed.
- [11-28-2026] (20:02:37) Live trace result, HOM-42 and PRO-158 (a runtime trace of the 7.2 client
  on MAIN104-OPT): owner uid 12 in its realm with craft make 43 running, uid 9 visiting through
  "Request to visit Serenitea Pot" and choosing Tubby's "Improve friendship to make creation
  quicker", twice. Hooked on the visitor: the client's packet send (0x15121ADF0, with its stack)
  and the gate trace. After `NpcTalkReq` 6890112 is answered, the visitor sends an empty command
  2237 about 0.1 s later each time (the gate logs it undecodable, `len=0`), then nothing else for
  the help; no page opens. 2237's id getter is 0x1490510B0. Its sender, 0x151B6E1A0, is reached
  from the talk's action dispatcher (0x150EF6610, through 0x14D136B80 from the dialog runner
  0x15894EE20), so it is the `open_homeworld_build_page_visitor` action: it asks 0x1507DE2E0
  whether the current world's owner differs from the player, and if so sends 2237 (0x151B6E300)
  and runs the dialog's continuation; only in the player's own realm does it build and open a
  page. The same 2237 is in the 11-28 18:16 trace's log after each 6890112, missed then.
  Conclusion: `FurnitureMakeHelpReq` is 7.2 2237, empty as in 3.4, sent by the visitor's Tubby
  option itself; neither 5161 nor 7994 is involved, and nothing gates the send but being in
  another player's realm. The reply the client takes is 2044's handler (toasts 9756 to 9760,
  success toast). Shots and log (session scratch `agents/trace665/`): c2-b8.png (the option),
  c2-a5.png (uid 9 in uid 12's realm), hom42-log.txt, hom42-send.json.
- [11-28-2026] (20:17:00) Live trace, the save to slot (HOM-76, open question 1's note), not
  settled (a runtime trace of the 7.2 client on MAIN104-OPT): uid 12 made a Replica of its realm
  from the Serenitea Pot page's Replica tab (`HomeCreateBlueprintReq`, slot 1, code 1384896759);
  uid 9 in its own realm (its slot 1 holds its own code 0907762711) used "Use Replica ID", searched
  the code (`HomeSearchBlueprintReq` 1311, answered on 7944), previewed it (21622 on 27937) and
  pressed Transfer, which sends `HomeSaveBlueprintToSlotReq` 2900 with only `share_code`. The
  reply handler (0x151B84DE0) and the slot store (0x14C240F50) were hooked; the server never
  answered 2900, because MAIN104 predates the merge holding the save handler, so neither hook
  fired and the preview page stayed open with no toast. So the client's save path is: Use Replica
  ID, search, Preview, Transfer. The trace has to run again on a build holding the save handler;
  uid 12's code 1384896759 stays published for it. Shots (session scratch `agents/trace665/`):
  c1-h10.png (uid 12's Replica), c2-h8.png (the search), c2-h11.png (after Transfer).
- [11-28-2026] (23:33:48) HOM-42 and PRO-158 on `feat/feature-home-craft-help`: the 11-28 20:02
  live trace placed `FurnitureMakeHelpReq` at 7.2 2237 (Client recovery). The protocol maps it
  (base command 1902, the 7.2 override at 2237, a golden test) and the visitor's help is built as
  official `onHelpHomeOwner` (Furniture making): the pure `check_help`, `check_can_accelerate` and
  `speed_up`, `help_owner` and `helps_given` (saved as field 24, cleared by the day start, listed by
  `FurnitureMakeReq` and the help reply), the home root's `HomeMakeCopy` (`feature-home/make-copy`,
  official `HomeFurnitureMakeComp`) filled from `MakeSlotsChanged` and on the owner's entry, and the
  game sending `SendFurnitureHelp` as the `FurnitureMakeHelp` offline op through multi.
  `apply_help` now shares `speed_up`. Tests seen failing against `todo!()` stubs first. Agent
  picks: the help's icon is the visitor's head picture id (the op carries no profile picture);
  the copy is also refreshed on the owner's entry. In-game checks under HOM-42 and PRO-158
  (catalogue), unticked, not run.
- [11-29-2026] HOM-77 on `feat/feature-home-friend-blueprint-copy`: a friend's create reads the
  realm owner's option and realm (official `getIsAllowFriendCopy` on the home; no friendship
  check, as official), its reply is followed by the agreed 1537, and the owner-confirm apply is
  built (9827 to the owner, the owner's 25479 answer, the 10 s run-out, either side leaving).
  Agent picks: reason 0 for a refusal, a run-out and the requester leaving, 9 for the owner
  leaving; no create reply for a refused or run out apply; no 1537 after a create the checks
  refuse; a second create while one waits `FAIL`; `src_app_id` left 0. The v72 `Reason` enum
  stays at 9: 11 and 12 read as cross-platform bans (Client recovery). Tests first, then the
  code; in-game checks on HOM-77, not run.
- [11-29-2026] HOM-77 review fixes on the same branch. Correction to the entry above: reading the
  option off the owner's entity, and refusing a friend whenever the owner was outside the realm,
  did not match official, whose `Home` (option and current realm) stays loaded while the owner is
  online; the home now keeps the option (`HomeFriendCopy`, from the setter and the owner's facts,
  `HomeOwnerFacts` 9 and 10 between games) and the realm comes from 052 through the seam
  (`CreateHome`). With owner confirmation an owner elsewhere on this game is asked through its
  world and its answer is relayed into the home; nothing reaches an owner on another game (no
  cross-game path for a client packet), so that create is refused as with copies off (gap).
  The requester leaving drops its apply with no notify; the owner leaving ends nothing, and the
  run-out says 9 when the owner is offline here, else 0 (agent pick: a leave does not say whether
  it is a logout). A create refused by the checks in another realm is now followed by the agreed
  1537 too, except while the requester's own apply waits; an agree after copies were turned off
  refuses the apply (agent pick, reason 0). Tests first, then the code; in-game checks on HOM-77,
  not run.
- [11-29-2026] (02:50:41) Review fixes for HOM-42 on `feat/feature-home-craft-help`: a help is
  counted and speeds the home copy only once multi answers that the offline op is queued
  (`help_sent`); the reply waits for that answer and is retcode 0 either way, as official, with
  the helps actually counted. A help waiting on multi counts against the daily limit
  (`HelpInFlight`), so a resent request cannot pass it. The op is sent as the visitor
  (`request_as`). The day start leaves an empty help map untouched and `store_copy` an equal copy,
  so neither saves again; the craft copy part has a round trip test. Official's cap of 10 queued
  help ops per owner is Open questions 2, not built; the dev clock rewind leaving a copy stale in a
  home its owner is not in is documented under Furniture making. Tests seen failing against
  `todo!()` stubs first. HOM-40, HOM-41, HOM-94 and HOM-103 stay ticked: nothing they show the
  client changed. In-game checks under HOM-42 and PRO-158, unticked, not run.
- [11-29-2026] (07:54:34) L28-2 on `fix/feature-home-blueprint-refusal-reply` (HOM-77, PRO-315): the
  stock 7.2 client drops every `PlayerApplyCreateBlueprintResultNotify` (1537): its listener
  has no case for it (Client recovery, corrected). An apply that ends without an agreement now
  answers the requester's create with a `HomeCreateBlueprintRsp` retcode and sends no 1537: 9817
  when the owner refuses, 9819 when the 10 s run out, 9719 (`HOME_OWNER_OFFLINE`, as co-op home applies answer) when the
  owner is offline or on another game,
  9810 for an agree after copies were turned off (agent pick). Official 3.4 has no owner
  confirmation, no 1537 and neither retcode; 9817 and 9819 follow their 7.x names. With no reason
  left to choose, the run-out no longer goes through the game: `AwayStep::RanOut`,
  `ran_out_away` and `CreateHome::owner_nickname` are gone, and `AwayOwnerCall` carries the ask
  itself. The agreed 1537 after every create answer in another realm stays, pending the human.
  Tests changed first and seen failing against a `todo!()` stub. HOM-77's refusal, copies off,
  run-out and offline checks and PRO-315's check are reworded to what the 7.2 client shows, with
  the L28-2 FAIL lines kept; unticked, not run.
- [11-29-2026] (12:20:49) L29-2 on `fix/feature-home-blueprint-owner-logout` (HOM-77): the owner
  logging out while a friend's copy apply waits leaves it to run out as 9819 at 10 s, not 9719 at
  once, and that is kept. Official 3.4 has no blueprint confirmation; its co-op applies (home and
  world) end only on the host's answer or the applicant's own 10 s timer, and the host's logout
  (`PlayerMpComp::onLogout`) touches no pending apply, while `HOME_OWNER_OFFLINE` answers only a
  target already offline when asked, as `owner_unreachable` does here. No code change: the home
  sees the owner's logout as a leave, already pinned by
  `the_owner_leaving_the_home_keeps_the_apply_for_its_answer_from_elsewhere` and
  `an_unanswered_apply_runs_out_after_ten_seconds`. The owner confirm section now says so and no
  longer lists an offline owner under 9819; HOM-77's logout check names the 9719 it must not
  show. Unticked, not run.
- [11-30-2026] (05:31:21) HOM-77's cooldowns on `feat/home-gaps`, as Handlers now describes:
  create (9808), slot option (9809), search (9813) and preview (9814) refuse while
  `now < last + cd` in whole seconds at official's place in each order, and stamp only a request
  that goes on (a create as its layout goes to multi). Built on the equal fallback: each reads the
  smallest slot of `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` (1 s in 7.2), never longer than the slot
  official reads, until 079 "Home blueprint cooldown slots" names them from server-only data. The
  save to slot waits none. Four tests seen failing on stubs first; one
  create test now waits out the cooldown between its two creates. In-game: one check, not run.
- [12-06-2026] (11:12:00) Client recovery, PRO-133 (static read of the 7.2 client): the
  `TryEnterHomeReq` builder (0x151B8DFB0: uid, point, safe point, main house) has six callers.
  Two lambdas of the big map page send the flags: one sets the main house flag (14), the other
  the safe point flag (2). Another map page method sends a point from its own state; the teapot's
  direct entry (two callers in one class) and a method taking a uid send neither flag. So the
  main house entry is on the map, as in 6.x's realm layer, not in the teapot's menu; the exact
  button was not traced.
