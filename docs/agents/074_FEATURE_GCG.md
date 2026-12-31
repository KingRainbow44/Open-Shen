# Human - Feature GCG

"World / player / features"

"Own schema, modelled on official"

"Pure logic, outbox + events"

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"Own resource pack repo"

"World first"

---

# Agent - Feature GCG

## Scope

Builds `crates/open-shen-feature-gcg`: the player side of the card game. Owned cards, card faces,
card backs, fields and decks; Invokation level, experience and level rewards; level challenges
(world, boss, character, quest, guide); tavern character challenges, PvP guest invites and random
PvP matching; weekly guest challenges; the save blobs for all of it; the client packets; and the
player's half of a duel: how a start request becomes a duel in multi, how operations and message
packs travel, and how the settle comes back and is applied.

Left to other plans: the duel rules, the AI and the playability check of a deck (`076_GCG_ENGINE`,
run by multi); hosting, relay and settle production, and the GCG match pool that pairs two
players (`037_MULTI_MATCH_MP`); the match request flow shared with the other match types
(`071_FEATURE_MATCH`); the game executors that
call multi (`036_MULTI_SERVICES`'s `ServerCalls`, in `src/open-shen-game/src/multi/gcg.rs`);
entering and leaving the duel table dungeon (`050_WORLD_DUNGEON` via 032); applying offline ops
(`015_SAVE_FORMAT`, `031`); item grants (`055_PLAYER_ITEM`); open states (`054_PLAYER_BASIC`); the
tavern scene's NPC placement on the world side (`046_WORLD_GROUP`, stage 3 below).

## Depends on

- `001` section 2: depends on `open-shen-player-core`, `open-shen-player-quest` (quest-gated
  unlocks, `GcgLevelSettle`, `GcgExpOverflow`) and `open-shen-player-watcher`. It never names `open-shen-gcg-engine`
  (076), which sits in the join layer below the leaves: card ids and decks are this crate's own
  `GcgCardId` and `GcgDeck`, and the settle carries plain values.
- `020_ECS_CORE`: `Plugin`, `Registrar` (`on_notify`, `on_request`, `on_event`, `on_player`,
  `persist`, `tick`), `HandlerCtx`, `Outbox`, `Outbox::respond_packet(&HandlerCtx, Packet)` for
  responses multi built, `Recipient`, `Intent`, `Event`, `emit`, `request`, `PlayerPhase`,
  `WallClock`, `WorldRng`, `GameData`.
- `021_ECS_PERSIST_MOVE`: `PersistEntry` (string `tag`), `SchemaVersion`, `DirtyCx`, `SaveCx`,
  `LoadCx`, `PartError`.
- `015_SAVE_FORMAT`: tag spelling `<crate short name>/<component>`; `OfflineOp` oneof with
  `GcgSettle gcg_settle = 2`; `OfflineOpKind::GcgSettle`.
- `031_GAME_LOGIN_SAVE`: `Registrar::login_notify` and `LoginRank` (rank under Packets).
- `037_MULTI_MATCH_MP`: `CreateGcgDuelReq` (its `business_type` is the `u32` of
  `GCGGameBusinessType`, which this crate maps from its own `BusinessType`), `GcgPlayerData`,
  `GcgPushNotify`, `GcgOperateNotify`, `GcgAskDuelReq`, `GcgBackToDuelReq`, `GcgGiveUpReq`,
  `GCG_DUEL_NOT_FOUND`; multi refuses a deck the engine cannot play and the reply carries that
  retcode.
- `032_GAME_SEAM`: intent `EnterDungeon { uid, dungeon_id, point_id }`; the tavern scene's
  `EnteredScene`, `DungeonLeft` and its two intents (stage 3, `seam/tavern.rs`).
- `017_RESOURCES_TABLES`: `Area::Gcg`, the `GcgTables` rows 076 adds plus the ones listed in
  Data.
- `071_FEATURE_MATCH`: `PlayerStartMatchReq` and `PlayerConfirmMatchReq` with `MATCH_TYPE_GCG`
  call this crate's `check_can_match`; 071 sends `PlayerMatchSuccNotify`,
  `PlayerGCGMatchConfirmNotify` and `PlayerGCGMatchDismissNotify`, and a refusal reaches
  `on_match_refused` through the game glue.
- `037_MULTI_MATCH_MP` (matching): a formed GCG team's duel is created by multi and arrives as a
  `MatchTeamFormed` push, which the game glue hands to `duel::on_match_formed`.
- `054_PLAYER_BASIC`: `basic::is_open(&World, Entity, OpenStateId) -> bool`;
  `open_state::{register_cond, recheck}` with `CondKind::GcgLevel`; `PlayerEvent` with
  `PlayerEventKind::UseOpOnGain { item_id, op, params, count }`, emitted by 055.
- `055_PLAYER_ITEM`: `item::grant(&mut World, Entity, &[ItemCount], ActionReason) ->
  GrantReport`, `item::check_cost` and `item::pay`; the virtual item 146 (Invokation exp), which
  055 does not store and reports in `PlayerEventKind::ItemsObtained`.
- `058_QUEST_CORE`: `player_quest::state(&World, Entity, QuestId) -> QuestState`, event
  `QuestStateChanged`, `ParentQuestStateChanged`; `player_quest::trigger` with
  `QuestTrigger::GcgLevelSettle { level_id, won }`.
- `061_WATCHER`: `player_watcher::report(&mut World, Entity, WatcherTriggerType, param, delta)`
  for 061's GCG rows.

## Design

### Crate layout

```
crates/open-shen-feature-gcg/
  build.rs             InternalBuild over proto/
  proto/save.proto     GcgDeckSystemCompBin, GcgProgressCompBin, GcgChallengeCompBin,
                       GcgTavernCompBin, GcgActiveDuelCompBin, GcgArenaCompBin
  src/lib.rs           PLUGIN and build
  src/model.rs         components and ids
  src/intent.rs        LeaveDungeon and the multi intents
  src/deck.rs          deck rules (pure) and the GCGDS* handlers
  src/progress.rs      level, exp, level rewards
  src/challenge.rs     unlock rules, finished challenges, settle application (pure core)
  src/duel.rs          GcgDuelLink, start, forward, push handling, settle entry point
  src/invite.rs        PvP guest battle invites inside one world
  src/matching.rs      random PvP matching: check_can_match, refusals and their punishment
  src/tavern.rs        tavern characters (stage 2)
  src/scene.rs         tavern scene builder: seating, regulars, NPC notify (stage 3)
  src/week.rs          weekly guests (stage 3)
  src/arena.rs         card game arena from the 7.2 client: deck, runs, settle count, history
  src/items.rs         on-gain item ops
  src/login.rs         data notify burst
  src/persist.rs       PersistEntry consts
```

### Components and ids

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GameId(pub u32);                 // GCGGameExcelConfigData id; also every level id
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeId(pub u32);            // GCGChallengeExcelConfigData id
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeckSlot(pub u32);               // GCGDeckStorageExcelConfigData id, 1..=20
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GcgCardId(pub u32);              // GCGCardExcelConfigData id

/// The duel-time deck sent to multi in `GcgPlayerData`; the cosmetics are the valid current
/// deck's, as official `fillGCGDuelExtra`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcgDeck { pub characters: Vec<GcgCardId>, pub cards: Vec<GcgCardId>,
                     pub card_back: u32, pub field: u32,
                     pub card_faces: BTreeMap<GcgCardId, u32> }   // chosen face types, 0 left out

#[derive(Component, Clone, Debug, Default)]
pub struct GcgDeckSystem {
    pub cards: BTreeMap<GcgCardId, OwnedCard>,
    pub decks: BTreeMap<DeckSlot, Deck>,
    pub current: Option<DeckSlot>,
    pub unlocked_slots: BTreeSet<DeckSlot>,
    pub card_backs: BTreeSet<u32>,
    pub fields: BTreeSet<u32>,
}
pub struct OwnedCard {
    pub count: u32,
    pub faces: BTreeSet<u32>,               // unlocked GCGCardFaceType values (gold 1)
    pub face: u32,                          // chosen face, 0 = normal
    pub proficiency: u32,                   // capped by CONST_VALUE_GCG_CARD_PROFICIENCY_LIMIT
    pub proficiency_rewards: BTreeSet<u32>, // taken indices
}
pub struct Deck {
    pub name: String,
    pub characters: Vec<GcgCardId>,
    pub cards: Vec<GcgCardId>,
    pub card_back: u32,
    pub field: u32,
    pub created_at: UnixMillis,
    pub saved_at: UnixMillis,
}

#[derive(Component, Clone, Debug, Default)]
pub struct GcgProgress {
    pub level: u32, pub exp: u32, pub level_rewards: BTreeSet<u32>,
    pub matches: BTreeMap<u32, MatchRecord>,  // GCGMatchExcelConfigData id
    pub ban_match_until: UnixMillis,
    pub ban_invite_until: UnixMillis,     // official ban_invite_expire_time
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchRecord { pub refuse_count: u32, pub punish_end: UnixMillis }

#[derive(Component, Clone, Debug, Default)]
pub struct GcgChallenges {
    pub finished: BTreeMap<GameId, BTreeSet<ChallengeId>>,
    pub won: BTreeSet<GameId>,
    pub world_unlocked: BTreeSet<u32>,      // GCGWorldLevelExcelConfigData ids
    pub boss_unlocked: BTreeMap<u32, BTreeSet<GameId>>,
    pub guide_progress: BTreeMap<u32, u32>,
}

#[derive(Component, Clone, Debug, Default)]
pub struct GcgTavern {
    pub characters: BTreeMap<u32, BTreeSet<GameId>>,   // character level id to unlocked levels
    pub last_duel_won: bool,
    pub week: WeekState,                                // stage 3
}

/// Persisted, so a player who relogs mid-duel is told about it (official GCGGameBriefBin).
#[derive(Component, Clone, Debug)]
pub struct GcgActiveDuel {
    pub duel_id: u32, pub verify_code: u32,
    pub business: BusinessType, pub game_id: GameId,
    pub custom_params: Vec<u32>,
}

/// Runtime only, never saved.
#[derive(Component, Debug)]
pub struct GcgDuelLink {
    pub state: LinkState,
    pub start: Option<(HandlerCtx, StartRequest)>,  // answered, echoed, once created
    pub pending_ops: VecDeque<(u32, HandlerCtx)>,    // op_seq to the request awaiting its rsp
    pub pending_ask: VecDeque<HandlerCtx>,
}
/// Each start request is answered with its own reply.
#[derive(Clone, Debug, PartialEq)]
pub enum StartRequest {
    Challenge(GCGStartChallengeReq),
    CheckReward(GCGStartChallengeByCheckRewardReq),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState { Creating, Loading, Running, Settling }
/// Runtime only: the last rename, kept per session as official's handler does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgDeckRenamed(pub UnixMillis);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusinessType { Pvp, Match, TavernChallenge, ConstChallenge, WorldChallenge,
                        BossChallenge, WeekChallenge, BreakChallenge, Quest, GuideGroup, Other,
                        Arena }
```

`BusinessType` maps to the `u32` of `GCGGameBusinessType` when 032's executor builds
`CreateGcgDuelReq`. `Match` is random player-against-player matching (below). `Gm` is not
offered. `Arena` is the card game arena's (GCG-102): its settle counts on the arena run, and no
start creates one yet. `PveActivity` and `ActivityJourney` belong to activities, which are
stub-only: a request that would start one answers `FEATURE_CLOSED` and creates nothing. A start
of level type `NONE`, or of a type past the known ones, answers `FAIL`, as official
`startLevel`'s default.

### Deck rules (`deck.rs`, pure)

```rust
pub struct DeckLimits { pub cards: usize, pub characters: usize, pub copies: usize,
                        pub name_len: usize, pub save_cd: Duration,
                        pub rename_cd: Duration }   // CONST_VALUE_GCG_*

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DeckError {
    #[error("slot {0:?} is locked")] SlotLocked(DeckSlot),
    #[error("name longer than {0} characters")] NameTooLong(usize),
    #[error("saved again before the cooldown")] Cooldown,
    #[error("card {0:?} is not owned")] NotOwned(GcgCardId),
    #[error("card {0:?} used {1} times, owned {2}")] NotEnoughCopies(GcgCardId, usize, u32),
    #[error("card {0:?} is not a {1}")] WrongKind(GcgCardId, &'static str),
}

/// Validity as the client shows it: sizes, copy limit, kinds; never refuses an incomplete deck.
pub fn is_valid(deck: &Deck, owned: &GcgDeckSystem, tables: &GcgTables, limits: &DeckLimits)
    -> bool;
/// Official `onGCGDSDeckSaveReq`: the name, the session's save cooldown, then `saveDeck`.
pub fn check_save(sys: &GcgDeckSystem, slot: DeckSlot, deck: &Deck, tables: &GcgTables,
    limits: &DeckLimits, last_save: Option<UnixMillis>, now: UnixMillis)
    -> Result<(), DeckError>;
/// The duel-time deck: the game row's fixed `cardGroupId` deck, or the current deck.
pub fn duel_deck(sys: &GcgDeckSystem, game: &GcgGameRow, tables: &GcgTables)
    -> Result<GcgDeck, StartError>;
/// Official `onGCGDSChangeDeckNameReq`: the name, then CONST_VALUE_GCG_DECK_CHANGE_NAME_CD.
pub fn check_rename(name: &str, limits: &DeckLimits, last: Option<UnixMillis>, now: UnixMillis)
    -> Result<(), Retcode>;
/// Official `tryUnlockDeck`: slots without a cond, and `DUEL_LEVEL` slots at `level`.
pub fn try_unlock_slots(sys: &mut GcgDeckSystem, storages: &Table<GcgDeckStorageRow>,
    level: u32) -> Vec<DeckSlot>;
```

A `cardGroupId` deck goes to 076 as `SeatKind::Fixed`, since the built-deck limits would refuse
seven of them in 7.2 (game 5's deck has one character, the four games from 30101 to 30105 two,
and those four, 26 and 61231 hold 0 to 14 cards); the current deck goes as `SeatKind::Built`.

A deck may be saved incomplete (the client allows it) and is stored with `is_valid` false; only a
valid deck can start a duel. Limits come from `CONST_VALUE_GCG_DECK_LIMIT_SIZE` (30),
`CONST_VALUE_GCG_CHAR_LIMIT_SIZE` (3), `CONST_VALUE_GCG_CARD_LIMIT` (2),
`CONST_VALUE_GCG_DECK_NAME_SIZE_LIMIT` (16), `CONST_VALUE_GCG_DECK_SAVE_CD` (300 ms).

Both deck cooldowns are milliseconds: official compares `getNowMs()` with the last stamp plus the
constant (`onGCGDSDeckSaveReq`, `onGCGDSChangeDeckNameReq`). The save cooldown is one per session
(`save_deck_ms_`, runtime `GcgDeckSaved`), across every slot, stamped by every save that gets past
the name and cooldown checks, failed or not. A rename and its `is_only_check` neither start nor
respect it.

When the deck system opens (open state 3304, quest 7066510 of the
`CONST_VALUE_GCG_PRE_QUEST_ID` chain, as official `GCGDeckSystem::onOpenStateChange`), the player
gets the cards and the first deck of `CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK` and slot 1 unlocked,
as `GCGDeckSystem::onDeckSystemOpen` does. Open state 3300 (quest 7066521) raises the Invokation
level to 1, as official `GCGBasic::onLevelStateOpen`. Deck slots unlock as official
`tryUnlockDeck`, at login, on the deck system's open and on each level up: the four 7.2
`GCGDeckStorageExcelConfigData` rows without `unlockCond` at once, the sixteen `DUEL_LEVEL` rows at
their `unlockParam` level. A slot opened mid-session is sent in a fresh `GCGDSDataNotify` (agent),
which predates `GCGDSDeckUnlockNotify`'s 7.2 id (21163). Since login unlocks those slots
before 3304 opens, a `GCGDSDeckSaveReq` while 3304 is closed answers `OPEN_STATE_NOT_OPEN`, as
official `onGCGDSDeckSaveReq`; an early saved deck would otherwise stop the initial deck from
coming. The other deck requests need a saved deck or an owned card, so they are not gated, as
official.

A rename inside `CONST_VALUE_GCG_DECK_CHANGE_NAME_CD` of the session's last one answers
`GCG_DS_DECK_CHANGE_NAME_CD`, as official; `is_only_check` checks the name only and starts no
cooldown (agent). The reply's `is_only_check` reaches the 7.2 client (24095, field 5), and
`GCGDSChangeDeckNameReq` is 2004 on 7.2 (name 9, deck 11, `is_only_check` 3; 009).

The deck builder's View Sharing Code builds the code in the client (the deck's ids packed into
bytes, sent as base64 in `GCGDSDeckCodeReq`, 7.2 27768) and waits for `GCGDSDeckCodeRsp` (5218).
Official 3.4 has no deck code, so the server answers success with the code echoed, which the
client shows (agent). The 7.2 client resends a changed code on `GCG_DS_DECK_CODE_ILLEGAL` up to a
retry limit; a code check (a word filter, `CONST_VALUE_GCG_DECK_CODE_CD` 500,
`GCG_DS_DECK_CODE_CD`) waits on the later official server's rules.

Import in the deck list is the other way round: the client parses the code, keeps the parsed deck
and sends the code in `GCGDSImportDeckCodeReq` (7.2 7984, 7.3 6474). `GCGDSImportDeckCodeRsp` (7.2
9237, 7.3 9540) must carry the same string: the dialog opens the kept deck as a new one only on
retcode 0 with an equal string, and a refusal drops it. The deck itself is made by the
`GCGDSDeckSaveReq` that follows, so the server only echoes the code (agent). An invalid code
never leaves the client.

### Cards from items (`items.rs`)

Materials with `useOnGain` and these `useOp`s are consumed on gain by 055 and reach this crate
through `r.on_event::<PlayerEvent>` as `PlayerEventKind::UseOpOnGain { item_id, op, params,
count }`:

| `useOp` | Effect |
|---|---|
| `ITEM_USE_GAIN_GCG_CARD` | `cards[param0].count += count`, `GCGDSCardNumChangeNotify`, report `GCG_OBTAIN_CARD` (or `GCG_OBTAIN_CHARACTER_CARD`) |
| `ITEM_USE_GAIN_GCG_CARD_FACE` | the `GCGCardFaceExcelConfigData` row whose `itemId` is the item names the card and its `cardFaceType`; as official `unlockCardFace`, the card is created if missing, the face type unlocked and worn; `GCGDSCardFaceUnlockNotify` |
| `ITEM_USE_GAIN_GCG_CARD_BACK` | unlock the back whose `itemId` is the item; `GCGDSCardBackUnlockNotify` (7.2 8953), as official `unlockCardBack` |
| `ITEM_USE_GAIN_GCG_CARD_FIELD` | unlock the field whose `itemId` is the item; `GCGDSFieldUnlockNotify` (7.2 8809), as official `unlockField` |

Shops (064) sell these items; nothing here knows about shops.

Faces are stored and sent as `GCGCardFaceType` values, not face row ids: 7.2 numbers most rows
`card * 10 + type`. Official 3.4 numbers `GCG_CARD_FACE_GOLD` 1; the 7.2 client numbers the
7.2-only `GCG_CARD_FACE_PLATINUM` 2.

### Progress and challenges

```rust
/// Official `GCGBasic::addExp`, levelling through GCGLevelExcelConfigData.
pub fn add_exp(progress: &mut GcgProgress, growth: &Growth, exp: u32) -> ExpGain;
pub struct Growth<'a> { pub levels: &'a Table<GcgLevelRow>,
                        pub locks: &'a BTreeMap<u32, MainQuestId>,
                        pub passed: &'a dyn Fn(MainQuestId) -> bool }
/// The lock rows whose main's first step has accept data, keyed by the level each holds.
pub fn held_locks(locks: &Table<GcgLevelLockRow>, quests: &QuestTables)
    -> BTreeMap<u32, MainQuestId>;
pub struct ExpGain { pub levels: Vec<u32>, pub overflow: ExpOverflow }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpOverflow { None, AtLevelLock }
/// Official `GCGBasic::isExpOverflow`, the `QUEST_COND_GCG_EXP_OVERFLOW` read.
pub fn is_exp_overflow(progress: &GcgProgress, levels: &Table<GcgLevelRow>, level: u32) -> bool;
/// Official `GCGBasic::onGMSetLevel`: the level needs its row and the bar empties; the old level.
pub fn set_level(progress: &mut GcgProgress, levels: &Table<GcgLevelRow>, level: u32)
    -> Option<u32>;
/// 034's `gcg level`: `set_level`, the level-up hooks only if it rose, then
/// `GCGGrowthLevelNotify`; false without a row.
pub fn gm_set_level(world: &mut World, player: Entity, uid: Uid, level: u32) -> bool;

pub enum StartTarget { Level { level_type: LevelType, level_id: GameId, config_id: u32 },
                       TavernCharacter { character_id: u32, level_id: GameId } }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StartError {
    #[error("card game is not open")] NotOpen,
    #[error("already in a duel")] InDuel,
    #[error("level {0:?} is locked")] Locked(GameId),
    #[error("boss level {0:?} is locked")] BossLocked(GameId),
    #[error("no valid current deck")] NoValidDeck,
    #[error("unknown level {0:?}")] UnknownLevel(GameId),
}

pub fn check_start(world: &World, player: Entity, target: &StartTarget, tables: &GcgTables)
    -> Result<DuelPlan, StartError>;

pub struct DuelPlan { pub business: BusinessType, pub game_id: GameId, pub deck: GcgDeck,
                      pub custom_params: Vec<u32>, pub dungeon_id: u32, pub point_id: u32 }

/// `CONST_VALUE_GCG_DUNGEON_ID`'s `DUNGEON_GCG` entry; 2163 and 2164 are replay and watch.
pub const DUEL_DUNGEON: DungeonId = DungeonId(2162);

/// Pure core of the settle; the caller applies the returned grants.
pub fn settle(ch: &mut GcgChallenges, tavern: &mut GcgTavern, settle: &GcgSettle,
    tables: &GcgTables) -> SettleResult;

pub struct SettleResult {
    pub newly_finished: Vec<ChallengeId>,
    pub rewards: Vec<RewardId>,              // GCGGameRewardExcelConfigData challengeRewardList
    pub unlocks: Vec<Unlock>,                // boss levels, world challenges, tavern levels
    pub proficiency: Vec<GcgCardId>,            // character cards that gain one point
}
```

`dungeon_id` is `DUEL_DUNGEON` for every duel kind. The 7.2 `CONST_VALUE_GCG_DUNGEON_ID` lists
2162, 2163 and 2164, where the official 3.4 `createAndEnterGCGDungeon` read a single id (2162);
the 7.2 dungeon rows type them `DUNGEON_GCG`, `DUNGEON_GCG_REPLAY` and `DUNGEON_GCG_WATCH`
(recovered 11-24-2026, pinned by a real-pack test), so every played duel loads 2162 and the other
two belong to replays and spectating, which this plan does not build.

Unlock rules read the tables' conditions: `GCGGameRewardExcelConfigData.condList` (`GCG_LEVEL` and
friends), `GCGBossLevelExcelConfigData.unlockCond`, `GCGCharacterLevelExcelConfigData`
`normalLevelList[].gcgLevel`, `GCGQuestLevelExcelConfigData.questId`. A condition type with no
implemented check keeps the level locked and logs once at `warn!` (agent). `challenge::is_unlocked`
is official `isLevelCanStart`: `GCG_LEVEL [level]` and `FINISH_LEVEL_CHALLENGE [level, count]`
(that many of the level's challenges finished); a cond short of its params fails, as official.
World challenges and bosses unlock as official `GCGLevelChallenge` (`unlock.rs`):
`tryUnlockWorldChallenge` adds every `GCGWorldLevelExcelConfigData` row whose `unlockCond` holds
(none, `GCG_LEVEL_UNLOCK_LEVEL` at or below the level, `GCG_LEVEL_UNLOCK_QUEST` once finished)
while 3307 is open; `tryUnlockBossChallenge` does the same for boss rows while 3306 is open, each
new boss taking its normal and hard levels that pass `isLevelCanStart`; `tryUnlockBossLevel`
reruns that level check for bosses already held. They run where official runs them: at login
(before the burst, which carries the result, so no notify), on a level-up, when 3307 or 3306
opens, when a parent quest a row unlocks on finishes, and after a win of a level that a world or
boss level's `FINISH_LEVEL_CHALLENGE` names (`GCGLevelSettleEvent`, before the watcher recount,
agent). A boss gained or grown mid-session sends `GCGBossChallengeUpdateNotify`; world unlocks
gained mid-session send `GCGWorldChallengeUnlockNotify` (7.2 5231) with the new ids, as official
`notifyWorldChallengeUnlock`, and only when something unlocked. Tavern characters and
their levels (`GcgTavern.characters`, official `GCGTavernChallenge::tryUnlockCharacter` and
`tryUnlockLevel`) are stage 2, built since in `tavern.rs` (`unlock_character`,
`unlock_levels`), and `GCG_FINISH_HARD_CHARACTER_CHALLENGE` counts them (`watchers.rs`).
The boss and hard character watchers count a level only once it is unlocked and has level data
(`GcgChallenges.finished` holds it, a win of a level with a reward row), as official
`getFinishSpecifiedDifficultyBossChallengeNum` and its character sibling ask `findLevelData`.
Proficiency follows official `PlayerGCGComp::settle`: only on a win and never with a fixed deck
(the game row's `cardGroupId`, read from the table since `GcgSettle` carries no card group,
agent); match, PvP and tavern wins always, the level kinds (business types 5 to 11) only on the
level's first win (`GcgChallenges.won`, official `recordLevelwin`), anything else never. Challenge judgement uses
`GCGChallengeExcelConfigData` (`type`, `progress`, `isAchieveFail`) against the settle's `stats`
(the `GcgDuelStats` message below); types with no mapping to a stat are left unfinished (agent).

Experience is the virtual item 146, as official: `PlayerItemComp::addVirtualItem` sends item 146 to
`PlayerGCGComp::addExp`, so exp arrives through ordinary reward grants. In 7.2, 254
`RewardExcelConfigData` rows carry item 146 (for example reward 4210004: 100 exp), 56 of them named
by `GCGGameRewardExcelConfigData.challengeRewardList`. This crate matches
`PlayerEventKind::ItemsObtained` for item 146 and calls `add_exp` with its count. A level's reward
(`GCGLevelExcelConfigData.rewardId`) is taken with `GCGGrowthLevelTakeRewardReq`, as official
`GCGBasic::takeLevelReward`: `level_reward(progress, levels, level) -> Result<RewardId, Retcode>`
refuses a level above the player's (`GCG_LEVEL_REWARD_LEVEL_ERROR`), a taken one
(`GCG_LEVEL_REWARD_ALREADY_TAKEN`), one without a row (`NOT_FOUND_CONFIG`) and a reward id 0
(`GCG_LEVEL_REWARD_NO_REWARD`), in that order; then the strict bag check (`check_grant`, reason
`GCG_LEVEL_REWARD`) answers its code, else the level is marked taken, the reward granted and
`GCGGrowthLevelRewardNotify` lists every taken level. The reply echoes the requested level either
way. Unit tests cover `level_reward` and the handler on the test harness; the claim screen is an
in-game check. Each
level gained calls `open_state::recheck(world, player, CondKind::GcgLevel)`; in `init_world` this
crate registers the `CondKind::GcgLevel` evaluator (param: level), a read of `GcgProgress.level`,
because `OpenStateConfigData` gates states 3301 and up on `OPEN_STATE_COND_GCG_LEVEL`. As
official `addExp`, no exp is added before the level's open state (3300) or at the max level,
neither sends `GCGGrowthLevelNotify`, and the bar is capped at what reaching it takes. Official
sends `GCGGrowthLevelNotify` only from `addExp`, a lock quest's level-up and the GM level; the
login burst carries `GCGBasicDataNotify` instead, and a level whose rewards hold no item 146 (the
tavern boss levels, such as 220101) moves no exp, so its win sends none. A level-up
runs its hooks (deck slots, world challenges and bosses, then the week, official `onGCGLevelUp`'s
order) before `GCGGrowthLevelNotify`, as official `addExp` and `onFinishParentQuestEvent` do. A
`GCGLevelLockExcelConfigData` row holds its `unlockLevel` until its `unlockMainQuestId` is once
finished (`tryLevelUp`); reaching a held level, or filling its bar,
is `ExpOverflow::AtLevelLock` and emits `GcgExpOverflowed { uid }`, which the seam turns into
`QuestTrigger::GcgExpOverflow` (official `tryAcceptQuestByCond(QUEST_COND_GCG_EXP_OVERFLOW)`).
The cond reads `params[0]` as a level through `is_exp_overflow`: below the player's level it
holds, above it not, at it when the bar is full. A lock main finishing
(`ParentQuestStateChanged`) reruns the level-up and notifies only on a change. A lock is
enforced only when its main's first step (lowest `order`) has accept data (`held_locks`, built
into `LevelLocks` at world init); any other lock is skipped and logged once at `info!`, so its
level rises as it did before the lock rows until that data lands. No 7.2 pack row accepts a lock
main yet, so all four 7.2 locks are skipped today: `079#quest-accept-data`.

### A duel, end to end

NPC duel (world, boss, character, quest, guide levels):

1. The 7.2 client first sends `GCGStartChallengeByCheckRewardReq` (7.2 834: `level_type` 8,
   `level_id` 9, `config_id` 13) and sends `GCGStartChallengeReq` (28796) only from the
   exceeded-items dialog its reply opens. Base gives it command 1775, 7.2 maps it to 834 (verified
   from the 7.2 client, 009). `duel::on_start_by_check_reward`, as official
   `onGCGStartChallengeByCheckRewardReq`: guide, break and quest levels start at once; level 0
   answers `FAIL`; any other level first checks each reward of its unfinished challenges
   (`challenge::unfinished_rewards`, official `getUnfinishedChallengeRewardIdSet`) with 055's
   `loose_exceeded` (official `checkFrontLooseGrantRewards` with its `FrontLooseCheckResult`, the
   same front-loose batch check as `check_loose`, with no exceed notify since the reply's dialog
   shows it). Every reward is checked: the refusals' items and stores add up into the reply's
   `exceeded_item_list` and `exceeded_item_type_list`, the last refusal's retcode answers
   `GCGStartChallengeByCheckRewardRsp` at once, and nothing starts. A reward id the pack lacks is
   skipped, as the settle skips it (agent). Otherwise it starts as below, answered by
   `GCGStartChallengeByCheckRewardRsp` in step 4.
   `GCGStartChallengeReq { level_id, config_id, level_type }` (or `GCGTCInviteReq` for a tavern
   character) starts without the reward check; both handlers are registered with `on_notify` and
   keep the `HandlerCtx` with the request as a `StartRequest`.
2. `check_start`. First the level kind's own gate, before the in-duel check that official
   `checkCanEnterGame` runs after it: a world level (official `startWorldLevel`) needs 3307 open
   (`OPEN_STATE_NOT_OPEN`), then its `GCGWorldLevelExcelConfigData` row in `world_unlocked` and a
   reward row whose `condList` holds (`GCG_WORLD_LEVEL_LOCKED`, a level without either is
   locked); a boss level (official `startBossLevel`) needs 3306 open, then the level in
   `boss_unlocked[config_id]` (`GCG_BOSS_LEVEL_LOCKED`, 12121); a guide level (official
   `startGuideLevel`) is the next one of its guide group, below. A refusal answers the start
   request's own reply with the retcode at once. Whether
   076 can play every card of the deck is multi's check: an unplayable deck comes back as the
   create reply's retcode (step 4).
3. Insert `GcgDuelLink { state: Creating, start: (ctx, request) }`, push intent `CreateDuel {
   uid, plan, player: DuelProfile }` (nickname, head avatar and costume; the plan's `GcgDeck`
   carries the back, field and faces). The game executor builds `GcgPlayerData` from them and
   calls `R.multi.gcg.duel.create`.
4. Reply ok: `duel::on_created` stores `GcgActiveDuel`, sets `Loading`, sends the reply's
   `GCGGameBriefDataNotify { is_new_game: true }`, answers the start request (retcode 0),
   then pushes `EnterDungeon { uid, dungeon_id, point_id }` (032). Reply error: remove the link,
   answer the request with the mapped retcode. Either answer echoes the request's `level_type`,
   `level_id` and `config_id`. Each player brief lists that seat's characters only, with their
   faces, as official `notifyGameInfo` walks the character zone; the 7.2 versus screen shows
   every card the brief lists, so a whole deck there drew the action cards too (human report).
5. The client loads the duel table and sends `GCGInitFinishReq`: answered at once with
   `GCGInitFinishRsp`; intent `ForwardDuelInit` publishes `R.multi.gcg.duel.init`. `Running`.
   Before it, the 7.2 client sends the empty `GCGDuelPrepareReq` (21398, an Open Shen name;
   3.4 has no such step) every 5 s after its `GCGAskDuelRsp` and stays on the VS screen's
   "Preparing..." until `GCGDuelPrepareRsp` (838) answers retcode 0; a non-zero retcode is its
   error 3005, no answer its error 3004. `duel::on_prepare` answers it at once: retcode 0 while a
   duel is active, `GCG_GAME_NOT_RUNNING` otherwise, as `GCGInitFinishReq` (agent).
   The 7.2 client sends `GCGInitFinishReq` only once the duel has left `START`. Its load
   coroutine (0x153D19680) asks, sends the prepare, builds the table, then waits (0x1478938C0).
   The waiter ends three ways: the phase reaches `DRAW`, so it asks again (21866) and sends
   28305; `START` allows nobody, so it ends without 28305 and leaves the table empty; or its
   timeout raises the failure dialog (0x14B647FF0). While loading, the duel manager's flag at
   +0x4B stays set, so the `START` phase object never marks itself done and the action queue
   (0x14C49CF00) holds every pushed phase change; only the `GCGAskDuelRsp` applier (0x14B643AA0)
   sets the phase directly (static, then traced: the flag stays 1 and a pushed `START` to `DRAW`
   waits at the queue head for good). So multi starts the duel at the first ask from a seated
   player: the snapshot is already at `REDRAW`, the waiter passes at once and 28305 follows
   (agent; the relog path loads the same way). The prepare and 28305 then only mark the seat
   ready, and `on_prepare` also does what `GCGInitFinishReq` does (`Running`,
   `ForwardDuelInit`). Before any start, multi's asked duel shows `START` allowing each player
   seat still loading, as official `GCGPhaseStart::onInit` allows both controllers and the AI's
   `setReady` at game start marks its own done. The opening packs carry no change to `START`
   (076), and the `FIRST_HAND` perform comes before the change to `DRAW`, as official.
6. `GCGAskDuelReq`: ctx queued in `pending_ask`; intent `AskDuel`; the reply's `GCGAskDuelRsp` is
   sent with `Outbox::respond_packet`. With no active duel it is answered `FAIL` at once, as
   official `onGCGAskDuelReq` answers when it cannot forward.
7. `GCGOperationReq { op, op_seq }`: `(op_seq, ctx)` queued; intent `ForwardDuelOperation`
   publishes `R.multi.gcg.duel.operate` with the request as a `GamePayload`.
8. `GcgPushNotify` reaches `duel::on_push(world, uid, packets)` in order. A `GCGOperationRsp`
   pops the matching `op_seq` and is sent with that ctx's `client_seq`; an unmatched one is
   dropped at `debug!`. Every other packet goes to `Recipient::Player(uid)` in arrival order.
9. The game-over pack arrives among the pushes; then multi's `GcgSettle` offline op arrives
   (`OfflineOpNotify`, or the next login). The game's offline op handler for
   `OfflineOpKind::GcgSettle` calls `duel::apply_settle`: `settle`, grants through 055, then
   `GCGLevelChallengeFinishNotify` (the level and the challenges this settle finished, none when
   it finished none; official `grantLevelChallengeReward` calls `notifyChallengeFinish`, for a week
   duel too), unlocks, proficiency, removes `GcgActiveDuel` and the link and sends
   `GCGSettleNotify`; then, on every
   settle, recounts the settle watcher kinds on a win (`GCG_WORLD_CHALLENGE_TOTAL_STAR_NUM`,
   `GCG_FINISH_*_CHALLENGE`) and calls `player_quest::trigger(QuestTrigger::GcgLevelSettle {
   level_id, won })` (official `GCGLevelSettleEvent`, which `QUEST_CONTENT_GCG_LEVEL_WIN` reads
   as `[level_id, 1 win or 2 loss]`), then reports `GCG_CHALLENGE_PROGRESS` (official
   `GCGChallengeProgressEvent`, every settle): a watcher whose param 0 is 1 moves only on a win,
   and adds the progress of each challenge its param 1 lists. A challenge's progress is
   `challenge::progress`, the settled controller's own counter for the challenge's type from
   `GcgSettle.stats` (multi's per-controller counters, field 9), the value official multi puts in
   that controller's `challenge_progress_map`; a type without a counter has no progress (agent:
   official multi tracks every challenge the start lists, these counters are what 076 keeps). As official `onOfflineOpExec`, a settle matches the active duel only on
   its `duel_id`, `verify_code` and business type together (multi reuses duel ids after a
   restart). A settle that does not match is still applied (rewards, unlocks, proficiency),
   since multi is the authority and the offline op queue makes it exactly once, and logged at
   `debug!`, but sends no `GCGSettleNotify` and keeps `GcgActiveDuel` and the link.
   The challenge rewards are granted under `GCG_CHALLENGE_FINISH` with official
   `grantLevelChallengeReward`'s item limit type: `GCG_REPEATABLE_CHALLENGE_REWARD` (3304) for a
   level some `GcgWeekLevel` row's `levelCondList` names (`isRepeatableLevel`), else
   `GCG_CHALLENGE_REWARD` (3303), by the settled level (`challenge::reward_limit`; 055).
   The forbidden challenges are official `getUnfinishedCanTakeRewardChallengeSet`'s exceeded
   set, built at the start as official `fillGCGDuelExtra`: `start_duel` puts each unfinished
   challenge of the level whose reward `loose_exceeded` refuses (a reward id the pack lacks is
   skipped, as in step 1) into `DuelPlan.forbid_finish_challenges`; the executor sends it as
   `GcgPlayerData.forbid_finish_challenges`, multi's seat keeps it (`SeatShow`, saved in
   `SeatBin`), shows it to that seat as `GCGDuel.forbid_finish_challenge_list` and returns it in
   the seat's `GcgSettle.forbid_finish_challenges`. `settle` finishes none of them, as official
   drops them from the progress map. `GCGSettleNotify` carries the set as
   `forbid_finish_challenge_list` and multi's `winner_controller` as `win_controller_id`, as
   official `PlayerGCGComp::settle`. A match seat has no level, so no forbidden challenges.
10. `GCGSettleOptionReq` (official `onGCGSettleOptionReq`): refused with
    `GCG_SETTLE_STILL_IN_DUEL` (12116) while a duel is active and `GCG_SETTLE_NOT_IN_DUNGEON`
    (12117) away from dungeon 2162, which the seam reads for the handler. `Exit` pushes this
    crate's `LeaveDungeon { uid }`, which 032 executes with 050's
    `quit(world, player, QuitReason::Client)`. `Restart` (official `restartLevel`) runs step 1
    again for the last level started (`GcgPreLevel`, official `recordPreLevelInfo`, recorded once
    its checks pass), with no start request to answer: the reply is the start's own retcode,
    `FAIL` with no level started. The created duel briefs and enters dungeon 2162 as in step 1;
    from inside it the seam's `EnterDungeon` runs 050's `enter_again`, a newly created copy as
    official's. Agent: with a co-op guest at the table that is refused, and the instance is reset
    in place (`restart` with `RestartReason::Reenter`). `Continue` is
    `GCG_UNSUPPORT_SETTLE_OPTION` (12118) but after a guide group level, where it starts the
    group's next level (official `continueGuideLevel`, below). `GcgPreLevel` is saved, as official does
    (`feature-gcg/pre-level`): a relog mid-duel comes back to the table. Official's
    `DUNGEON_RESULT_NONE` check is not built, as dungeon 2162 settles only when left, and 12116
    covers the running duel.

Card game guide (GCG-113, `guide.rs`, official `GCGLevelChallenge` guide calls). The 7.2
client's start after Diona's talk is `GCGStartChallengeByCheckRewardReq { level_type: GUIDE_GROUP,
config_id: <quest>, level_id: 0 }`; the continue is `GCGSettleOptionReq { OPT_CONTINUE }`, answered
by `GCGSettleOptionRsp` before the next duel's brief, as a restart.

- `guide::group_of_quest(&SubQuestRow) -> Option<u32>`: official keeps a quest list per
  `GCGGameGroupExcelConfigData` row (3.4: group 1, quest 7066505), a column the 7.2 client lacks.
  Client recovery: the group is the first `params[0]` of the quest's `GCG_GUIDE_PROGRESS` finish
  step (7.2 7066505: group 1, count 4), which gives the same pair. `StartView::quest` carries
  `config_id`'s sub quest. A quest with no such step takes the group whose level list holds the
  one level its won `QUEST_CONTENT_GCG_LEVEL_WIN` steps name (`guide::group_of_level`), as the
  pack tool's equal fallback for a stripped 7.2 row (agent, 12-05-2026): main 70526's 7052602
  (win 30105) is group 1's. 3.4 lists only 7066505, so official 3.4 refuses 7052602 with 12132.
  Its start plays group 1's current level like any listed quest's, so it is 30105 only once
  30101 to 30104 are won, and only that win finishes 7052602 and moves the group on.
- `guide::current_level(progress, tables, group) -> Option<GameId>`: official `getGuideLevel`,
  the group's `levelList[progress]`, none past the end. A start with level 0 plays it; a restart
  names its level, which must still be it; anything else is `GCG_QUEST_ID_ERROR` (12132). The
  quest must be running (`GCG_QUEST_NEED_UNFINISHED`, 12133); level conds and the reward check
  are skipped. `GcgPreLevel` records the level played, as official `startLevel` does.
- `guide::on_settle(progress, tables, level, won)`: official `onGuideLevelSettle`, a `GUIDE_GROUP`
  settle's win of the group's current level adds 1 to `GcgChallenges::guide_progress` (saved as
  `GcgGuideBin`). Player-quest's `GCG_GUIDE_PROGRESS` content sets the won level's place, so
  7066505 finishes on the fourth level, 30105.
- The guide games 30101 to 30105 set `isIgnoreRedraw` and `isIgnoreDeckShuffle`, and decks 30001
  and 30002 hold no action cards (3.4 too): the duel deals no redraw and keeps the deck order
  (076 "Phases and turns"), except that the pack clears 30105's redraw flag, as its tutorial waits for one.
  Their starting field cards and preset active characters are server-only
  (`079#gcg-game-opening-setup`).
- Continue starts the last guide level's quest with level 0. Agent: it runs the start's quest
  check too, where official `continueGuideLevel` does not; the quest only ends on the group's last
  win, after which there is no level to continue to.

Give up: `GiveUpDuel` (official `tryGiveUpGame`) is pushed where official 3.4 calls it, and multi
ends the duel with the give-up end reason and the settle follows as in step 9:

- a declined back (below);
- a start whose checks pass while a duel is active (official `startSingleGame`): the active duel
  is given up and forgotten, then the new one is created. The give up rides on `CreateDuel`, and
  the game sends the create only after multi answered it, as for an invite (below). Official `checkCanEnterGame` has no
  in-duel check; a start while a duel is still being created (a link, no active duel) is refused
  with `GCG_ALREADY_IN_DUEL` as before (agent: stands in for official's 10 s enter guard,
  `last_enter_game_time_`);
- the tavern owner leaving the tavern scene with a character invited, for anywhere but the card
  game dungeon (official `GCGTavernChallenge::onLeaveScene` then `onOwnerLeaveTavern`: the invite
  is cleared and a tavern duel given up). Built as `tavern::on_owner_leave_tavern`, called from
  the seam's `tavern.rs` on the owner's next scene entry after a `LeftScene` from the tavern
  (040's `LeftScene` carries no destination) unless that entry is into 2162;
- an accepted guest invite (official `startInviteDuel` then `startMultiGame`): once both
  players' enter checks pass, the host's active duel is given up, then the guest's
  (`invite::start_invite_duel`). The give ups ride on `CreateInviteDuel`, and the game sends the
  create only after multi answered each, so multi never sees a seat still in its old room. The
  invite's and the answer's enter checks are `duel::multi_enter_deck`: an active duel no longer
  refuses them, a duel still being created and a pick draft still do, as for a single start, and
  a player outside a player scene (official `isPlayerScene`: a world or room scene, so not at a
  duel table) is refused `GCG_NOT_IN_PLAYER_WORLD`, as in every `checkCanEnterGame`. Not built:
  the GM start, official's other `startMultiGame` caller;
- not built, by design: `GCGTavernChallenge::onGiveUp`. Its body is `onOwnerLeaveTavern`'s
  (clear the invite, give up a tavern duel), built as `tavern::on_owner_leave_tavern`, and
  nothing in the 3.4 sources calls it. A player's own concede from the duel menu is the client's
  give up inside the duel: multi ends it with the give-up end reason and the settle follows as
  in step 9 (GCG-90);
- a formed random match gives nothing up: official `checkCanMatch` has no duel check, and its
  match path (`onServerGCGMatchFinishNotify`, then `onServerGCGNewGameInfoNotify`) overwrites the
  game info without `tryGiveUpGame`. `check_can_match` still refuses a player in a duel (agent):
  without it, multi would refuse the formed match's create `GCG_ALREADY_IN_DUEL`, as an
  unfinished room keeps its player seated.

Relog mid-duel: `GcgActiveDuel` is saved. As official `onPostEnterSceneEvent` (`isInGame` and not
`isInGCGDungeon`, then `notifyGameInfo(false)`), each `EnteredScene` outside dungeon 2162, the
login's own included, sends `GCGGameBriefDataNotify { is_new_game: false }`
(`duel::brief_running_duel`, called by the game's `seam/tavern.rs`); the login burst carries no
brief, as official `notifyAllData`. In the burst, before `PlayerEnterSceneNotify`, the 7.2 client
offered the return prompt only for duels it had never sent `GCGInitFinishReq` for (L6-8 logs,
agent). On 7.2 the brief carries its game id and business type, but not `game_uid` or
`verify_code`, which are not recovered (009), and no players: multi fills them only on a back
(037). The client's
`GCGBackToDuelReq` is answered as official `onGCGBackToDuelReq`: with no active duel,
`GCG_BACK_DUEL_NO_GAME` (12130) at once (no 7.2 retcode number yet); otherwise it pushes
`BackToDuel` and multi re-binds the seat (037). As official, `is_back` false pushes `GiveUpDuel`,
removes `GcgActiveDuel` and `GcgDuelLink` at once (official resets its game info before any
answer) and sends an empty reply. Multi's
`GCG_BACK_DUEL_NO_GAME` clears `GcgActiveDuel`; otherwise the link is rebuilt `Running` and
`EnterDungeon` is pushed again (agent). Every forwarded back is answered, as official
`onServerGCGBackToDuelRsp`: `GCGBackToDuelRsp` with multi's retcode (`FAIL` when multi never
answered), after the `EnterDungeon` request on success; `BackToDuel` carries the request's
context for it. A reply for a duel that has since ended or been replaced is still answered but
rejoins nothing (agent). Not built: official's 12129 inside the duel dungeon, and its client data
version check (12142).

Quest levels, as official `GCGLevelChallenge::startQuestLevel`: the request's `config_id` is the
quest. The duel plays the quest's `GCGQuestLevelExcelConfigData` row's level, whatever `level_id`
the request names. Neither 3.4 nor 7.2 has a row for main 70526's 7052604 (Prince's duel, reached
through post-3.4 main 1025's global var 10006), and every row both hold equals its quest's
`QUEST_CONTENT_GCG_LEVEL_WIN` level. Official 3.4 refuses 7052604 with 12132, as its table lacks
the row; we infer the row for post-3.4 quests, as the pack tool's equal fallback for a missing 7.2
row (agent, 12-05-2026): a quest without a row plays the one level its won steps (`params[1]` 1)
name, unless a world, boss, character, weekly guest, other (event) level, guide group or PvE
challenge lists that level and the quest level table does not. So 7052604 plays 30111, while
7066511 (world 11001), 7066519 (guide 30101), 7052602 (guide 30105, played as a guide duel
instead) and 7321946 (other 50101) are refused. With no row and no such level the start answers
`GCG_QUEST_ID_ERROR` (12132). The checks run in official `startQuestLevel`'s order, which we keep:
the level (12132), then the enter checks (no duel, a valid deck unless the game has its own), then
the quest must be `Unfinished` (`GCG_QUEST_NEED_UNFINISHED`, 12133), so a quest the player does
not hold answers 12132 when it has no level and 12133 when it has one. No reward condition is
read, as official.

Tavern characters (`tavern.rs`), official `GCGTavernChallenge`:

```rust
/// Runtime only: official `GCGTavernInfo`; its duel flags go when the character is dismissed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcgTavernInvite { pub character_id: u32, pub level_id: GameId, pub point_id: u32,
    pub owner_in_duel: bool, pub last_duel_won: bool }
/// Official `getCharacterNpcSitPoint` (the seating's `inviteScenePoint`) for a session the gate
/// named an older version, 8 for "v72" or none; 0 before a seating.
pub fn sit_point(tavern: &GcgTavern, tables: &GcgTables,
    protocol: Option<&ProtocolVersion>) -> u32;
/// Official `findGCGCharacterNpcStandPoint`: `CONST_VALUE_GCG_TAVERN_POINT_ID`'s first value,
/// `"sit:stand,sit:stand"`, 0 for an unpaired sit point.
pub fn stand_point(values: &ConstValues, sit: u32) -> u32;
/// Official `onEnterTavern`, called by the seam before the scene builder's entry.
pub fn on_enter_tavern(world: &mut World, uid: Uid, owner: Entity);
/// Official `enterStateOwnerInDuel` and `enterStateOwnerLeaveDuel`, called by the seam.
pub fn on_owner_enter_duel(world: &mut World, player: Entity, uid: Uid);
pub fn on_owner_leave_duel(world: &mut World, player: Entity, uid: Uid);
/// Official `tryUnlockLevel`: normal levels at their `gcgLevel`, then the hard level, each only
/// once `isLevelCanStart` holds; true when the set grew.
pub fn unlock_levels(levels: &mut BTreeSet<GameId>, row: &GcgCharacterLevelRow, gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool) -> bool;
/// Official `tryUnlockAllCharacter`: every row without `isNeedUnlock` joins with its levels.
pub fn unlock_free(tavern: &mut GcgTavern, tables: &GcgTables, gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool) -> Vec<u32>;
/// Official `tryUnlockAllLevel`: the held characters whose level set grew.
pub fn unlock_all_levels(tavern: &mut GcgTavern, tables: &GcgTables, gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool) -> Vec<u32>;
```

- Login runs `unlock_free` and `unlock_all_levels` before the burst, which carries the result
  (official `onLogin`, before the level challenges'). A level-up (after the world and boss
  unlocks, before the week) and a win of a level a character level's `FINISH_LEVEL_CHALLENGE`
  names (official `isTavernChallengeUnlockLevel`, before the world and boss check) run
  `unlock_all_levels` and send `GCGTCTavernChallengeUpdateNotify` per grown character.
- `GCGTCInviteReq { character_id, level_id }` (7.2 8457, reply 5308), official `invite`, in its
  order: open states 3309 (`OPEN_STATE_GCG_TAVERN_SCENE_BUILDER`) and 3301
  (`OPEN_STATE_GCG_INVITE`), each `OPEN_STATE_NOT_OPEN`; the character row (`NOT_FOUND_CONFIG`);
  the condition quests (`GCG_TC_COND_QUEST`); the character unlock: a held one only reruns its
  levels with a notify, a new one with `isNeedUnlock` pays `costItemId` x `costCount`
  (`ITEM_COUNT_NOT_ENOUGH` short, reason `GCG_TAVERN_CHALLENGE_UNLOCK_CHARACTER`) and then joins
  with its levels and a `GCGTCTavernChallengeUpdateNotify`; the level in its set
  (`GCG_TC_LEVEL_LOCKED`); the enter checks for that level. Then `GcgTavernInvite` is set and the
  reply echoes `character_id`. The unlock pays before the last two checks, as official.
- A `CHARACTER` start (official `GCGTavernChallenge::startLevel`) needs the invite with
  `config_id` its character and `level_id` its level (`GCG_TC_NO_INVITE_DATA`), then the enter
  checks; no reward condition is read. Any other duel created clears the invite (official
  `afterSetGameInfo` calling `onEnterOtherGame`). The invite is not saved: official clears it at
  a fresh login anyway.
- Quests (built 11-30-2026, official 3.4): a row's `preQuestId` holds a character back from
  `tryUnlockAllCharacter` until the quest is finished, and its finish (`QuestStateChanged`,
  official `onQuestFinish`) brings every row waiting on it, a paid one without paying, with a
  `GCGTCTavernChallengeUpdateNotify` each. `GCGTCInviteReq` checks the cond quests after the row
  (`GCG_TC_COND_QUEST` while one runs), then, for a character not yet held, the pre quest
  (`GCG_TC_UNLOCK_CHARACTER_QUEST_NOT_FINISH`) before the payment. A cond quest starting
  dismisses the invited character unless its tavern duel runs (official `onQuestStart`,
  `onCondQuestStart`), and a `CHARACTER` start during one is refused with `GCG_TC_COND_QUEST`
  and dismisses it (official `startLevel`). No 3.4, 4.0 or 7.2 row carries either column, so
  today no character waits and none is busy (`079#gcg-tavern-character-quests`).
- The regulars' broadcast (built 11-30-2026): a change of a seated regular's cond quest, or of
  a cond quest of any of this week's guests (official `GCGWeekChallenge::onQuestStateChangeEvent`
  over its guests' `GCGWeekLevelExcelConfigData` rows), sends the tavern
  `GCGTavernNpcInfoNotify` again (official `onQuestStateChangeEvent`; agent: on any state change,
  official on one into or out of running, which every real change is). No regular or week guest
  row carries a cond quest either.
- `GCGTCTavernInfoNotify` (7.2 25517), official `fillTavernInfo`: the owner's chosen avatar
  (`avatar_id`, its current depot's energy skill element as `element_type`) and the invite's
  `character_id`, `level_id` and `point_id`, zeros without one. Sent as official: to a player
  entering the tavern scene (the owner's info, before the scene builder's entry), and broadcast
  (intent `BroadcastTavernInfo`, which the seam sends to everyone in the owner's tavern scene)
  together with the scene builder's `GCGTavernNpcInfoNotify` when the character sits (a
  successful invite: `point_id` the sit point, official `enterStateCharacterSit`), stands (a
  tavern duel's settle while invited: the stand point of the current seating's sit point,
  official `enterStateCharacterStand`) and leaves (any other duel created, official
  `clearTavernInfo`; only when one was invited).
- The notify's duel flags (7.2 `is_owner_in_duel` 10, `is_last_duel_win` 3), kept on the
  invite as official keeps them on `GCGTavernInfo`. `is_owner_in_duel` is set when the invited
  character's owner enters a scene of their own world while in the duel dungeon (official
  `onEnterScene` with `isInGCGDungeon`) and cleared when they leave the duel dungeon (official
  `onLeaveGCGDungeon`, which checks the tavern business type: only a tavern duel keeps the
  invite), each broadcasting the tavern info alone, no `GCGTavernNpcInfoNotify`; a sit clears it.
  `is_last_duel_win` is the tavern settle's result (official `enterStateCharacterStand`), kept
  when the character is invited again (official `enterStateCharacterSit` leaves it) and gone
  with the invite. Both only change while invited. Tests: the in-duel span and the last result
  through settles, a new invite and the dismissal; the seam's calls are an in-game check.
- The owner leaving the tavern (built 11-30-2026, official `onLeaveScene` and
  `onOwnerLeaveTavern`): the seam marks the owner's `LeftScene` of their own tavern and reads
  the destination at the next `EnteredScene`; anywhere but the duel table dismisses the
  invited character and gives up a running tavern duel. Not built: `onGiveUp`'s clear.
- Client recovery: 7.2's `CONST_VALUE_GCG_TAVERN_POINT_ID` is `["8:9", "8:10"]` (points 8 and
  10 sit, 9 stands, all far outside scene 1076's tavern), while every seating's
  `inviteScenePoint` is still 1 or 4 (3.4's const was `["1:2,4:5", "1:3,4:6"]`). Built as
  official over the 7.2 rows: the character sits on 1 or 4 and stands on point 0, since neither
  is paired, which the human confirmed (11-26-2026). Recovered (static, 11-27-2026): the 7.2
  tavern manager (the class whose `GCGTCTavernInfoNotify` handler is 0x1505DA040) parses
  `CONST_VALUE_GCG_TAVERN_POINT_ID` itself (0x1505CC160): the first value into sit:stand pairs,
  the second into sit:pairs. While the tavern
  info's `is_owner_in_duel` is set, its refresh (0x1512C5E70) places the owner's avatar at the
  point 0x1512C2DE0 returns for the last `GCGTavernNpcInfoNotify`'s `character_npc.scene_point_id`:
  the first-value pair holding that point as sit or stand, then the second-value pair with the
  same sit, whose other point (10) is a `GCGScenePointExcelConfigData` row giving the position and
  rotation. Over 7.2's `["8:9", "8:10"]` only a character on point 8 or 9 gets the owner shown at
  10; on 1 or 4 the lookup misses and the owner's avatar takes the default position. So the 7.2
  client expects the invited character on 8 (stand 9).
- The seat per protocol (built 12-01-2026, open question 3): `sit_point` reads the owner's
  `ProtocolVersion`, the gate's per-session version name that hide-and-seek's info shape already
  switches on. "v72", or no name (the gate's default manifest), seats the character on 8; any
  other name (an older client) keeps the seating's `inviteScenePoint` 1 or 4, as official. The
  settle's stand point stays official's lookup over `CONST_VALUE_GCG_TAVERN_POINT_ID`, which
  pairs 8 with 9 on 7.2 and leaves 1 and 4 unpaired (stand 0). In co-op the owner's version
  places the character for everyone in the tavern (agent pick: the invite holds one point, and
  every broadcast carries it). Tests: the sit point per version, a 7.2 invite on 8, a 7.2 settle
  on 9, the older invite and settle on the seating's points, and a pack test that the pack's
  `CONST_VALUE_GCG_TAVERN_POINT_ID` still pairs 8 with a stand point, so a pack that drops the
  pair fails it instead of standing the character on 0.
- The invitation board (group 201076001 config 1001, gadget 70350454) starts `GearStop`, which
  its gadget config makes uninteractable; the group's Lua sets it `Default` when step 7066518
  (main 70665) or 7052605 (main 70526) finishes, each of whose `finishExec` notifies that group.
  No server state opens it.

PvP guest invite (`invite.rs`), inside one co-op world, so no multi relay:

1. Host sends `GCGInviteGuestBattleReq { uid }` (official `GCGBasic::invite`, which reads no
   scene: no tavern check). In official order: the host's `OPEN_STATE_GCG_PVP` (3303,
   `OPEN_STATE_NOT_OPEN`); the guest is the host (`GCG_INVITE_TARGET_IS_SELF`); the host's enter
   checks; the guest is a player of the host's own big world (`GCG_INVITE_TARGET_NOT_IN_WORLD`,
   also when the host is a guest elsewhere, as official's `getMyPlayerWorld` holds no one else
   then); the guest's 3303 (`GCG_INVITE_TARGET_STATE_NOT_OPEN`); the guest's enter checks, a
   refusal reworded by official `transTargetRetcode` (`GCG_CUR_DECK_INVALID` becomes
   `GCG_INVITE_TARGET_CUR_DECK_INVALID`; the other rewordings name checks `enter_deck` does not
   run). The enter checks are `duel::multi_enter_deck` (a duel still being created, a player
   scene, a pick draft, the deck); an active duel is given up at the create instead (step 3,
   "Give up").
2. The host keeps `GcgGuestInvite { guest, invited_at }` (official `invite_uid_`, `invite_time_`;
   runtime only, replaced by the next invite) and the guest gets
   `GCGInviteBattleNotify { confirm_end_time }`, `invited_at` plus
   `CONST_VALUE_GCG_INVITE_TIME_EXPIRE` (30 in 7.2) in seconds; the reply echoes `uid` and carries
   the same `confirm_end_time`. No timer: official's apply checks the time itself.
   The invite bans, official `ban_invite_expire_time` on `GCGBasicBin`, saved as
   `GcgProgress::ban_invite_until`: after the host's 3303, a banned host is refused
   `GCG_BAN_INVITE` with the ban end as `punish_end_time`; after the guest's 3303, a banned guest
   `GCG_TARGET_BAN_INVITE`. Official sets the ban only through the `BanPlayerGCGPVPOp` offline
   op, which is not built, so nothing holds one yet. Not built: the feature switch (142, off by
   default).
3. `GCGApplyInviteBattleReq { is_agree }` (7.2 26351) from the guest, official
   `GCGBasic::inviteApply`, in order: the guest's 3303 (`OPEN_STATE_NOT_OPEN`); the guest's
   invite ban (`GCG_TARGET_BAN_INVITE`, the ban end as the reply's `punish_end_time`); the world
   owner's entity (`FAIL` without one); the owner's `GcgGuestInvite` names this guest
   (`GCG_APPLY_INVITE_NOT_ALLOW`) and now is at most `CONST_VALUE_GCG_INVITE_TIME_EXPIRE` plus
   2 s past `invited_at` (`GCG_APPLY_INVITE_TIMEOUT`, official `checkInviteData`). The invite is
   then cleared. Agreed: the guest's enter checks (a refusal answers the guest alone, the host
   hears nothing), then official `startInviteDuel`: the host's enter checks, the guest in the
   host's own big world (`GCG_INVITE_TARGET_NOT_IN_WORLD`), the guest's enter checks again, then
   official `startMultiGame`: the host's and then the guest's active duel are dropped, and
   both get a `Creating` link and intent `CreateInviteDuel { host, guest, game_id, host_seat,
   guest_seat, give_ups }`, the game giving each duel up in that order and creating after the
   last reply (game `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID`, seats as `MatchSeat`). The host
   gets `GCGApplyInviteBattleNotify { is_agree, retcode }` with `startInviteDuel`'s retcode (0
   for a decline), and the guest's reply carries the same retcode. The game calls
   `gcg.duel.create` with business `PVP` and both players, host first; the reply reaches each
   seat through `duel::on_invite_formed` (`on_match_formed` as `BusinessType::Pvp`; a failed
   create drops the `Creating` link). Both follow steps 4 to 10.

```rust
#[derive(Clone, Debug)]
pub struct CreateInviteDuel { pub host: Uid, pub guest: Uid, pub game_id: GameId,
                              pub host_seat: MatchSeat, pub guest_seat: MatchSeat }
pub(crate) fn on_apply_invite(world: &mut World, ctx: &HandlerCtx,
    req: GCGApplyInviteBattleReq) -> GCGApplyInviteBattleRsp;
pub fn on_invite_formed(world: &mut World, uid: Uid, duel: MatchDuel);
```

Tests: the apply steps above (accept, decline, no invite, expiry, guest ban, the guest's and the
host's enter refusals), both invite bans, the invite duel's begin and failed create, and the
game's two-seat create request. In-game: GCG-44's decline and accept check.

Random PvP matching (`BusinessType::Match`), as the official `PlayerGCGComp::checkCanMatch`,
`GCGBasic::onMatchConfirmRefuse` and the multiserver GCG match pool:

```rust
pub fn check_can_match(world: &World, player: Entity, match_id: u32, now: UnixMillis)
    -> Result<(), Retcode>;
pub fn on_match_refused(progress: &mut GcgProgress, punish: &[Duration], match_id: u32,
    now: UnixMillis);
```

1. `PlayerStartMatchReq { match_type: MATCH_TYPE_GCG, match_id }` reaches 071, which calls
   `check_can_match`, in order: open state `OPEN_STATE_GCG_MATCH` (3302, `OPEN_STATE_NOT_OPEN`);
   `ban_match_until` passed (`GCG_BAN_MATCH`); a `GCGMatchExcelConfigData` row for `match_id`
   (`FAIL`); that match's `punish_end` passed (`GCG_MATCH_IN_PUNISH`); then `check_start`'s
   enter-game checks with the current deck (valid deck, no duel). The player's MP setting is left
   alone, unlike the other match types.
2. 071 adds the player as a one-player unit to 037's GCG match pool; two units form a match,
   071 sends both `PlayerMatchSuccNotify` with `gcg_match_info`, and each answers
   `PlayerConfirmMatchReq`; 071 sends `PlayerGCGMatchConfirmNotify` for each agree.
3. Both agree: 037 creates the duel the way `gcg.duel.create` does (`BusinessType::Match`, game
   `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID`, both decks) and pushes `MatchTeamFormed` with its brief
   to each player's game; the game glue calls `duel::on_match_formed(world, uid, duel)`, and each
   player follows steps 4 to 10.
4. A refusal, or a confirm timeout naming the player (071 sends `PlayerGCGMatchDismissNotify` with
   `MATCH_CONFIRM_TIMEOUT`), reaches `on_match_refused` through the game glue: `refuse_count += 1`,
   and `punish_end = now + punish[min(old refuse_count, len - 1)]`. The punish list is the match
   row's `punishTimeList`; the 7.2 client's rows carry only `id`, so the list is server data
   (`079#gcg-match-punish-times`) and `game.gcg.match_punish_secs` stands in (default empty: no
   punishment, which is what the official code does for an empty list).

Built in `matching.rs` and the game's `multi/matching.rs`:

```rust
/// Official `checkCanMatch`; the seat multi keeps for the duel it creates once a team forms.
pub fn check_can_match(world: &World, player: Entity, match_id: u32) -> Result<MatchSeat, Retcode>;
pub struct MatchSeat { pub deck: GcgDeck, pub player: DuelProfile }
/// `game.gcg.match_punish_secs`, inserted by the game's world preset.
#[derive(Resource, Clone, Debug, Default)] pub struct MatchRules { pub punish: Vec<Duration> }
/// Official `onMatchConfirmRefuse` on one record; the caller checks the match row exists.
pub fn on_match_refused(progress: &mut GcgProgress, punish: &[Duration], match_id: u32,
    now: UnixMillis);
/// The world wrapper: the row (as official `getMatchData`), the rules and the clock.
pub fn refuse_match(world: &mut World, uid: Uid, match_id: u32);
/// The ban or punishment end `checkCanMatch` writes into the start answer for `retcode`.
pub fn refusal_end(progress: &GcgProgress, match_id: u32, retcode: Retcode) -> Option<UnixMillis>;
/// Multi's duel for a formed team: as `on_created` with `BusinessType::Match` and game 10.
pub fn duel::on_match_formed(world: &mut World, uid: Uid, duel: MatchDuel);
```

- The deck check runs with no level (official `GCGEnterCheckOption` zeroed), so the valid
  current deck, dressed as a duel deck, is the seat. The game's `StartMatch` executor runs
  `check_can_match` before `match.unit.add` and sends the seat as `GcgMatchDeck.deck` (an
  encoded `GcgPlayerData`, `ai_deck_id` 0); a refusal is `MultiReply::Failed(retcode)`. Before
  that, the game's 071 `CardGameCheck` hook runs `check_can_match` inside 071's `check_start`, so
  a refusal answers `PlayerStartMatchRsp` itself, with `refusal_end`'s ban end
  (`GCG_BAN_MATCH`) or the match's punishment end (`GCG_MATCH_IN_PUNISH`) as `punish_end_time`,
  as official `checkCanMatch` sets them. A game built without `feature-gcg` still answers every
  card game start `FAIL`.
- A `Dismissed` naming the player, or a `Removed`, with `Refused` or `ConfirmTimeout`, while the
  player's match is a card game one, calls `refuse_match` with its match id after 071's own
  handling. A `Formed` push carrying a duel calls `duel::on_match_formed` after 071's handling;
  a duel multi failed to create (non-zero retcode) is logged and dropped.

```proto
// added to crates/open-shen-transport/proto/offline_op.proto as oneof field 2 (015)
message GcgSettle {
  uint32 duel_id = 1;
  uint32 verify_code = 2;
  uint32 business_type = 3;        // GCGGameBusinessType
  uint32 game_id = 4;
  bool is_win = 5;
  uint32 end_reason = 6;           // GCGEndReason
  uint32 rounds = 7;
  repeated uint32 custom_params = 8;
  GcgDuelStats stats = 9;          // the settled player's stats, plain counters
  repeated uint32 character_cards = 10;   // the player's characters, for proficiency
  uint32 winner_controller = 11;   // GCGControllerValue; 0: nobody won
  repeated uint32 forbid_finish_challenges = 12;  // the seat's GcgPlayerData set, returned
}
```

`OfflineOpKind::GcgSettle = 2` in the game binary (015's rule: kind equals the oneof number).

### Intents and events

Intents pushed here, executed by the game (`src/open-shen-game/src/multi/gcg.rs`, through 036's
`ServerCalls`): `CreateDuel`, `ForwardDuelInit`, `AskDuel`, `ForwardDuelOperation`, `GiveUpDuel`,
`BackToDuel`. Each carries `uid` (`BackToDuel` the request's whole context, so the game answers
it); replies come back as plain calls on this crate:
`duel::on_created`, `duel::on_ask_reply`, `duel::on_back_reply`, `duel::on_push`,
`duel::apply_settle`, all `fn(&mut World, Uid, ...)` that drop at `debug!` when the uid is no
longer in the world. An ask, back or give-up reply whose `duel_id` and verify code no longer
match the player's `GcgActiveDuel` (settled meanwhile, or a newer duel) reaches only
`on_ask_reply`, which still answers the queued ask, or the back's `GCGBackToDuelRsp`.

Also pushed: 032's `EnterDungeon`, and this crate's own `LeaveDungeon` (a leaf-only intent lives
in the leaf; 032 executes it).

```rust
#[derive(Debug)] pub struct LeaveDungeon { pub uid: Uid }
impl Intent for LeaveDungeon {}
/// 032 turns it into `QuestTrigger::GcgExpOverflow`.
#[derive(Clone, Copy, Debug)] pub struct GcgExpOverflowed { pub uid: Uid }
impl Event for GcgExpOverflowed {}
```

Watchers and quests learn about duels, cards and levels through the `player_watcher::report`
and `player_quest::trigger` calls above; no other event is published, since 061 and 067 cannot
subscribe to a leaf. The card game watchers are leaf kinds (`watchers.rs`): each report recounts
through its refresh, as official `refreshWatcher` over the GCG components, so a watcher accepted
later starts at the current count. `GCG_OBTAIN_COIN` is not raised (official `GCGCoinEvent` is
never raised in 3.4); `GCG_FINISH_WEEK_CHALLENGE` adds one per finished weekly guest (Weekly
guests) and `GCG_CHALLENGE_PROGRESS` is reported on every settle (step 9), neither with a
refresh, as official.

Consumed: `PlayerEventKind::UseOpOnGain` (055), `QuestStateChanged` (058, re-checks quest-gated
unlocks).

### Packets

Handled (`on_request` unless noted, so the response follows its notifies):

| Request | Response and notifies |
|---|---|
| `GCGDSDeckSaveReq` | `GCGDSDeckSaveRsp`; `GCGDSDeckUpdateNotify` |
| `GCGDSDeckCodeReq` (7.2 27768) | `GCGDSDeckCodeRsp` (7.2 5218): success, the client's code echoed (agent) |
| `GCGDSImportDeckCodeReq` (7.2 7984) | `GCGDSImportDeckCodeRsp` (7.2 9237): success, the client's code echoed (agent) |
| `GCGDSDeleteDeckReq`, `GCGDSChangeCurDeckReq`, `GCGDSChangeDeckNameReq` | matching `Rsp`; `GCGDSCurDeckChangeNotify` on a current change |
| `GCGDSChangeCardFaceReq`, `GCGDSChangeCardBackReq`, `GCGDSChangeFieldReq` | matching `Rsp`; `GCGDSCardFaceUpdateNotify` |
| `GCGDSTakeCardProficiencyRewardReq` | item grant notifies, then `Rsp` |
| `GCGGrowthLevelTakeRewardReq` | item grant notifies, then `Rsp`; `GCGGrowthLevelRewardNotify` |
| `GCGStartChallengeByCheckRewardReq` (`on_notify`; base 1775, 7.2 834) | `GCGStartChallengeByCheckRewardRsp`: a refusal at once, else after multi, step 4 |
| `GCGStartChallengeReq`, `GCGTCInviteReq` (`on_notify`) | answered after multi, step 4 |
| `GCGInitFinishReq` | `GCGInitFinishRsp` |
| `GCGDuelPrepareReq` (7.2 21398) | `GCGDuelPrepareRsp` (7.2 838) at once; the duel init, step 5 |
| `GCGAskDuelReq`, `GCGBackToDuelReq` (`on_notify`) | multi's `GCGAskDuelRsp`, `GCGBackToDuelRsp`; a refusal at once |
| `GCGOperationReq` (`on_notify`) | multi's packs, then multi's `GCGOperationRsp` |
| `GCGSkillPreviewAskReq` (`on_notify`) | `GCGSkillPreviewAskRsp`; preview notify (076 stage 5) |
| `GCGSettleOptionReq`, `GCGClientSettleReq` | matching `Rsp` |
| `GCGInviteGuestBattleReq`, `GCGApplyInviteBattleReq` | matching `Rsp`; invite notifies |
| `GCGWorldPlayerGCGStateReq` | `GCGWorldPlayerGCGStateRsp` for every player in the world |
| `GCGResourceStateNotify` (client) | records `is_complete`; a duel needs it true (agent) |

Login burst (`login_notify` at rank 6800, the official GCG component's slot, so after 054's open
state notify; order taken from `PlayerGCGComp::notifyAllData`, checked in-game):
`GCGBasicDataNotify`, `GCGLevelChallengeNotify`, `GCGDSDataNotify`,
`GCGTCTavernChallengeDataNotify`, `GCGWeekChallengeInfoNotify` (stage 3). Neither
`GCGGameBriefDataNotify` (sent after the scene entry, see Relog mid-duel) nor
`GCGTavernNpcInfoNotify` is in it: official sends the latter on entering the tavern (Tavern
scene).

### Weekly guests (`week.rs`, stage 3)

Official `GCGWeekChallenge`, behind open state 3308 (`OPEN_STATE_GCG_WEEK_CHALLENGE`, Invokation
level 2 on 7.2). A guest is a `GCGWeekLevelExcelConfigData` row; its `id` is the packets'
`npc_id`.

```rust
pub struct WeekState { pub refreshed_at: UnixMillis, pub refresh_level: u32,
                       pub guests: Vec<WeekGuest> }      // in GcgTavern, saved with it
pub struct WeekGuest { pub id: u32, pub level_id: GameId, pub unlocked: bool }
pub struct WeekClock { pub now: UnixMillis, pub rules: DailyRules }
pub struct WeekInputs<'a> { pub tables: &'a GcgTables, pub gcg_level: u32, pub clock: WeekClock,
                            pub quests: &'a dyn Fn(QuestId) -> QuestState }

pub fn unlock_count(row: &GcgWeekRefreshRow, week_day: u32) -> usize;    // getUnlockNpcCount
pub fn unlock_time(row: &GcgWeekRefreshRow, index: usize, clock: WeekClock)
    -> Option<UnixMillis>;                                                 // getNpcUnlockTime
pub fn roll(row: &GcgWeekRefreshRow, inputs: &WeekInputs, rng: &mut WorldRng)
    -> Option<Vec<u32>>;                                                   // getRefreshNpcVec
pub fn append(guests: &mut Vec<WeekGuest>, row: &GcgWeekRefreshRow, inputs: &WeekInputs,
    rng: &mut WorldRng);                                                   // appendNpc
pub fn try_unlock(guests: &mut [WeekGuest], inputs: &WeekInputs) -> bool; // tryUnlockNpc
pub fn needs_refresh(week: &WeekState, clock: WeekClock) -> bool;         // isNeedRefresh
pub fn refresh(week: &mut WeekState, inputs: &WeekInputs, rng: &mut WorldRng) -> bool;
pub fn level_up(week: &mut WeekState, inputs: &WeekInputs, rng: &mut WorldRng) -> bool;
pub fn info_notify(week: &WeekState, tables: &GcgTables, gcg_level: u32, clock: WeekClock,
    npc_change: bool) -> GCGWeekChallengeInfoNotify;
```

- The refresh row is `GcgTables::week_refresh(level)`, the one with the highest `gcgLevel` at or
  below the level (official `getWeekRefreshExcelConfig`). A week runs Monday to Sunday from the
  daily reset. `CONST_VALUE_GCG_RELEASE_TIME` (December 2022) moves the start day only in the week
  of the card game's release, so the week starts on Monday (agent); the refresh days are
  `refreshDays` capped at 7 and `min(refresh days, week day) * dailyRefreshCount` guests are due.
- A roll picks one `npcRefreshList` plan by `weight`, then fills each refresh day with
  `dailyRefreshCount` guests, the first `characterNpcRefreshList[day]` of them (capped at the
  daily count) characters. A guest can come once the level reaches its `openGcgLevel` and its
  `openQuestId`, when set, is finished; it is busy while a `condQuestList` quest is running. Each
  pick is uniform (official weight 1) over the free guests of the wanted kind, then the free ones
  of the other kind, then the busy ones in the same order; a day stops at its first empty pick,
  and a roll with no weighted plan keeps last week's guests, as official. On 7.2, 27 guests carry
  an `openQuestId` of 101, 102, 103 or 201, none of them a quest; read as official 3.4 reads it,
  they would never come. The 7.2 client never reads the field (its row class has getters only
  for `id` and `npcId`), so what the values name is server data
  (`079#gcg-week-guest-open-conditions`): by the guests, 101 is Inazuma, 103 Natlan, 102 one
  Inazuma regular and 201 Tartaglia. Built (11-30-2026, equal fallback): an `openQuestId` no
  quest row holds reads as no gate (`WeekInputs::is_quest`), as official 4.0's rows of 108, 205
  and 212 carry no open quest; a real quest id still gates as official 3.4.
- A due guest unlocks with the level id of the highest `levelCondList` entry the player's level
  reaches (official `getWeekNpcLevelId`); without one it stays locked.
- Login with 3308 open refreshes when the last refresh is not in this week, unlocks, and sends
  `GCGWeekChallengeInfoNotify` in the burst after the tavern notify, `is_notify_npc_change` true
  when it refreshed (agent: official sends a second notify for the refresh). Opening 3308
  refreshes and notifies. A daily refresh refreshes in a new week and unlocks; any change is
  notified once with the flag true (agent: official may send two).
- A level up whose refresh row differs from the last refresh's records the level; when the new
  row's week holds more guests than the list, the missing ones are rolled (official `appendNpc`:
  kept guests stay and count against the plan's characters), else due guests unlock. Either
  change is notified with the flag true.
- The notify lists each guest with `unlock_time` the reset of its day (0 once due),
  `is_finished` (see Week duels), and `next_refresh_time` next Monday's reset.

Pinning a week (no official twin, a test hook behind 034's admin `gcg week <guest_id...>`):

```rust
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PinError { NotOpen, NoWeek(u32), NotAGuest(u32), Repeated(u32), TooMany { size: usize } }
/// A refresh to `ids`, in that order, in place of a roll.
pub fn pin(week: &mut WeekState, ids: &[u32], inputs: &WeekInputs) -> Result<(), PinError>;
/// `pin` on the player's week, then the daily refresh's notify, seating and broadcast;
/// answers the guests unlocked now.
pub fn pin_guests(world: &mut World, player: Entity, uid: Uid, ids: &[u32])
    -> Result<Vec<u32>, PinError>;
```

- Refused while 3308 is closed (`NotOpen`), without a refresh row for the level (`NoWeek`), for
  an id that is not a `GCGWeekLevelExcelConfigData` row (`NotAGuest`), an id given twice
  (`Repeated`) and more ids than the row's week holds (`TooMany`); fewer are kept, and a level up
  appends the rest as for any week. A guest's `openGcgLevel`, `openQuestId` and busy quests are
  not checked, so a guest no roll can bring (269's `openQuestId` 103) is reachable.
- Otherwise it is `refresh` with the ids in place of the roll: the finished guests' level
  challenges are dropped, the refresh time and level are stamped now, due guests unlock on their
  day as usual (the first `dailyRefreshCount` ids on Monday), and the notify goes out with
  `is_notify_npc_change` true. Nothing is pinned past the week: the next Monday's reset rolls.

A console test deck (official `onGMSetDeck` sets a whole deck only, deleting an invalid one),
behind 034's admin `gcg deck <char_id,char_id,char_id> [action_card_id...]`:

```rust
pub enum GmDeckError { NotOpen, NoSlot, CharacterCount(usize), RepeatedCharacter(u32),
    NotCharacter(u32), NotActionCard(u32), TooManyCards(usize), TooManyCopies(u32, usize),
    TalentWithoutCharacter(u32, u32), NotEnoughFillers(usize) }
/// The action cards: `named` as given, then fillers (owned ones first) up to the deck size.
pub fn build(sys: &GcgDeckSystem, characters: &[GcgCardId], named: &[GcgCardId],
    tables: &GcgTables, limits: &DeckLimits) -> Result<Vec<GcgCardId>, GmDeckError>;
/// Writes the deck on `slot`, makes it current and gives the copies it lacks; the new totals.
pub fn write(sys: &mut GcgDeckSystem, slot: DeckSlot, characters: Vec<GcgCardId>,
    cards: Vec<GcgCardId>, now: UnixMillis) -> Vec<(GcgCardId, u32)>;
pub fn set_deck(world: &mut World, player: Entity, uid: Uid, characters: &[u32], cards: &[u32])
    -> Result<DeckSet, GmDeckError>;
```

- The rules are the duel's (`is_valid`): exactly the limit's characters, at most the deck size of
  action cards, each at most the copy limit (lowered to the card's owned limit). On top, a named
  character may not repeat and a named talent (`GCGDeckCardExcelConfigData`
  `relatedCharacterId`) needs its character, as the client's deck builder asks.
- Fillers are deck cards with no related character that are equipment or supports
  (`GCG_CARD_MODIFY`, `GCG_CARD_ASSIST`): events are left out, as resonance and nation cards need
  two matching characters. Owned ones come first, then the lowest ids, each at its copy limit; a
  named card is never a filler.
- The slot is a fixed scratch slot, the highest unlocked one, overwritten each time (its back,
  field, name and creation time kept). The deck becomes current.
- Every copy the deck uses beyond the owned count is given (`GCGDSCardNumChangeNotify`, the card
  watchers). Then the save's watchers, `GCGDSDataNotify` again (so the client holds the new
  contents), `GCGDSDeckUpdateNotify` as after a save, and `GCGDSCurDeckChangeNotify` (official
  `setCurDeckId`) when the current deck moved.

A console duel start (no official twin), behind 034's admin `gcg duel <level_type> <level_id>
[config_id]`: `duel::start_by_console(world, player, uid, level_type, level_id, config_id)` runs
`on_start_by_check_reward` on the request a cat, board or guest would send, from a context with no
client sequence, so the reward, open state, unlock and deck checks all apply and a refusal answers
the client. `duel::boss_of_level(tables, level_id) -> Option<u32>` names the boss whose normal or
hard level it is, the `config_id` its cat sends.

Week duels, official `startWeekLevel` and `GCGWeekChallenge::onSettle`:

```rust
pub struct WeekGuest { /* as above */ pub finished_at: UnixMillis }   // official finish_time
/// The guest's gate; the duel's custom params `[npc_id, refresh secs, finish secs]` on success.
pub fn start_params(
    week: &WeekState,
    npc_id: u32,
    level_id: GameId,
    is_open: &dyn Fn(OpenStateId) -> bool,
) -> Result<Vec<u32>, StartError>;
pub enum WeekSettle { Current(usize), Stale { finished: bool }, Refused }
/// Which week a won settle's custom params name: this one's guest, a past week's, or neither.
pub fn settle_kind(week: &WeekState, level_id: GameId, custom_params: &[u32]) -> WeekSettle;
pub enum WeekFinish { ThisWeek, PastWeek }
pub struct WeekSettled { pub result: SettleResult, pub finished: Option<WeekFinish> }
/// Official `onSettle`, run by `apply_settle` for a week duel instead of `challenge::settle`.
pub fn settle(
    week: &mut WeekState,
    ch: &mut GcgChallenges,
    settle: &Settle,
    tables: &GcgTables,
    now: UnixMillis,
) -> WeekSettled;
/// The finished guests' levels, whose level challenges a refresh drops.
pub fn finished_levels(week: &WeekState) -> Vec<GameId>;
```

- A `WEEK` level start (`level_type` 2, `config_id` the guest's `npc_id`) needs 3309 then 3308
  open (`OPEN_STATE_NOT_OPEN`), the guest in this week's list (`GCG_WEEK_NPC_NOT_EXIST`), the
  request's level the guest's and the guest unlocked (`FAIL` for either), then the enter checks;
  no reward condition is read. A finished guest can be played again. The duel carries the custom
  params `[npc_id, refresh time, finish time]` in seconds, as official.
- A won week settle (business type 8) whose custom params hold all three: when the refresh time
  is this week's, the guest must match level, be unlocked and unfinished, else nothing is granted
  (`Refused`); its challenges settle as any level's, and once every challenge of the level is
  finished (official `isLevelChallengeAllFinished`: a non-empty finished set covering the
  level's reward rows) the guest's `finished_at` is set, `GCG_FINISH_WEEK_CHALLENGE` adds one
  and `GCGWeekChallengeInfoNotify` goes out with `is_notify_npc_change` false. A settle of an
  earlier week (`Stale`) whose finish time was 0 grants, adds one to the watcher when that
  finishes the level, and then drops the level's challenges; one whose finish time was set does
  neither, as official `onSettle`. A loss, or fewer than three params, finishes nothing.
  Proficiency is applied as for any settle.
- A refresh first drops the level challenges of every finished guest (official
  `refreshNpcInfo`'s `removeLevelData`), then sends `GCGLevelChallengeDeleteNotify` (7.2 4888)
  with those levels, sorted and once each, and nothing when no guest finished (official
  `notifyChallengeDelete`, `week::delete_notify`). A stale settle of an unfinished guest drops
  its level with no notify, as official.
- The notify's `is_finished` is `finished_at` set.

Unit tests cover every pure function above; the hooks and the notify reaching the client are
in-game checks. Not built: the GM start day.

The gauntlet progress bar (GCG-42, client recovery, static, 11-27-2026): 7.2's
`GCGWeekChallengeInfoNotify` carries two fields 3.4 lacks, a repeated `ItemParam` at 4 and a
`uint32` at 15. Its handler (0x1505CCC10) stores the refresh time, the `uint32`, each guest as a
state (2 when `is_finished`, 1 while `unlock_time` is set, else 0) and the item list in one block
of the card game manager, raises client event 1441 and runs the guest refresh (0x1505CF550,
which reads neither new field). Nothing is sent at 4 or 15.

Recovered (static, 11-27-2026): both are read by the card game handbook's weekly page
(`MonoGcgHandbookWeeklySubPage`, refreshed by 0x150B6CB20 and drawn by 0x150B6D160):
- Its challenge count (`_challengeProcessTxt`) is the guests in state 2 (finished) out of all the
  week's guests, so it counts `is_finished` and needs nothing new.
- Its progress bar (`_progressTxt`, `_progressMask`) takes the `GCGWeekRewardExcelConfigData` row
  with the highest `gcgLevel` at or below the `uint32` at 15 (a card game level), the first item
  of that row's list (Lucky Coins 107021 on every row), and shows the `count` of that item in the
  `ItemParam` list at 4 out of the item's `EIJJFPIGGEL` (the largest of its four counts, 2400 on
  the first row). The bar is the week's gain of that reward item against its weekly cap.
- 7.2's `GCGSettleNotify` carries the same pair under the same 7.2 names (a message at 13 holding
  the list at 2 and the `uint32` at 13), so a settle refreshes the bar too.
- Official 3.4 has no weekly reward cap: no `GCGWeekReward` table and no field to send. Filling
  the bar needs the server to count each week's card game reward items, which no plan designs
  (open question 2). Not built.

### Tavern scene (`scene.rs`, stage 3)

Official `GCGTavernSceneBuilder`: which regulars (`GCGSceneConstNpcExcelConfigData`) and week
guests sit at which `GCGScenePointExcelConfigData` point of the tavern (scene
`CONST_VALUE_GCG_TAVERN_SCENE_ID`, 1076), and which cat suite its group shows.

```rust
/// Saved in `GcgTavern`: official `GCGTavernSceneBuilderBin` without `last_refresh_game_time`.
pub struct TavernScene { pub distribution_id: u32,
                         pub regulars: BTreeMap<u32, u32> }   // regular id to its scene point
pub struct WeekGuest { /* as above */ pub scene_point: u32 }  // 0 while unseated, saved
/// Runtime only: official `last_refresh_time_`.
#[derive(Component)] pub struct GcgTavernRefreshed(pub UnixMillis);
pub enum Seat { Regular(u32), Guest(u32) }
pub struct SceneInputs<'a> { pub tables: &'a GcgTables, pub regular_count: usize,
                             pub quests: &'a dyn Fn(QuestId) -> QuestState }

pub fn pick_distribution(tables: &GcgTables, current: u32, rng: &mut WorldRng) -> Option<u32>;
pub fn pick_regulars(inputs: &SceneInputs, rng: &mut WorldRng) -> BTreeSet<u32>;
pub fn seat(points: Vec<u32>, seats: BTreeSet<Seat>, tables: &GcgTables, rng: &mut WorldRng)
    -> BTreeMap<Seat, u32>;
/// The cat suite of the new seating; `None` keeps the scene as it was.
pub fn refresh(tavern: &mut GcgTavern, inputs: &SceneInputs, rng: &mut WorldRng) -> Option<u32>;
pub fn seat_new_guests(week: &mut WeekState, scene: &TavernScene, tables: &GcgTables,
    rng: &mut WorldRng);
pub fn npc_notify(tavern: &GcgTavern, invite: Option<&GcgTavernInvite>, tables: &GcgTables,
    quests: &dyn Fn(QuestId) -> QuestState) -> GCGTavernNpcInfoNotify;
/// The duel's custom params `[npc_id]`.
pub fn const_start_params(scene: &TavernScene, npc_id: u32, level_id: GameId,
    tables: &GcgTables, is_open: &dyn Fn(OpenStateId) -> bool,
    can_start: &dyn Fn(GameId) -> bool) -> Result<Vec<u32>, StartError>;
/// What the seam reads of an entry: the scene's players, a return from the duel dungeon.
pub struct TavernEntry { pub players: usize, pub after_duel: bool,
                         pub owner_in_duel_dungeon: bool }
pub fn on_enter_tavern(world: &mut World, uid: Uid, owner: Entity, owner_uid: Uid,
    entry: TavernEntry);
pub fn reseat_and_broadcast(world: &mut World, owner: Entity, owner_uid: Uid);
```

- A refresh (official `refreshNpcInfo`, behind open state 3309) picks another seating than the
  current one (`getRandomDistributionId`: official weighs each row by its own id, the 3.4 row has
  no weight column), then `CONST_VALUE_GCG_TAVERN_CONST_NPC_COUNT` regulars (4 on 7.2): rows whose
  `preQuestId`, when set, is finished; the free ones (no `condQuestList` quest running) first,
  uniformly, then busy ones for the rest. Every week guest loses its point, and the regulars and
  the unlocked guests are seated over `basicScenePointList` then `extraScenePointList`: first each
  stand point goes to a guest whose `isUseStandScenePoint` is set, then every point left, in list
  order, to anyone left, each pick uniform. Who finds no point stays unseated. The regulars' map
  is replaced. The group `CONST_VALUE_GCG_TAVERN_GROUP_ID` of the tavern scene then hears
  `EVENT_GCG_TAVERN_SCENE_REFRESH` with `param1` the row's `catSuiteIndex` (official
  `notifyGroupRefreshSuite`, only when the group is loaded); the group's `V3_2/PubAnimal` module
  answers it with `RefreshGroup` to that suite. Intent `RefreshTavernCats { uid, suite }`, which
  the seam runs on the owner's tavern scene.
- Entering the tavern (official `onEnterScene`, the seam on 040's `EnteredScene`): the scene
  owner's builder refreshes when the entering player is the only one in the scene, did not last
  leave the duel dungeon (official `getLastDungeonId`; official `updateLastDungeonId` runs after
  every scene entry, so the mark counts for the next entry only), and the owner's
  `checkCanRefreshScene`
  holds: 12 s since the last refresh, no tavern character invited, the owner neither in the duel
  dungeon nor in a duel. Then the entering player gets the owner's `GCGTavernNpcInfoNotify`.
  `checkCanRefreshScene`'s game-time gate (`CONST_VALUE_GCG_TAVERN_REFRESH_INTERVAL` game hours
  since the last refresh) is not built: neither the 7.2 constant table nor the official 3.4 to
  4.0 server constants (type 517) carry it, so official reads 0 and never refuses
  (`079#gcg-tavern-refresh-interval`); GCG-38 is built as that (11-30-2026).
- Opening 3309 while someone is in the owner's tavern scene refreshes and broadcasts (official
  `onOpenStateChange`; the seam checks the scene).
- A week change that seats guests (official `tryUnlockNpc` calling
  `appendWeekNpcScenePointInfo`): every unlocked guest without a point takes one of the seating's
  points no regular or guest holds, by the same two passes; nothing before a first seating. The
  week's notifying changes (3308 opening, the daily refresh, a level up) also broadcast the
  notify (official `broadNpcInfo`) to everyone in the owner's tavern scene: intent
  `BroadcastTavernNpcs { uid, notify }`, which the seam sends.
- The notify (official `fillNpcInfo`, empty before 3309): each seated regular whose cond quests
  are not running with its point and `levelId` (7.2 field 9), each unlocked week guest whose cond
  quests are not running with its point and level (field 5), and always `character_npc` (field
  10, official `GCGTavernChallenge::fillNpcInfo`): the invite's character, level and point, zeros
  without one.
- A `CONST` level start (`level_type` 1, `config_id` the regular, official `startConstLevel`):
  3309 open (`OPEN_STATE_NOT_OPEN`), the regular seated, its row and its `levelId` the request's
  (`FAIL` for each, `StartError::RegularNotSeated`), the level able to start
  (`GCG_CONST_LEVEL_LOCKED`, 12131, `StartError::ConstLocked`), then the enter
  checks; the duel carries the custom params `[npc_id]`. Before this a regular's level read the
  level conds like a world level.
- Not built: the quest-state broadcast (official `onQuestStateChangeEvent` for a regular's cond
  quests): 7.2 regulars carry no quests (`079#gcg-tavern-character-quests` covers the
  characters'), and the GM refresh.

Unit tests cover the picks, the seating, the refresh, the seating of new guests, the notify, the
const start and the entry gate; the seam glue, the cats and the seats the client shows are
in-game checks.

7.2's `GCGWeekRefreshExcelConfigData` and `GCGSceneDistributionExcelConfigData` keys are
scrambled; 017 reads them through aliases, located by value against the 3.4 fields. No 7.2 client
class names any of these keys, so neither table is read by the client; the pairs the values
cannot tell apart are ordered by AstaPS-Resource's export of the same rows, which keeps both
tables' columns in the 3.4 declaration order (its value-located columns sit at their 3.4 places:
`refreshDays` second and `npcRefreshList` fourth; `catSuiteIndex` fourth and `inviteScenePoint`
fifth), as it does for `MatchNewRuleExcelConfigData` (037):

| 7.2 key | 3.4 name | Evidence |
|---|---|---|
| `FMNCGBOGHPH`, `CHJLNJAMCJA` | `npcRefreshList`, `characterNpcRefreshList` | the one list of plans and the per-day list inside it |
| `OMAPHBJEPNL` | `refreshDays` | 4 and 1, the length of each row's first plan list |
| `CIEAGKLCHJK`, `PPECGHPKAPM` | `gcgLevel`, `dailyRefreshCount` | equal on both rows (1 and 4); ordered by the 3.4 declaration order (`gcg_level` first, `daily_refresh_count` third) |
| `DIIMJDJDOEJ` | `inviteScenePoint` | 1 or 4, a sit point in the side room neither point list of the row uses |
| `JAIEDJNADAA` | `catSuiteIndex` | 1 or 2, the remaining number |
| `ANAMDHGNCEJ`, `PHMANODCJEL` | `basicScenePointList`, `extraScenePointList` | the 3.4 declaration order (`basic_scene_point_list` second, `extra_scene_point_list` third); the first holds only main-floor sit points, the second the side rooms and stand points |

### Activity duels from the 7.2 client (GCG-102 to GCG-104)

Official 3.4 has no arena, PvE activity or pick duel (human, 11-26-2026: design and build them
from the 7.2 client). Each is designed here from the 7.2 messages, the 7.2 tables of the pack and
the client's behaviour; a step whose command id, field or rule is not recovered stays dark, and
`docs/CHECKLIST.md` lists it as client recovery. Until a duel kind's entry request is built,
`GCGStartChallengeReq` keeps answering `FEATURE_CLOSED` for its level type (GCG-23).

**Arena (GCG-102, business type `ARENA`).** Data: `GCGArenaScheduleExcelConfigData` (106 rows,
`scheduleId` with `startTime` and `endTime`; the last runs to 2027-10-16, so the 7.2 data keeps
an arena open), `GCGArenaValueExcelConfigData` (one row: `matchId` 201 and five unnamed numbers,
10, 9, 120, 3 and 5), `GCGArenaIconExcelConfigData` (rank icons). What the 7.2 client sends: the
arena page's start step checks the chosen deck, sends `GCGSetArenaDeckReq` (7.2 22792:
`deck_id`, `schedule_id`), then `GCGStartArenaChallengeReq` (29268: `schedule_id`); both replies
carry the schedule's `GCGArenaScheduleDetailInfo`, and `GCGStartArenaChallengeRsp` (27846) sets
the page's in-challenge flag that `GCGCancelArenaChallengeRsp` (22671, after
`GCGCancelArenaChallengeReq` 24035) clears.
- Save: `GcgArenaCompBin` (part tag `feature-gcg/arena`): the schedule id it belongs to, the
  arena deck (a copy of the chosen deck's characters and cards with its name, so later deck edits
  do not change it), `is_in_challenge`, the current win and fail counts, the best win count, and
  one history entry per finished schedule (characters and win count per run, best win count).
  A part whose schedule has ended is moved to history on login, on the next request and at the
  schedule's edge: a wall timer (runtime only, armed on spawn at `next_change`, the nearest
  schedule start or close after now) rolls the part over and re-sends
  `GCGArenaScheduleBriefInfoNotify` to the online player when the schedule changed, as tower's
  schedule timer does. While an arena duel has yet to settle the roll over waits for it, so the
  duel counts on the run it was played in; its settle then rolls over and re-sends the brief. A
  duel given up or forgotten without a settle leaves the roll over to the next request or login
  (agent). A schedule seen again after a wall clock shift joins its history entry rather than
  adding a second one. A player who never used the arena gets no part saved: a new part holding
  only its schedule is not inserted (agent).
  Built (`arena.rs`, `model.rs`): `GcgArena { schedule_id, deck: Option<ArenaDeck>,
  in_challenge, wins, fails, best_wins, runs: Vec<ArenaRun>, history: Vec<ArenaHistory> }`,
  `ArenaDeck { name, characters, cards }`, `ArenaRun { deck, wins }` (a run keeps its cards too,
  for the history's deck detail), `ArenaHistory { schedule_id, best_wins, runs }`.
  `open_schedule(&GcgTables, TimeZone, now) -> Option<u32>`: the `GCGArenaScheduleExcelConfigData`
  row whose `startTime` to `endTime` (both wall clock in the region's zone, `endTime` its last
  second) holds now. `roll_over(&mut GcgArena, Option<u32>)`: a part of another schedule ends its
  running run, moves to `history` when it holds a run (agent: a schedule never played leaves no
  entry) and starts afresh on the open schedule.
- `GCGSetArenaDeckReq`: the schedule must be the open one, the player not in a challenge, the
  deck a saved deck that passes `deck.rs`'s rules; the copy is stored, `is_set` true.
  Retcodes (base `retcode.proto`): no open schedule `GCG_ARENA_SCHEDULE_INACTIVE`, another
  schedule `GCG_ARENA_SCHEDULE_NOT_MATCH`, in a run `GCG_ARENA_IN_CHALLENGE_CANNOT_SET_DECK`, no
  such deck or an invalid one `GCG_ARENA_DECK_INVALID`.
- `GCGStartArenaChallengeReq`: a set deck and no challenge running; sets `is_in_challenge` and
  zeroes the run's counts. The duels of a run are random PvP matches with the arena deck through
  071's GCG matching under `matchId` 201 (`check_can_match` reads the arena deck, not the current
  one). `GCGCancelArenaChallengeReq` ends the run as it stands.
  Retcodes: the schedule checks as the set; no deck `GCG_ARENA_DECK_NOT_SET`; a start in a run
  or a cancel outside one `FAIL`. A start in co-op (official `isInMpMode`) answers
  `GCG_ARENA_START_CHALLENGE_IN_MP_MODE` (12346; orchestrator assumption q251, pending the human:
  base `retcode.proto` carries it, official 3.4 has no arena to show where it is checked). A
  start or a cancel while an arena duel is active answers `FAIL` (agent), so a run never changes
  under the duel whose settle counts on it. Both replies carry the schedule detail. Not built:
  the run's duels (below).
- `GCGGetArenaScheduleInfoReq`: rolls over, then answers the open schedule's detail
  (`schedule_id`, the deck, `is_in_challenge`, the counts, `best_win_count`), or
  `GCG_ARENA_SCHEDULE_INACTIVE` with none open. `challenge_finish_info` and `look_back_info`
  stay empty, and so do the detail's `character_card_list` (7.2 2) and its two unplaced
  counts: what fills them is not recovered. The detail's `schedule_end_time` is the schedule
  row's `endTime` in unix seconds. Official 3.4 has no card game arena, so sending the end time
  as the row writes it is an agent pick; the 7.2 arena page counts down to it and reads 0 as
  "This event has finished" (client recovery under the 11-29 L29-7 entry). The start and cancel
  replies carry the same detail.
- Login: after the roll over, `GCGArenaScheduleBriefInfoNotify` with `cur_schedule_id` (0 with
  none open) and `is_in_challenge`; `end_schedule_id` stays 0, not recovered.
- History: `GCGGetArenaHistoryInfoReq` lists `history` oldest first, each with its schedule,
  best win count and one brief (characters, wins) per run; `honor_character_card_list` stays
  empty. `GCGGetArenaHistoryDeckDetailInfoReq` answers the run at `deck_index` (agent: the
  0-based index into that schedule's briefs) with its cards, characters and wins, or `FAIL`.
- `GCGGetArenaHonorCharacterInfoReq`: success with no characters, echoing the schedule (agent:
  an empty page rather than an unanswered request).
- Settle (`ARENA`): a win or a loss counts on the run; the run ends at the fail limit
  (`IJIPPEKAPHJ`, 3) or the win limit (`MGDDHIIPHBD`, 5, agent: the count the settle shows the
  wins against), and the best win count updates. `GCGSettleNotify.arena_settle` (7.2 512) carries
  the run's `cur_win_count` (3) and `cur_fail_count` (11).
  Client recovery (static, 11-27-2026): the settle page's arena list (0x14B5F28A0, items of
  `MonoGcgArenaSettleItem`) reads the settle model's `arena_settle` (model offset 0x30). Its first
  row formats the settle's `uint32` at 3 against the arena value row's `MGDDHIIPHBD`; its second
  row is a list of hearts as long as `IJIPPEKAPHJ`, whose item callback (0x14B5EA5D0) lights
  `IJIPPEKAPHJ` minus the settle's `uint32` at 11 and animates the next one, so 11 is the fail
  count and 3 the win count. 7.2's `GCGArenaScheduleDetailInfo` carries both under the same 7.2
  names, so its `cur_win_count` is 5 and `cur_fail_count` 4; its `last_get_win_count`,
  `last_get_fail_count` and `schedule_end_time` (7.2 12, 6 and 1) stay unplaced. Official 3.4 has
  no arena and never fills the settle, so nothing is sent until the arena is built.
  Built: `BusinessType::Arena` (15); `apply_settle` counts the active arena duel's settle (one
  that names another duel counts nothing) on a running run
  (`arena::count`: a win or a loss, the best win count, the run ended and kept for history at
  either limit, read from `GCGArenaValueExcelConfigData` row 1; a pack without the row never
  ends a run by count) and the matching duel's `GCGSettleNotify` carries `arena_settle`. A settle
  outside a run counts nothing. An arena win grants no proficiency (agent: not designed).
- Not designed further until recovered: the honour characters (`GCGDeckHonorCharacterInfoNotify`,
  `GCGGetArenaHonorCharacterInfoReq`) and the rank icons' thresholds.
- The run's duels (built 11-30-2026 on the neutral fallback): `GCGMatchExcelConfigData` has no
  row 201, so the arena match pool's size and level band are unknown
  (`079#gcg-arena-match-pool`), and which 7.2 request starts an arena match after
  `GCGStartArenaChallengeRsp` is not recovered (agent: `PlayerStartMatchReq` naming 201).
  Resources read the value row's `matchId` as an id-only match row, as the festivals' are.
  `matching::is_arena_match` names it; `check_can_match` then refuses co-op with
  `GCG_ARENA_START_CHALLENGE_IN_MP_MODE` as the run's start does (open question 4), needs a
  running run (`FAIL` without one) and no duel or draft, and seats the run's deck
  (`arena::run_deck`, no card back, field or faces) instead of the current deck. The game seam
  sends `GcgMatchDeck.business_type` `ARENA`, multi creates the team's duel with it (0 stays
  `MATCH`), and `on_match_formed` makes an `ARENA` brief an `Arena` duel, whose settle counts on
  the run. While the player starts, waits in or confirms match 201, a run start or cancel
  answers `GCG_IN_MATCH` (agent, as official `checkCanEnterGame` refuses a game while in a
  match), so the queued deck stays the run's (`matching::QueuedMatch`, set by the game). The
  pool is a plain two-player card game pool with no AI fallback: a lone player waits until
  multi's `[multi.match] host_timeout_ms` (an hour) or cancels.

**PvE activity (GCG-103, business type `PVE_ACTIVITY`).** Data: `ActivityGCGPVEExcelConfigData`
(45 challenges: `scheduleId`, `levelList` of three levels, each a `GCGGameExcelConfigData` id
with `gameType` `PVE` (`AI` for the 12 levels of challenges 1071, 1072, 1091 and 1092), its
`baseScore` and `GCG_PVE_TYPE_SIMPLE`/`NORMAL`/`HARD`, and two affix id lists),
`ActivityGCGPVEAffixExcelConfigData` (144 affixes: `GCG_AFFIX_SKILL` with a skill id as
`param`, `GCG_AFFIX_CHALLENGE` with a small number, each with a `score`),
`ActivityGCGPVEGeneralExcelConfigData` (`beginDay` per schedule), `ActivityGCGPVEScoreConfigData`
(medal thresholds), `ActivityGCGPVERewardConfigData` (watchers per challenge), and the
`GCG_PVE_INFINITE` and `GCG_PVE_PUZZLE` kinds' level, score and reward tables. The client sends
`GCGPVEStartGameReq` (7.2 330: `level_id`, `game_id`, `affix_list`) and reads the activity's
`GCGPVEDetailInfo` (`level_data_list`: level, game, best score, affixes; `is_gcg_pve_mode_open`).
`GCG_PVE_INFINITE` (5148) and `GCG_PVE_PUZZLE` (5152) are separate activities ("Endless Swarm and
puzzle stages" below).
- Start (built, 11-28-2026; official 3.4 has no PvE activity, so the shape is its
  `startSingleGame` with this design's checks): the game seam's `seam/gcg_pve.rs` finds the
  opening `NEW_ACTIVITY_GCG_PVE` record (`opening_of_type`, `NewActivityType::GcgPve` at its 7.2
  client code 3705) and hands its schedule to `duel::start_pve`, which runs
  `pve::plan_start` over `GcgTables::pve_challenges` (`ActivityGCGPVEExcelConfigData`, optional):
  - no opening activity: `ACTIVITY_CLOSE`; `level_id` not a challenge of the opening schedule
    (`scheduleId`), `game_id` not one of its `levelList` ids, an `affix_list` not one entry per
    affix list (`DBHGLFOFDIE`, two on every 7.2 row), or an entry neither 0 nor in its own
    slot's list: `FAIL` (agent: no PvE retcode in base); the checks run in that order;
  - then as a level start: a duel still being created `GCG_ALREADY_IN_DUEL`, an unknown game
    `GCG_GAME_ID_INVALID`, the valid current deck (`GCG_CUR_DECK_INVALID`); an active duel is
    given up first.
  - The duel is the game's (its enemy deck, `ruleId`) with business type `PVE_ACTIVITY` (14),
    created like a level start. It records no level to restart (`GcgPreLevel` is dropped), so
    a restart from the settle page answers `FAIL`.
  - No reply is sent: base gives `GCGPVEStartGameRsp` no command id and 7.2 maps none, so a
    refusal is only logged. A success reply does nothing on the 7.2 client (client recovery
    below), so only a refusal's toast waits on the id.
  - Client recovery (static, 11-28-2026): the start button (0x150488490) sends `level_id` from
    the shown challenge row (the field read beside its `scheduleId`, which also filters the tabs
    to the activity's schedule), `game_id` from the chosen `levelList` entry, and always two
    affixes, one from each of the row's lists, 0 for none chosen. That `level_id` is the row's
    `id` and the entry field its game id are read from offsets, not names; the in-game check
    settles them.
  - The skill affixes' HP is built (11-30-2026, see Affixes below); the challenge affix's
    in-duel challenge is not, as no duel shows in-duel challenges yet. The chosen challenge and
    affixes ride on the plan to the settle (below).
  - A 7.2 pack whose challenge rows lack `DBHGLFOFDIE` fails the load, as the arena value row's
    scrambled keys do; a 3.4 pack has no PvE table and loads it empty.
- The enemy side is a PvE monster side: the engine plans its intentions each round
  (076 "PvE intentions", built).
- Settle (built 11-28-2026). Official 3.4 has no PvE activity: no `GCGPVEActivitySettle`, and
  its `GCGSettleNotify` has no detail oneof, so the shape follows the 7.2 client (recovery
  below) and the plan's rule. On a win the score is the level's `baseScore` plus the chosen
  affixes' scores; `GCGSettleNotify.pve_activity_settle` (7.2 1481: `level_id` 3, `score_list`
  13, `is_new_record` 9) carries it and the level's best score is kept in the save.
  - The start's choice rides on `DuelPlan::pve` (`PveChoice { level_id, affixes }`, the
    challenge row id and the request's `affix_list`); the created duel keeps it as
    `GcgPve::running` (`PveDuel { duel_id, choice }`), saved, so a relog mid-duel keeps it.
  - `apply_settle` for a settle that ends the active duel (`pve::on_settle`) takes `running`
    when its duel id matches. A win sends `level_id` (the challenge id), `score_list` (the
    level's `baseScore` from the challenge's `levelList` entry of the settled game, then
    `ActivityGCGPVEAffixExcelConfigData.score` of each chosen affix in slot order, 0 entries
    skipped; an affix without a row scores 0, and so does a `GCG_AFFIX_CHALLENGE` affix whose
    `param` challenge `challenge::judge` does not finish on the settle's rounds, or that has no
    challenge row) and `is_new_record` when the list's sum beats `GcgPve::bests[level_id]`
    (agent: strictly greater, none read as 0, so a first win scoring more than 0 is a record); a
    record keeps the sum with the settled game and the chosen affixes. A settled game outside
    the challenge's `levelList` scores a base of 0 and logs it. A loss or a give up sends no
    detail and keeps the best (agent: official has none; the 7.2 page takes its plain layout
    without the detail). A settle of another duel leaves `running` alone; the next PvE start
    replaces it.
  - Save (agent): `GcgPveCompBin`, part tag `feature-gcg/pve`: `levels` (`level_id`,
    `max_score`, `game_id`, `affixes`, one per challenge as `GCGPVELevelDataInfo` holds them)
    and `running` (`duel_id`, `level_id`, `affixes`). It lives in feature-gcg, not in the
    activity record's `detail`, because the settle that reads the best for `is_new_record` runs
    in feature-gcg, which does not depend on feature-activity; a later `GCGPVEDetailInfo` reads
    it through the seam, game and affixes included. Each challenge id belongs to one schedule,
    so a new schedule starts with no best. A player who never started a PvE level saves no
    part.
  - Client recovery (static, 11-28-2026): the settle page's PvE layout (0x14B5EC7C0) reads the
    settle model's `GCGPVEActivitySettle`. `level_id` finds the `ActivityGCGPVEExcelConfigData`
    row by `id` (0x1517A30E0) for the subtitle, so it is the challenge id; the score list gets
    one row per `score_list` entry; the total shown is the sum of every entry; `is_new_record`
    switches the new record badge. The row callback (0x14B5EF5A0) labels row 0 with the
    `baseScore` of the table's level, found through the client's own level data for that
    challenge (0x1517A2E70, the activity's `GCGPVEDetailInfo` entry), and row i >= 1 with the
    i-th nonzero affix of that level data's `affix_list`, valued `score_list[i]` (a 0 shows a
    fixed text instead of a number, the missed challenge affix). With no level data the
    callback hides every row, row 0 included (0x141464FC0 with false), and the subtitle is set
    to the empty string, so only the total and the badge show. Without `pve_activity_settle`,
    past the activity's end, or with no activity info for the PvE activity at all
    (0x1517A0690), the page takes its plain layout (0x14B5EC0B0) with no score group.
  - Detail (built 11-29-2026, 062 "Card game PvE detail"): the `GCG_PVE` kind sends
    `GCGPVEDetailInfo` with one `GCGPVELevelDataInfo` per won challenge of its schedule
    (`pve::level_data` over `GcgPve::bests`: challenge id, the best's game, total and affix
    slots), read through 062's `GcgPveReads`, which the game seam installs, so feature-activity
    stays off feature-gcg. A new record calls `GcgPveHooks::best_kept` from `pve::on_settle`,
    which the seam fills to resend the opening record's info, so it reaches the client before
    `GCGSettleNotify`, as official sends its state notifies before the settle (the level
    challenges' `notifyChallengeFinish` already does, `apply_settle`). A record's page is so
    labelled by the record itself, a first win included. `is_gcg_pve_mode_open` is sent true:
    the 7.2 page's only reader passes it to a method whose native body ignores it, and 3.4's
    PvE switch is open by default (062).
  - Client recovery (static, 11-29-2026): the client finds a level entry by `level_id` (8) for a
    challenge (0x1517A2E70) and by `game_id` (11) back to its challenge (0x1517A2680); an entry
    is only looked up, so a challenge with no best simply has none. The settle page labels its
    rows from the entry of the settled challenge, which holds the best's affixes, so a win that
    is not a record and chose other affixes than the best labels its rows by the best's affixes.
    The row callback (0x14B5EF5A0) is bounds-safe: its scan for the (i-1)-th nonzero affix stops
    at the end of `affix_list`, the affix lookup (0x1517A08D0) answers null for the 0 it then
    holds, and the callback returns there. So a non-record win with more nonzero affixes than
    the best shows its extra rows with no affix name and no score text, and no exception; its
    `score_list[i]` read is bounds-checked too, against the settle's own list.
  - Score watchers (built 11-30-2026, agent pick): the 135
    `TRIGGER_GCG_PVE_MODE_SCROE_REACH` watchers (`ActivityGCGPVERewardConfigData`, params
    challenge id and score, progress 1) take one step when a won settle's kept best for the
    challenge reaches the score, as the crystal link level score watcher counts; how official
    counts them is not recovered (061 recovery order, `GCG_PVE_*`).
  - In-duel challenges (built 11-30-2026, official 3.4 `fillGCGChallengeData`,
    `GCGPlayerController::attachChallenge`, `GCGChallengeRoundNum`): a start's challenge affix
    rows go to multi as `GcgPlayerData.challenges` (id, type, progress); multi lists them in the
    seat's `GCGDuel.challenge_list` and, at each round change (official `onRoundChange` as the
    End Phase exits, so round 1 shows only in the list), sends a round challenge's
    `GCGChallengeUpdateNotify` with the new round as its progress, after the packs of that
    broadcast, each notify taking the seat's next server sequence (official `genServerSeq`).
    Other challenge types show 0 until the settle judges them; only PvE starts send a list, as
    level duels' own challenge list (official: the level's unfinished challenges with a
    takeable reward and the `GCG_CHALLENGE_PROGRESS` watchers' challenges) is not built.
- Affixes (7.2 tables and text map, 11-27-2026): a `GCG_AFFIX_CHALLENGE` affix's `param` is a
  `GCGChallengeExcelConfigData` id, 13 to 17, each `GCG_CHALLENGE_ROUND_NUM` with
  `isAchieveFail` and `progressShow` 3 to 7, matching its text "No more than N rounds"; the design
  (agent) adds it to the duel as one more challenge, failed once the round count reaches its
  progress. A
  `GCG_AFFIX_SKILL` affix's `param` (102001 to 102012) names a skill in no 7.2 table, client or
  `BinOutput/GCG`, with the text "+1 HP" to "+30 HP"; which side's characters gain the HP is
  server data (`079#gcg-pve-affix-skills`).
- Skill affix HP (built 11-30-2026, wiki and equal fallback): the Fandom wiki's PvE event pages
  let the player set "the health of opponents", so the AI side gains it; every AI character
  gains it on HP and max HP alike (agent: equal fallback). `pve::SKILL_HP` maps each skill to
  its text's amount (102001 to 102006: 1 to 6, 102008 to 102012: 10 to 30 in steps of 5), and
  `plan_start` sums the chosen skill affixes into `DuelPlan::ai_hp_bonus`. The game seam sends
  it as `CreateGcgDuelReq.ai_hp_bonus`, and multi sets the AI seat's `hp_override` to each
  character card's HP plus the bonus.
- Client recovery of `GCGPVEStartGameRsp` (static, 11-28-2026), not settled. 330's one sender is
  the activity module's start method (0x14ED4DF20: level, game and affix list); it sets no
  waiting state a reply would clear. Every retcode-only reply the card game module dispatches
  and 7.2 leaves unmapped only toasts its retcode: 8536, 27561, 29455 and 29971, beside the pick
  replies 21488 and 25599 and the replay reply 2093 (its handler names `GCG_REPLAY_EXPIRE`). The
  activity module's dispatcher (0x14ED85190) holds about 60 more unmapped retcode-only replies.
  Nothing static tells which one answers 330. No v72 dump entry or override in the protocol
  repository names `GCGPVEStartGameRsp`, and neither do the 6.5, 6.6 and 7.0 tables (12-02-2026),
  so it stays client recovery (081 lists it missing).
  Rechecked 12-03-2026 (r101), still not settled. 330's sender is called only from the hard mode
  page's start (`FEPLOHNIIEN`, 0x150488490), which sets no waiting state either, so the page
  awaits no reply: its notify handler (0x1504890F0) reacts only to client notify types 720 and
  727, each naming its activity, and to 1428 and 1430. Beside the replies its dispatcher calls,
  the activity module keeps 84 handlers of retcode-only replies whose 7.2 classes carry no
  command id (no cmd getter), such as 0x14ED4EB10 for `CPENGNNKEKA` (retcode at 1, base
  `GCGPVEStartGameRsp`'s layout), which only toasts the retcode; no code calls any of the 84. If
  the reply is one of those, the 7.2 client cannot receive it; nothing static tells.
  Live trace wanted: trace the card game module's packet dispatcher (`EFKFMKDLOLG.HPOPEGPLJIP`,
  0x1505D1CC0) and the activity module's (`FAADFHMCNDG.HGAPJLHBOGA`, 0x14ED85190) against the
  official server; press start on a card game PvE level and read the cmd id of the first
  packet either one receives after 330 goes out.
  Blocked 12-04-2026: the 7.2 client alone cannot tell the id, as nothing in it waits on the
  reply and every candidate only toasts; it stays unmapped (009 12-04).
- Not built: the affixes' effects (the skill affixes wait on server-only data).
  `GCGPVEStartGameRsp` has no 7.2 id (live trace above); it only matters for a refusal's toast.

**Endless Swarm and puzzle stages (GCG-103, activity types `GCG_PVE_INFINITE` 3803 and
`GCG_PVE_PUZZLE` 4003, business types 16 and 17).** Official 3.4 has neither; the 7.2 client and
the Fandom wiki ("The Forge Realm's Temper: Endless Swarm" and ": Game of Wits") give the shape.
Data: `ActivityGCGPVEInfiniteLevelExcelConfigData` (44 stages: `scheduleId`, the game id as
`FJDFELKKGJG`, three rule texts and an unplaced number `MIAEMIBMCNM`, 3 to 5),
`ActivityGCGPVEInfiniteMonsterScoreExcelConfigData` (per game id, an enemy character card and the
score its defeat earns, the wiki's "Points" column), `ActivityGCGPVEInfiniteScoreLevelExcelConfigData`
(medal thresholds 1000 to 4500), `ActivityGCGPVEInfiniteRewardExcelConfigData` (the stages'
`TRIGGER_GCG_PVE_INFINITE_SCROE_REACH` watchers: stage and score), and
`ActivityGCGPVEPuzzleLevelExcelConfigData` (37 stages: `scheduleId`, the game id as
`FJDFELKKGJG`, the enemy deck's characters then its reserve as `PKLBKIDOIFD`) with
`ActivityGCGPVEPuzzleRewardExcelConfigData` (one `TRIGGER_GCG_PVE_PUZZLE_WIN` watcher per stage,
param the stage). The enemy decks' reserve lineups sit in `GCGDeckExcelConfigData` under a
scrambled key, each with a repeat count.
- Client recovery (static, 12-01-2026), the 7.2 dump and, where named, its single-file export:
  - `GCGLevelType` adds `GCG_LEVEL_PVE_INFINITE` (12) and `GCG_LEVEL_PVE_PUZZLE` (13), and the
    export's `GCGGameBusinessType` adds `GCG_GAME_ACTIVITY_PVE_INFINITE` (16), `_PUZZLE` (17) and
    `_AUTO_BATTLE_CARD` (18); base has them since 12-01-2026 (009, `GCG_LEVEL_TYPE_PVE_INFINITE`,
    `GCG_GAME_BUSINESS_TYPE_ACTIVITY_PVE_INFINITE` and the rest).
  - The activity detail is `gcg_pve_infinite_info` (7.2 1059: a `uint32` to `uint32` map at 4 and
    `is_gcg_pve_mode_open` at 13) and `gcg_pve_puzzle_info` (7.2 1374: a `uint32` list at 12 and
    `is_gcg_pve_mode_open` at 9). That the list holds the won stages is an agent reading of the
    tables. The map is stage id to best score: the Endless Swarm page's reader (0x14CDAEFE0)
    looks a stage's row id up in it and shows the value as the stage's best (12-04-2026).
  - The export gives `GCGSettleNotify` `pve_infinite_activity_settle` (7.2 188,
    `GCGPveInfiniteActivitySettle`: `level_id` 7, `score` 13, `is_new_record` 12), not yet
    checked against the client (009 Tasks).
  - Neither kind starts through `GCGPVEStartGameReq`: 330's one sender (0x14ED4DF20) has one
    caller, the `GCG_PVE` start button. The level start (`EFKFMKDLOLG.PGOGLLEJNBO`, 0x1505D6480,
    which sends `GCGStartChallengeByCheckRewardReq` and, through its closure, `GCGStartChallengeReq`)
    has five static callers, passing level types 4, 5, 8 and a table of 1, 2, 3, 6 and 9; none
    passes 12 or 13, and `GCGStartChallengeReq` is built only from the check reward reply's
    closures.
  - Each kind has its own start (12-04-2026): the Endless Swarm main page's start (0x151B1C700)
    sends 23044 (sender 0x14ED2C1D0), the puzzle main page's (0x1488BE9E0) sends 20762 (sender
    0x151D971D0), each with only the picked stage's level row id, a `uint32` at 2 and at 6. Base
    names them `GCGPVEInfiniteStartGameReq` and `GCGPVEPuzzleStartGameReq` (2103 and 2104,
    guessed). No reply is identified: the retcode and level id shaped candidates (2459, 27932,
    1176, 5385, 25765, 4622) have toast-only handlers in the activity module.
  - `is_gcg_pve_mode_open` (12-04-2026): the `GCG_PVE` hard page's view setup reads the
    detail's flag through 0x1517A1450 (true when it is unset) and passes it to the page's "activity
    ended" setter (0x1519D4CC0), whose native body ignores its argument and reads the page's own
    field; none of the Endless Swarm detail getter's four callers reads its flag. The puzzle
    detail's readers are not traced. Sending all three true is safe.
- Start (built 12-01-2026 on the banked q368 rule, then 12-04-2026 on the recovered requests):
  `GCGPVEInfiniteStartGameReq` or `GCGPVEPuzzleStartGameReq` (`duel::on_start_infinite`,
  `duel::on_start_puzzle`), unanswered, or `GCGStartChallengeReq` with level type 12 or 13 and
  `level_id` the stage id, answered. Each becomes a pre-level of the kind's level type, and
  `create_level` hands it to `pve::plan_stage` instead of `plan_start`: the opening activity of
  the kind (`GcgPveHooks::opening_schedule`, which the game seam fills from `opening_of_type`)
  else `ACTIVITY_CLOSE`; a stage of another schedule or none `FAIL`; then a duel being created
  `GCG_ALREADY_IN_DUEL`, an unknown game `GCG_GAME_ID_INVALID` and the deck checks of a level
  start. The duel is the stage's game with business type `PveInfinite` (16) or `PvePuzzle` (17),
  kept as the level to restart; only the `GCGStartChallengeReq` start is answered, with
  `GCGStartChallengeRsp` (7.2 20162), and a refused stage page start is only logged. The stage
  rides on `DuelPlan::pve` (no affixes) into `GcgPve::running`, as a `GCG_PVE` start's does.
  `GCGStartChallengeByCheckRewardReq` with level type 12 or 13 skips the reward check, as its
  level id is a stage id and not a game's.
- Reward watchers (built 12-01-2026, agent pick; official 3.4 has none of the three kinds): the
  7.2 activity rows of 5143, 5148 and 5152 list only their last schedule's reward watchers, so a
  `GCG_PVE`, `GCG_PVE_INFINITE` or `GCG_PVE_PUZZLE` record registers, lists and removes its own
  schedule's instead (feature-activity `record_watchers`): the watchers of
  `ActivityGCGPVERewardConfigData`, `ActivityGCGPVEInfiniteRewardExcelConfigData` or
  `ActivityGCGPVEPuzzleRewardExcelConfigData` whose challenge or stage is on the record's
  schedule. `ActivityIndex` maps every one of them to its activity. A schedule with no reward
  row, or a pack without the tables, keeps the row's watchers.
- Settle (built 12-01-2026): multi lists the other seat's characters defeated at the end
  (`GcgSettle.defeated_opponent_cards`, a card per defeated character), and the game's `Settle`
  carries them.
  - Endless Swarm (`pve::on_infinite_settle`): the score is each defeated card's monster score row
    for the settled game, a card without a row scoring 0, so the wiki's "points based on the
    number of opponents defeated". Every end of the running duel scores, a loss or a give up
    included (agent pick: the stage ends at its round limit, not with a win). The stage keeps its
    best (`GcgPve::infinite_bests`; an end with no defeat keeps none until the stage has one, so
    an unplayed stage stays unlisted), and the best goes to its
    `TRIGGER_GCG_PVE_INFINITE_SCROE_REACH` watchers as the `GCG_PVE` score does (param 0 the
    stage, param 1 the score; agent pick, not recovered).
  - Puzzle (`pve::on_puzzle_settle`): a win keeps the stage (`GcgPve::puzzles_won`) and steps its
    `TRIGGER_GCG_PVE_PUZZLE_WIN` watchers whose param 0 is the stage (agent pick); a loss keeps
    nothing.
  - Save: `GcgPveCompBin` gains `infinite_bests` (stage, best) and `puzzles_won`.
- Details and settle (built 12-01-2026, on the base messages 009 added that day):
  - An Endless Swarm end builds `pve_infinite_activity_settle`: the stage as `level_id`, the
    run's score, and `is_new_record` when the score beats the stage's kept best (none counts as
    0, so a first run scoring 0 is no record). Every end of the running stage duel builds it, as
    every end scores (agent pick). `GCGSettleNotify` carries it at 7.2 188, whose numbers and
    types were checked against the client; which uint32 is the score is the export's naming (009,
    12-01-2026). A puzzle settle carries no detail; 7.2 has none for it.
  - Every Endless Swarm settle names the player's own seat in `win_controller_id` (multi's
    `shown_winner`, 12-06-2026), while `is_win` and everything a win feeds stay the duel's: the
    7.2 settle page (0x14B5F0D80) opens its Endless Swarm layout, score and record badge only
    when `win_controller_id` is the player's (the notify handler 0x1510217B0 sets the page's win
    flag from it alone, never from `is_win`), so a give up or a round limit end showed a plain
    Defeat (C-35). A settle for a room that cannot be replayed after a multi restart names the
    player too. Agent pick: how official names the winner of a run end is not recovered.
  - The duel's `GCGMsgGameOver` names the same seat in an Endless Swarm duel, live and in an
    ask's history, so the table's end and the settle page agree. The 7.2 client reads its
    `win_controller_id` (field 4) in two message readers of its own (0x14C855580, 0x1502A45C0)
    besides the settle page's flag; which view draws from them is not recovered.
  - The `GCG_PVE_INFINITE` record's detail is `gcg_pve_infinite_info`: each kept best of a stage
    on the record's schedule (`level_best_score_map`, stage id to best), and the
    `GCG_PVE_PUZZLE` record's is `gcg_pve_puzzle_info`: each won stage on its schedule
    (`passed_level_list`). Both send `is_gcg_pve_mode_open` true, as `GCG_PVE`'s does. The map is
    read by the 7.2 page as above; the list is the agent reading; the field names are guessed (009).
  - A new Endless Swarm best or a puzzle stage's first win resends that kind's opening record
    before the settle (`GcgPveHooks::best_kept` now names the kind), as a `GCG_PVE` best does.
- Known limits:
  - A stage start while a stage duel runs gives the old duel up and creates the new one. If the
    new duel's creation lands before the old give-up's settle, `GcgPve::running` names the new
    duel and the old run scores nothing, as with a `GCG_PVE` start (ordering not verified).
  - A game binary from before these fields drops `GcgPveCompBin` fields 3 and 4 on its resave,
    so a downgrade loses the Endless Swarm bests and won puzzles; the save still loads.
- Endless Swarm duel rules (built 12-02-2026; the shape is the wiki's "Defeat as many opponents
  as possible within the Round limit" and its reserve lineups, the reserve itself official 3.4's
  waiting zone):
  - Reserve lineup: `GCGDeckExcelConfigData`'s `initHpList` (`GcgDeckRow::reserve`) holds the
    enemy deck's reserve as `{id, condCount}` entries in the wiki's reserve order (stage 1001's
    3201, 3406, 3202, 3204, 3404 against the wiki's Hydro Abyss Mage, Electro Slime, Hydro
    Samachurl, Hydro Slime, Electro Abyss Mage); it is official 3.4's deck
    `waiting_character_list` (`GCGWaitingCharacterInfo`: card id and `cond_count`). Multi gives
    every AI seat its deck's list (`SeatSetup::reserve`, padding entries dropped), whatever the
    business type (below). As official `GCGField::processWaitingCharacter`, once a side's
    defeats are processed its front entry enters while the side has `cond_count` or fewer living
    characters, each entered card counting as living, so one pass can bring several: deck
    12302's counts 0, 1, 2 and 3 bring all four cards at once when its lineup falls. Each entry
    enters once, in order, and nothing repeats. Every Endless Swarm row's count is its active
    lineup less one, so each defeat brings in one card: stage 1001 has 4 active and 5 reserve
    characters, the wiki's "9", and stages 1002 and 1094 (one active character, no count) bring
    the next card only once their lone character falls. The wiki's "repeats" for those has no
    official counterpart: 3.4 has no repeating waiting zone.
  - Defeat and removal (built 12-03-2026), as official 3.4 `GCGGameMode::onCardDie`: every
    defeated character of one pass sends its `GCGMsgCharDie` first; then each side's defeated
    characters whose `GCGCharExcelConfigData` row sets `isRemoveAfterDie` (every reserve deck's
    characters but deck 100's 2201; `CharacterDef::remove_after_die`) leave the character zone
    in one `GCGMsgRemoveCards` (reason `REMOVE_AFTER_DIE`), controller 1's then 2's. A removed
    active character leaves the side with none on stage (on-stage guid 0) until its pick; the
    turn order goes on from the next survivor, as official `onDelCard` recalculates it.
  - Entry timing: when no active character fell in the pass, both sides' reserves are processed
    at once, the first fallen side's first, as official `onCardDie`. When one did, the die select
    comes first: a side left with no living character takes its entries before its pick (official
    `GCGPhaseDie::onInit`), and once every pick is made both sides' reserves are processed, the
    first fallen side's first (official `GCGActionWaitingCharacter`), so a picked character can
    never be a card that joined in the same pass. A side that still has no living character after
    its entries loses.
  - As official 3.4 `GCGCharacterZone::addNewCharacter`, each entering card is a new character
    card at full HP, placed just before the first card of the side's turn order (the active
    character, or after a removed active's pick the picked one), so last in its turn order, or
    last in the zone when that card holds the first slot. Each sends `GCGMsgNewCard` and
    `GCGMsgAddCards` (character zone, its slot as `pos`, reason `DEFAULT`). The zone holds at most
    official's four cards (`GCGRule::character_zone_max_size`), defeated cards still in it
    counted: the entry that finds it full leaves the waiting zone without joining and ends the
    pass, as official `checkCanAdd` makes `addNewCharacter` fail. Once every card of the pass
    has joined, each gets the Heated Battle Mode's character statuses (agent pick: official 3.4
    has no such mode, and its setup places them after every character), their `AddCharacter`
    triggers are queued, as official `triggerAllNewAddCharacters` queues a trigger action (many
    reserve monsters create their starting status there), and `GCGMsgWaitingListChange` (7.2
    315) carries the side's popped count, a dropped entry included; a pass where nothing joined
    sends none. An `ActiveOrChosen` status held for a fallen active one goes to the pick. A side
    whose characters are all defeated loses only once its reserve is spent, as official
    `onCardDie`; no card enters in a skill preview or once the other side has lost.
  - A reserve card that joins a monster seat (world level 115's game 15302) plans as its side's
    next turn opens, with the virtual dice the round's plan left, and like any other character
    from the next round on (076 "PvE intentions").
  - The 7.2 `GCGPlayerField.waiting_list` (12, `GCGWaitingCharacter` card id 9 and
    `cond_count` 11) carries each side's whole reserve in `GCGAskDuelRsp`'s duel; 7.2 has no
    `cur_waiting_index`, so the entered count reaches the client only through
    `GCGMsgWaitingListChange`. How the 7.2 client shows the reserve and an entry is not
    recovered (client recovery: a runtime read of the duel page's waiting list). Static, 12-06:
    the duel load (0x14F5BFFD0) hands the list to the side's setter (0x14D2386B0), which keeps
    it as pairs of uint32 in the side's list at 0x38; the duel's PVE info panel
    (`MonoGcgUIActiveProxyPveInfo`) has a reinforcement tip (`PveTipsReinforce`) beside its wave,
    round and score tips, driven by the proxy's declared values, not traced to that list.
  - Every AI deck (built 12-03-2026): official 3.4 `GCGGameMode::initController` runs
    `initCardGroup` for any seat with a deck id, and it adds every `waiting_character_list` entry
    to the side's waiting zone whatever the business type. Multi does the same for the AI seat's
    deck (the game's enemy deck or the request's `ai_deck`); a drafted AI seat and a player seat
    carry no deck id, so they have no reserve. 78 decks of the 7.2 pack carry entries: the
    Endless Swarm and puzzle decks (60201 to 63304), the world challenge decks (world level 17's
    game 11101, and 12105, 12302, 12307, 13101, 13102, 14001, 14004, 14101, 14104, 14204 and
    world level 115's 15302), quest decks 20001 and 20004, and decks 100, 101, 102, 202, 206,
    207 and 211 (games of the same ids); the 18 of them official 3.4 holds match its rows.
    Tests: multi `every_ai_seat_takes_its_deck_s_reserve_whatever_the_business_type`,
    `a_drafted_ai_seat_has_no_reserve`, `an_ai_deck_without_reserve_entries_has_no_reserve`;
    real pack gcg-engine
    `every_reserve_deck_seats_its_reserve_and_each_reserve_character_loads_with_its_skills`
    (every non-Endless-Swarm deck above, each reserve character playable but for 3603 in decks
    12302 and 12307 and 3202 in 14101, whose `Char_Skill_36032` and `Char_Skill_32022` the pack
    does not script yet); the entry rule is gcg-engine's
    `a_reserve_card_waits_for_the_die_select_then_joins_just_before_the_picked_active`,
    `a_reserve_card_joins_just_before_a_later_slot_active`,
    `a_defeated_bench_character_removed_after_die_leaves_the_zone_before_the_reserve_joins`,
    `a_removed_active_leaves_no_active_until_the_pick_and_a_first_slot_pick_puts_the_entry_last`,
    `a_lineup_removed_at_once_takes_every_entry_its_cond_counts_allow_before_the_pick`,
    `an_entry_past_the_four_card_zone_is_dropped`,
    `a_side_whose_reserve_finds_its_zone_full_loses_once_every_character_falls`,
    `a_pass_brings_both_sides_reserves_the_fallen_side_first`,
    `every_entry_of_a_pass_joins_before_its_mode_statuses_and_its_waiting_list_change`, and
    `a_monster_whose_active_joined_from_its_reserve_falls_back_to_the_tree_and_acts`.
  - Each defeat lists its card in `DuelStats::defeated_cards`, and multi's settle reads the
    other seat's from there, so a run scores every defeated reserve card, not only the board's.
  - Round limit: the stage row's `MIAEMIBMCNM` (`GcgPveStageRow::rounds`, 3 to 5) is the round
    count (agent reading of an unnamed column); multi sets the duel's `last_round` to the stage's
    by its game, and the duel ends with `ROUND_LIMIT` and no winner after that round's End
    Phase, so every run ends by its count unless the player's side falls first.
  - Not built: the stage's special rules (the level row's three rule texts); no 7.2 table links
    a stage to its cards (079 "GCG PvE stage rule cards").
- Puzzle win conditions (not built, 12-02-2026): the puzzle stage row holds the game and the
  enemy's cards only (`PKLBKIDOIFD`, the deck's characters then most of its reserve), and no 7.2
  game, deck or stage column names a victory or defeat condition. The wiki's conditions ("If
  none of your characters have been defeated by the end of the second Round, you win") are rule
  cards such as 423025 "Game of Wits: Enduring Victory", which no 7.2 row puts in a stage's duel
  (079 "GCG PvE stage rule cards"); the engine's `FinishDuel` effect runs one once its card and
  script are known. A puzzle duel gets its deck's reserve as every AI deck does (above), and
  otherwise plays as a plain duel won by defeating every enemy character and its reserve.

**Pick duels (GCG-104, business type `ACTIVITY_JOURNEY`, level type `JOURNEY`).** Data:
`ActivityJourneyGCGPickStageExcelConfigData` (four stages: `normalLevelId` and `hardLevelId`,
`GCGGameExcelConfigData` ids of `gameType` `AI` with `isIgnoreDicePhase`, the stage's NPC,
`unlockCond`, `watcherList`, and four unnamed lists of pick group ids: `DKJKEBIACBM` eight,
`JPKCPGFEJED` four of those eight, `GFNDGBDMBHP` and `HPFPMANADLP` the same three outside
them), `ActivityJourneyGCGPickAgent` (NPC to map mark), `GCGPickGroupExcelConfigData` (682
rows: a character card and the action cards that come with it, four on 623 rows and ten on 59,
a weight of 100 on 486 rows and 200 to 1500 on the rest; the ids fall in blocks by their
thousands, 101 to 172 and 501 to 502), and `ActivityGCGFestivalPickExcelConfigData` (another
activity's per-element character pools). The 7.2 client sends `GCGPickSelectReq` (23608:
`pick_list`), `GCGPickConfirmReq` (8159: `cur_pick_list`), `GCGPickDetailReq` (26712) and
`GCGPickGiveUpReq` (23809), and takes the draft's notifies (`GCGPickInfoNotify` 2783,
`GCGPickDetailNotify` 25716, `GCGPickRoundInfoUpdateNotify` 23317, `GCGPickSelectNotify` 5387,
`GCGPickFinishNotify` 25013; 009). The fieldless `GCGPickInfoNotify` drops the client's pick
state and arms a two-button prompt: yes sends `GCGPickDetailReq` (rejoin; the detail notify
rebuilds the state and opens the page), no sends `GCGPickGiveUpReq`. The round's `cur_uid` is
whose turn it is (a `GCGPickSelectNotify` from another uid is refused) and `cur_pick_num` how
many cards that select must carry.
- Client recovery (static, 11-28-2026):
  - Select and confirm both carry exactly `cur_pick_num` card ids and both go out only on the
    player's own turn (the round's `cur_uid` is the player's uid). Select (`BDMOOHDGOMG`,
    0x1512CE2F0) is sent by the pick page's slot callback (0x149BE60D0), zeros for empty slots
    allowed; confirm (`KBJBAFKMHHA`, 0x1505D65F0) by the page's confirm button (0x14B3F9390),
    which first toasts and sends nothing while a slot is still 0. So select is the turn's
    tentative choice, which the server shows the other side as `GCGPickSelectNotify`, and
    confirm locks it.
  - The replies were unpaired here. 6993's handler (0x1505D28E0) does nothing on success; on a
    failure it toasts, then copies the reply's list over the round's `cur_pick_list` and raises
    event 1459 for whose turn it is when the sizes match `cur_pick_num`, or opens an error dialog
    when they do not. 24510's handler only toasts. The dump gives both lists the confirm's
    `cur_pick_list` name; the 11-29-2026 recovery below pairs them by the handlers. 25599 and 21488
    (detail and give up) both only toast.
  - All four handlers do nothing on success, so the pairing matters only for a refusal: a server
    answering success behaves the same on either id.
  - `JourneyInvitePickGameReq` is absent from 7.2: the three unmapped commands holding only `id`
    belong elsewhere. 87 is sent by the card game replay page (0x1505DB070, from
    `LIKELIPAMAE`), 8851 by the `MonoLanV6DanmakuUpgradeDialog` page (0x14ED1ABB0, from
    `DLGJBGMDOJB`), 23771 by the in-level clue shop page (`PIGKDIMKACI`). With
    `JourneyStartPickGameReq` absent too, no 7.2 request starts a journey pick duel; the
    detail notify carries `match_id` and `business_type`, so 7.2 may open a draft from a match
    instead (human decision, open question 5).
  - The round count, the pick numbers and the candidates are the server's: the client takes
    `cur_pick_num` and the candidate list from the notifies and holds no rule of its own
    (`079#gcg-pick-draft-rules`).
  - Live trace wanted: trace `JCGOJPDPKGP` (0x1505D2D60, 25599) and `CPGDGKFLEEN`
    (0x1505CD1E0, 21488) against the official server after answering the rejoin prompt yes and
    no.
- Client recovery (static, 11-29-2026), the select and confirm replies: 6993 answers
  `GCGPickSelectReq` and 24510 `GCGPickConfirmReq`. 6993's failure path (0x1505D28E0) is the
  select notify 5387's handler (0x1512C39A0) step for step: the same two size checks against the
  round's pick number and tentative list, the copy over the round's tentative `cur_pick_list`,
  event 1459 with whether it is the player's turn. Only a select sets that list, so 6993 puts a
  refused select's slots back; 24510's handler only toasts. 6993 carries the list at 8 and the
  retcode at 15, 24510 the list at 13 and the retcode at 2 (009). The detail and give up replies
  stay unpaired: both handlers toast the retcode and nothing else, their classes hold only the
  retcode, the two requests are sent by the same callback, and no other code reads 25599 or
  21488, so no static fact tells them apart.
- Design: rounds of candidates from `GCGPickGroup` rows, each side picking `cur_pick_num` per
  round within `expire_time`, the NPC side picking by weight; the confirmed picks become a fixed
  deck (each picked character with its group's cards) and the duel starts on the draft's game.
  Heated Battle Mode's Sprinting Stratagems and Tactical Formation are pick drafts too (11-29-2026,
  open question 5): a draft is looked up by match id (a matched Heated Battle Mode draft) or by
  game id (a journey stage's level game).
- Data: the draft rules are the server-only overlay `Server/GCGPickDraft.json`
  (`079#gcg-pick-draft-rules`), one row per business type, game id and match id:
  `{"businessType", "gameId", "matchId", "rounds": [{"round", "picker": "first" | "second" |
  "both", "pickNum", "durationS"}], "candidates": {"source": "pickGroup" | "unknown", "count",
  "seen": [{"id", "drafts"}]}, "drafts"}`, `durationS` optional. Loaded as
  `GcgTables::pick_drafts` (`GcgPickDraftRow`, absent file an empty table, a repeated key, an
  unknown field or rounds that cannot finish failing the load: rounds in strictly rising
  `round` order, each `pickNum` at least 1, each seat ending with 1 to 4 picks (official
  `character_zone_max_size`, the engine's fixed seat limit) and no more picks in all than
  `count`, as a round asking for more than is left could never be confirmed).
  `ActivityJourneyGCGPickStageExcelConfigData` loads as `GcgTables::pick_stages`
  (`GcgPickStageRow`: `id`, the two level ids and the eight-group list `DKJKEBIACBM`; agent:
  the eight are the stage's candidates, what the four-id and three-id lists hold is not
  recovered). `GCGPickGroupExcelConfigData` loads as
  `GcgTables::pick_groups` (`GcgPickGroupRow`: `id`, `characterId`, the action cards
  `ILKELMDBGIO` and the weight `HCGOAMBFGDM`, optional, absent from 3.4 packs).
- Built (`pick.rs`, 11-29-2026), the draft of one player against the AI seat:
  - `PickDraft`, a plain state machine over the row's rounds and two seats (the player first
    hand, the AI seat uid 0 second, as multi's AI seat; agent). A round names its pickers
    (`first`, `second`, or `both` seats), `cur_uid` the picker's uid (0 for `both`),
    `cur_pick_num` the row's `pickNum`, `expire_time` the round's start plus `durationS` in unix
    seconds (0 and no expiry without it).
  - `open(world, player, uid, DraftKey, playable)`: `DraftKey::Match { match_id, game_id }` finds
    the row with that match id (never 0), else the wiki draft below for that game;
    `DraftKey::Game(game_id)` the `ACTIVITY_JOURNEY` row with that game id and match 0.
    `playable` is the pick groups multi's engine can run, so a draft never offers a card whose
    duel would be refused. Refused in order: a match key without the wiki draft or a journey key
    without a row, a candidate source other than `pickGroup`, a business type with no duel kind,
    rounds that cannot finish (the wiki draft over fewer playable characters than its six picks),
    or fewer playable characters than `count`: `FEATURE_CLOSED`, as official refuses a closed
    feature (GCG-23); a duel active or being created `GCG_ALREADY_IN_DUEL`; a running draft
    `GCG_FESTIVAL_MODE_IN_PICK` (agent). The pool is the row's `seen` ids when it lists any, else
    a journey stage's eight-group list (`GcgPickStageRow`, the stage whose normal or hard level
    is the game), else every group; groups of weight 0 and groups `playable` lacks are left out.
    Then `count` candidates are drawn without repeats, each by its own weight and never two of
    one character, so neither seat can hold a character twice (7.2 repeats 115 characters across
    editions; agent), and listed by id. The draft starts and `GCGPickDetailNotify` goes to the
    player (round, candidates, game, match, first hand, business type, and the player's card as
    `player_info_list`).
  - `GCGPickSelectReq`: the uid must be a picker of the round still to confirm
    (`GCG_PICK_CUR_UID_NOT_MATCH`), the list exactly `pickNum` entries, each 0 or a candidate no
    seat holds, no repeats (`GCG_PICK_SELECT_PARAM_ERROR`); kept as the seat's tentative choice
    and shown to the other human seat as `GCGPickSelectNotify` (none against the AI). Answered by
    `GCGPickSelectRsp` (6993) with the retcode: the request's list on success, on a refusal the
    tentative list the server holds for the requester (the picker's in a turn round, its own in
    a `both` round, since each client shows its own there; the 7.2 client copies it back into
    its slots), the request's own list without a draft (`GCG_PICK_BACK_NO_GAME`; agent, so the
    client's size check passes and nothing changes).
  - `GCGPickConfirmReq`: as select, without 0 (`GCG_PICK_CONFIRM_ERROR`); the picks join the
    seat. Once each picker of the round confirmed, the next round, or the finish. A candidate
    goes to one seat only (agent: a draft). Answered by `GCGPickConfirmRsp` (24510) with the
    retcode and the request's list, after the round updates and any finish it set off.
  - The AI seat picks by weight at the start of a round only it plays, and in a `both` round
    once the player confirmed, so it never takes a pick from under the player (agent). A round's
    expiry (wall timer) picks for each picker yet to confirm: its tentative entries still free,
    then the rest by weight.
  - `GCGPickRoundInfoUpdateNotify` for every round as it begins, the AI's included (the client's
    event 1458 gets each round in turn), and the last round once more as it ends, carrying the
    AI's final picks, before the finish.
  - Finish: `GCGPickFinishNotify` (`close_time` the finish time, agent), then the duel of the
    row's business type and game with the player's picks as a fixed deck (each group's
    character card, then its action cards, in pick order; default back and field, agent) and
    the AI's picks the same way as `DuelPlan::opponent`, which the create carries as `ai_seat`
    and multi seats as the fixed AI deck (games 24 and 25 have no enemy deck of their own);
    created like a PvE start: no level to restart, no reply.
  - While a draft runs, every other duel start is refused with `GCG_FESTIVAL_MODE_IN_PICK`
    (`pick::in_draft`, checked in `enter_deck` for matching, invites and tavern levels, in a
    level start and in a PvE start; agent), as the finish would give that duel up.
  - A won pick mode duel (game `modeType` `PICK` or `RUSH_PICK`) gains no proficiency: the deck
    is fixed, and official `PlayerGCGComp::settle` gains none with a fixed deck. A journey draft
    (`ACTIVITY_JOURNEY`) gains none either.
  - `GCGPickDetailReq` resends the detail; `GCGPickGiveUpReq` sends `GCGPickFinishNotify` with
    `is_force_stop` and the player's uid and drops the draft, no duel. Login sends the fieldless
    `GCGPickInfoNotify` after the card game's burst while the player's draft runs (the rejoin
    prompt).
  - The draft lives on its own runtime entity, so it outlives a relog on the same node; a server
    restart drops it, and so does a finish with the player gone (agent). A draft with no round
    time whose player never returns stays until a restart (open question 6).
  - The detail and give up requests get no reply: 25599 and 21488 stay unpaired (client
    recovery 11-29-2026), so a refusal of either is only logged. Both handlers only toast, so
    the 7.2 client is the same without them on success.
    `BusinessType::ActivityJourney` (13) carries a journey draft's duel.
  - Tests: the state machine (rounds, pickers, select and confirm checks, `both` rounds, the AI
    seat, the updates), the select and confirm replies, the candidate draw (weights, one group
    per character, playability, the stage list), the expiry pick, the open refusals, the
    lookup, the finish's opponent, the duel starts refused during a draft and the proficiency
    gate are unit tests; the client's page, timer and rejoin prompt are in-game checks
    (GCG-104).
- Heated Battle Mode's draft from the Fandom wiki (11-29-2026, human: "consult the wiki regarding
  building out the Sprinting Stratagems mode"), the fallback of a match key without an overlay
  row; the overlay overrides it (seed from what we have, refine with server data,
  `079#gcg-pick-draft-rules`). Every Sprinting Stratagems and Tactical Formation edition page
  (4.0 to 7.2) gives the same rules:
  - "The first player to choose selects 1 Character Card, and the second player to choose will
    then select 2 Character Cards. The first player will then select another 2 Character Cards,
    and then the second player will select 1 Character Card." Built as four rounds: first 1,
    second 2, first 2, second 1; each side ends with three characters.
  - "The first player to choose the cards will start first." Built through the game row: games
    24 and 25 carry `initHand` `SELF`, so multi gives the duel's first turn to the first seat, the
    player, who also picks first.
  - "Before the duel begins, you can see the details of all the preset decks and cards that
    will appear in the duel." Built as the candidate list: every pick group of the newest
    edition. The pick group ids count editions in thousands, an edition's characters in a block
    ending in 1 and its monsters in the next: blocks 101 and 102 hold 48 groups, the 2023-06-03
    edition's 48 preset decks, 121 and 122 the 2023-11-25 edition's 60, 141 and 142 the
    2024-03-23 edition's 79, 151 and 152 the 2024-05-04 edition's 83. The newest pair on the 7.2
    pack is 171 and 172 (148 groups; the 2026-08-29 page lists 145, the 7.2 page none). Blocks 501
    and 502 (ten card decks) are no edition's and are left out. The weights then play no part,
    as every group is offered (agent).
  - "Each deck contains an additional 6 random action cards", so a side's deck is three
    characters with their four cards and six random ones each, 30 cards. Built (11-30-2026,
    agent): which cards the six are drawn from is not given, so each is drawn uniformly from the
    action cards of every group the draft showed (the candidate list; the seat's own groups
    alone could not fill 30 within the copy limit, 11-30-2026), leaving out a talent whose
    character (`GCGDeckCardExcelConfigData.relatedCharacterId`) is not in the deck, as some groups list
    another character's talent, never past the copy limit (`CONST_VALUE_GCG_CARD_LIMIT`),
    stopping early once every such card is at it, so a deck can stay short of 30
    (`gcg_pick::add_random_cards`, review fix 11-30-2026); every `MATCH` draft gets them, lone
    and two-seat, a journey draft none. The cap holds for the random cards only: several 7.2
    groups share a card (311406 is in 171107, 171311 and 171314; 312202 in 172202, 172204 and
    172205), so the picked groups alone can already hold it past the limit. A fixed deck skips
    the engine's copy check, so such a deck still plays.
  - The rules text (Sprinting Stratagems: 4 Omni and 4 different random Elemental Dice, the
    first card each round 2 less, switching a Fast Action) is the duel's, GCG-110 and GCG-111.
  - Silent, so left as the overlay shape's default: the round time (no `durationS`, so
    `expire_time` 0 and no expiry; agent) and what happens on a timeout.
- Client recovery (static, 11-29-2026): the detail handler (0x1505D2030) builds the pick state
  through 0x14F874360, which copies the candidate list whole (no size limit, so the client takes
  any count) and splits `player_info_list` by each entry's `uid` against the local uid, the own
  card and the other's to two slots. The detail now carries the player's `PlayerCard`
  (`OnlinePlayerInfo`); the AI seat sends none. The round update handler (0x1505D2660) refuses
  with a toast when no pick state exists, else merges the round and raises event 1458 with the
  round before and after. What the page does with `expire_time` 0 is not reached statically;
  the hook targets for a live trace are handed to the in-game lead.
- Hook-up to Heated Battle Mode's match (built 11-29-2026):
  - Client recovery (static, 11-29-2026): the pick festival page's constructor (`INIDLOPHEHJ`,
    0x150930E50) first runs the plain festival page's (0x14CB55DC0, `IELOFBOADDK`, taking the
    schedule id), so the pick page is the plain page's subclass and keeps its start flow:
    `PlayerStartMatchReq` with the row's `matchId`. Whether it overrides the start button is
    not traced; the in-game check reads 20106 from it.
  - The game marks a match seat whose game's `modeType` is `PICK` or `RUSH_PICK`
    (`GcgMatchDeck.pick`). Multi's matching asks the duel create of such a formed team for its
    draft (`CreateGcgDuelReq.pick_match_id`); the create answers a lone player with
    `GcgPickStart` (match id, game, the pick groups its engine runs) and creates nothing, and
    two players with a draft in multi (below). The game hands `GcgPickStart` to
    `pick::on_match_formed`, which opens the draft by `DraftKey::Match`, or links the seat to
    multi's draft when `draft_id` is set.
  - Multi's `duel_mode` plays `PICK` with no mode status and `RUSH_PICK` with its hidden card
    510401, whose skills are built-ins ("Heated Battle Mode", Sprinting Stratagems).
  - `GcgFestivalMode::is_built` holds both pick modes (11-29-2026): their match rows read as
    id-only rows (agent, "Heated Battle Mode") and two players draft in multi. The AI fallback
    (official `match_ai_time_limit` and the match row's `ai_game_id`, without which no team
    forms with the AI seat) is server data (`079#gcg-heated-battle-mode-rules`), so a lone
    player waits in the queue until a second one joins. Once a fallback forms, multi creates its
    duel on the match row's `aiGameId` as official `getAIGameIdByMatchId` does
    (`CreateGcgDuelReq.ai_match_id`, 037), else on the match's own game.
  - The duel's first hand is the game row's `initHand` for every game, as official
    `GCGPhaseStart` reads it (`RANDOM` 0 a coin flip, `SELF` 1 the first seat, `OPPONENT` 2 the
    second; an unknown value reads as `RANDOM`; `GcgInitHand`, multi `create::first_hand`).
    The 7.2 rows that carry it say `SELF` (1036 `AI` games, 418 `PVE`, the `PVE_ABC` game and
    games 24 and 25), so those duels open on the player's turn. The 13 rows without it stay a
    coin flip: the player against player games 1 to 5, 9 and 10, the festival games 21 to 23
    and the `AI` games 11 to 13. A match's AI fallback plays the match row's `aiGameId` once
    one is known (above), else the match's game, a coin flip. A draft always seats the player
    first, so it agrees with `SELF`; a pick game of `RANDOM` or `OPPONENT` would start the duel
    against its draft's order (none on 7.2).
- Built (11-29-2026), the draft of two matched players:
  - `PickDraft`, its rules lookup, the candidate draw and the picked deck moved to resources'
    `gcg_pick`, the one crate both feature-gcg and multi may use; feature-gcg keeps the player
    side, multi hosts the two-player draft (`gcg/draft.rs`, 037).
  - A formed pick team of two: multi's create finds the match's rules (only a `MATCH` row, as
    multi starts only match duels from a draft; agent), draws the candidates over the groups its
    engine runs and opens the draft under the duel id it allocated, the team's first player as
    the first seat and first picker (agent), and sends nothing yet. It holds both seats in its
    seat map, so a seat already in a draft or a duel refuses the draft with
    `GCG_ALREADY_IN_DUEL` and no uid is in two drafts (agent: the simplest rule multi's
    cross-shard seat map supports). Each seat's game gets `GcgPickStart` with that `draft_id`,
    links the player (`GcgPickLink`, saved since q364) and only then asks multi for the detail (a
    `GCGPickDetailReq` call), so the detail reaches the client after the match result, as in the
    lone flow (agent).
  - A linked seat's `GCGPickSelectReq`, `GCGPickConfirmReq`, `GCGPickDetailReq` and
    `GCGPickGiveUpReq` go to multi as one `gcg.pick.call`; select and confirm are answered with
    multi's retcode and list once it replies, so the reply may come after the pushes it set off
    (agent). The other seat's `GCGPickSelectNotify`, every round update, the finish and the
    detail reach the games as `GcgPushNotify` packets.
  - At the finish multi creates the `MATCH` duel of both seats' picks as fixed decks on the
    draft's game under the same id and pushes it to both games, which take it as a formed
    match duel (`duel::on_match_formed`); a give up sends both the force stop and frees the id.
    A duel that cannot start (its create refused) sends both seats the force stop instead,
    starts nothing and is logged at warn (agent). The link drops only for its own draft: on an
    end push whose `duel_id` is the linked draft, a `GCG_PICK_BACK_NO_GAME` reply or a successful
    give up reply; any other draft's end push is dropped (agent). Other duel starts while
    linked are left to multi's refusal (see "Rejoin").
  - Rejoin (q364 assumed, open question 6): the link is the save part `feature-gcg/pick-link`
    (`GcgPickLinkCompBin`, the draft id), so a relogged seat can rejoin. At login a linked seat
    first sends multi a `REJOIN` call (`PickCall::Rejoin`, `GCG_PICK_ACTION_REJOIN`), routed by
    the saved draft id to its partition: multi moves the seat to this node and delivers nothing.
    Only its `SUCC` sends the rejoin prompt (`GCGPickInfoNotify` 2783), as a lone draft's player
    gets at login; a `GCG_PICK_BACK_NO_GAME` (the draft ended, was dropped or multi restarted)
    drops the saved link with no prompt, and an unanswered call keeps the link unprompted. The
    prompt's yes sends `GCGPickDetailReq`, forwarded to multi, which re-sends the draft's detail
    to that seat, and its no gives the draft up for both. Every seat's call carries the server
    it comes from and the player's login epoch (`GcgPickCallReq.login_epoch`), and multi moves
    the seat there (`DraftRoom::seat_on`) unless an older login's call arrives after a newer
    one's; node's offline notice parts a seat only for its current or a newer login (agent, so
    a late call or logout of the old node cannot pull the seat back). The duel starts here
    (`check_free`, a level, a PvE level) look at a draft held here only: multi refuses a duel
    for a seat in its draft with `GCG_ALREADY_IN_DUEL`, so a stale link locks out nothing.
  - Agent picks: the other seat waits while one seat is away (open question 6); multi drops a draft
    once both seats are offline (node's offline notice, `Shard::offline`), freeing both seats and
    the id, while one seat gone keeps it open (as built, open question 6); multi drops its
    drafts on a restart, and the next call answers `GCG_PICK_BACK_NO_GAME` and frees the seat.
  - Tests: the draft room (open, turns, the wiki draft's order, select notify, finish decks,
    give up, detail, expiry, both seats away) and the region flow in multi (a seat in a draft
    refused another, both seats offline, a refused duel's force stop, expiry on the tick), the
    seat's link, its detail ask and forwarding in feature-gcg, the call codec golden bytes in
    transport; the rejoin (a relogged seat's `REJOIN` call, the prompt only on its `SUCC`, the
    saved link dropped on `GCG_PICK_BACK_NO_GAME`), a remote link refusing no start here, the
    seat moves and offline notices of an older login ignored, and a lone `MATCH` finish drawing
    random cards from groups the player did not pick. In-game: GCG-104, GCG-110 and GCG-111 two-client checks.
- The AI fallback of a pick match (built 11-30-2026; equal fallback, as the festival match rows'
  `match_ai_time_limit` is server data): a lone pick unit meets the AI seat after multi's
  `[multi.match] gcg_pick_ai_ms`, by default 120 s, official 3.4's longest card game rank AI
  wait (ranks 104 and up of match 1), so two players queueing together still meet first; the
  pool seats the AI for a pick unit without an AI deck, the AI drafting its own, and the formed
  lone team opens the draft against the AI as built above. The confirm prompt lists the AI seat
  after the player (071, official `notifyMatchSuccToAll`), uid 0 with a random official 3.4 AI
  name and a picture from the match row, nameless with a fixed picture while the pack lacks them
  (post-3.4 rows carry no pictures, 079 "GCG Heated Battle Mode rules"); the 7.2 client accepts
  only a prompt naming two seats. Plain festival modes keep no AI fallback (their AI deck is
  server data too).
- Not built: a 7.2 request that opens a journey draft (open question 5, q364 assumed "the match
  start request naming the pick match": no journey stage has a match row, no 7.2 journey page
  sending a match start was found statically, and the draft would need multi's playable groups,
  which only a formed match carries; a live client trace of a 7.2 journey stage's start settles it); the
  detail and give up replies (25599 and 21488 unpaired).
### Heated Battle Mode (7.2 `GCG_FESTIVAL`, GCG-106 to GCG-111)

A recurring Cat's Tail event: card game matches under a rule set that rotates with the activity
schedule. Official 3.4 has none (no `GCG_FESTIVAL` activity, no festival match, no mode game), so
the design follows the 7.2 client and its tables.

Data (7.2 pack): `ActivityGCGFestivalExcelConfigData` (34 rows keyed by schedule id: activity
5119's 5119001 to 5119026 and 5230's 5230001 to 5230009; `matchId`, `modeType`, `openDay`,
`closeDay`), `ActivityGCGFestivalTextExcelConfigData` (one text row per mode),
`GCGGameExcelConfigData` games 21 to 25 (one per mode through `modeType`, rule 1; 21 and 25 with
`isIgnoreDicePhase`, 24 and 25 with `initHand` `SELF`) and game 26 (`PVE_ABC`, rule 3), the
mode cards of `GCGCardExcelConfigData` (below), and `GCGMatchExcelConfigData` rows 101 and 102
with only their id. The modes, by `GCGFestivalModeType`:

| Mode | Name | Match ids | Game | Rule text |
|---|---|---|---|---|
| `PAIMON` (1) | Omnipotent Guide | 101, 105 | 21 | no reroll, 8 Omni dice each Roll Phase |
| `COST_REDUCTION` (2) | The Profound Purpose of Practice | 102, 106 | 22 | the first card each round costs 2 less; each character's first skill or talent each round costs 1 less |
| `FAST` (3) | Reinforcements | 103, 107 | 23 | switching is a Fast Action; defeating an opposing character with a Combat Action keeps the turn |
| `PICK` (4) | Tactical Formation | 104, 108 to 124 (even) | 24 | characters picked on the spot, random action cards |
| `RUSH_PICK` (5) | Sprinting Stratagems | 109 to 125 (odd) | 25 | the pick, 4 Omni and 4 different random dice each Roll Phase, the first card each round costs 2 less, switching is a Fast Action |
| `ABC` (6) | Automatic Artistry | 116 | 26 | `PVE_ABC`: lineups, both sides act on their own left to right (GCG-65) |

Mode cards (7.2 card and skill tables): 510101 Omnipotent Guide (hidden combat status, skill 77
`Effect_Fix_Paimon_8`), 510201 (combat status, 5102011: a card costs 2 less, once per round),
510202 (character status, 5102021: a talent or a skill costs 1 less, once per round), 510203
(hidden, 5102031), 510301 Reinforcements (combat status, 5103011 and 5103012), 510302 (hidden,
5103021), 510401 Sprinting Stratagems (hidden, 5104011, 5103011, 76 `Effect_Fix_Paimon_4` and 78
`Effect_Fix_Random_4`).

- Client recovery (static, 11-29-2026; the client's festival helper class `LNEKOJGFLGM`):
  - The mode is the `GCG_FESTIVAL` activity's. The helper finds the first activity of its type
    list in the activity module (0x1478F74B0) and reads its `ActivityInfo.schedule_id` (the
    message's uint at 0xA8, written by its serialiser with tag 0x10, field 2). The festival row
    is looked up by that schedule id (0x1478F7C80), so the rule set rotates with the calendar
    entry's schedule, not with a field the server sends.
  - "Is the mode open" (0x1478F75A0) is the activity detail's bool: `GCGFestivalDetailInfo`
    (oneof 1632) `is_gcg_festival_mode_open`, or for oneof 1700 (activity 5230's detail) its
    bool at 0x38, mapped as `is_mode_open` since 12-01. While it is false the page shows the
    open date it computes as `begin_time + 86400 * openDay - 86400` and hides the match buttons
    (0x14CB553C0).
  - The card game page router (0x150F2A730) opens the festival page by the row's mode: `PICK` and
    `RUSH_PICK` one page (0x150930E50, class `INIDLOPHEHJ`), `ABC` another (0x150F2AF60,
    `OICGEPMPIEJ`), the plain modes `IELOFBOADDK` (built from the schedule id, a
    `MonoGcgSpecialMatchEntryPage`). Without the activity it opens a dialog instead.
  - The plain page sets its match id to the row's `matchId` and its mode to `modeType`
    (0x14CB55F20). Its start button (the match page base, 0x151FFEAF0) needs open state 3302
    (`OPEN_STATE_GCG_MATCH`), checks the deck, then sends `PlayerStartMatchReq` (20106) with
    `match_type` `MATCH_TYPE_GCG` and that `match_id` through the card game match module
    (0x148DE8AA0 into the start sender 0x148DE8C30), as the plain random match does. No festival
    request of its own exists; the rest is the shared match flow (071).
  - Match id to mode (0x1478F7000): 0 is none, 1 the plain match, any other the festival row
    whose `matchId` it is.
  - Not recovered: `closeDay`'s use, and the bool at 0xA3 of `ActivityInfo` the plain page also
    reads is not placed (the `ABC` page shows it as content closed). The `ABC` page's start is
    7.2 cmd 7097 ("Built" below, 12-06-2026); the pick page keeps the plain page's start (see
    "Pick duels").
- Design (agent, from the client recovery):
  - `GCG_FESTIVAL` (3404, 062's kind): `GCGFestivalDetailInfo.is_gcg_festival_mode_open` is
    true while the opening record's schedule names a festival row and the schedule's day index
    (`schedule_day_index`, reset days from 1) has reached its `openDay` (agent; the 7.2 page's
    date counts whole days from the begin). `closeDay` is not read (every 7.2 row opens on day
    1; whether official closes the mode before the record ends is not recovered). The flag is
    also false while the schedule's mode is not built (`GcgFestivalMode::is_built`) or its
    `matchId` has no match row (agent pick: official would open it, but its match button would
    only fail here).
  - A card game match whose id a festival row names (`festival::match_game`, run by
    `check_can_match` after the match row and punishment checks): the open schedule's row must
    name that id, and its mode must be built (`GcgFestivalMode::is_built`, the one list multi's
    `duel_mode` is pinned to by a test) and be played by a game, else
    `GCG_FESTIVAL_MODE_NOT_OPEN` (12151, base `retcode.proto`; agent). The seat carries that
    game, the one game whose `modeType` is the row's, and multi creates the formed team's
    `MATCH` duel on it (`GcgMatchDeck.game_id`) instead of the default PvP game. Every other
    match keeps game 0.
  - Multi's `duel_mode` turns any game row into the engine's `DuelMode`: the mode's combat
    statuses for both sides and its character statuses on every character from the start, and
    `isIgnoreDicePhase` as no reroll (7.2 also sets it on journey AI games 50311 to 50322 and
    puzzle game 61231, none startable yet); a game of a mode with no rules built, or one a
    later pack adds (`Unknown`), is refused with `GCG_GAME_ID_INVALID`. Which cards official
    puts in play for a mode, and what the hidden ones do, is server data
    (`079#gcg-heated-battle-mode-rules`); Open Shen places the card whose text states the rule.
  - The match row stays required as official `getMatchData`. The 7.2 table holds 101 and 102
    with only their id; agent pick (11-29-2026): every festival row's `matchId` the table lacks
    reads as such an id-only row too (`GcgTables` load, `with_named_matches`), so 103 to 125
    queue and their schedules' pages open once their mode is built. Their server columns
    (`ai_game_id`, the punish times, the scores) stay server data (same 079 entry), and a
    server-only row replaces the id-only one.
  - With no reroll the change to `Dice` allows no seat, as the 7.2 client sets up a reroll only
    for an allowed seat (agent; official 3.4 has no such game). Omnipotent Guide's fixed faces
    come before any other card's (an elemental artifact's `Effect_Fix_<El>_2`), as its text
    replaces the whole roll (agent).
- Built (11-29-2026): the kind and its open flag, the festival check and game choice, the game
  through multi's match, and Omnipotent Guide end to end (GCG-107): game 21 starts both sides
  with 510101, whose skill 77 runs the built-in `Effect_Fix_Paimon_8` (eight `FixRerollDice`
  Omni, from the card text), and skips the reroll.
- Design, Practice and Reinforcements (agent, 11-29-2026, from the 7.2 card text; the scripts
  `Card_Rule_5102011`, `5102021`, `5103011` and `5103012` are server data, so Open Shen's are
  built-ins written from the text with the engine's existing modifiers):
  - The Profound Purpose of Practice (game 22): 510201 in each side's combat statuses, its
    5102011 a `PlayCardCostRevise` of 2 with `per_round` 1 ("When you play any card: Spend 2
    fewer Elemental Dice. (Once per Round)"); 510202 on every character of both sides
    (`DuelMode.character_statuses`, as its row is a `GCG_CARD_STATE`), its 5102021 a
    `SkillUseCostRevise` of 1 for its character's skills but Techniques and a
    `PlayCardCostRevise` of 1 for a Talent card equipped to its character (`EventAboutHolder`
    on the play's target), sharing `per_round` 1 ("When you play a Talent card or a Character
    uses a Skill: Spend 1 fewer Elemental Die. (Once per Round)").
  - Reinforcements (game 23): 510301 in each side's combat statuses, its 5103011 a
    `ChangeCharacterSetQuick` with no usage and no round limit (as Katheryne's, without its
    `per_round`), its 5103012 a `CharacterDefeated` trigger hearing the opponent's defeats while
    its owner is acting, running `ActAgain` (as Fresh Wind of Freedom's, with no usage). The
    engine spends a granted extra action on a Fast Action, so a defeat by an event card keeps
    nothing; only a Combat Action's does.
  - Agent picks: the hidden 510203 (5102031) and 510302 (5103021) are not placed, as no text
    says what they do. A revision that changes no cost takes no round use, so a free card or a
    skill paid by energy alone leaves Practice's cut for the next one. The cuts apply in the
    engine's board order: the active character's 510202, then the combat status 510201, then
    the standby characters' 510202, so a Talent card for the active character takes 1 then 2
    and one for a standby character 2 then 1 (a 2-die Talent then keeps its target's cut). The
    hand's cost preview has no target, so it shows a Talent with the active character's cut.
    A Technique takes no cut from 510202, as the text names Skills; every other
    `SkillUseCostRevise` still cuts a Technique (engine behaviour before this mode). A defeat
    strips 510202 with every other attachment; a revived character gets a fresh 510202 with
    its round use unspent (whether official does this through 510203 is not recovered).
    Reinforcements' quick switch comes first among the side's combat statuses, so a "next
    switch is fast" card such as Leave It to Me! is kept for later.
  - Tests: each rule in a duel against the test catalog with the built-in scripts (gcg-engine),
    the real pack's three cards playable, multi's `duel_mode` for games 22 and 23, and the
    festival check and open flag for both modes. In-game: GCG-108 and GCG-109.
- Design, Sprinting Stratagems (agent, 11-29-2026; human ruling: "each Roll Phase
  only four dice are rolled, with no rerolls, and 4 Omni dice are created; switching characters
  is a Fast Action; once per round a player can play a card for 2 fewer Elemental dice"; the
  card text reads "During the Roll Phase: Receive 4 Omni Dice and 4 different random Elemental
  Dice. The first Action Card played each Round will cost 2 fewer Elemental Dice. Switching
  Character Cards is always a Fast Action"):
  - Game 25 places 510401 in each side's combat statuses; its four skills are built-ins written
    from the text: `Effect_Fix_Paimon_4` (four `FixRerollDice` Omni), `Effect_Fix_Random_4`
    (four `FixRerollDice` `DifferentBasic`: four distinct elements drawn from the seven each
    roll), Reinforcements' `Card_Rule_5103011` (every switch quick) and `Card_Rule_5104011` (a
    `PlayCardCostRevise` of 2 with `per_round` 1, Practice's 5102011 shape).
  - Agent picks: all eight dice come from one roll of fixed faces, so the Roll Phase shows four
    Omni and four elements at once and no die is left random; the reroll is skipped through
    game 25's `isIgnoreDicePhase`, as Omnipotent Guide's. The cut follows Practice's rules: a
    revision that changes no cost takes no round use, so a free first card leaves it for the
    next. The mode's fixed faces come first, as Omnipotent Guide's, so an elemental artifact's
    own fixed dice are not added on top.
  - Tests: each rule in a duel against the test catalog with the built-in scripts (gcg-engine)
    and the real pack's card playable. In-game: GCG-110.
- Built (11-29-2026): Sprinting Stratagems (GCG-110) and Tactical Formation (GCG-111) are in
  `GcgFestivalMode::is_built`: their match rows read as id-only rows (above), 510401 runs on its
  built-ins, and two matched players draft in multi ("Pick duels", two players).
- Built (12-01-2026): Automatic Artistry (GCG-65, 076 "Automatic Artistry (7.2)") is in
  `GcgFestivalMode::is_built`. Its schedules belong to activity 5230
  (`NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD`), whose open schedule opens the mode as 5119's does; the
  `GCG_FESTIVAL` detail's open flag still reads 5119's alone. Its game row names no `modeType`, so
  match 116 and an `ABC` invite play the game whose `gameType` is `PVE_ABC` (26); multi starts it
  as an automatic duel. With both activities open, a match plays the first open schedule naming
  it, 5119's before 5230's (agent). Activity 5230's detail (`GCGAutoBattleCardDetailInfo`, oneof
  1700) carries the page's open flag at 1 (`is_mode_open`).
- Client recovery (static, 12-06-2026): the `ABC` page (`OICGEPMPIEJ`) takes its state from the
  `NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD` (5201) activity alone: no `ActivityInfo` is Closed, the info's bool at 0xA3 is
  ContentClosed, and otherwise the detail at 1700 decides, `is_mode_open` (its bool at 0x38, tag
  8) giving OnGoing (the match buttons) and false NotOpen. No other detail field is read for it,
  so the open flag the server sends is all the page needs. Its buttons are Record, Codex, Build,
  Continue, Give Up and Instruction. The start (0x150F5A800) calls the card game module's sender
  (0x14ED2BFA0) with `false`, and the settle page's continue (0x14B5EC730) calls it with `true`;
  it sends 7.2 cmd 7097, a message the v72 mapping lacks (client class `HOOJFMCJILK`, packed
  repeated uint32 at 1, never filled by either sender, and the bool at 5). Its reply and what the
  server does next (the run's lineup, the match) are not located; 079 "Automatic Artistry runs"
  keeps the run itself.
- Design and built (12-01-2026, agent, from activity 5230's watcher rows and the client's
  challenge text: "Play 10 matches", "Win 7 times", "Win at least 4 times in a single match",
  whose Chinese counts fights for the first and one run for the third): the trigger names count
  rounds inside a battle (battle the whole run, round one fight), so each settled `MATCH` or
  `PVP` duel of Automatic Artistry's game (`gameType` `PVE_ABC`) counts as one round of its run
  (`watchers::report_settle`); player-watcher's table holds both kinds as recovered leaves, so
  the reports reach the watchers:
  - `TRIGGER_GCG_AUTO_BATTLE_CARD_FINISH_ROUND_NUM_REACH` (1523001, progress 10): one step per
    settled duel, won, lost or drawn.
  - `TRIGGER_GCG_AUTO_BATTLE_CARD_ROUND_WIN_NUM_REACH` (1523002, progress 7): one step per won
    duel.
  - Both rows carry param 0 `0`; a watcher with another param 0 takes no step, as its meaning is
    not known (agent).
  - Not built: `TRIGGER_GCG_AUTO_BATTLE_CARD_FINISH_BATTLE_AND_ROUND_WIN_NUM_REACH` (1523003,
    param 0 `4`): it counts a whole run's wins at the run's end, and the run is server data (079
    "Automatic Artistry runs").
  - The kind (062 "Card game festival detail") sends activity 5230's detail at 1700 with its mode
    open flag (`is_mode_open`, 7.2 1) by the festival flag's rule; its other fields stay client
    recovery.
  - Tests: feature-gcg `an_automatic_artistry_settle_steps_its_rounds_and_a_win_its_wins`,
    `only_a_param_0_of_0_takes_an_automatic_artistry_step`,
    `a_settled_artistry_or_festival_duel_steps_its_activity_watchers`; player-watcher
    `the_festival_and_automatic_artistry_kinds_are_recovered_leaves_their_settles_report`.
    In-game: GCG-65.
- Not built:
  - Automatic Artistry's run around its battles (079 "Automatic Artistry runs").
  - The pick modes' AI fallback and six random action cards are built ("Pick duels",
    11-30-2026).
- Built (11-30-2026):
  - `TRIGGER_GCG_PLAY_FESTIVAL_MODE` (activity 5119's three watchers, "Complete N Heated Battle
    Mode matches", param 0 of `0`): every settled `MATCH` duel, and every `PVP` duel of an
    invite, whose game plays a festival mode adds one to the watchers whose param 0 is 0 or that
    mode's `GCGFestivalModeType` number (`watchers::report_settle`; agent: a loss counts, as the
    text says complete, not win; an invite counts, as the wiki names invites a way to play).
    The watchers step from 12-01-2026, when player-watcher's table gained the kind as a
    recovered leaf; before, each report was dropped.
  - An invite naming a mode (`GCGInviteGuestBattleReq.festival_mode_type`, 7.2 14; agent, as
    official 3.4 has no festival): checked after the self check, the host's open schedule must
    play that mode, built and not a pick mode (a pick invite would need a two-seat draft), else
    `GCG_FESTIVAL_MODE_NOT_OPEN`; the invite keeps the mode's game and the accepted duel plays
    it (`festival::invite_game`). 0 keeps the default PvP game. The base reply and notify echo
    the mode; 7.2 carries neither field.
  - `closeDay` (10, 17 or 25 on 7.2, every row opening on day 1) stays unread: the mode stays
    open until its record ends, the neutral fallback, since what official closes on it is not
    recovered.
  - Omnipotent Guide, Practice and Reinforcements count as built on their card text (GCG-107 to
    GCG-109, the equal fallback); how official places their cards and what the hidden 510203 and
    510302 do stay server data (`079#gcg-heated-battle-mode-rules`).

### Stages

1. Deck system, cards from items, login burst, NPC duels for world, character and guide levels,
   settle with challenges, exp from item 146. Playable only for decks whose cards 076 can run.
2. Tavern character challenges, PvP guest invites, random PvP matching, boss and quest levels,
   level rewards.
3. Weekly guests and tavern scene NPC placement: `GCGWeekRefreshExcelConfigData` and the scene
   distribution tables have obfuscated fields, located through the 3.4 names of
   `gcg_week_challenge.cpp` and `gcg_tavern_scene_builder.cpp` in 018's name map; placement drives
   the tavern group (`CONST_VALUE_GCG_TAVERN_GROUP_ID`) through `EVENT_GCG_TAVERN_SCENE_REFRESH`,
   which its Lua turns into the cat suite (Tavern scene).

## Persistence

| Tag | Component | Message (`proto/save.proto`, package `open_shen.feature_gcg`) |
|---|---|---|
| `feature-gcg/deck-system` | `GcgDeckSystem` | `GcgDeckSystemCompBin` |
| `feature-gcg/progress` | `GcgProgress` | `GcgProgressCompBin` |
| `feature-gcg/challenges` | `GcgChallenges` | `GcgChallengeCompBin` |
| `feature-gcg/tavern` | `GcgTavern` | `GcgTavernCompBin` |
| `feature-gcg/active-duel` | `GcgActiveDuel` | `GcgActiveDuelCompBin` |
| `feature-gcg/arena` | `GcgArena` | `GcgArenaCompBin` (no official twin; 3.4 has no card game arena) |
| `feature-gcg/pve` | `GcgPve` | `GcgPveCompBin` (no official twin; 3.4 has no card game PvE activity) |
| `feature-gcg/pick-link` | `GcgPickLink` | `GcgPickLinkCompBin` |
| `feature-gcg/pre-level` | `GcgPreLevel` | `GcgPreLevelCompBin` |

All scope `Player`, `SchemaVersion(1)`, each with a golden test. Field shapes follow the official
`GCGDeckSystemBin`, `GCGBasicBin`, `GCGLevelChallengeBin`, `GCGTavernBin`, `GCGWeekChallengeBin`
and `GCGGameBriefBin`, without `app_id` and `thread_index` (multi routing is by subject, not
recorded in the save). `GcgDuelLink` is never saved. The `GcgSettle` offline op is 015's queue.

## Events and intents

See "Intents and events" above. Crossings: the duel table dungeon is reached by intent (032
mechanism 2); open states are a direct call down to player-core (same side); everything that
talks to multi is an intent the game executes.

## Packets

See the table above. Orderings the client depends on: `GCGGameBriefDataNotify` before
`GCGStartChallengeRsp`, both before the dungeon entry sequence; per operation, multi's packs
before its `GCGOperationRsp` (037 keeps them in order, this crate forwards in arrival order);
`GCGSettleNotify` after the last message pack.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `GCGCardExcelConfigData`, `GCGCharExcelConfigData`, `GCGCardFaceExcelConfigData`, `GCGDeckBackExcelConfigData`, `GCGDeckFieldExcelConfigData`, `GCGDeckStorageExcelConfigData` | deck system | exist |
| `GCGGameExcelConfigData`, `GCGGameRewardExcelConfigData`, `GCGChallengeExcelConfigData` | levels, rewards, challenges | exist; every level id is a game id (checked on 7.2 data) |
| `GCGWorldLevelExcelConfigData`, `GCGBossLevelExcelConfigData`, `GCGCharacterLevelExcelConfigData`, `GCGQuestLevelExcelConfigData`, `GcgOtherLevelExcelConfigData` | level families | exist |
| `GCGLevelExcelConfigData`, `GCGProficiencyRewardExcelConfigData` | growth and proficiency rewards | exist |
| `GCGWeekLevelExcelConfigData`, `GCGWeekRefreshExcelConfigData`, `GCGSceneDistributionExcelConfigData`, `GCGScenePointExcelConfigData`, `GCGSceneConstNpcExcelConfigData` | stage 3 | exist; the refresh and seating keys scrambled, read through aliases located by value (Weekly guests); `openQuestId` holds no quest id on 7.2 and the client never reads it (`079#gcg-week-guest-open-conditions`) |
| `MaterialExcelConfigData` (`ITEM_USE_GAIN_GCG_*`), `OpenStateConfigData`, `ConstValueExcelConfigData` (`CONST_VALUE_GCG_*`) | items, gates, limits | exist |
| `GCGArenaScheduleExcelConfigData`, `GCGArenaValueExcelConfigData` | arena schedules, run limits | exist, both optional; the value row's limits read through `IJIPPEKAPHJ` (fails) and `MGDDHIIPHBD` (wins), a row without either key fails the load, the rest unnamed |
| `ConstValueExcelConfigData` `CONST_VALUE_GCG_TAVERN_SCENE_ID`, `_GROUP_ID`, `_CONST_NPC_COUNT`; `GCGWeekLevelExcelConfigData.isUseStandScenePoint` | tavern scene | exist (1076, 201076002, 4; six standing guests); `CONST_VALUE_GCG_TAVERN_REFRESH_INTERVAL` is not in the 7.2 table (`079#gcg-tavern-refresh-interval`) |
| `RewardExcelConfigData` rows with item 146 | Invokation exp | exist (254 rows) |
| `GCGMatchExcelConfigData` | match ids, `punishTimeList` | exist, `id` only; the punish list is server data (`079#gcg-match-punish-times`), config fallback |
| `DungeonExcelConfigData` 2162 to 2164 | the duel dungeon | `DUNGEON_GCG`, `DUNGEON_GCG_REPLAY`, `DUNGEON_GCG_WATCH`; every duel loads 2162 |
| Skill scripts | every duel | **blocked** in 076 |

## Tests

Unit tests:

- `a_deck_with_31_cards_is_saved_but_not_valid`
- `a_third_copy_of_a_card_makes_the_deck_invalid`
- `a_save_inside_the_cooldown_fails_whichever_slot_it_names`
- `deck_limits_read_the_save_and_rename_cooldowns_as_milliseconds`
- `a_deck_code_is_answered_with_success_and_the_same_code`
- `a_deck_using_more_copies_than_owned_fails_with_not_enough_copies`
- `duel_deck_uses_the_games_fixed_deck_when_it_names_one`
- `opening_the_deck_system_grants_the_initial_deck_once`
- `gain_card_ops_add_counts_and_unlock_faces_backs_and_fields`
- `add_exp_levels_through_the_level_table_and_reports_each_level`
- `a_set_level_needs_its_row_and_empties_the_bar_either_way`
- `the_gm_level_notifies_each_set_and_runs_the_level_up_only_when_it_rose`
- `obtaining_item_146_adds_its_count_as_exp`
- `a_duel_kind_without_a_recovered_dungeon_loads_2162`
- `check_can_match_refuses_a_ban_a_punishment_and_an_unknown_match_id`
- `a_ban_or_a_punishment_refusal_names_its_end`
- `refusing_a_match_punishes_by_the_refuse_count_capped_at_the_list_end`
- `an_empty_punish_list_never_punishes`
- `an_arena_or_activity_duel_answers_feature_closed`
- `a_duel_of_no_level_type_answers_fail`
- `the_arena_deck_is_a_copy_that_later_edits_of_the_saved_deck_leave_alone`
- `setting_the_deck_refuses_another_schedule_a_running_run_and_an_invalid_deck`
- `a_start_needs_a_set_deck_and_no_run_and_zeroes_the_last_run_s_counts`
- `a_cancel_outside_a_run_fails_and_inside_one_keeps_the_run_for_history`
- `the_settle_counts_wins_and_fails_and_the_third_loss_ends_the_run`
- `the_fifth_win_ends_the_run_and_the_best_win_count_keeps_the_most`
- `a_settle_outside_a_run_counts_nothing`
- `a_new_schedule_moves_a_played_one_to_history_and_an_unplayed_one_leaves_none`
- `history_lists_past_runs_and_details_a_run_by_its_index`
- `the_open_schedule_runs_from_its_start_to_the_end_of_its_last_second`
- `the_limits_come_from_the_value_row_and_without_it_never_end_a_run`
- `login_names_the_open_schedule_and_whether_a_run_is_on`
- `the_active_arena_duel_s_settle_carries_the_run_s_counts`
- `a_start_in_co_op_is_refused_with_its_own_retcode`
- `an_arena_duel_in_flight_refuses_the_cancel_and_the_start`
- `only_the_active_arena_duel_s_settle_counts_on_the_run`
- `an_arena_duel_settling_after_its_schedule_closed_counts_on_its_run`
- `the_next_change_is_the_nearest_schedule_edge_after_now`
- `the_schedule_close_rolls_the_arena_over_and_re_sends_the_brief`
- `a_schedule_played_again_after_a_clock_shift_joins_its_history_entry`
- `a_player_who_never_used_the_arena_gets_no_arena_part_saved`
- `an_arena_value_row_without_its_limit_keys_fails_to_load`
- `both_7_2_arena_tables_load_with_rows_and_the_value_row_holds_the_run_limits` (real pack)
- `the_arena_part_encoding_matches_the_golden_bytes`
- `a_level_of_an_open_challenge_starts_a_pve_activity_duel_of_its_game`
- `no_open_activity_answers_activity_close`
- `a_challenge_of_another_schedule_or_none_is_refused`
- `a_game_outside_the_challenges_levels_is_refused`
- `each_slot_takes_none_or_an_affix_of_its_own_list`
- `an_affix_of_another_slot_or_none_a_repeat_or_a_wrong_count_is_refused`
- `a_duel_being_created_an_unknown_game_or_no_valid_deck_is_refused`
- `of_two_faults_the_earlier_check_answers`
- `a_pve_start_creates_its_duel_records_no_restart_and_sends_nothing`
- `a_refused_pve_start_creates_nothing`
- `a_start_keeps_its_challenge_and_affixes_for_the_settle`
- `a_win_scores_the_level_s_base_then_each_chosen_affix_in_slot_order`
- `an_affix_without_a_row_keeps_its_place_at_zero`
- `a_challenge_affix_scores_only_when_the_duel_meets_its_challenge`
- `only_a_total_above_the_kept_best_is_a_new_record_and_keeps_its_game_and_affixes`
- `a_won_pve_duel_settles_with_its_scores_and_keeps_the_best`
- `a_lost_pve_duel_settles_with_no_scores_and_keeps_no_best`
- `a_settle_of_another_duel_than_the_active_one_leaves_the_pve_run_unscored`
- `the_active_duel_s_settle_scores_nothing_when_the_pve_run_names_another_duel`
- `the_pve_part_encoding_matches_the_golden_bytes`
- `a_pve_challenge_row_reads_its_levels_and_its_obfuscated_affix_lists` (resources)
- `a_pve_challenge_row_without_its_affix_key_fails_to_load` (resources)
- `a_pve_affix_row_reads_its_type_param_and_score` (resources)
- `every_7_2_pve_challenge_offers_three_levels_that_are_games_and_two_affix_lists` (real pack)
- `every_7_2_pve_level_and_offered_affix_scores_above_zero` (real pack)
- `every_7_2_pve_affix_is_a_skill_or_names_a_challenge_row` (real pack)
- `check_start_refuses_a_locked_level_and_an_invalid_deck`
- `a_world_level_starts_only_with_its_state_open_and_its_world_challenge_unlocked`
- `a_boss_level_starts_only_with_its_state_open_and_the_level_in_its_bosss_set`
- `an_unlocked_level_never_won_counts_for_no_boss_or_tavern_watcher`
- `an_unplayable_deck_reply_answers_the_start_with_its_retcode`
- `the_gcg_level_cond_reads_the_progress_level`
- `exp_at_the_max_level_reports_an_overflow`
- `a_won_settle_triggers_gcg_level_win`
- `business_type_maps_to_its_proto_number`
- `settle_finishes_each_challenge_once_and_returns_its_reward`
- `an_achieve_fail_challenge_finishes_only_when_its_stat_stays_under_progress`
- `a_condition_type_without_a_check_keeps_the_level_locked`
- `operation_rsp_is_sent_with_the_client_seq_of_its_request`
- `an_unmatched_operation_rsp_is_dropped`
- `only_the_settle_matching_the_active_duel_notifies_and_ends_it`
- `an_expired_invite_cannot_be_accepted`
- `accepting_an_invite_creates_one_pvp_duel_for_both_and_tells_the_host`
- `declining_an_invite_tells_the_host_and_clears_it`
- `an_answer_without_a_matching_invite_is_not_allowed`
- `a_banned_guest_cannot_answer_and_learns_the_ban_end`
- `a_guest_who_cannot_enter_a_duel_is_refused_and_the_host_hears_nothing`
- `a_host_who_cannot_enter_a_duel_is_named_to_both`
- `a_banned_host_or_guest_cannot_be_part_of_an_invite`
- `an_invite_duel_is_active_as_pvp`
- `a_failed_invite_duel_drops_the_creating_link`
- `inviting_a_guest_notifies_the_guest_and_keeps_the_invite_on_the_host`
- `an_invite_refuses_by_host_state_then_self_then_stranger_then_guest_state`
- `a_guest_without_a_valid_deck_is_refused_with_the_target_retcode`
- `a_host_without_a_valid_deck_is_refused_before_the_guest_is_looked_up`
- `a_host_visiting_another_world_reaches_no_guest`
- `every_gcg_save_message_encoding_matches_the_golden_bytes`
- `a_player_without_saved_card_game_parts_loads_none_of_them`
- `renaming_inside_the_cooldown_fails_with_change_name_cd`
- `slots_without_a_cond_unlock_at_once_and_duel_level_slots_at_their_level`
- `the_deck_system_opens_on_3304_and_the_level_on_3300`
- `a_deck_save_before_3304_is_refused_and_the_initial_deck_still_comes`
- `a_face_item_creates_the_card_and_wears_the_face_once`
- `a_duel_deck_carries_the_current_decks_back_field_and_chosen_faces`
- `pushed_packets_go_out_in_order_before_the_answer_retires_its_op`
- `face_types_follow_the_7_2_client_gold_1_and_platinum_2`
- `asking_for_a_duel_outside_one_answers_fail`
- `going_back_to_no_duel_answers_no_game`
- `going_back_forwards_to_the_duel`
- `declining_to_go_back_gives_the_duel_up_forgets_it_and_answers_at_once`
- `unfinished_rewards_leave_out_the_challenges_the_level_already_finished`
- `a_link_goes_creating_loading_running_and_ends_with_the_matching_settle`
- `going_back_relinks_a_running_duel_and_no_game_drops_it`
- `a_check_reward_start_is_answered_with_its_own_reply_once_created`
- `a_check_reward_start_of_level_0_answers_fail_and_starts_nothing`
- `a_reward_the_bag_refuses_answers_the_check_reward_start_at_once`
- `a_guide_start_skips_the_reward_check_and_needs_its_quest_s_group`
- `a_guide_start_plays_its_quest_s_current_level_while_the_quest_runs`
- `continue_after_a_guide_level_starts_its_quest_s_current_level`
- `a_won_guide_level_moves_its_group_on_and_a_lost_one_does_not`
- `a_quest_belongs_to_the_group_its_guide_progress_step_counts`,
  `a_level_belongs_to_the_group_listing_it`, `the_current_level_is_the_first_one_not_won_and_none_past_the_last`,
  `only_a_won_current_level_moves_its_group_on` (`guide.rs`)
- `week_refresh_and_scene_rows_read_their_scrambled_keys` (017)
- `a_week_guest_takes_the_level_of_the_highest_cond_reached` (017)
- `the_week_refresh_row_is_the_highest_at_or_below_the_level` (017)
- `due_guests_grow_a_day_at_a_time_up_to_the_refresh_days`
- `a_guest_unlocks_at_the_reset_of_its_day`
- `a_roll_fills_each_day_with_the_plans_characters_first`
- `a_pick_falls_back_to_the_other_kind_then_to_busy_guests`
- `a_guest_below_its_open_level_or_before_its_open_quest_never_comes`
- `a_roll_without_a_weighted_plan_keeps_last_weeks_guests`
- `due_guests_unlock_at_the_level_their_conds_reach`
- `the_week_refreshes_once_per_monday_reset`
- `a_level_up_into_a_longer_week_appends_guests_and_keeps_the_old_ones`
- `a_pin_refuses_an_unknown_repeated_or_extra_guest_and_keeps_the_week`
- `a_pin_refreshes_to_the_given_guests_in_order_and_unlocks_the_due_ones`
- `the_week_notify_lists_unlock_times_and_next_mondays_reset`
- `a_week_start_needs_both_states_the_guest_its_level_and_its_unlock`
- `a_week_start_carries_the_guest_and_the_weeks_refresh_and_finish_times`
- `a_won_settle_of_this_week_finishes_its_guest_once_every_challenge_is_done`
- `a_settle_naming_another_guest_or_level_or_too_few_params_grants_nothing`
- `a_settle_of_a_past_week_grants_and_drops_its_level_only_while_its_guest_was_unfinished`
- `a_refresh_drops_the_challenges_of_the_finished_guests_only`
- `a_refresh_notifies_the_finished_guests_levels_once_each_and_nothing_without_one`
- `a_finished_guest_shows_finished_in_the_week_notify`
- `a_week_start_carries_its_guests_params_and_skips_the_level_conds`
- `a_challenge_counts_the_settled_controllers_own_counter`
- `proficiency_alone_leaves_the_challenges_as_they_are`
- `a_level_is_all_finished_only_once_each_of_its_challenges_is`
- `a_finished_week_guest_adds_one_to_its_watcher`
- `a_challenge_progress_watcher_adds_its_challenges_and_may_ask_for_a_win`
- `a_start_forbids_the_challenges_the_bag_refuses`
- `a_settle_keeps_multis_forbidden_challenges_and_names_the_winner`
- `a_seat_keeps_its_forbidden_challenges_into_its_settle_and_snapshot` (multi)
- `a_match_needs_a_valid_current_deck_and_no_duel`
- `refusing_a_match_without_a_row_records_nothing`
- `a_formed_match_duel_is_active_and_briefs_the_client`
- `a_match_duel_multi_failed_to_create_starts_nothing`
- `a_running_duel_is_briefed_again_as_a_relog_on_a_scene_entry`
- `no_duel_no_brief_on_a_scene_entry`
- `the_login_burst_leaves_the_duel_brief_to_the_scene_entry`
- `a_quest_start_plays_its_quest_level_only_while_the_quest_runs`
- `a_quest_the_level_table_lacks_plays_the_one_unlisted_level_its_win_step_names`
- `a_quest_start_without_a_level_row_plays_its_win_step_s_level_while_the_quest_runs`
- `every_7_2_quest_level_row_is_its_quest_s_win_step_and_only_7052604_s_level_is_added` (real pack)
- `a_character_start_needs_the_invite_of_its_character_and_level`
- `any_other_duel_dismisses_the_invited_character`
- `levels_unlock_at_their_gcg_level_and_the_hard_level_once_it_can_start`
- `only_free_characters_join_and_each_once`
- `a_level_up_grows_the_held_characters_only`
- `an_invite_needs_both_open_states_and_a_known_character`
- `inviting_a_paid_character_pays_once_and_announces_it`
- `an_invite_without_a_valid_deck_is_refused_after_the_unlock`
- `a_win_named_by_a_characters_finish_cond_grows_its_levels`
- `only_a_refusal_or_a_timeout_of_a_card_game_match_names_its_match` (game)
- `a_formed_push_carries_the_teams_duel_and_no_other_push_does` (game)
- `a_new_seating_is_never_the_current_one`
- `seatings_are_weighed_by_their_own_id`
- `regulars_past_their_pre_quest_are_drawn_the_ones_not_in_a_quest_first`
- `a_standing_guest_takes_a_stand_point_before_anyone_sits`
- `seats_past_the_last_point_stay_unseated`
- `a_refresh_reseats_the_regulars_and_the_unlocked_guests_and_names_the_cat_suite`
- `a_refresh_without_another_seating_keeps_the_scene`
- `new_guests_take_the_points_nobody_holds`
- `no_guest_is_seated_before_a_first_seating`
- `the_notify_lists_seated_regulars_and_unlocked_guests_not_busy_in_a_quest`
- `a_const_start_needs_its_regular_seated_on_that_level`
- `a_const_level_that_cannot_start_answers_const_level_locked`
- `a_const_start_plays_a_seated_regulars_level_with_its_id_as_param`
- `entering_the_tavern_alone_reseats_it_and_tells_the_player`
- `a_lone_entry_within_12_seconds_of_the_last_reseat_keeps_the_seats`
- `a_crowded_tavern_a_return_from_a_duel_an_invite_or_a_duel_keeps_the_seats`
- `before_3309_an_entry_reseats_nothing_and_lists_nobody`

In-game checks live in `docs/CATALOGUE.md` (12, Genius Invokation TCG) under the feature each
proves:

- The opening quest, Invokation exp and the login burst: GCG-1, GCG-2, GCG-5.
- Cards, faces and the card shop: GCG-6, GCG-7, GCG-15.
- The deck builder: GCG-11, GCG-12, GCG-13, GCG-14.
- Starting a duel (the reward check, the duel kinds, the world NPC start): GCG-19, GCG-20, GCG-24.
- Back to duel, the settle screen and challenges: GCG-26, GCG-28, GCG-34.
- The tavern's regulars and co-op invites: GCG-39, GCG-44.
- Random matching and its punishment: GCG-45, GCG-46.

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/gameserver/src/`):
  `player/card_game/player_gcg_comp.cpp` (`startSingleGame`, `startMultiGame`,
  `createAndEnterGCGDungeon`, `onOfflineOpExec`, `settle`, `notifyAllData`, `checkCanEnterGame`,
  `checkCanMatch`, `onMatchConfirmRefuse`), `player/item/player_item_comp.cpp`
  (`addVirtualItem`: item 146 to `addExp`), `player/match/player_match_comp.cpp`
  (`MATCH_TYPE_GCG` in `onPlayerStartMatchReq`, `startMatch`, `onPlayerConfirmMatchReq`),
  `player/card_game/gcg_deck_system.cpp` (`saveDeck`, `checkDeckValid`, `onDeckSystemOpen`,
  `addCard`, `unlockCardFace`), `player/card_game/gcg_basic.cpp` (`addExp`, `tryLevelUp`,
  `invite`, `inviteApply`), `player/card_game/gcg_level_challenge.cpp` (`onSettle`,
  `checkLevelUnlockCondIsMeet`, `tryUnlockBossChallenge`),
  `player/card_game/gcg_tavern_challenge.cpp`,
  `player/card_game/gcg_week_challenge.cpp`, `player/card_game/gcg_tavern_scene_builder.cpp`,
  `handler/player_gcg_handler.cpp` (every client and server GCG message).
- hk4e-sources: `multiserver/src/service/match/gcg_match_pool.cpp`, `gcg_match_team.cpp` (the
  GCG match pool, for 037).
- hk4e-sources: `hk4e_proto/src/server_only/bin.server.pb.cc` (`PlayerGCGCompBin` and its
  parts), `bin_common.server.pb.cc` (`OfflineOpGCGSettle`), `cmd_gcg.server.pb.cc`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gcg.proto` (`GCGDS*`, `GCGStartChallengeReq`,
  `GCGTCInviteReq`, `GCGSettleNotify`, `GCGInviteGuestBattleReq`, `GCGBasicDataNotify`),
  `cmd_gcg_common.proto` (`GCGGameBusinessType`, `GCGLevelType`).
- animegamedata2: `ExcelBinOutput/GCG*ExcelConfigData.json`, `MaterialExcelConfigData.json`,
  `OpenStateConfigData.json`, `ConstValueExcelConfigData.json`.

## Tasks

- [x] Report to the lead for 032: the `LeaveDungeon` executor (050's `quit`), the
  `GcgExpOverflowed` route (built in `seam/quest.rs` as a trigger, not a fact), and the
  `BusinessType` to `u32` mapping in the create executor.
- [x] Watcher and quest reports: the card game leaf watchers in `watchers.rs`,
  `GCGLevelLockExcelConfigData` rows and official `addExp` with `GcgExpOverflowed`,
  `QUEST_COND_GCG_EXP_OVERFLOW` and `QUEST_CONTENT_GCG_LEVEL_WIN` in player-quest; tests first.
- [x] `GCG_FINISH_WEEK_CHALLENGE` (with stage 3) and `GCG_CHALLENGE_PROGRESS` as `Leaf` entries,
  the progress read from the settle's per-controller stats (see step 9). `GCG_OBTAIN_COIN` stays
  unraised, as official.
- [x] `open-shen-resources` rows for the deck system, level, reward, challenge, growth,
  proficiency and match tables in Data (with 076's `GcgTables`), parse tests on inline JSON, and
  the level-id-is-game-id test on the test pack.
- [x] `open-shen-resources` rows for the stage 3 tables (`GCGWeekLevelExcelConfigData`,
  `GCGWeekRefreshExcelConfigData`, `GCGSceneDistributionExcelConfigData`,
  `GCGScenePointExcelConfigData`, `GCGSceneConstNpcExcelConfigData`), with parse tests.
- [x] `proto/save.proto` and the golden tests; `persist.rs` entries.
- [x] `deck.rs`, then the `GCGDS*` handlers (the stage 1 tests were written with the code).
- [x] `deck.rs`, `items.rs`, `duel.rs`: rerun the stage 1 tests written with their code against
  `todo!()` stubs and watch each fail.
- [x] `items.rs` with the on-gain op table.
- [x] `progress.rs` and `challenge.rs` tests first, implement.
- [x] `duel.rs`: the `on_push` ordering test; intents.
- [x] `duel.rs`: link state machine tests (`LinkState` is set but nothing reads it yet).
- [x] Game executors in `src/open-shen-game/src/multi/gcg.rs` with 036's glue, and the plugin
  added to the game binary.
- [x] `login.rs` burst at rank 6800 (report it to 031).
- [x] Recover from the 7.2 client which `CONST_VALUE_GCG_DUNGEON_ID` dungeon each duel kind loads
  and the GCG match `punishTimeList`; record how each was obtained. Every duel loads 2162; the
  punish list is server data (Progress 11-24-2026).
- [x] `duel.rs`: `GCGStartChallengeByCheckRewardReq` on base command 1775: the reward check of
  official `onGCGStartChallengeByCheckRewardReq`, the start, and its own reply.
- [x] Verify `GCGStartChallengeByCheckRewardReq`'s 7.2 id 834, its fields (`level_type` 8,
  `level_id` 9, `config_id` 13) and the reply's two exceeded lists from the 7.2 client (009
  Inputs 1: only the single-file export holds them), then map them in v72; record how each was
  obtained.
- [x] World challenge and boss unlocks in `unlock.rs` with `FINISH_LEVEL_CHALLENGE` in
  `is_unlocked`, proficiency on a level's first win only, and the 3300 and max level guards of
  `gain_exp`, as official; tests first.
- [x] Integration M review fixes: a world or boss start checks its open state and unlock, the
  boss and hard character watchers need level data, the level-up hooks run before the growth
  notify in official order, `unlock` is crate-private.
- [x] Stage 2: tavern characters, random matching (`check_can_match`, `on_match_refused`,
  `on_match_formed`), boss and quest levels, level rewards; report the `MATCH_TYPE_GCG` routing
  to 071's owner and the GCG match pool to 037's.
- [x] Stage 2: `invite.rs`, once `GCGApplyInviteBattleReq` has a 7.2 id. `GCGInviteGuestBattleReq`
  is 8032 (009, 11-24-2026, likely: cmd id getter and AstaPS); the replies and notifies were
  already mapped (27960, 2160, 6791, 9200). The apply request is one of four unmapped bool
  classes carrying `is_agree`, not told apart statically (runtime request).
- [x] Stage 3: locate the week refresh and scene distribution fields through their 3.4 names
  (reported to 018's owner), then `week.rs`.
- [x] Stage 3: the week duel start and settle (official `startWeekLevel`, `onSettle`, dropping a
  finished guest's level challenges at refresh); tests first.
- [x] Stage 3: the tavern scene builder (`GCGTavernNpcInfoNotify`, scene points, the cat suite
  through the tavern group's `EVENT_GCG_TAVERN_SCENE_REFRESH`, the regulars' const starts); see
  "Tavern scene". Not built: its game-time gate (`079#gcg-tavern-refresh-interval`) and the
  regulars' quest broadcast; `character_npc` came with the tavern info (Progress 11-26-2026).
- [x] The invited character's seat: `GCGTCTavernInfoNotify` on tavern entry and its sit, stand
  and clear broadcasts with `character_npc`; tests first.
- [x] Recover from the 7.2 client which of `GCGTCTavernInfoNotify` fields 3 and 10 is
  `is_owner_in_duel` and which `is_last_duel_win` (Progress 11-26-2026), then set both.
- [x] Recover from the 7.2 client which scene point the invited character takes (seating
  `inviteScenePoint` 1 or 4, or `CONST_VALUE_GCG_TAVERN_POINT_ID`'s 8): 8 (Progress
  11-27-2026); the seat moved to 8 for the 7.2 client per open question 3 (12-01-2026).
- [x] Recover from the 7.2 client what `GCGWeekLevelExcelConfigData.openQuestId` holds (101 to
  201, no quest), which of `CIEAGKLCHJK` and `PPECGHPKAPM` is `gcgLevel`, and which seating list
  is the basic one; record how each was obtained. The client reads none of them; the order is
  settled from the data, `openQuestId` is server data (Progress 11-24-2026).
- [x] Watcher and quest reports: 061's 13 GCG trigger kinds as `Leaf` entries reported from
  `progress.rs`, `items.rs`, `deck.rs` and `challenge.rs`; `GcgExpOverflowed` raised on a
  `GCGLevelLock` row as official `GCGBasic::addExp` (`progress.rs` raises it at the max level
  today) and its fact writer; 059's `QUEST_COND_GCG_EXP_OVERFLOW` and
  `QUEST_CONTENT_GCG_LEVEL_WIN`; tests first.
- [x] Create `crates/open-shen-feature-gcg/INDEX.md` with the in-game items.
- [x] Integration N review fixes: `GCGSettleNotify` carries the forbidden challenges (built at the
  settle, never finished) and multi's winner controller; tests first.
- [x] The duel's `GCGDuel.forbid_finish_challenge_list` from multi: the start carries the
  forbidden set in `GcgPlayerData` (official `fillGCGDuelExtra`), multi's seat keeps it and
  returns it in `GcgSettle`.
- [x] Level rewards: `GCGGrowthLevelTakeRewardReq` as official `takeLevelReward` (see "Progress
  and challenges"), and `GCGGrowthLevelTakeRewardRsp`'s 7.2 id and fields from the client; tests
  first.
- [x] Recover from the 7.2 client which of `GCGTavernNpcInfoNotify`'s two unmapped lists (7.2
  fields 5 and 9) is `week_npc_list` and which `const_npc_list`; record how it was obtained. The
  tavern scene builder's NPCs reach a 7.2 client only through them. Static: the client's reader
  fills field 5 and field 9 with `GCGTavernNpcInfo` entries, and its handler places field 5's as
  tavern NPC kind 2 (`Week`) and field 9's as kind 3 (`Const`); mapped in the v72 overrides.
- [x] Design the arena, PvE activity and pick duels from the 7.2 client (see "Activity duels
  from the 7.2 client"); the missing command ids are listed as client recovery in
  `docs/CHECKLIST.md`.
- [x] Arena: `GcgArenaCompBin`, `GCGSetArenaDeckReq`, `GCGStartArenaChallengeReq`,
  `GCGCancelArenaChallengeReq` and the arena settle, once `GCGGetArenaScheduleInfoReq`/`Rsp` have
  7.2 ids; tests first.
- [ ] Arena run duels: the arena match (`079#gcg-arena-match-pool`), the 7.2 request that queues
  it, and an `ARENA` business type through multi and the game glue. Blocked: server data (GCG-102).
- [ ] PvE activity: the start from `GCGPVEStartGameReq` (330), the PvE settle with its score,
  the activity's `GCGPVEDetailInfo` and the Endless Swarm and puzzle stages are built; the
  affixes' effects wait on `079#gcg-pve-affix-skills` and a refusal's reply on a 7.2 id for
  `GCGPVEStartGameRsp`, which the 7.2 client cannot tell (12-04-2026); the stage starts are
  recovered and `is_gcg_pve_mode_open` gates nothing natively; the Endless Swarm reserve lineup and round limit and the puzzles'
  win conditions are engine rules not built. Blocked: server data and client recovery (GCG-103).
- [x] Pick duels: `GcgPickDraftRow` and `GcgPickGroupRow` in resources, and `pick.rs`: the draft
  of one player against the AI seat (rounds, select, confirm, the AI's and the expiry's picks,
  detail, give up, the rejoin prompt) and its duel with the picked deck; tests first (GCG-104).
- [x] Pick duels, review fixes and the hook-up: validated overlay rows, playable candidates of
  distinct characters, journey candidates from the stage list, the AI's picks in the duel, an
  update per round, other duel starts refused during a draft, no proficiency, and a formed
  Heated Battle Mode pick team opening the draft (GCG-104, GCG-110, GCG-111).
- [x] Pick duels, two players: the draft of two matched players in multi, the seat's link and
  its calls on `gcg.pick.call` (GCG-104, GCG-110, GCG-111).
- [ ] Pick duels, rest: a journey opener on the 7.2 client, the replies. Blocked: server data
  (`079#gcg-pick-draft-rules`, `079#gcg-heated-battle-mode-rules`), client recovery and open
  questions 5 and 6 (GCG-104).
- [x] Heated Battle Mode: the `GCG_FESTIVAL` open flag, the festival match check and its game
  through multi, and Omnipotent Guide (see "Heated Battle Mode"; GCG-106, GCG-107).
- [x] Heated Battle Mode: The Profound Purpose of Practice and Reinforcements from their cards'
  text (see "Heated Battle Mode"; GCG-108, GCG-109).
- [x] Heated Battle Mode's pick rule sets: Sprinting Stratagems' 510401 from its card text,
  the missing festival match rows as id-only rows, both pick modes in `is_built` (GCG-109,
  GCG-110, GCG-111).
- [ ] Heated Battle Mode's pick rule sets, rest: the AI fallback of a pick match and the six
  random action cards. Blocked: server data (GCG-110, GCG-111).
- [x] Official `startMultiGame` on the invite path: both players' active duels given up before
  the invite duel's create (see "Give up"; GCG-44). `GCGTavernChallenge::onGiveUp` stays unbuilt
  by design: no 3.4 caller, and its body is the built tavern leave.
- [x] Official GM `GCG_GROWTH LEVEL` (`GCGBasic::onGMSetLevel`) as `progress::set_level` and
  `gm_set_level`, behind 034's `gcg level` (ACC-345, GCG-67's Marjorie setup).

## Open questions

1. ~~Official 3.4 has no card game arena, PvE activity or pick duel; each needs a design.~~
   Answered (human, 11-26-2026): "Design and build them from the 7.2 client now". Designed under
   "Activity duels from the 7.2 client"; building waits on the client recovery listed there.
2. The 7.2 weekly guest page's progress bar shows the week's gain of a card game reward item
   against `GCGWeekRewardExcelConfigData`'s weekly cap (see "Weekly guests"), which 3.4 lacks.
   Should the server count each week's card game reward items, per item and reset on the
   Monday reset, and send them in `GCGWeekChallengeInfoNotify` (4, with the card game level at
   15) and `GCGSettleNotify` (13)? Counting alone changes no reward; capping the rewards by it
   would be stricter than 3.4, so off by default. Which card game rewards count, and whether 15
   is the current level or the level of the week's refresh, are not recovered.
3. The 7.2 client places the owner's avatar in a tavern duel only when the invited character
   sits on point 8 or 9 (see "Tavern characters", client recovery 11-27-2026), while the build
   seats it on the seating's `inviteScenePoint` 1 or 4 as official reads the 7.2 rows (human,
   11-26-2026). Seat the invited character on 8 and stand it on 9 for the 7.2 client?
   Answered (human, 11-28-2026): 8 and 9 for the 7.2 client, 1 and 4 kept for older clients,
   set up as a per-protocol option. Built 12-01-2026 ("Tavern characters", the seat per
   protocol; GCG-41).
4. A card game arena start in co-op answers `GCG_ARENA_START_CHALLENGE_IN_MP_MODE` (12346), an
   orchestrator assumption (q251) pending the human: base `retcode.proto` carries the retcode,
   official 3.4 has no arena to show the check. Keep the refusal? Queueing for the arena's match
   201 in co-op is refused the same way, so a run's duel never starts from co-op.
5. How does a 7.2 player start a pick duel? The 7.2 client has neither `JourneyStartPickGameReq`
   nor `JourneyInvitePickGameReq` (see "Pick duels", client recovery 11-28-2026), while
   `GCGPickDetailNotify` carries a `match_id` and a business type. Open the draft from a card
   game match (which pool and which business type), from another request, or leave pick duels
   unbuilt for the 7.2 client? Partly answered (11-29-2026): Heated Battle Mode's Sprinting
   Stratagems and Tactical Formation are pick drafts, looked up by match id, and a journey
   stage's by its level game id (built, "Pick duels"). The Heated Battle Mode pick page keeps the
   plain page's match start (static, 11-29-2026), so a formed pick match opens the draft (built);
   which 7.2 request opens a journey draft stays open.
6. A pick draft with no round time (the wiki draft) whose player logs out and never comes back
   keeps its room until a restart, and a relog on another node can open a second one. Close such
   a draft at logout (the rejoin prompt then only serves drafts with a round time), close it a
   grace time after logout (how long?), or keep it as built? The same holds for a two-player
   draft in multi (11-29-2026): a relog loses the seat's link, and the other seat waits; multi
   drops the draft once both seats are offline (agent, 11-29-2026). Built on the assumed answer
   (q364, 11-30-2026): the two-player seat's link is saved, so a relog gets the rejoin prompt
   and its yes re-sends the draft state to the returning seat, on whichever node it is now
   (see "Pick duels"). The lone draft's room still stays until a restart.

## Progress

- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#gcg-skill-configs`.
- [11-21-2026] (05:15:12) `GcgTables` rows for this plan landed in `excel/gcg.rs`; the stage 3
  tables are split into their own open task. `GcgTables::load` is not wired into `ResourcePack`
  yet.
- [11-21-2026] (06:51:43) `GcgTables` now loads under `Area::Gcg` in `ResourcePack`
  (`ResourcePack::gcg()`); a `cardGroupId` deck goes to 076 as `SeatKind::Fixed`.
- [11-21-2026] (08:13:20) Stage 1 crate built: save parts, deck rules and handlers, cards from
  items, exp and the level cond, challenge judgement and the settle core, the duel link, the
  login burst. Tests for `progress.rs`, `challenge.rs` and `persist.rs` were watched failing
  against `todo!()` first; `deck.rs`, `items.rs` and `duel.rs` tests were written with the code.
  Agent picks: deck system open state 3300; face type is the face row id mod 100; challenges and
  proficiency only on a win; challenge types with params or no plain counter stay unfinished;
  every duel loads dungeon 2162 at point 0; exp at the max level is dropped; level 0 counts as 1;
  settle option `Exit` only, others answer `FAIL`. Not registered for want of a base command id:
  `GCGStartChallengeReq`, `GCGInitFinishReq`, `GCGAskDuelReq`, `GCGBackToDuelReq`,
  `GCGDSDeleteDeckReq`, `GCGDSChangeCurDeckReq`, `GCGDSChangeCardBackReq`, `GCGDSChangeFieldReq`,
  `GCGDSChangeCardFaceReq`; `GCGOperationRsp`, `GCGInitFinishRsp`, `GCGBackToDuelRsp` and the
  face, back and field unlock notifies cannot be sent. Not built: quest and watcher reports (no
  `GcgLevelWin` trigger yet), level rewards, unlocks of boss and tavern levels, match checks.
- [11-21-2026] (09:19:05) Review fixes on `feat/feature-gcg`:
  - A part with no saved bytes is left unloaded, so a missing `GcgActiveDuel` no longer reads as
    duel 0.
  - Only a settle naming the active duel removes it and the link; another duel's settle is still
    rewarded.
  - The deck system opens on 3304 and level 1 on 3300, as official; deck slots unlock as official
    `tryUnlockDeck` at login, on open and on each level up, resent in `GCGDSDataNotify` (agent).
  - Faces are `GCGCardFaceType` values (gold 1); a face item creates its card and wears the face.
    The platinum number is not recovered, so platinum items unlock nothing yet.
  - The start answer echoes the request; `CreateDuel` carries `DuelProfile` and the current
    deck's back, field and faces; `AskDuel`, `BackToDuel` and `GiveUpDuel` carry the verify code.
  - The rename cooldown is enforced per session; `is_only_check` starts none (agent).
  - Unregistered for want of a 7.2 command id, now with the other unmapped handlers:
    `GCGDSChangeDeckNameReq` and `GCGSettleOptionReq`. Sent without a 7.2 id, so dropped on 7.2:
    `GCGGameBriefDataNotify`, `GCGSettleNotify`, `GCGAskDuelRsp` (and `GCGDSDeckUnlockNotify` has
    no base id at all). Full unmapped list: `GCGStartChallengeReq`, `GCGInitFinishReq`/`Rsp`,
    `GCGAskDuelReq`/`Rsp`, `GCGBackToDuelReq`/`Rsp`, `GCGOperationRsp`, `GCGSettleOptionReq`/`Rsp`,
    `GCGSettleNotify`, `GCGGameBriefDataNotify`, `GCGDSChangeDeckNameReq`, `GCGDSDeleteDeckReq`/`Rsp`,
    `GCGDSChangeCurDeckReq`/`Rsp`, `GCGDSChangeCardBackReq`/`Rsp`, `GCGDSChangeFieldReq`/`Rsp`,
    `GCGDSChangeCardFaceReq`, `GCGDSCardFaceUnlockNotify`, `GCGDSCardBackUnlockNotify`,
    `GCGDSFieldUnlockNotify`, `GCGDSCurDeckChangeNotify`, `GCGGrowthLevelTakeRewardReq`/`Rsp`.
  - Not built: the `GiveUpDuel` call sites (leaving the duel table, starting another duel).
  The new tests were seen failing first, against the old code or `todo!()` stubs, except
  `pushed_packets_go_out_in_order_before_the_answer_retires_its_op` and the profile half of
  `a_started_duel_carries_the_profile_and_the_current_decks_cosmetics`, written after their code.
- [11-21-2026] (10:21:39) Second review fixes on `feat/feature-gcg`: a settle notifies and ends
  the active duel only when its duel id, verify code and business type all match, as official
  `onOfflineOpExec`; any other settle is still rewarded without a notify. A deck save while 3304
  is closed answers `OPEN_STATE_NOT_OPEN`, as official, so the initial deck still comes. Both
  tests were seen failing first.
- [11-21-2026] (12:26:53) 7.2 ids recovered from the 7.2 client and its obfuscated dump (009); base
  gives the 23 GCG messages that lacked one commands 1741 to 1763. Registered:
  `GCGStartChallengeReq`, `GCGInitFinishReq`, `GCGAskDuelReq`, `GCGBackToDuelReq`,
  `GCGSettleOptionReq` and the `GCGDSChangeDeckNameReq`, `GCGDSDeleteDeckReq`,
  `GCGDSChangeCurDeckReq`, `GCGDSChangeCardBackReq`, `GCGDSChangeFieldReq` and
  `GCGDSChangeCardFaceReq` handlers; the plugin is still not in the game binary.
  `GCG_CARD_FACE_PLATINUM` is 2 (test seen failing first), so platinum items unlock their face.
  Every id the 11-21-2026 (09:19:05) entry listed as unmapped is now mapped; the v72 messages still
  lack `GCGAskDuelRsp.duel` and `GCGSettleNotify`'s settle details (their types have no 7.2
  numbering), `GCGGameBriefData`'s `player_brief_list`, `game_uid` and `verify_code`, and
  `GCGDSDataNotify`'s unlock lists, so the slot resend reaches a 7.2 client without its slots, and
  `GCGDSCardNumChangeNotify` maps no field at all. Not built (new behaviour, left out): sending
  `GCGOperationRsp`, the face, back, field and deck unlock notifies and `GCGDSCurDeckChangeNotify`,
  and `GCGGrowthLevelTakeRewardReq`'s handler.
- [11-21-2026] (13:07:53) Review fixes on `fix/proto-v72-gcg-home-ids`, against the 12:26:53
  entry, which stays as written: `GCGSettleNotify` 2722 and `GCGDSChangeDeckNameReq` 2004 are
  unmapped again, since only the single-file export holds them (009), so `GCGSettleNotify` is
  dropped on 7.2 and the rename handler is unreachable there; `GCGDSChangeCardFaceRsp` now
  carries the card at 12 and the face at 13, and `GCGDSChangeDeckNameRsp` `is_only_check` at 5.
  `GCGAskDuelReq` with no duel answers `FAIL`, and `GCGBackToDuelReq` answers
  `GCG_BACK_DUEL_NO_GAME` with no duel and an empty reply when declined, forwarding only
  `is_back` (three tests, seen failing first). `GCGStartChallengeByCheckRewardReq` (834) is the
  client's first start request and is not built, so NPC duels cannot start from a 7.2 client yet.
  Still not sent: `GCGOperationRsp`, and `GCGBackToDuelRsp` after a forwarded back.
- [11-21-2026] (13:30:42) Second review fixes on `fix/proto-v72-gcg-home-ids`, after the human
  ruling that ids and field numbers only the single-file export holds are verified from the
  client first (009 Inputs 1). Unmapped on 7.2, so dropped there: `GCGDSChangeCardBackRsp`,
  `GCGDSChangeFieldRsp`, `GCGGrowthLevelTakeRewardRsp`, `GCGDSCardBackUnlockNotify` and
  `GCGDSFieldUnlockNotify`. Sent with no fields on 7.2: `GCGAskDuelRsp`, `GCGInitFinishRsp`,
  `GCGBackToDuelRsp`, `GCGSettleOptionRsp` and `GCGGameBriefDataNotify`; `GCGBackToDuelReq` and
  `GCGSettleOptionReq` arrive with no fields, so every settle option reads as none and is refused.
  `on_back` no longer reads `is_back` and forwards every back with a duel (test seen failing
  first); the decline, with its give-up and the removal of `GcgActiveDuel` and `GcgDuelLink`,
  waits on the number. The settle and decline checks now name these prerequisites.
- [11-22-2026] (16:33:16) Design for the game side, `feat/game-gcg-executors`: the `feature-gcg`
  Cargo feature (game and facade, in `all-logic`) puts `PLUGIN` in `stock_plugins`, and
  `src/open-shen-game/src/multi/gcg.rs` holds the glue.
  - Executors on 036's `ServerCalls`: `CreateDuel` calls `gcg.duel.create` on the uid's
    partition with one `GcgPlayerData` (profile, deck, faces, back, field, `fixed_deck`) and
    `business_type` from `BusinessType::wire`; the reply, or `FAIL` when multi never answers,
    goes to `on_created` with the brief taken out of its `GCGGameBriefDataNotify`.
    `ForwardDuelInit` and `ForwardDuelOperation` publish `gcg.duel.init` and `gcg.duel.operate`
    on `of_key(duel_id)` with this game's id, one world's publishes in order (mp's `in_turn`).
    `AskDuel`, `BackToDuel` and `GiveUpDuel` call `gcg.duel.ask`, `back` and `give_up` on
    `of_key(duel_id)`: the ask's board, or a bare `GCGAskDuelRsp` with the retcode, goes to
    `on_ask_reply`; the back's retcode to `on_back_reply`; a `GCG_BACK_DUEL_NO_GAME` ask or
    give-up also forgets the duel through `on_back_reply`, and the ask leaves the duel table
    (037: a duel multi lost). `LeaveDungeon` runs world-dungeon's `quit(QuitReason::Client)`,
    registered with the world-dungeon plugin.
  - `R.game.{id}.push.gcg`: its own subscription task, started beside multi's other pushes; each
    push runs `on_push` in the player's world before the next is read, so packets keep client
    order. An undecodable packet is dropped alone.
  - `OfflineOpKind::GcgSettle`: a stock offline op handler mapping transport's `GcgSettle` into
    `Settle` for `duel::apply_settle`.
  - Unit tests for the pure mappings only: the create request, the create reply, the operate
    payload, the push, the ask answer and the settle. The calls, the subscription and the
    registrations are wiring, left to the in-game checks.
- [11-22-2026] (19:46:59) Game executors built on `feat/game-gcg-executors` as designed above; the
  ten mapping tests were seen failing against `todo!()` stubs first. Not built: the
  `GcgExpOverflowed` writer, since player-quest has neither a `gcg_exp_overflow` fact nor a
  `QUEST_COND_GCG_EXP_OVERFLOW` evaluator (official 3.4 raises it on a `GCGLevelLock` row in
  `GCGBasic::addExp`, not at the max level). Every duel still waits on the 834 handler, so the
  executors' in-game check is recorded on the game's `src/multi/` entry.
- [11-22-2026] (20:07:40) Review fixes on `feat/game-gcg-executors`, designed before code: the
  ask, back and give-up replies go through `ask_replied`, `back_replied` and `give_up_replied`,
  which act only while `GcgActiveDuel` still holds the called `duel_id` and verify code (a
  finished room answers `SUCC` to a back in its linger, after the settle ended the duel here);
  the queued ask is answered either way. Unit tests drive those three on a bare world. The
  `push.gcg` reader no longer awaits a world: pushes go into an unbounded queue drained in order
  by one forwarding task, like `match.result`, since a full subscription drops messages.
- [11-23-2026] (04:08:59) `feat/feature-gcg-npc-duel-start`: `GCGStartChallengeByCheckRewardReq`
  gets base command 1775 (Base gaps) and `duel::on_start_by_check_reward`, designed in "A duel,
  end to end" step 1: guide, break and quest levels start at once, level 0 answers `FAIL`, any
  other level is refused at once when 055's `check_loose` (official's front-loose check, notify
  off) refuses a reward of an unfinished challenge; otherwise the duel starts and
  `GCGStartChallengeByCheckRewardRsp` answers after multi. `GcgDuelLink.start` holds a
  `StartRequest`, so each request gets its own reply. Agent picks: an unknown reward id is skipped
  in the check, as the settle skips it; the reply's exceeded lists stay empty. Not mapped on 7.2:
  834 and its field numbers come only from the single-file export (009 Inputs 1), so 7.2 NPC
  duels still cannot start; the new task names the verification. `LinkState` transitions are
  pinned by two tests.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked the game executors task
  (`src/open-shen-game/src/multi/gcg.rs` on 036's calls, `PLUGIN` behind `feature-gcg` in
  `src/open-shen-game/src/builder.rs`, merged from `feat/game-gcg-executors`). Added a task for
  the watcher and quest reports, which no task named; none of the 13 GCG trigger kinds has a
  `Leaf` entry on main yet. The report to the lead stays open on that writer; the stage 1 test
  reruns, stage 2 and 3, the 834 verification and the client recovery stay open.
- [11-23-2026] (05:29:34) `feat/feature-gcg-watcher-quest-reports`: watcher and quest reports
  as designed in "Progress and challenges", step 9 and "Also pushed". Official 3.4 replaces the
  earlier design: the overflow is raised at `GCGLevelLock` rows, not at the max level, and the
  cond reads a level, not a fact; `QUEST_CONTENT_GCG_LEVEL_WIN` counts every settle with a win
  flag (losses fail quests). The lock rows now hold levels as official, so level 2 waits on main
  70666, whose accept rows are missing (`079#quest-accept-data`). The settle's tail moved into
  `end_duel`; reports follow `GCGSettleNotify` as official. Not built: coin, week challenge and
  challenge progress watchers (new open task).
- [11-23-2026] (05:58:43) Follow-up on `feat/feature-gcg-watcher-quest-reports`: a level lock
  whose main's first step has no accept data is skipped and logged once, so the current pack's
  four locks no longer pin Invokation level 2; test
  `a_lock_holds_only_when_its_quests_first_step_has_accept_data`. The in-game checks are reworded
  to match.
- [11-23-2026] (05:17:01) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client; evidence in `overrides.json`, golden tests in `v72/tests/golden.rs`.
  `GCGStartChallengeByCheckRewardReq` is 834 (`level_type` 8, `level_id` 9, `config_id` 13): its
  sender's callers pass the level's config, level and type, and the reply's handler sends 28796 from
  its exceeded-items dialog with the values it kept. The reply (730) now carries
  `exceeded_item_list` at 3 (item ids shown with the player's count) and `exceeded_item_type_list`
  at 6 (item types 2 to 4, which pick the dialog's text). `GCGSettleNotify` is 2722 with
  `win_controller_id` 6, `business_type` 8, `reason` 9, `is_win` 10 and `reward_item_list` 14, read
  from the client's two settle handlers. Not mapped, so dropped on 7.2: the two challenge lists (3
  and 12, not told apart: only the UI reads them), `game_id` (15 by elimination only) and the settle
  detail oneof (four 7.2 message fields, two of one shape). With the 834 handler now on main, a 7.2
  client's NPC duel request reaches it.
- [11-23-2026] (06:08:27) Integration I and J review fix on `fix/game-integration-ij-review`:
  `GCGStartChallengeByCheckRewardReq` checks every unfinished reward with 055's new
  `loose_exceeded` and fills the reply's `exceeded_item_list` and `exceeded_item_type_list`, the
  last refusal's retcode answering, as official. The two lists reach the 7.2 client once the
  open-shen proto pointer carries the protocol repository's 7.2 numbers 3 and 6. The new test
  was seen failing on a `todo!()` stub first; fmt, workspace clippy and the feature-gcg tests
  pass.
- [11-23-2026] (06:58:00) On `feat/proto-base-escoffier-and-reward-plan`: the duel start and settle exit checks no longer wait on a
  `GCGSettleNotify` id (7.2 2722); the exit check still waits on `GCGSettleOptionReq.option`.
- [11-23-2026] (06:07:20) `feat/feature-gcg-week`: the stage 3 rows (weekly guests, week refresh,
  tavern seating, scene points, tavern regulars) with the scrambled refresh and seating keys read
  through aliases located by value (Weekly guests), and `week.rs`, designed in "Weekly guests":
  the weekly roll, the unlock day and level, the refresh on a new week, the append on a level up,
  `GCGWeekChallengeInfoNotify` in the login burst and after each change; the week saves in the
  tavern part. Agent picks: the week starts on Monday (`CONST_VALUE_GCG_RELEASE_TIME` is past),
  one notify where official may send two. The pure tests were written against `todo!()` stubs;
  the row parse tests with the rows. Not built: the week duel and settle, the tavern scene builder,
  the GM start day. `openQuestId` holds no quest on 7.2, so 27 guests never come yet.
- [11-23-2026] (06:53:26) Test-first rerun on `chore/gcg-test-first-reruns`: with every fn above
  each file's tests stubbed to `todo!()`, all 12 `deck.rs` and 3 `items.rs` tests failed, and 17
  of 19 `duel.rs` tests. The two that passed test `GcgDuelLink::take_op`, so they moved to
  `model.rs`'s tests and were seen failing against a stubbed `take_op`.
- [11-23-2026] (06:51:10) Review fixes of integration K, on `fix/game-integration-k-review`:
  nothing filled `GcgChallenges.world_unlocked` or `boss_unlocked`, so the world star and boss
  watchers never moved; `unlock.rs` now unlocks them as official `GCGLevelChallenge` (see
  "Progress and challenges"), and `is_unlocked` checks `FINISH_LEVEL_CHALLENGE`, which also opens
  the hard boss levels to a start. Tavern characters stay stage 2, so the hard character watcher
  stays at 0. Proficiency comes only on a level's first win and never with a fixed deck;
  `gain_exp` drops exp before 3300 opens and sends no notify at the max level. Not fixed here:
  7.2 `GCGSettleNotify` drops the challenge lists and `game_id` (the protocol repository's
  mapping); the duel.rs in-game check now waits on them.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`: `GCGSettleNotify` now
  maps `finished_challenge_id_list` 3, `forbid_finish_challenge_list` 12 and `game_id` 15 on
  7.2. The client's reader fills both lists into the settle view; 3 carries the field name of
  `GCGLevelChallengeFinishNotify`'s finished list, 12 the name of the duel's forbidden list, and
  15 the name `game_id` has in six other card game messages. The settle handler keeps 15 for the
  challenge business types and looks the activity journey duel up by it. The settle detail oneof
  is still unmapped.
- [11-23-2026] (08:09:04) Integration M review fixes, on `fix/game-integration-m-review`:
  `plan_start` never read `world_unlocked`, `boss_unlocked` or open states 3307 and 3306, so a
  locked world or boss level started; it now runs official `startWorldLevel` and
  `startBossLevel`'s gates first (see step 2), with `GCG_BOSS_LEVEL_LOCKED` added to 003's
  `retcodes!` list. `boss_levels` counted an unlocked hard level never played, so the hard boss
  watcher moved on the win that unlocked it; it and `hard_tavern_levels` now also need the level
  in `GcgChallenges.finished`. `gain_exp` and the lock quest level-up send
  `GCGGrowthLevelNotify` after the level-up hooks, and `unlock::on_level_up` runs before
  `week::on_level_up`, as official. `unlock` is now a private module. Tests:
  `a_world_level_starts_only_with_its_state_open_and_its_world_challenge_unlocked`,
  `a_boss_level_starts_only_with_its_state_open_and_the_level_in_its_bosss_set`,
  `an_unlocked_level_never_won_counts_for_no_boss_or_tavern_watcher`, each seen failing against
  `todo!()` stubs first; the existing start tests now carry unlocked world and boss challenges,
  and the test harness holds world challenge 1 on game 1. Not run in-game.
- [11-23-2026] (08:54:38) Integration N review fixes, on `fix/game-integration-n-review`:
  `GCGSettleNotify` left `forbid_finish_challenge_list` and `win_controller_id` empty. Transport's
  `GcgSettle` gains `winner_controller` (11), which multi fills from the duel's winner, and
  `apply_settle` builds the forbidden challenges at the settle (step 9), which `settle` no longer
  finishes. Tests: `a_forbidden_challenge_stays_unfinished_and_pays_nothing`,
  `a_settle_forbids_the_challenges_the_bag_refuses_and_names_the_winner`, the multi disconnect test
  asserting the winner controller, and the game's settle mapping test, each seen failing against
  `todo!()` stubs first; transport's `schema.lock` blessed by its lock test. Gate: fmt, workspace
  clippy with `-D warnings`, and the transport, resources, feature-shop, feature-gcg, multi,
  world-gadget, feature-exploration and game (all features) tests pass. The new in-game check is
  unticked, not run.
- [11-23-2026] (18:14:25) `fix/feature-gcg-human-findings`, from the maintainer's own play on the
  7.2 client:
  - Claiming a level reward did nothing: `GCGGrowthLevelTakeRewardReq` (5850) had no handler and
    its reply no 7.2 id. Built as designed in "Progress and challenges"; the reply is 25925 with
    `level` 1 and `retcode` 4, read from the 7.2 client's dispatch case and the class's reader.
  - No deck builder item: official 3.4 grants none; the deck builder opens with state 3304. The
    only card game item of the opening chain is the quest item 339901 in main 70665's reward
    170665. The account had 3300 to 3309 open with 70665 never accepted, its global vars
    7066501 and 7066502 unset, and its level at 1 below the gates of 3302 and 3306; its first
    step 7066501 has no accept row (`079#quest-accept-data`), so the chain cannot start yet.
  - No tavern NPCs to challenge: official places them with `GCGTavernSceneBuilder` through
    `GCGTavernNpcInfoNotify` (stage 3, not built); the tavern's three scene groups hold no NPCs,
    and the 7.2 notify maps only `character_npc`, which needs tavern characters (stage 2). The
    other two lists are 7.2 fields 9 and 5, told apart in the client's handler only by the NPC
    kind it passes on (new recovery task).
  The three level reward tests were seen failing against a `todo!()` stub of `level_reward`
  first. Gate: fmt, workspace clippy with `-D warnings` and the workspace tests pass. The claim's
  in-game check is unticked, not run.
- [11-23-2026] (22:10:36) Stage 2 on `feat/feature-gcg-tavern-matching`: tavern characters
  (`tavern.rs`: login, level-up and win unlocks, `GCGTCInviteReq` 8457 with the paid unlock, the
  invite a `CHARACTER` start needs), quest level starts (official `startQuestLevel`), and random
  matching (`matching.rs`: `check_can_match`, `on_match_refused`, `refuse_match`;
  `duel::on_match_formed`), with the game's start executor sending the seat to multi's card game
  pool and the match pushes punishing refusals and taking formed teams into their duel. Not
  built: `invite.rs`, since the guest battle invite messages have no 7.2 ids; the tavern's sit
  point and `GCGTCTavernInfoNotify` (stage 3); the cond and pre quests, which 7.2 rows lack
  (`079#gcg-tavern-character-quests`). Reported to 071's owner: the start reply goes out before
  `check_can_match`, so a refusal is a match stop without `punish_end_time`. Every new test was
  seen failing against `todo!()` stubs first. Gate: fmt, workspace clippy with `-D warnings`
  and the workspace tests pass. The new in-game checks are unticked, not run.
- [11-23-2026] (23:45:00) On `feat/m8-small-leftovers`: `refusal_end` names the ban or
  punishment end of a `check_can_match` refusal, and the game installs 071's `CardGameCheck`
  with it, so a refused card game start is answered with its retcode and `punish_end_time` as
  official, instead of a SUCC then a match stop. Test `a_ban_or_a_punishment_refusal_names_its_end`
  seen failing on a `todo!()` first.
- [11-24-2026] (00:25:38) On `fix/player-core-gcg-use-on-gain`: 055's `classify` answered `None`
  for every `ITEM_USE_GAIN_GCG_*` item, so the reward-checked duel start refused any level whose
  unfinished challenge rewards a card (`GCGStartChallengeByCheckRewardRsp` -1), and `give` of a
  card item failed. The four ops are now in 055's `ON_GAIN_OPS`, so every grant path uses the
  item on gain and `items.rs` runs on the `ItemUsed`. A face item now also sends
  `GCGDSCardFaceUnlockNotify` (7.2 25533), as official `unlockCardFace`; the back and field
  unlock notifies and `GCGDSCardFaceUpdateNotify` have no 7.2 id and are not sent. Not built:
  official `addCard`'s cap at `GCGDeckCardExcelConfigData.limit` (refused with 12206 at the cap),
  since no 7.2 column of that table is known to hold the limit (client recovery task); the
  grant's own `stackLimit` cut still applies per grant. Harness tests grant card, face, back and field items through the bag; the card,
  back and field ones were seen failing against the old `classify`, the face notify one against
  the old `items.rs`.
- [11-24-2026] (01:40:00) On `feat/feature-gcg-week-duels`: week duels (official
  `startWeekLevel` and `GCGWeekChallenge::onSettle`; a refresh drops the finished guests' level
  challenges; the week notify shows each guest's finish), `GCG_FINISH_WEEK_CHALLENGE` and
  `GCG_CHALLENGE_PROGRESS` as leaves (agent: the progress is the settled controller's own counter
  from `GcgSettle.stats`), and the forbidden challenges built at the start and carried by multi
  as official `fillGCGDuelExtra`. `GCGTavernNpcInfoNotify`'s two lists are mapped on 7.2 (week
  guests at 5, regulars at 9). Not built: the tavern scene builder, since the basic seating list
  is not recovered, so no week guest stands in the tavern yet; `GCGLevelChallengeDeleteNotify`,
  which has no command. Every new test was seen failing against `todo!()` stubs first, except
  `a_start_forbids_the_challenges_the_bag_refuses` and
  `a_week_start_carries_its_guests_params_and_skips_the_level_conds`, written after their code.
  Gate: fmt, workspace clippy with `-D warnings` and the workspace tests pass. The new in-game
  checks are unticked, not run.
- [11-24-2026] (02:52:57) On `feat/proto-v72-m8-recovery-r2` (009), client recovery:
  `GCGDSCardNumChangeNotify` (7436) is `card_id` 2 and `num` 13, `GCGDSCardProficiencyNotify`
  (7416) `card_id` 6 and `proficiency` 7, and `GCGDSCardData` `num` 4, `face_type` 6,
  `proficiency` 8, `proficiency_reward_taken_idx_list` 10, `card_id` 11 and
  `unlock_face_type_list` 14, so the login burst's cards and the count notify now reach a 7.2
  client. Not recovered: which of `ANAMDHGNCEJ` and `PHMANODCJEL` is `basicScenePointList` (no
  client code reads the seating table, and official concatenates basic first, so the order
  matters); the tavern scene builder stays unbuilt. `GCGDeckCardExcelConfigData.limit` is not in
  the 7.2 client (its one candidate column is 1 only on cards 330001 to 330015 and 331004 to
  331013), so it is server-side data (`079#card-game-card-count-limits`) and the 12206 cap stays
  unbuilt.
- [11-24-2026] (09:40:00) `invite.rs`, the host's half of the PvP guest invite, on
  `feat/m8-recovered-request-handlers`: `GCGInviteGuestBattleReq` (7.2 8032) as official
  `GCGBasic::invite`, written under "PvP guest invite" step 1 and 2 (no tavern check, official
  reads no scene; the bans and feature switch not built). Tests seen failing on a `todo!()` stub
  first. The guest's `GCGApplyInviteBattleReq` still has no 7.2 id, so the invite cannot be
  accepted. In-game check on the crate's `INDEX.md`, not run.
- [11-24-2026] (09:12:11) `fix/proto-v72-gcg-deck-slots`: the 7.2 Deck List showed every slot locked because
  `GCGDSDataNotify`'s three unlock lists had no 7.2 numbers, so login's `unlock_deck_id_list`
  never reached the client. Recovered statically from the 7.2 client: unlocked decks 6, fields
  15, card backs 14 (each the list its unlock notify's handler appends to), and the back and
  field unlock notifies `GCGDSCardBackUnlockNotify` 8953 (`card_back_id` 2) and
  `GCGDSFieldUnlockNotify` 8809 (`field_id` 9). `GCGDSDeckData`'s mapping was checked against
  the client reader and is right. `items.rs` now sends both notifies on a gained back or field,
  as official `unlockCardBack` and `unlockField`; harness test seen failing first. Protocol
  golden tests seen failing first. In-game checks on the protocol's `v72/INDEX.md` and this
  crate's `INDEX.md`, not run.
- [11-24-2026] (11:04:32) `fix/proto-v72-gcg-duel-snapshot`: a world NPC duel hung on the VS
  screen at "Preparing..." with '?' for both badges. 7.2 mapped no field of `GCGAskDuelRsp`,
  `GCGGameBriefDataNotify`, `GCGInitFinishRsp`, `GCGBackToDuelReq`/`Rsp` or
  `GCGSettleOptionReq`/`Rsp` and had no `GCGDuel`, so the client dropped the brief (its handler
  needs the brief, the player list and the game id) and got an empty duel. Recovered statically
  from the 7.2 client (009): the whole duel snapshot (`GCGDuel`, `GCGPlayerField`, phase, show
  info, op timer, waiting character), the brief and player brief, the four duel replies, the
  back and settle requests, `GCGDSChangeCardBackRsp` 22760, `GCGDSChangeFieldRsp` 4848 and
  `GCGDSChangeDeckNameReq` 2004. The badges read the player brief's `profile_picture`, so they
  were a mapping gap only. The init finish and ask flow already matches official. `on_back` now
  gives the duel up on a decline, as official; the login deck system notify lists the default
  back and field (0) after the owned ones, as official `GCGDeckSystem` does. Tests seen failing
  first. Not recovered: `GCGGameBriefData`'s `game_uid` and `verify_code` (3 or 15),
  `GCGPlayerField.cur_waiting_index` (62 or 1164); the brief handler needs neither. Not
  built: official 12129 for a back inside the duel dungeon. In-game checks on this crate's
  `INDEX.md` and the protocol's `v72/INDEX.md`, not run.
- [11-24-2026] (12:00:00) On `feat/m8-recovery-r4`, client recovery batch R4:
  - `CONST_VALUE_GCG_DUNGEON_ID` (2162, 2163, 2164): the 7.2 dungeon rows are `DUNGEON_GCG`,
    `DUNGEON_GCG_REPLAY` and `DUNGEON_GCG_WATCH`, so every played duel loads 2162 and no
    per-kind map is needed; `GcgDungeonMap` is dropped from the design. Real-pack test
    `every_duel_kind_plays_in_the_one_card_game_dungeon_the_7_2_const_lists` (a data pin, written
    against the existing constant).
  - `GCGMatchExcelConfigData.punishTimeList`: the client's rows carry only `id`, so the list is
    server data, `079#gcg-match-punish-times`; `game.gcg.match_punish_secs` stays.
  - `openQuestId`: the 7.2 client's week guest row class has nine fields (the condition quest
    list, `iconName`, `levelCondList`, four integers, `isUseStandScenePoint`, `npcType`) and
    getters only for `id` (offset `0x28`) and `npcId` (`0x34`, which places the tavern NPC), so
    the two integers left, `openQuestId` and `openGcgLevel`, are never read. What 101 to 201 open
    is server data, `079#gcg-week-guest-open-conditions`; the guests keep official's reading.
  - `CIEAGKLCHJK` is `gcgLevel` and `ANAMDHGNCEJ` `basicScenePointList`, by the 3.4 declaration
    order (Weekly guests). The aliases already read them so; no code change. The tavern scene
    builder (stage 3 task) is still to design.
  - Give up: official's call sites are a declined back, a passing start while a duel is active
    (`startSingleGame`), the tavern owner leaving the tavern and `GCGTavernChallenge::onGiveUp`;
    leaving the duel dungeon is not one. Built: `start_duel` gives the active duel up once the
    start's checks pass; `StartView.creating_duel` replaces `in_duel`, so only a duel still being
    created refuses a start. Tests
    `starting_a_duel_while_one_is_active_gives_the_old_one_up_first` (seen failing on a `todo!()`
    stub) and `a_refused_start_keeps_the_active_duel` (passes before and after: a refused start
    never reaches the give up). Not built: the tavern leave (needs the transfer destination on
    040's `LeftScene`), `onGiveUp` and the match start's give up.
  - In-game check on this crate's `INDEX.md` (`src/duel.rs`), not run.
- [11-24-2026] (10:56:10) On `fix/feature-gcg-duel-prepare`: the 7.2 VS screen stayed on
  "Preparing..." because the client sends an empty 21398 after `GCGAskDuelRsp` and holds the duel
  start until 838 answers it (static: the start coroutine's step resends it every 5 s, error 3004
  on timeout, 3005 on a non-zero retcode, and only then goes on towards `GCGInitFinishReq`).
  3.4 has no such step; the protocol names the pair `GCGDuelPrepareReq` / `GCGDuelPrepareRsp`
  (guessed) and `duel::on_prepare` answers at once (step 5). The relog's "Failed to connect to
  match / ErrorCode-3004" was that step's timeout, not the login brief: the login brief carries
  no player list, which the 7.2 brief handler needs, so it drops it. Not built: official sends
  the stored brief (game id, business type, player briefs, no uid or verify code) after each scene
  entry outside the duel dungeon (`onPostEnterSceneEvent`), not in the login burst; that needs the
  player briefs kept in `GcgActiveDuel`. A duel never initialised still ends by multi's init
  timeout (official `onInitTimeout`). In-game checks on this crate's `INDEX.md` (`src/duel.rs`)
  and protocol v72, not run.
- [11-24-2026] (11:49:06) On `feat/feature-gcg-tavern-scene`, task 1149: the tavern scene builder
  (`scene.rs`) reseats regulars and unlocked week guests on a lone entry, picks the next seating
  weighed by its id, fires `EVENT_GCG_TAVERN_SCENE_REFRESH` for the cats and sends
  `GCGTavernNpcInfoNotify` on entry; a const start needs its regular seated. The game-time
  refresh gate (`079#gcg-tavern-refresh-interval`), `character_npc` and the GM refresh are not
  built. In-game checks on this crate's `INDEX.md` and the seam's, not run.
- [11-24-2026] (12:49:49) On `fix/feature-gcg-duel-init`: after 838 the 7.2 table stayed empty
  and 28305 never came. Static: once the table is built from the asked duel, the client sends
  `GCGInitFinishReq` only when the duel has left `START`, waits while `START` allows a controller,
  and gives up when it allows none; multi's asked duel showed `START` with an empty allow map.
  Now `START` allows each player seat still loading (official `GCGPhaseStart::onInit`) and the
  prepare forwards the duel init, so multi starts the duel then (step 5). The 6368 sent beside
  it is the 7.2 `GetBeyondPlayerSocialInfoReq` for the server contact (uid 99), unrelated to the
  duel; the friends module answers it with its `param` and no player, as
  `GetBeyondPlayerInfoReq`. Tests `preparing_an_active_duel_forwards_the_init_and_runs_the_link`,
  `the_asked_start_allows_each_player_seat_still_loading` and
  `the_asked_start_never_allows_the_ai_seat`, each seen failing first. In-game checks on this
  crate's `INDEX.md` (`src/duel.rs`) and protocol v72, not run.
- [11-24-2026] (15:58:42) On `fix/gcg-duel-message-pack`: in a duel loaded through the back
  prompt every step stalled about 15 s until the client asked for the duel again, and skills
  were refused. Nothing sent `GCGOperationRsp` (step 8 was never built), and the 7.2 request's
  op seq at 15 was unmapped, so every operation arrived as seq 0. Static, 7.2 client: the
  operation reply clears the duel's pending operation only when its op seq matches; the message
  pack layout (packs at 10, server seq at 14, messages at 12, action type at 2, controller at
  13, every message case) matches v72, and the server seq checks (a pack must be the last seq
  plus one, the ask and heartbeat equal to it) pass on the logged runs. Protocol maps
  `GCGOperationReq.op_seq` at 15 and `GCGMessagePack.action_trans_id` at 10; `on_push` now
  replies to the request with multi's answer, as official `onGCGOperationRsp` (test seen
  failing first). Still open: a fresh duel's table stays empty because the client never leaves
  its post-838 wait although the opening pack reaches it; static work cannot tell whether the
  client applies packs during that wait, so a runtime trace is requested and nothing about the
  start order changed. The 7.2 cmds 9469, 1419, 7253 and 5863 come at every login and are not
  part of the duel. In-game checks on this crate's `INDEX.md` (`src/duel.rs`) and protocol
  v72, not run.
- [11-24-2026] (19:04:01) On `fix/gcg-versus-preview-and-start`: the VS screen before a duel
  showed every card of both decks, and since the start fix a fresh duel stayed on its
  "Preparing..." screen. The brief listed whole decks; official `notifyGameInfo` lists each
  seat's character zone and those cards' faces only, and multi now does the same. A client trace
  of the fresh start showed the opening `FIRST_HAND` perform passing the action queue's gate and
  the `START` to `DRAW` change behind it held there every frame, so the post-838 waiter never
  saw `DRAW`; the engine now sends the change first and the perform after it (step 5, 076).
  Tests `the_brief_lists_only_each_seats_characters_and_their_faces` and
  `the_start_leaves_start_for_draw_before_the_first_hand_perform`, each seen failing first.
  In-game checks on the multi and engine `INDEX.md`, not run.
- [11-24-2026] (20:37:21) On `fix/gcg-versus-preview-and-start`, the fresh duel start again:
  putting `DRAW` before the perform did not leave "Preparing...". A client trace showed the duel
  manager's load flag set from the launch on and the `START` phase never marked done, so no
  pushed phase change can apply while the client loads. Multi now starts the duel at the first
  ask, so the asked snapshot is past `START` (step 5). The engine order is back to official, and
  its in-game check moved to multi's `room.rs`. Tests
  `the_first_ask_starts_the_duel_so_its_snapshot_is_past_start`,
  `the_init_after_an_asked_start_starts_nothing_again` and
  `an_ask_from_a_uid_not_seated_starts_nothing`, each seen failing first. In-game checks on
  multi's `INDEX.md`, not run.
- [11-24-2026] (21:40:00) Card copy limits on `feat/resources-extracted-overlays`, official 3.4
  `GCGDeckSystem::addCard` (`079#card-game-card-count-limits`):
  - Resource: the optional `Server/Gcg/CardLimit.json`, a server-only overlay table in the pack,
    `[{"cardId": 1101, "limit": 1}]` (146 rows), read as `GcgTables::card_limits`
    (`GcgCardLimitRow`), keyed by card id; absent is empty, unknown fields and repeated ids
    refused.
  - Gain (`items.rs`, `ITEM_USE_GAIN_GCG_CARD`): a card already at its limit is refused (official
    12206, no count change, no `GCGDSCardNumChangeNotify`); below it the count grows by the gain
    and is cut back to the limit. A card without a row keeps no cap, as before (later cards the
    table does not list). Not built: the cap on the initial deck cards, which official also adds
    through `addCard` but whose counts stay within every limit.
  - Tests: the row loader; `gain` capping a grant at the limit, refusing at the limit, and leaving
    an unlisted card uncapped.
  - In-game: with a card at its limit, use another copy's item; the count stays.
- [11-24-2026] (23:14:42) On `fix/feature-gcg-back-to-duel`, the relog prompt (L6-8): since a
  fresh duel's client sends `GCGInitFinishReq`, no relog offered "unfinished round ...
  Continue?" any more, although the login burst still carried the same brief. Across the
  test logs the prompt showed only for duels whose client had never sent 28305. The 7.2
  brief handler stores the brief and sets a reconnect flag that the duel manager's reset clears;
  the prompt itself is driven from the client's scripts, so the exact condition was not read.
  Official sends the brief after each scene entry outside the duel dungeon, never in the burst,
  so the brief moved there (Relog mid-duel). Tests
  `a_running_duel_is_briefed_again_as_a_relog_on_a_scene_entry`,
  `no_duel_no_brief_on_a_scene_entry` and
  `the_login_burst_leaves_the_duel_brief_to_the_scene_entry`, each seen failing first. In-game
  check on this crate's `INDEX.md` (`src/duel.rs`), not run.
- [11-25-2026] (10:54:59) On `fix/feature-gcg-world-npc-spawn`, world card NPCs with no
  target in-game: no server change is needed. Official 3.4 never spawns them; every
  `GCGWorldLevelExcelConfigData` npc (1437, 1605, 1567, ...) is a no-group NPC the client places
  from its own born data, most unconditionally (a few on activity, quest var or daytime
  conditions), so no group Lua lists them. The duel option is the row's `talkId`, whose
  `beginCond` `QUEST_COND_GCG_LEVEL_UNLOCKED` the client checks against
  `unlock_world_challenge_list` of `GCGLevelChallengeNotify`; the server checks no such cond. The
  login burst already carries every row once 3307 is open, and NPC 1435 (row 9, the same kind)
  was talked to in-game. The only gap is a mid-session unlock (3307 opening after quest 7066510):
  official sends `GCGWorldChallengeUnlockNotify`, which has no 7.2 command id, so the duels show
  after a relog (client recovery). In-game checks under GCG-16, not run.
- [11-25-2026] (10:55:04) On `fix/feature-gcg-challenge-and-growth-notify`, from the 7.2 client runs:
  - L10-1: a won settle that finishes challenges now sends `GCGLevelChallengeFinishNotify` (7.2
    7313, already mapped) before `GCGSettleNotify`, as official `notifyChallengeFinish`, so the
    challenge list shows them without a relog. Tests
    `the_finish_notify_lists_only_the_newly_finished_challenges_of_the_level` and
    `a_won_settle_tells_the_client_its_finished_challenges_before_the_settle_once`, each seen
    failing first.
  - PRO-287: `GCGGrowthLevelNotify` was already sent as official (exp change only); the run won a
    boss level whose rewards carry no exp. No code change; the check now wins a world duel.
  - L10-2: the seam's duel mark outlived the entry after the duel (it survived relogs and trips
    out), so every later lone entry kept the seats. It now lasts one scene entry, as official
    `updateLastDungeonId`. Test `leaving_the_duel_marks_only_the_next_scene_entry`, seen failing
    first.
  - GCG-42: guest unlocks match official `getUnlockNpcCount` (one a day from Monday below level 4,
    all four on Monday from it); no code change. The gauntlet progress bar's source is not
    recovered. The week finish's only 7.2 watcher is the Adventurer Handbook target 40001, no
    achievement, so no `AchievementUpdateNotify` follows it.
- [11-25-2026] (17:06:42) On `fix/feature-gcg-settle-restart`, from the 7.2 world duel runs:
  - Try Again (`OPT_RESTART`) answered `FAIL` and did nothing. It now restarts the last level
    started, as official `restartLevel` (step 10), and the settle options take official's
    mid-duel and duel-table checks. Tests
    `a_restart_creates_the_last_level_again_and_answers_no_start_request`,
    `a_settle_option_mid_duel_or_away_from_the_table_is_refused_first`,
    `a_restart_with_no_level_started_answers_fail`,
    `a_restart_whose_start_checks_fail_answers_their_code_and_creates_nothing`,
    `continue_is_unsupported_outside_a_guide_level`, `the_settle_exit_leaves_the_duel_table` and
    050's `a_reenter_restarts_a_running_run_in_place_and_keeps_its_way_back`, each seen failing
    first.
  - The VS screen of a world duel shows the player and their characters against the stage's title
    and description. That is official: multi fills a seat's name and picture only from the
    player's own `OnlinePlayerInfo`, so an NPC seat's brief has neither. No code change; the
    checks are reworded.
  - No `GCGMessagePackNotify` before `GCGInitFinishReq`: official sends the start packs only once
    the init finish readies the seat, and this server starts the duel at the first ask instead
    (step 5), so the board rides `GCGAskDuelRsp`. Kept for the 7.2 client; the check is reworded.
  - The 7.2 client never sends `GCGStartChallengeReq` after the reward-checked start, and need not:
    official `onGCGStartChallengeByCheckRewardReq` starts the level itself, as here. 6368
    (`GetBeyondPlayerSocialInfoReq`) comes at each scene init with other players' uids and 99,
    and 3.4 has no such message. Checks reworded.
- [11-25-2026] (11:45:48) On `fix/proto-v72-gcg-unlock-and-make-help`, the mid-session world
  unlock notify: `GCGWorldChallengeUnlockNotify` is 7.2 5231 with `unlock_id_list` at 10 (plan
  009 has the evidence). `try_unlock_world` now returns what it unlocked and every mid-session
  caller (level-up, 3307 opening, parent quest finish, level settle) sends it when non-empty; the
  login run stays silent, since the burst's `GCGLevelChallengeNotify` carries the list (agent).
  Test `opening_the_world_challenge_state_mid_session_notifies_the_new_unlocks_once`, seen
  failing first. GCG-16's mid-session check is no longer blocked; not run.
- [11-25-2026] (12:51:30) On `fix/proto-v72-gcg-delete-and-home-basic`: the week refresh's
  `GCGLevelChallengeDeleteNotify`. Recovered as 7.2 4888 with `level_id_list` at 6, base command
  1810 (plan 009 has the evidence). Official 3.4 sends it only from `refreshNpcInfo`, after
  dropping the finished guests' levels; `onSettle`'s stale branch calls `removeLevelData` with
  no notify, and the GM refresh path none either, so the stale settle is unchanged. `update` now
  takes the uid and its drop sends the notify. Test
  `a_refresh_notifies_the_finished_guests_levels_once_each_and_nothing_without_one`, seen
  failing first. In-game checks under GCG-42 and PRO-294, not run.
- [11-25-2026] (14:10:00) On `fix/feature-home-companion-costume`: a stale week settle whose
  guest was already finished (finish time param set) no longer drops its level's challenges.
  Official `GCGWeekChallenge::onSettle` grants and calls `removeLevelData` only when the finish
  time is 0; proficiency stays, since official `PlayerGCGComp::settle` applies it after
  `onSettle` for every won settle. Test
  `a_settle_of_a_past_week_grants_and_drops_its_level_only_while_its_guest_was_unfinished`,
  seen failing first. No in-game check: the case needs a duel straddling the Monday reset.
- [11-25-2026] (20:40:00) on `fix/clock-rewind-weekly-and-fish-refresh`: `needs_refresh` (official `isNeedRefresh`) compared the
  refresh's week for equality, so a `time reset` after a `time shift` into a later week rolled new
  guests again. A refresh stamped in this week or a later one now holds through its own week
  (`WeekClock::this_week_or_later` replaces `same_week`), the rule 064's daily refreshes follow.
  Test `a_refresh_at_a_later_clock_holds_through_its_own_week_after_a_rewind`, seen failing first.
  In-game check under GCG-42, not run.
- [11-26-2026] (03:00:31) on `feat/feature-gcg-pin-week-guests`: `week::pin` and `pin_guests`
  behind 034's admin `gcg week <guest_id...>`, so the weekly guest checks no longer wait on a roll or a
  `time shift`. Tests `a_pin_refuses_an_unknown_repeated_or_extra_guest_and_keeps_the_week`,
  `a_pin_refreshes_to_the_given_guests_in_order_and_unlocks_the_due_ones`, seen failing first.
  In-game check under ACC-289, the GCG-80 guest checks reworded to start with it; none run.
- [11-26-2026] (04:35:14) On `fix/feature-gcg-invitation-board`, for in-game fail L15-2 (no F
  prompt on the invitation board, no `GCGTCTavernInfoNotify`): the board is official, gated by
  group 201076001's Lua on steps 7066518 and 7052605 (see "Tavern characters"). Built official
  `GCGTavernChallenge`'s tavern info: `GcgTavernInvite.point_id`, `sit_point`, `stand_point`,
  `GCGTCTavernInfoNotify` (7.2 25517) on tavern entry and broadcast (intent
  `BroadcastTavernInfo`) with the NPC notify on the sit, the stand after a tavern settle and the
  dismissal by another duel, and `character_npc` in every NPC notify. Tests
  `the_sit_point_is_the_current_seatings_invite_point`,
  `the_stand_point_is_paired_with_the_sit_point_in_the_first_value_only`,
  `an_invite_seats_the_character_on_the_invite_point_and_tells_the_tavern`,
  `a_tavern_settle_stands_the_invited_character_on_its_stand_point`,
  `entering_the_tavern_tells_the_player_where_the_owners_character_sits`,
  `the_notify_names_the_invited_character_its_level_and_point` and the reworked dismissal test,
  seen failing against `todo!()` stubs first. Not built: the two duel flags and the owner
  leaving the tavern (client recovery task above). In-game checks under GCG-41, GCG-80's
  invitation checks reworded to need the open board; none run.
- [11-26-2026] (04:50:18) on `fix/feature-gcg-deck-share-code`: View Sharing Code spun forever on
  an unknown 27768. It is `GCGDSDeckCodeReq` (base 1837, the client-built code at 1), answered by
  `GCGDSDeckCodeRsp` (5218, code 11, retcode 13; base 1838), now answered with success and the
  code echoed. A save right after a rename check answered `GCG_DS_DECK_SAVE_CD`: both deck
  cooldowns read their 300 as seconds, official compares milliseconds; the save cooldown is now
  one per session across slots, as official `save_deck_ms_`. Tests
  `a_save_inside_the_cooldown_fails_whichever_slot_it_names`,
  `deck_limits_read_the_save_and_rename_cooldowns_as_milliseconds`,
  `a_deck_code_is_answered_with_success_and_the_same_code`, seen failing first. In-game checks
  under GCG-11, GCG-12, GCG-94 and PRO-303, not run.
- [11-26-2026] (07:54:21) GCG-23 on `feat/feature-gcg-arena-and-activity-duels`: official 3.4 has
  no arena or activity duel. Its business types end at `GUIDE_GROUP` (11) and its level types at
  `GUIDE_GROUP` (8); `startLevel` answers any other level type -1, and neither its card game
  handlers nor its activities start a duel any other way. The post-3.4 entries and their 7.2 state:
  - Arena: `GCGSetArenaDeckReq` (base 603) is named in the 7.2 name translation but has no 7.2
    command id or fields; `GCGStartArenaChallengeReq` and `GCGCancelArenaChallengeReq` have no
    base command id and no 7.2 name. The settle's `GCGArenaSettle` is named, not mapped.
  - PvE activity: `GCGPVEStartGameReq` (base 598) is named but has no 7.2 command id or fields;
    `GCGPVEActivitySettle` is named, not mapped. Only the activity detail (`GCGPVEDetailInfo`)
    reaches a 7.2 client.
  - Activity journey: `JourneyStartPickGameReq`, `JourneyInvitePickGameReq` and the `GCGPick*`
    requests have no base command id and no 7.2 name.
  - `GCG_FESTIVAL` carries only its mode flag (`is_gcg_festival_mode_open`); base holds no entry
    request of its own for it.
  Nothing built: every entry waits on client recovery (task above) and a design. GCG-23 is the
  start request's `FEATURE_CLOSED` for `JOURNEY` and `PVE`, already built; the entries are
  GCG-102 to GCG-104, blocked, with one in-game check each.
- [11-26-2026] (09:10:55) `fix/proto-v72-recovery-batch-1`: `business_of` now answers `GCGLevelType::NONE` (and any type past the known
  ones) with `FAIL`, as official `startLevel`'s default does, and keeps `FEATURE_CLOSED` for
  `JOURNEY` and `PVE`. Test `a_duel_of_no_level_type_answers_fail`, seen failing first. Client
  recovery for the activity duels (009): `GCGSetArenaDeckReq` 22792 and `Rsp` 29778,
  `GCGStartArenaChallengeReq` 29268 on 27846, `GCGCancelArenaChallengeReq` 24035 on 22671,
  `GCGPVEStartGameReq` 330, `GCGSettleNotify`'s `pve_activity_settle` 1481,
  `GCGPickSelectReq` 23608 and `GCGPickConfirmReq` 8159 are mapped. Still open:
  `GCGArenaSettle`'s win and fail counts (so `arena_settle` 512), `GCGPickDetailReq`,
  `GCGPickGiveUpReq`, and the journey pick requests, which have no 7.2 command id. The arena
  and activity duels themselves stay unbuilt (GCG-23).
- [11-26-2026] (15:32:42) GCG-102 to GCG-104 rechecked against official 3.4 now that the 7.2
  entry requests are mapped: official has no handler, message or business type for any of them.
  Its arena challenge
  activity (`StartArenaChallengeLevelReq`) is a combat gallery, not a card game duel, and its
  card game code holds no `GCGStartArenaChallengeReq`, `GCGCancelArenaChallengeReq`,
  `GCGSetArenaDeckReq`, `GCGPVEStartGameReq` or `GCGPick*` handling. Nothing built, since
  official answers none of them; each entry now waits on a human decision (a design) instead of
  the command ids. Still unmapped: `GCGArenaSettle`'s win and fail counts, `GCGPVEStartGameRsp`,
  `GCGPickDetailReq`, `GCGPickGiveUpReq`, the `GCGPick*` replies and the journey pick requests.
- [11-26-2026] (17:56:11) `feat/feature-gcg-invite-answer-and-blueprint-options`: GCG-44's answer built as
  official `inviteApply` and `startInviteDuel` (step 3 above), on the recovered
  `GCGApplyInviteBattleReq` (26351): the host's `GcgGuestInvite` checked (this guest, the expiry
  plus 2 s) and cleared, `GCGApplyInviteBattleNotify` to the host, an accept pushing
  `CreateInviteDuel` (both seats `Creating`, game `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID`) which the
  game sends to multi as one `PVP` create of two players, each seat answered through
  `duel::on_invite_formed`. The invite bans are built too: `GcgProgress::ban_invite_until` (saved,
  `ban_invite_until_ms` 6), refusing an invite (`GCG_BAN_INVITE` with the end, or
  `GCG_TARGET_BAN_INVITE`) and an answer (`GCG_TARGET_BAN_INVITE` with the end as
  `punish_end_time`). Correction: official sets the ban only through the `BanPlayerGCGPVPOp`
  offline op, not `inviteApply`; that op is not built, so no ban is ever held yet. Tests seen
  failing on `todo!()` first. In-game checks on GCG-44, not run.
- [11-26-2026] (18:40:45) On `feat/feature-gcg-arena-pve-pick-design`: the arena, PvE activity
  and pick duels designed from the 7.2 client (human answer of 11-26-2026, open question 1); none
  built: the arena's schedule info, the PvE start reply and the draft messages lack 7.2 ids, and
  the arena limits, the affix effects and the draft rules are not recovered. The PvE side's
  intentions are built in 076 and 037.
- [11-26-2026] (19:06:12) Arena command ids recovered from the 7.2 client (009, same date,
  `fix/proto-v72-recover-activity-cmds-2`), base commands 1856 to 1860 for the five without
  one: `GCGGetArenaScheduleInfoReq` 26854 (empty, sent by the arena page's setup) and its reply
  27786 (`challenge_finish_info` 3, `look_back_info` 13, `detail_info` 9, `retcode` 15);
  `GCGArenaScheduleBriefInfoNotify` 545; `GCGGetArenaHistoryInfoReq` 25428 (the page's history
  button) and its reply 26385, whose handler opens the history page; that page's
  `GCGGetArenaHistoryDeckDetailInfoReq` 7104 and reply 25844; `GCGGetArenaHonorCharacterInfoReq`
  20245 and reply 422; `GCGDeckHonorCharacterInfoNotify` 4172. Every reply and notify is
  handled by the arena module's dispatcher, with 27846 and 22671. The arena page's setup also
  reads two values of config row 3602 before it sends 26854, falling back to 3 and 5; which
  table and which limits they are is not settled. Five `GCGArenaScheduleDetailInfo` counts
  (7.2 fields 1, 4, 5, 6 and 12) and `GCGArenaSettle` stay unmapped. No handler built (GCG-102).
- [11-26-2026] (21:02:26) `GCGTCTavernInfoNotify`'s duel flags recovered from the 7.2 client
  (`fix/proto-v72-ida-queue-gcg-and-fields`, GCG-41): the tavern module keeps the notify, spawns
  the owner's avatar (its `avatar_id` and `element_type`) at the duel seat while the bool at 10 is
  set, so 10 is `is_owner_in_duel`; the invited character's set-up picks its talk from the bool at
  3 and whether `level_id` is its own duel level, so 3 is `is_last_duel_win`. Both mapped in v72;
  the server sets neither yet. The invited character's 7.2 point stays open.
- [11-26-2026] (21:24:05) GCG-41's duel flags on `feat/feature-gcg-tavern-duel-flags`: the invite
  carries `owner_in_duel` and `last_duel_won`, `fillTavernInfo` sends them, and the seam calls
  `on_owner_enter_duel` and `on_owner_leave_duel` on the owner's entry into and exit from the duel
  dungeon (design under Tavern characters). Tests
  `the_owner_is_in_duel_from_entering_the_duel_dungeon_until_leaving_it` and
  `the_last_duel_result_holds_through_a_new_invite_until_the_character_is_dismissed` seen failing
  against `todo!()` first. `GcgTavern.last_duel_won` (saved) is still written on every tavern
  settle and read by nothing. In-game check under GCG-41, not run.
- [11-27-2026] (13:37:52) `feat/feature-gcg-client-recovery`: recorded from the 7.2 tables and
  client what a PvE affix is (`079#gcg-pve-affix-skills` for the skill affixes), the arena
  settle's two counts (order still unread) and the gauntlet notify's two extra fields (reader not
  located). Nothing built here.
- [11-27-2026] (14:17:21) L22-1: the invite duel's guest seat was refused its duel table entry
  with `MP_IN_MP_MODE`. No change here: both seats still send `EnterDungeon`, as official
  `createAndEnterGCGDungeon` runs per seat; 050 now lets a `DUNGEON_GCG` entry past the owner
  check, so the guest joins the host's copy of the table. In-game rerun under GCG-44, not run.
- [11-27-2026] (20:01:13) `fix/proto-v72-gcg-pick-fields` (009, same date): the pick round's
  `cur_uid` (7.2 12) and `cur_pick_num` (14), the round `expire_time` (8) and the finish
  `close_time` (6, base now `fixed32` for both times) are mapped, and so are `GCGPickDetailReq`
  26712 and `GCGPickGiveUpReq` 23809: the fieldless `GCGPickInfoNotify` arms a rejoin prompt,
  yes sends the detail request and no the give up. Design text above updated. Draft room still
  unbuilt; two in-game checks added under GCG-104, not run.
- [11-27-2026] (13:37:52) `feat/feature-gcg-client-recovery`: recorded from the 7.2 tables and
  client what a PvE affix is (`079#gcg-pve-affix-skills` for the skill affixes), the arena
  settle's two counts (order still unread) and the gauntlet notify's two extra fields (reader not
  located). Nothing built here.
- [11-27-2026] (14:58:17) `fix/proto-v72-gcg-settle-and-gauntlet`, static pass over the 7.2
  client:
  - Arena: `GCGArenaSettle` is `cur_win_count` 3 and `cur_fail_count` 11, at
    `GCGSettleNotify.arena_settle` 512, and `GCGArenaScheduleDetailInfo` carries the same counts at
    5 and 4 (golden tests seen failing first); the fail limit is `IJIPPEKAPHJ` (3) and the settle
    shows the wins against `MGDDHIIPHBD` (5). See "Activity duels from the 7.2 client". Official
    3.4 fills no arena settle and the arena is not built, so nothing is sent yet (GCG-102).
  - Weekly guests: the handbook page's challenge count is the finished guests over the week's
    guests (already sent); its progress bar is the week's gain of the first reward item of the
    level's `GCGWeekRewardExcelConfigData` row against its cap, from the notify's fields 4 and 15.
    Not built: open question 2 (GCG-42).
  - Tavern: the 7.2 client shows the owner in the duel at point 10 only when the invited
    character's `scene_point_id` is 8 or 9 (`CONST_VALUE_GCG_TAVERN_POINT_ID`'s pairs), so it
    expects the character on 8. The seat stays on 1 or 4 as the human confirmed; open question 3
    (GCG-41).
  - Not recovered: the draft's rounds, pick numbers and candidates (GCG-104); the static pass did
    not reach the pick UI.
- [11-27-2026] (20:24:10) GCG-102 design on `feat/feature-gcg-arena-duels` (see "Activity duels
  from the 7.2 client", Arena): the arena part, deck, start, cancel, schedule info, login brief,
  history, honor and the `ARENA` settle count; the run's duels stay unbuilt (no match row 201,
  `079#gcg-arena-match-pool`). Unit tests first, against `todo!()`: the deck set and kept
  through later deck edits, the set's refusals, the start refused without a deck, the settle
  counting wins and fails and ending the run at either limit, the roll over into history and the
  history's lists, the open schedule by wall clock, the arena save part's golden bytes, the
  value and schedule rows' names, the schedule info reply and the settle notify's
  `arena_settle`. In-game checks under GCG-102.
- [11-27-2026] (20:43:44) GCG-102 built on `feat/feature-gcg-arena-duels` as designed above:
  `arena.rs`, the `feature-gcg/arena` part, `BusinessType::Arena`, the seven arena requests, the
  login brief and the `ARENA` settle count with `arena_settle`; `GcgTables` loads the arena schedule
  and value rows (optional), and the five arena retcodes join `Retcode`. The tests listed in the
  design entry were seen failing against `todo!()` first; `business_type_maps_to_its_proto_number`
  was updated with the code. Agent picks: a schedule never played leaves no history entry, history
  is oldest first, `deck_index` is 0-based, an arena win grants no proficiency, the honor request
  answers an empty list. Not built: the run's duels (`079#gcg-arena-match-pool`). Six in-game checks
  under GCG-102, not run.
- [11-27-2026] (21:58:06) GCG-102 review fixes on `feat/feature-gcg-arena-duels`: an arena settle
  counts only when it names the active duel, start and cancel answer `FAIL` during an arena duel,
  and the schedule roll over waits for that duel's settle; a start in co-op answers
  `GCG_ARENA_START_CHALLENGE_IN_MP_MODE` (orchestrator assumption q251, pending the human); a wall
  timer at each schedule edge rolls the part over and re-sends the brief; a value row without its
  limit keys fails the load; the schedule readers take the region zone with no fallback; the
  arena module is crate-private; a schedule seen again joins its history entry; an unused arena
  saves no part. Each behaviour test was seen failing first. Two in-game checks added under
  GCG-102, not run.
- [11-28-2026] (08:31:42) Coverage sweep of the 21 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`). No item is a GAP, so no code changed.
  - STALE, the 17 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under GCG-1 to GCG-46, where their state lives (several are ticked there). The two
    "once `GCGStartChallengeByCheckRewardReq` maps" items no longer wait: 834 is mapped (GCG-19,
    GCG-39). The list now names the catalogue features.
  - STALE, removed: "Full gate from `rust.md`": every branch runs the gate before it merges.
  - BLOCKED, kept open: the arena run duels (`079#gcg-arena-match-pool`, GCG-102), the PvE
    activity (no 7.2 id for `GCGPVEStartGameRsp`, `079#gcg-pve-affix-skills`, GCG-103) and the
    pick duels (the draft rules and `JourneyStartPickGameReq`, GCG-104).
- [11-28-2026] (15:58:49) `feat/gcg-engine-pick-and-pve-recovery`, static client recovery
  for GCG-103 and GCG-104 (see "Activity duels from the 7.2 client"):
  - GCG-103: `GCGPVEStartGameRsp` not settled; every unmapped retcode-only reply of the card game
    module only toasts, so a live trace is written into the plan. Not built.
  - GCG-104: select is the turn's tentative choice (zeros allowed) and confirm locks it (no
    zeros); the four replies stay unpaired (6993 restores the round's list on a refusal, 24510
    only toasts), live trace written. `JourneyInvitePickGameReq` is absent from 7.2 (87, 8851
    and 23771 belong to the replay page, a danmaku dialog and the clue shop), so no 7.2 request
    starts a journey pick duel: open question 5. The draft rules are server data
    (`079#gcg-pick-draft-rules`). Not built.
- [11-28-2026] (16:34:25) `feat/gcg-engine-pick-and-pve-recovery`, review fixes:
  - GCG-103 start built (see "PvE activity"): `NewActivityType::GcgPve` (3705),
    `GcgTables::pve_challenges`, `BusinessType::PveActivity`, `pve::plan_start`,
    `duel::start_pve` and the game seam's `gcg_pve.rs`; tests watched failing first. Official
    3.4 has no PvE activity; its `startSingleGame` gives the shape. A success reply does nothing
    on the 7.2 client, so the missing `GCGPVEStartGameRsp` id only hides a refusal's toast: the
    blocker became partial, and no reply is sent (base has no command for it either). The settle and the affixes' effects stay unbuilt. In-game: GCG-103,
    not run.
  - GCG-104: the reply pairing matters only for a refusal (all four handlers do nothing on
    success), so its blocker became partial; 6993's error dialog on a size mismatch is recorded.
    GCG-104 stays blocked on open question 5 and the draft rules.
- [11-28-2026] (19:13:21) `fix/game-gcg-pve-start-review`, GCG-103 review fixes:
  - The start binds affix `i` to affix list `i` and refuses an `affix_list` that is not one entry
    per list (`StartError::AffixCount`); a challenge row without `DBHGLFOFDIE` fails the load.
  - Tests pin the refusal order and that a PvE start queues no packet. The settle and score stay
    unbuilt; a PvE duel settles with no detail, so GCG-103 gained an in-game settle page check.
- [11-28-2026] (23:44:40) `feat/feature-gcg-pve-activity-settle`, GCG-103 settle and score:
  - Official 3.4 rechecked: no `GCGPVEActivitySettle`, no PvE activity, and its
    `GCGSettleNotify` has no detail oneof; the shape follows the 7.2 settle page (client recovery
    under "PvE activity", settle) and the plan's score rule.
  - Built as designed there: `GcgPveLevel::base_score`, `GcgPveAffixRow`
    (`GcgTables::pve_affixes`, optional), `DuelPlan::pve`, the `feature-gcg/pve` part (`GcgPve`,
    `PveChoice`, `PveDuel`), `pve::on_created`, `pve::on_settle` and the `PVE_ACTIVITY` arm of
    `apply_settle`. Unit tests first, seen failing against `todo!()`: the score list, the new
    record rule, the start's kept choice, the won, lost and stale settles, the part's golden
    bytes and the affix row.
  - Agent picks: the best lives in feature-gcg's save; a record is strictly greater; a loss or
    give up sends no detail; an affix without a row keeps its place at 0. Not built: challenge
    affix judgement (affix effect) and `GCGPVEDetailInfo` (062 sends no `GCG_PVE` block).
    In-game: GCG-103, not run.
- [11-29-2026] (00:40:17) `feat/feature-gcg-pve-activity-settle`, GCG-103 review fixes:
  - A chosen `GCG_AFFIX_CHALLENGE` affix is judged at the settle with `challenge::judge` on its
    `param` challenge row and the settle's rounds; a missed one scores 0 in its slot.
    `GcgPveAffixRow` gains `affix_type` and `param`, both required.
  - Each challenge's best keeps its game and affixes (`PveBest`, `GcgPveLevelBin` fields 3 and
    4), so `GCGPVEDetailInfo` can be filled later; a settled game outside the challenge's levels
    logs. Real pack tests pin every level's and offered affix's score above 0.
  - Client recovery corrected: without level data the settle page hides every row and empties
    the subtitle. The `TRIGGER_GCG_PVE_MODE_SCROE_REACH` watchers are listed as not built.
    In-game: GCG-103 gained a challenge affix check, not run.
- [11-29-2026] (02:31:48) `feat/feature-activity-gcg-pve-detail`, GCG-103 detail:
  - Official 3.4 rechecked: no `GCGPVEDetailInfo` and no card game PvE activity, so the block
    follows the 7.2 client (client recovery under "PvE activity", settle and detail).
  - Built: `pve::level_data`, `GcgPveBestKept` from `pve::on_settle` on a new record, 062's
    `GCG_PVE` kind and `GcgPveReads`, and the game seam's reads and resend. Tests first, seen
    failing against `todo!()`.
  - The 7.2 mapping was already right (`gcg_pve_info` 1744, `level_data_list` 5,
    `is_gcg_pve_mode_open` 3; `level_id` 8, `max_score` 10, `game_id` 11, `affix_list` 14, the
    level, game and affix fields sharing their dump field names with `GCGPVEStartGameReq`), so
    the protocol is unchanged. Agent picks: only won challenges are listed, those of the
    record's schedule.
    In-game: GCG-103 gained the activity page check, not run.
- [11-29-2026] (03:27:56) `feat/feature-activity-gcg-pve-detail`, GCG-103 review fixes:
  - The new best's resend runs from `GcgPveHooks` in `pve::on_settle`, before `end_duel`, so the
    detail precedes `GCGSettleNotify`; `GcgPveBestKept` is dropped. Tests seen failing first.
  - `is_gcg_pve_mode_open` is sent true. Client recovery: the settle row callback is
    bounds-safe for a win with more affixes than the best (under "PvE activity").
    In-game: GCG-103's settle check now expects the first win's rows, not run.
- [11-29-2026] (14:30:00) L28-5: the arena schedule request is 28600 (009, same date), so the
  page's request reaches `on_schedule_info` and its 27786 carries `detail_info`; the 11-26 entry's
  26854 is the replay list request. No server change. GCG-102's page check is fixed for rerun.
- [11-29-2026] (13:30:07) `feat/feature-gcg-pick-draft`, GCG-104 pick drafts (see "Pick duels"):
  - Built: `GcgPickDraftRow` (`Server/GCGPickDraft.json`, optional) and `GcgPickGroupRow`
    (`GCGPickGroupExcelConfigData`, optional) in resources; `pick.rs` with `PickDraft`, the
    lookup by match id or game id, the weighted draw, the AI seat's and the expiry's picks, the
    select, confirm, detail and give up handlers, the login rejoin prompt and the finish's duel
    (`duel::start_picked`); `BusinessType::ActivityJourney`; the pick retcodes in types. The
    state machine and ECS tests were seen failing against `todo!()` first; the resources parse
    tests were written with their row types.
  - The 7.2 pick groups weigh 100 to 1500 and carry four or ten cards, not 100 and four as this
    plan read; each group draws by its own weight (agent), the id blocks left as one pool.
  - Agent picks: the player is the first hand and the AI seat (uid 0) the second; a candidate
    goes to one seat; an open during a draft answers `GCG_FESTIVAL_MODE_IN_PICK`; `close_time`
    is the finish time; the picked deck wears the default back and field; the draft is runtime
    state on its own entity.
  - Not built: what opens a draft on the 7.2 client, a draft of two matched players, the AI's
    picks in the duel. In-game: GCG-104's three checks, not run (blocked on an opener and the
    overlay row).
- [11-29-2026] (14:04:23) `feat/feature-gcg-pick-draft`, Heated Battle Mode's draft from the wiki:
  - `pick::wiki_draft`, the fallback of a match key without an overlay row (see "Pick duels");
    `DraftKey::Match` carries the festival game; a row's `seen` ids, when listed, bound the draw
    pool; the detail carries the player's card. Tests seen failing against `todo!()` first.
  - Client recovery of the detail and round update handlers (static); hook targets for a live
    trace handed to the in-game lead. The hook-up to Heated Battle Mode's entry is listed under
    "Pick duels"; nothing on this branch calls `open` yet. In-game: GCG-104 gained a Sprinting
    Stratagems check, not run.
- [11-29-2026] (13:06:51) `fix/gcg-turn-timer`, H29-2 (no turn countdown, reported by the human):
  - Every duel on the reporting account was against an NPC (weekly guests, tavern, world and
    level challenges), and every NPC game row (`AI` and `PVE`) uses rule 2. Official 3.4's rule 2
    has all operation times at 0, `GCGGameMode::init` copies the row's times without regard to
    game type, and `GCGOperationTimer::tryStart` sends no `GCGMsgOpTimer` at a total of 0, so an
    NPC duel shows no countdown as official.
  - Client recovery: the 7.2 client's rule 2 row carries none of the timer or countdown display
    keys (`clientShowCountDownTimes`, the progress bar keys), only rule 1 does, so nothing on the
    client times an NPC turn. The countdown runs from `GCGMsgOpTimer` (op 1412) and
    `GCGDuel.op_timer_list` (789), which the server fills; the UI reader was not traced, the 7.2
    database having no symbols for it.
  - Rule 1 (the default PvP game 10 an invite starts, and the festival modes) is timed by its row
    since GCG-54; the only player duels in the logs ran on builds before that. No server change.
    In-game: GCG-54 gained the Action Phase countdown check, not run.
- [11-29-2026] (16:30:00) L29-7 on `fix/feature-activity-finished-label`: the arena page still
  said "This event has finished" with 27786 answered. Client recovery (static, 7.2): the arena
  page context `ADEPCJPOBHG` copies the detail (`JANLPEDJDNE`) into its model on the 27786
  notify (0x14A4FEAB0: the uint32 at class offset 0x28, field 12 by the class's writer
  0x148446290, tag 96, into model 0x20), and its refresh (0x14A501300) formats the page's `time`
  text with the remaining-time formatter (0x14E675C60), which returns "This event has finished"
  once server time reaches that value. Field 12 is `schedule_end_time` (base 8); the server
  never set it, so it went out as 0. Built: `arena::detail` fills `schedule_end_time` from the
  schedule row (`schedule_end_time`, 0 for an unknown schedule). Tests first, seen failing.
  In-game: GCG-102's page check reworded, not run.
- [11-29-2026] (17:30:00) Same branch: v72 maps `schedule_end_time` at 12 (protocol 7c80135, 009
  entry), so the arena schedule's end reaches the 7.2 page. GCG-102's page check is fixed for
  rerun.
- [11-29-2026] (13:24:31) Heated Battle Mode: 7.2 client recovery recorded, the open flag, the
  festival match check, the game through multi's match (`begin_pvp` now keeps the brief's game)
  and Omnipotent Guide built, tests watched failing first. GCG-108 to GCG-111 are blocked on
  `079#gcg-heated-battle-mode-rules` and the pick draft. In-game: GCG-106, GCG-107, not run.
- [11-29-2026] Heated Battle Mode after review: the skipped reroll's `Dice` change allows no
  seat, Omnipotent Guide's Omni win over equipped fixed dice, an unknown `modeType` loads as
  `Unknown`, `GcgFestivalMode::is_built` is the one built list, the open flag is off for a mode
  not built (agent pick), and the festival ids are newtypes. In-game: GCG-106, GCG-107, not run.
- [11-29-2026] `feat/feature-gcg-pick-draft`, GCG-104 review fixes and the Heated Battle Mode
  hook-up (see "Pick duels"):
  - Overlay rows whose rounds cannot finish fail the load; a match key never takes a journey
    row; candidates are only groups multi's engine runs, one per character, by id; a journey
    draws from its stage's eight-group list (`GcgPickStageRow`); the AI picks after the player
    in a `both` round; every round sends its update and the last one its end; the AI's picks
    reach multi as `ai_seat`; other duel starts answer `GCG_FESTIVAL_MODE_IN_PICK` during a
    draft; a pick mode win gains no proficiency.
  - Hook-up: `GcgMatchDeck.pick`, `CreateGcgDuelReq.pick_match_id` and `ai_seat`,
    `GcgPickStart`, `pick::on_match_formed`; `duel_mode` plays `PICK` and `RUSH_PICK`; both stay
    out of `is_built` (their match rows and AI fallback are server data). Client recovery of the
    pick page's start (static). Tests seen failing against `todo!()` first.
  - Not done: the replies (protocol repository), the first hand from `initHand`, open question
    6. In-game: GCG-104's checks reworded, GCG-110 and GCG-111 gained draft checks, not run.
- [11-29-2026] (15:59:03) L30-4 on `fix/feature-gcg-arena-shifted-clock`: after `time shift +1d`
  no `GCGArenaScheduleBriefInfoNotify` came and a relog still named schedule 90. Not a fault:
  the arena's lookup and timer read `WallClock`, which carries the admin offset, and the region
  zone was `Etc/GMT+5`, so schedule 90 closes at 2026-12-01 09:00Z (its end 1796115599, read as
  +08 in the report) while the shifted clock read 2026-11-30 20:29Z. Earlier in the same log a
  shift to 2026-12-01 09:55Z sent 545 naming schedule 91 at once and on relog. No server change,
  no test added (`the_schedule_close_rolls_the_arena_over_and_re_sends_the_brief` already covers a
  forward jump). In-game: GCG-102's clock shift check stays open for a rerun past 09:00Z.
- [11-29-2026] (16:12:34) `feat/feature-gcg-pick-replies`, GCG-104 follow-ups (see "Pick duels"):
  - Client recovery (static): 6993 answers select and 24510 confirm, by the 6993 handler's
    failure path matching the select notify's; base gives `GCGPickSelectRsp` and
    `GCGPickConfirmRsp` commands 1919 and 1920 and v72 maps them (009). Select and confirm are
    now requests answered with their retcode; a refused select carries the round's tentative
    list back.
  - The duel's first hand is the game row's `initHand` for every game, as official
    `GCGPhaseStart` (`GcgInitHand`, multi `create::first_hand`), so games 24 and 25 and every
    7.2 game row carrying `SELF` open on the player's turn (GCG-112). Tests seen failing against
    `todo!()` first.
  - Not done: the detail and give up replies (25599 and 21488 unpaired; live trace above).
    In-game: GCG-104's reply check and GCG-112's first turn check added, not run.
- [11-29-2026] `feat/feature-gcg-pick-replies`, review fixes (GCG-104, GCG-112, GCG-91):
  - The commit `feat(multi): start each duel on its game's initHand` says 7.2 AI games open on
    the player's turn; a commit message cannot change, so this entry corrects it: only the rows
    carrying `initHand` `SELF` do, and the `AI` games 11 to 13 and the match AI fallback stay a
    coin flip ("Pick duels", hook-up).
  - Multi's match AI fallback creates its duel on the match row's `aiGameId`, official
    `getAIGameIdByMatchId`, else the match's game; no 7.2 row carries it (079). An unknown
    `initHand` reads as `RANDOM` instead of failing the card game load. A refused select in a
    `both` round returns the requester's own tentative list, not zeros.
  - Static, 7.2 client: the reply codecs confirm 6993's tags (list 8, retcode 15: tags 0x40 and
    0x42, 120) and 24510's (list 13, retcode 2: tags 0x68 and 0x6A, 16) from their parse
    functions (0x14E86A4E0, 0x152353CF0) and list codecs (0x14E86A5D0, 0x152353CC0).
  - GCG-91's in-game check reworded for a round the NPC acts first in, which `SELF` now reaches
    only from round 2, and unticked until run as worded. Tests seen failing first.
- [11-29-2026] (16:59:41) `feat/gcg-engine-heated-battle-cost-fast`: The Profound Purpose of
  Practice (GCG-108) and Reinforcements (GCG-109) built from their cards' text (see "Heated
  Battle Mode", design and agent picks): built-in `Card_Rule_5102011`, `5102021`, `5103011` and
  `5103012`, `DuelMode.character_statuses` for 510202, multi's `duel_mode` for games 22 and 23,
  and both modes in `GcgFestivalMode::is_built`. Tests first, seen failing. Match 103 still
  answers `FAIL` for lack of its 7.2 row (079). In-game: GCG-108, GCG-109, not run.
- [11-29-2026] (19:20:09) `feat/gcg-engine-heated-battle-cost-fast`, review fixes: Practice's
  Talent cut comes from the 510202 of the Talent's target (the play's equip target now rides
  on the cost event), a Technique takes no cut from 510202, a revived character gets a fresh
  510202 (agent), and the festival flag also needs the match row, so only the pages of
  5119001 and 5119002 open on the 7.2 pack (see "Heated Battle Mode", agent picks). Tests
  first, seen failing; the already-built rules' new tests (a free first card, the Talent order,
  the fast action defeat) were seen failing against a broken copy. In-game: GCG-108 gained a
  standby Talent check, not run.
- [11-29-2026] (22:13:28) `feat/gcg-engine-sprinting-stratagems`, GCG-110 and GCG-104's
  two-player draft (see "Heated Battle Mode", Sprinting Stratagems, and "Pick duels", two
  players):
  - Sprinting Stratagems' 510401 from its card text and the human ruling: built-ins
    `Card_Rule_5104011`, `Effect_Fix_Paimon_4` and `Effect_Fix_Random_4` and the reused
    `Card_Rule_5103011` (076).
  - Every festival match id the 7.2 match table lacks reads as an id-only row (agent, as 101 and
    102 are), so every festival match 103 to 125 queues: Reinforcements' 103 (GCG-109), the
    reruns' 105 to 107, and the pick modes' 104 and 108 to 125 (116 is also Automatic Artistry's,
    which stays closed as not built).
  - Two matched players draft in multi (037); `PickDraft` and its rules moved to resources'
    `gcg_pick`. Both pick modes are in `GcgFestivalMode::is_built`.
  - Tests seen failing first. In-game: GCG-104, GCG-110 and GCG-111 gained two-client checks,
    GCG-109's check lost its match row block and GCG-106's not-built page checks now expect the
    pages open; none run.
- [11-29-2026] (22:25:21) rv854 fix on `fix/multi-gcg-match-accept` (GCG-26): every forwarded
  `GCGBackToDuelReq` is answered, as official `onServerGCGBackToDuelRsp`. `BackToDuel` carries
  the request's context, and the game sends `GCGBackToDuelRsp` with multi's retcode: 0 after the
  `EnterDungeon` request on success, `GCG_BACK_DUEL_NO_GAME` for a room multi no longer holds and
  `FAIL` for a call never answered. A reply for a duel since ended or replaced is still answered
  and rejoins nothing (agent). Not built: official's client data version check (12142). Tests
  `going_back_forwards_to_the_duel` (now checks the forwarded context),
  `a_back_answered_for_the_duel_played_rejoins_its_table`,
  `a_back_answered_after_its_duel_ended_rejoins_nothing` and
  `a_back_without_a_game_or_an_answer_from_multi_answers_its_retcode`, seen failing first.
  GCG-26's go-back check is unticked and now names the 25883 retcode 0. In-game: not run.
- [11-29-2026] (23:43:08) rv857 review fixes on `feat/gcg-engine-sprinting-stratagems` (GCG-104,
  GCG-110, GCG-111; see "Pick duels", two players):
  - A linked seat asks multi for the draft's detail once linked, and multi sends nothing at
    open, so the detail follows the match result. Tests
    `a_two_player_draft_links_the_seat_then_asks_multi_for_its_detail` (feature-gcg) and
    `a_formed_pick_team_of_two_opens_one_draft_each_seat_asks_for_on_its_game` (multi).
  - The link drops only for its own draft id, and also on a successful give up reply; the game
    drops another draft's end push. Tests `a_draft_multi_lost_ended_or_given_up_frees_the_seat`
    and `another_draft_s_end_or_reply_leaves_the_seat_linked`.
  - Multi holds both seats while a draft runs (`GCG_ALREADY_IN_DUEL` for a second draft or a
    duel), drops a draft once both seats are offline, and force stops both seats when the
    drafted duel is refused (warn). Tests
    `a_seat_in_a_running_draft_is_refused_a_second_draft_or_a_duel`,
    `a_draft_is_dropped_once_both_seats_are_offline`,
    `a_finish_whose_duel_cannot_start_force_stops_both_seats` and
    `a_draft_is_abandoned_only_while_both_seats_are_away`.
  - New coverage of built behaviour:
    `a_round_past_its_time_picks_for_the_late_seat_and_nothing_before`,
    `two_late_rounds_finish_the_draft_on_expiry`,
    `the_wiki_draft_runs_first_one_second_two_first_two_second_one` and
    `a_draft_past_its_round_times_picks_on_the_tick_and_starts_its_duel` (multi).
  - The fixed tests were seen failing first against stubs and the old behaviour; the coverage
    tests pass on the existing code. The id-only rows' range now reads 103 to 125 (079, "Heated
    Battle Mode"), and the ruling references drop a wrong date. In-game: GCG-104's, GCG-110's
    and GCG-111's two-client pick page checks reworded for the detail order and GCG-104 gained a
    both-seats-offline check; none run.
- [11-30-2026] GCG-43 on `feat/gcg-modes-tavern`: a weekly guest's `openQuestId` that no quest
  row holds reads as no gate (equal fallback, "Weekly guests"; 079 entry), so 7.2's 27 guests
  carrying 101 to 201 come by level like the rest. Test seen failing first. In-game: GCG-43's
  weekly list check, not run.
- [11-30-2026] GCG-38 on `feat/gcg-modes-tavern`: marked built as official 3.4 runs it. The
  refresh interval is constant type 517, which no official 3.4 to 4.0 server table carries, so
  official's game-time gate reads 0 and never refuses; 079's entry named 518 (the settle
  countdown) and is corrected. No code change. In-game: GCG-37's reseat checks cover it.
- [11-30-2026] GCG-41 on `feat/gcg-modes-tavern`: built official 3.4's tavern character quest
  rules over `preQuestId` and `condQuestList` (no official row carries them, so nothing changes
  until a pack does), the regulars' cond quest broadcast, the owner leaving the tavern, and the
  invited character on point 8 standing on 9 for 7.2, built on the assumed answer of open
  question 3 ("Tavern characters"). Tests seen failing first. In-game: GCG-41's point 8 and 9
  checks (reworded and unticked), the leave check and the pre quest check, none run.
- [11-30-2026] GCG-106 to GCG-109 on `feat/gcg-modes-tavern`: the festival play watcher and the
  festival invite are built (agent picks under "Heated Battle Mode"), `closeDay` stays unread as
  the neutral fallback, and the three card text modes are marked built with their placement
  gaps kept in 079. Tests seen failing first. In-game: GCG-106's watcher and invite checks, not
  run.
- [11-30-2026] GCG-104, GCG-110 and GCG-111 on `feat/gcg-modes-tavern`: a lone pick match
  player meets the AI seat after multi's `gcg_pick_ai_ms` (120 s, official 3.4's longest rank AI
  wait, the equal fallback), and every `MATCH` draft deck takes the wiki's six random action
  cards per character from its shown groups (agent pick, "Pick duels"). A journey opener and
  the rejoin of a two-seat draft stay open questions 5 and 6. Tests seen failing first. In-game:
  the AI draft checks of GCG-104, GCG-110 and GCG-111 lose their AI fallback prerequisite;
  none run.
- [11-30-2026] GCG-103 on `feat/gcg-modes-tavern`: the skill affixes' HP on every AI character
  (Affixes, "Skill affix HP"). The challenge affix stays judged at the settle only. Tests seen
  failing first. In-game: the affix HP check, blocked on 079 "GCG PvE affix skills"; not run.
- [11-30-2026] GCG-102 on `feat/gcg-modes-tavern`: the run's duels (Arena, "The run's duels"):
  match 201 seats the running run's deck and forms an `ARENA` duel through multi. Tests seen
  failing first. In-game: the arena duel check stays blocked on 079 "GCG arena match pool";
  not run.
- [11-30-2026] Review fixes on `feat/gcg-modes-tavern`: the invited tavern character sits on the
  seating's invite point again (1 or 4 on 7.2, the human's 11-26-2026 ruling), so open question
  3 stays open and blocks GCG-41; a festival invite's `PVP` duel counts toward
  `TRIGGER_GCG_PLAY_FESTIVAL_MODE`; a week guest's cond quest change resends the tavern NPCs
  (official `GCGWeekChallenge::onQuestStateChangeEvent`); a pick seat's random cards come from
  its own groups, no talent of a character outside the deck; an arena run start or cancel while
  queued for match 201 answers `GCG_IN_MATCH`, and queueing for 201 from co-op answers
  `GCG_ARENA_START_CHALLENGE_IN_MP_MODE`; the tavern dismissal on a busy start is tested. Each
  new test failed before its fix, multi's draft test excepted. In-game: GCG-41's invite and settle
  checks back on the invite point (unticked), GCG-102's queue check (blocked on 079 "GCG arena
  match pool") and GCG-106's invite check, none run.
- [11-30-2026] Endgame batch on `feat/endgame-runs-and-picks`, pick decks: a `MATCH` draft's six
  random action cards per character are drawn from the cards of every group the draft showed,
  not only the seat's own picked groups, still leaving out another character's talent and
  capped by the copy limit, so three picks of four cards reach 30 ("Pick duels", agent).
  `gcg_pick::add_random_cards` takes the shown groups; feature-gcg and multi pass the draft's
  candidate list. Tests seen failing on `todo!()` first. In-game checks under GCG-104 and
  GCG-111, not run.
- [11-30-2026] (10:55:00) q364 on `feat/endgame-runs-and-picks`, built on the assumed answer: a
  two-player draft's seat link is saved (`feature-gcg/pick-link`), so a relog gets the rejoin
  prompt and its yes re-sends the draft's detail; multi moves a seat to the server its call
  comes from (`DraftRoom::seat_on`). Not built: the journey draft's opener (open question 5:
  no journey stage has a match row or a 7.2 start found statically). Tests seen failing on
  `todo!()` first. In-game check under GCG-104, not run.
- [11-30-2026] Review fixes on `feat/endgame-runs-and-picks`, pick rejoin: a linked seat's login
  asks multi with a `REJOIN` call before any prompt (seat moved to this node; a gone draft's
  `GCG_PICK_BACK_NO_GAME` drops the saved link); multi moves a seat and parts it on an offline
  notice only for its newest login epoch; the duel starts here no longer refuse a remote link.
  Tests seen failing first, the lone `MATCH` finish's random cards against the picks passed back
  in. In-game check under GCG-104 reworded, not run.
- [11-30-2026] GCG-103 on `feat/gcg-engine-reactions-pve`: the PvE score watchers and the
  challenge affix shown in the duel (Design, "Score watchers" and "In-duel challenges"). A
  chosen challenge affix's row rides the create request; multi lists it in the duel and sends
  `GCGChallengeUpdateNotify` as each round begins. GCG-103 counts as built: the skill affix's
  side stays a recorded data gap (079), and `GCGPVEStartGameRsp`'s 7.2 id stays unrecovered.
  Tests seen failing first. Two in-game checks under GCG-103, not run.
- [11-30-2026] Review fixes on `feat/gcg-engine-reactions-pve`: the first
  `GCGChallengeUpdateNotify` goes out at the first round change, as official, not with the start
  broadcast. GCG-103 is unticked: the `GCG_PVE_INFINITE` and `GCG_PVE_PUZZLE` kinds are not
  built (official 3.4 has neither) and `GCGPVEStartGameRsp`'s 7.2 id and `is_gcg_pve_mode_open`
  stay unrecovered. GCG-30 and GCG-65 are unticked too, as no duel reaches them until Automatic
  Artistry is built (q372). Tests seen failing first.
- [12-01-2026] GCG-103 on `feat/feature-gcg-pve-infinite-puzzle`: the `GCG_PVE_INFINITE` and
  `GCG_PVE_PUZZLE` kinds, server side ("Endless Swarm and puzzle stages"). Static recovery of the
  7.2 dump placed the level types, business types, detail blocks and the Endless Swarm settle, but
  found no request that starts a stage, so the start is built on `GCGStartChallengeReq` (banked
  q368). `NewActivityType` gains both kinds at 3803 and 4003; resources read the stage and
  monster score tables; multi's settle lists the defeated opposing cards (`GcgSettle` field 13).
  Built on agent picks: every Endless Swarm end scores, the two watcher kinds' params. Not built:
  the detail blocks and the infinite settle (protocol change), the reserve lineup, round limit and
  puzzle conditions (engine). Tests seen failing on `todo!()` first. Three in-game checks under
  GCG-103, not run.
- [12-01-2026] GCG-103 review fixes on `feat/feature-gcg-pve-infinite-puzzle`: the three card game
  PvE kinds register their own schedule's reward watchers from the reward tables ("Reward
  watchers"); a stage start by `GCGStartChallengeByCheckRewardReq` skips the reward check; an
  Endless Swarm end with no defeat keeps no best. The two Endless Swarm in-game checks now name
  the pack's schedule 5148011 and stage 1101, and the puzzle check stage 1081 of schedule 5152009.
  Tests seen failing first.
- [12-01-2026] GCG-41 on `feat/feature-gcg-tavern-seat-points`: the invited tavern character's
  seat per protocol, as the human answered open question 3 ("Tavern characters", the seat per
  protocol). `sit_point` reads the owner's `ProtocolVersion`: "v72" or no name seats on 8 and
  the settle stands on 9 through official's const lookup; an older client keeps the seating's
  `inviteScenePoint`. In co-op the owner's version places the character for everyone (agent
  pick). Tests seen failing on `todo!()` first. In-game: GCG-41's 7.2 point 8 check, and the
  invite and settle checks reworded for older clients; none run.
- [12-01-2026] GCG-41 review fixes on `feat/feature-gcg-tavern-seat-points`: a pack test that
  the pack's `CONST_VALUE_GCG_TAVERN_POINT_ID` pairs the 7.2 sit point 8 with a stand point;
  GCG-41 joins the tavern batch, its 7.2 check also confirms the duel still starts from the
  invite page, and the co-op check's stale not-built line is gone. In-game: none run.
- [12-01-2026] GCG-65 and GCG-30 on `feat/gcg-engine-automatic-artistry`: Automatic Artistry
  (q372, built on the assumed answer: recovered from the client statically and built). Its
  festival schedules open, match 116 and an `ABC` invite play game 26, and multi starts it as an
  automatic duel with one discover refresh a side (076 "Automatic Artistry (7.2)", 037). The run
  around its battles is server data (079 "Automatic Artistry runs"). Tests seen failing first.
  In-game checks under GCG-65 and GCG-30, not run.
- [12-01-2026] GCG-103 on `feat/proto-v72-gcg-pve-artistry-cook`: the protocol change the
  Endless Swarm and puzzle stages waited on (009, PRO-319 and PRO-320). The `GCG_PVE_INFINITE`
  and `GCG_PVE_PUZZLE` records send their details, an Endless Swarm end builds its settle detail
  (not sent until 188 is checked against the client), and a new stage best or first puzzle win
  resends its record ("Details and settle"). The level and business types use the base enum
  values. Automatic Artistry's phases, mastery message, refresh count and detail (GCG-65,
  GCG-30) are mapped only; their sender is on `feat/gcg-engine-automatic-artistry`. Tests seen
  failing first. In-game checks under GCG-103, PRO-319 and PRO-320, not run.
- [12-01-2026] GCG-65 on `feat/feature-activity-gcg-auto-battle`: activity 5230's kind sends its
  detail at 1700 empty (062), and each settled Automatic Artistry duel steps its round watchers
  1523001 and 1523002 ("Heated Battle Mode", agent: a duel is one round of the run). The battle
  watcher 1523003 needs the run and is not built (079 "Automatic Artistry runs"). Tests seen
  failing first. In-game check under GCG-65, not run.
- [12-01-2026] GCG-65 review fixes on `feat/feature-activity-gcg-auto-battle`: player-watcher's
  table gains `GCG_PLAY_FESTIVAL_MODE` and the two `GCG_AUTO_BATTLE_CARD` round kinds as recovered
  leaves, so their reports, dropped before, step activities 5119's and 5230's watchers (GCG-106,
  GCG-65); Automatic Artistry rounds count only `MATCH` and `PVP` settles, as the festival mode
  does. Tests seen failing first.
- [12-01-2026] GCG-103 on `fix/proto-v72-gcg-export-checks`: `GCGSettleNotify` 188's numbers
  and types are checked against the 7.2 client (009), so an Endless Swarm end's settle carries
  `pve_infinite_activity_settle`; the `SEND_INFINITE_SETTLE` switch is gone. Test seen failing
  first. In-game checks under GCG-103 and PRO-319, not run.
- [12-01-2026] GCG-65 on `fix/proto-v72-roguelike-detail-artistry-open`: activity 5230's detail
  now carries its mode open flag (`GCGAutoBattleCardDetailInfo.is_mode_open`, 7.2 1, the bool
  the page's open check reads at 0x38), true while its schedule opens the mode, as Heated Battle
  Mode's flag (062). In-game check under GCG-65, not run.
- [12-02-2026] GCG-103 on `feat/feature-gcg-pve-stage-start`: the three parts left on GCG 12.4 are
  client recovery. No v72 dump entry or override names `GCGPVEStartGameRsp`, the 12-01 static
  reading found no request passing level type 12 or 13, and no static reader of the Endless Swarm
  and puzzle details' `is_gcg_pve_mode_open` is traced, so nothing new is built: the stage start
  stays on `GCGStartChallengeReq` (banked q368), no reply to 330 is sent and every mode flag is
  sent true. 081 gains the `GCGPVEStartGameReq` and `GCGPVEStartGameRsp` rows. GCG-103 stays open
  on the Endless Swarm and puzzle engine rules. In-game: one refusal check under GCG-103, not run.
- [12-02-2026] GCG-103 on `feat/gcg-engine-pve-infinite-puzzle-rules`: the Endless Swarm duel
  rules ("Endless Swarm and puzzle stages"): the enemy deck's reserve lineup enters as each enemy
  falls and the stage's round count ends the run, engine (`ReserveCard`, `DuelSetup::last_round`,
  `DuelStats::defeated_cards`), resources (`GcgDeckRow::reserve`, `GcgPveStageRow::rounds`) and
  multi (an Endless Swarm AI seat's setup, the settle's defeats, `waiting_list` and
  `GCGMsgWaitingListChange`). Each reserve entry enters once by its `cond_count`, as official
  3.4's waiting zone; an entry clears the defeated look, takes the mode's statuses and held
  `ActiveOrChosen` ones and fires its `AddCharacter` triggers. Agent readings: the round column
  and the in-place entry. Not built: the puzzles' win conditions and the stages' special rules,
  as no 7.2 row links a stage to its rule cards (079 "GCG PvE stage rule cards"), and other
  decks' reserves. In-game checks under GCG-103, not run.
- [12-03-2026] GCG-103 and GCG-16 on `feat/gcg-engine-ai-deck-reserves`: every AI deck gets its
  reserve lineup ("Endless Swarm and puzzle stages", every AI deck), as official 3.4
  `initCardGroup` fills the waiting zone for any deck with entries: multi gives the AI seat its
  deck's `initHpList` entries whatever the business type, and only Endless Swarm duels take the
  stage's round count. Puzzle, world challenge, quest and other NPC decks with entries now bring
  in their reserve. Tests seen failing first. In-game check under GCG-16 (world level 17), not
  run.
- [12-03-2026] GCG-103 and GCG-16 review fixes on `feat/gcg-engine-ai-deck-reserves`: the entry
  follows official `processWaitingCharacter` and `addNewCharacter` ("Endless Swarm duel
  rules"): one pass brings every card the living count allows, each a new character card
  placed just before the active one (last if that holds the first slot), and a fallen active one
  is replaced by the side's pick. A test seats every non-Endless-Swarm reserve deck of the pack.
  Tests seen failing first. In-game checks under GCG-16 and GCG-103, not run.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: the tavern owner's
  leave is built (`tavern::on_owner_leave_tavern`). Still open: `GCGTavernChallenge::onGiveUp` and
  `startMultiGame` giving up both duels.
- [12-03-2026] (06:40:00) Give ups on `feat/gcg-engine-give-up-multi-game`: official
  `startMultiGame` is built on the invite path (`invite::start_invite_duel` gives the host's,
  then the guest's active duel up, the create sent after both replies; the invite and answer
  enter checks are `duel::multi_enter_deck`, which refuses a duel still being created, a player
  outside a player scene and a pick draft).
  Tests `an_accepted_invite_gives_up_the_hosts_then_the_guests_duel_with_its_create`,
  `a_host_gone_to_a_duel_table_is_refused_outside_a_player_scene`,
  `a_refused_acceptance_keeps_both_active_duels` and
  `a_guest_whose_duel_is_still_being_created_is_refused_and_the_host_hears_nothing`, seen failing
  on a `todo!()` stub. `GCGTavernChallenge::onGiveUp` is not built, by design: no 3.4 caller and
  the same body as the built tavern leave; the player's concede is the in-duel give up (GCG-90).
  The random match path gives nothing up, as official; `check_can_match` keeps refusing a player
  in a duel, or multi would refuse the formed match's create. In-game checks under GCG-44, not
  run.
- [12-03-2026] Single start give up on `fix/gcg-engine-single-start-give-up-race`: the give up of
  official `startSingleGame` rides on `CreateDuel` (`duel::create_duel` takes the active duel),
  and the game seam creates only after multi answered it, reusing the invite's `give_up_then`,
  so multi no longer refuses the create `GCG_ALREADY_IN_DUEL` while the old room still seats the
  player. Test `starting_a_duel_while_one_is_active_gives_the_old_one_up_with_its_create` seen
  failing first. GCG-21's relog check unticked, as the code behind it changed; a second check
  added. Both not run.
- [12-03-2026] Card copy limit fallback on `feat/player-avatar-duplicate-conversion`
  (`079#card-game-card-count-limits`): every official 3.4 `CardLimit` row follows character card
  1, action card 2, so `items.rs`'s `copy_limit` applies that rule as an equal fallback to a card
  with no row: 1 when `GcgTables::characters` holds it, 2 when `cards` does; a card in neither
  stays uncapped. Test `a_card_newer_than_the_limit_rows_takes_one_copy_as_a_character_and_two_as_an_action`,
  written with the code, not seen failing first. In-game check under PLT-279, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `gm_deck::build`, `write` and `set_deck` behind
  034's admin `gcg deck` (ACC-311), so the GCG-68, GCG-80 and GCG-81 card checks skip the client's
  deck builder. Tests `the_named_cards_come_first_then_owned_fillers_then_the_lowest_ids`,
  `fillers_skip_events_talents_and_cards_without_a_deck_card_row`,
  `a_named_talent_with_its_character_is_kept_and_without_it_refused`,
  `a_deck_with_the_wrong_characters_or_too_many_cards_is_refused`,
  `too_few_legal_fillers_refuse_the_deck`,
  `writing_makes_the_deck_current_and_gives_only_the_missing_copies`, seen failing on `todo!()`
  stubs first. In-game check under ACC-311, not run.
- [12-03-2026] On `feat/game-console-gcg-deck`: `duel::start_by_console` and `boss_of_level` behind
  034's admin `gcg duel` (ACC-313), so the boss duel of GCG-20 needs no cat. Test
  `a_boss_level_names_its_boss_by_the_normal_or_hard_level`, written with the code, not seen
  failing first. In-game check under ACC-313, not run.
- [12-04-2026] GCG-103 on `fix/proto-client-recovery-12-04c`: the Endless Swarm and puzzle
  stages start from their 7.2 requests, 23044 and 20762 (`duel::on_start_infinite`,
  `duel::on_start_puzzle`, unanswered), recovered statically; `is_gcg_pve_mode_open` gates
  nothing natively; `GCGPVEStartGameRsp`'s id is blocked. Tests
  `the_7_2_endless_swarm_start_starts_its_stage_s_duel_unanswered`,
  `the_7_2_puzzle_start_starts_its_stage_s_duel` and
  `a_7_2_stage_start_without_its_activity_open_creates_nothing_and_answers_nothing`, seen failing
  on `todo!()` stubs first. One in-game check under GCG-103, not run.
- [12-04-2026] (06:05:13) GCG-113 on `fix/gcg-guide-group-start`: the card game guide starts.
  A `GUIDE_GROUP` start (`config_id` the quest, no level) plays its quest's group's current level
  (`guide.rs`, "A duel, end to end"), continue on the settle screen plays the next, and a won
  guide level moves the saved group progress on; the console's `gcg duel guide 0 <quest_id>` does
  the same start. Tests listed under Tests, seen failing on `todo!()` stubs first but for
  `a_guide_start_skips_the_reward_check_and_needs_its_quest_s_group` and
  `continue_after_a_guide_level_starts_its_quest_s_current_level`, whose quest names no group and
  never reaches them. Three in-game checks under GCG-113 and one under ACC-313, not run.
- [12-05-2026] (07:07:18) GCG-3 on `fix/game-console-quest-finish-parent`: the live pack carries
  the accept rows of the four lock mains' first steps (079 "Quest accept data", 12-05), so no lock
  is skipped and level 2 holds until main 70666 ends. 7066604 is hidden and finishes at once on
  `LEAVE_SCENE` 79999, so the lock shows as 7066601 in the quest log; GCG-3's and ACC-329's checks
  say so. Nothing yet shows a player can finish 70666 alone (its path checks are unticked), so the
  known issue of the Invokation level held at 2 stays, worked around by 034's `quest finish-parent
  70666`, until GCG-3's live-pack checks are ticked.
- [12-05-2026] (13:59:44) C-39 and C-40 on `fix/gcg-quest-duel-and-guest-count`: a quest duel
  whose quest has no `GCGQuestLevelExcelConfigData` row plays the one level its win steps name
  ("A duel, end to end", quest levels), so Prince's 7052604 plays 30111 instead of answering
  12132. `StartView` carries the config's sub quest instead of its guide group. Tests seen failing
  on `todo!()` stubs first. C-40's `0/0` is the Sennight Gauntlet reward bar (open question 2),
  not a guest count, so GCG-42's check is reworded; QST-37's check is reworded to the 7.2 order
  of 70666. In-game checks under GCG-18, GCG-42 and QST-37, not run.
- [12-05-2026] (15:20:00) Review fixes on `fix/gcg-quest-duel-and-guest-count`: the quest level
  fallback counts only won steps and skips levels another kind lists (7066511, 7066519 and
  7321946 stay refused); a guide start whose quest has no guide progress step takes the group of
  its won level, so 7052602 starts as a group 1 guide duel; the start keeps official's check
  order (level, enter, quest state). Main merged in; C-39's and C-40's FAIL lines are main's, with
  the rerun note on each. Tests seen failing on `todo!()` stubs first. In-game checks not run.
- [12-06-2026] `docs/client-recovery-12-06-2`: the `ABC` page's state and start read from the
  7.2 client ("Built" under Heated Battle Mode, 12-06-2026): only `is_mode_open` drives the
  page, and its start is the unmapped 7.2 cmd 7097. GCG-65 and PRO-319's waiting lines now name
  7097's reply; mapping 7097 is a build line in the checklist.
- [12-06-2026] On `fix/feature-gcg-level-gm` (C21 GCG-67): a tester at Invokation level 5 or more
  could not meet Marjorie's game 1021, as the week guest's level follows the player's level and
  nothing lowered it. Official GM `GCG_GROWTH LEVEL` is now `progress::set_level` (a level with a
  `GCGLevelExcelConfigData` row, exp 0, the old level) and `gm_set_level` (official `onLevelUp`'s
  hooks only when the level rose, then `GCGGrowthLevelNotify` either way); a lower level reopens no
  hook and closes nothing, as official. Tests
  `a_set_level_needs_its_row_and_empties_the_bar_either_way` and
  `the_gm_level_notifies_each_set_and_runs_the_level_up_only_when_it_rose`, seen failing on
  `todo!()` first. GCG-67's two Marjorie checks now start with `gcg level 1` and `gcg week 102`;
  not run.
- [12-09-2026] (03:55:00) The `ABC` page's 7.2 cmd 7097 is mapped as `GCGAutoBattleCardChooseReq`
  (base 2354; `choose_list` at 1, filled only by the pick page, and `is_continue` at 5, false from
  the page's start and true from the settle page's continue; both names guessed) with its reply
  `GCGAutoBattleCardChooseRsp` on 26937 (retcode at 12; its handler posts `GcgAbcPickFailed` on
  12158, `GCG_AUTO_BATTLE_CARD_CHOOSE_LIST_ERROR`). The same module fires `GcgAbcGiveUp` from the
  24960 reply and `GcgAbcShowSettle` from 28354. The server refuses 7097 `FEATURE_CLOSED`
  (feature-gcg `auto_battle.rs`, PRO-319) so the page never waits; GCG-65's waiting lines name the
  run's build and what follows 7097 (079 "Automatic Artistry runs").
- [12-23-2026] `feat/unanswered-requests`: Import with a sharing code did nothing, as its request was
  unnamed on both clients. Named `GCGDSImportDeckCodeReq` and `GCGDSImportDeckCodeRsp` (base 2356
  and 2357, Open Shen names) from the 7.2 client's import step (0x1505D1140), reply handler
  (0x1512CF9C0) and dialog (0x153675520), and answered with the code echoed. In-game check not run.
- [12-30-2026] (07:35:00) Try Again and "To the next battle" answered -1 after a relog in the duel, as `GcgPreLevel` was
  runtime only. It is the ninth save part now, `feature-gcg/pre-level`. A tavern character's level also needs
  its invite, which stays runtime only, so the restart puts it back from the level. Tests:
  `a_restart_after_a_relog_creates_the_level_started_before_it` and
  `a_restart_after_a_relog_still_plays_the_invited_tavern_character`, seen failing first, and
  `the_pre_level_part_encoding_matches_the_golden_bytes`. Not run in the game (GCG-28).
- [12-31-2026] `fix/game-gcg-fresh-table`: "To the next battle" from guide level 30101 played 30102 on
  the same table, with Diona silent and her name tag breaking each turn, on 7.3 with the missing
  skill end already fixed. The same level started from the quest loaded a new table and she spoke. The next duel at
  the table now enters a new copy (step 10), so the client loads it again. Test
  `the_next_duel_at_the_table_enters_a_fresh_one_as_only_a_level_load_clears_the_last`, seen failing
  first. In-game on 12-31-2026 on 0.1.23, 7.3: 30101 to 30105 played with continue, Diona speaking
  in each, with `fix/gcg-engine-preset-opening` and `fix/gcg-tutorial-guide` included. Try Again
  after a won duel against level 11106 passed the same day (GCG-28).
