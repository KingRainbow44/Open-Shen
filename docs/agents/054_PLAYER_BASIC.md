# Human - Player Basic

"World / player / features"

"As proposed"

"One entity, components from both sides"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Packets + timers + slow tick"

"Own schema, modelled on official"

"Own resource pack repo"

"World first"

"Set any player prop"

- Exp at a quest-locked adventure rank cap: "As the official server does"

---

# Agent - Player Basic

## Scope

Builds the skeleton of `crates/open-shen-player-core` (manifest, save schema build, `PLUGIN`) and
its `basic` part: the player entity's own components, the profile (nickname, signature, head
image, name card, birthday) with the optional nickname and signature audit, player properties and
their notifies, adventure rank and world level,
open states with their unlock conditions, original resin and its wall-clock regeneration, the
daily reset hook, the pausable player clock, the guid sequence, born data, the registration
time, the `PlayerEvent` type every player-core module publishes, the shared `intent` module, and
the `player-core/basic` save tag. It also fixes where stamina lives. Game time of day and its lock
are world-scene's (039), not this crate's.

Left to other plans: the material map, equipment and the grant and pay primitives
(055_PLAYER_ITEM); avatars (056_PLAYER_AVATAR); teams, scene progression records and world facts
(057_PLAYER_TEAM_PROGRESS); the login sequence that calls `basic::notify_all` (031); draining
stamina and spring volume (042_WORLD_COMBAT_PROPS); the climate meter (039, whose four props
032's seam writes here); friends, show lists and chat
(066_FEATURE_SOCIAL); multiplayer settings (033_GAME_COOP_TRANSFER).

## Depends on

- 020_ECS_CORE: `PlayerUid`, `ids::spawn_player`, `PlayerIndex`, `Outbox`, `Recipient`, `send`,
  `emit`, `request`, `Event`, `Intent`, `Timers`, `TimerSpec`, `Clock`, `Repeat`, `Fired`,
  `schedule`, `cancel`, `WallClock`, `PausableClock`, `ClockState`, `WorldRng`, `GameData`,
  `Plugin`, `Registrar`, `PlayerPhase`, `HandlerCtx`, `Phase`, and the seam components
  `PlayerLevel`, `WorldLevel`, `PlayerCard`, `Stamina`, `StaminaValue`.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `SchemaVersion`, `changed_on_root`, `SaveCx`, `LoadCx`,
  `PartError`. 015_SAVE_FORMAT: tags are strings `<crate>/<component>`; this plan's is
  `player-core/basic`, scope `Player`.
- 010_INTERNAL_MESSAGES: `InternalBuild::from_cargo_env("proto")`, package `open_shen.player_core`.
- 007/008: base messages under `open_shen_proto::game`, open enum newtypes, `Retcode` constants
  without the `RETCODE_` prefix (`Retcode::OPEN_STATE_NOT_OPEN`).
- 003_TYPES (assumed): `Uid`, `Guid`, `UnixMillis`, `AvatarId`, `ItemId`, `ItemCount`, `QuestId`,
  `MainQuestId`, `RewardId`. `Retcode` is the proto crate's (below).
- 017_RESOURCES_TABLES: `ResourcePack`, `Table`, `PlayerLevelRow`, `reward::items`. Rows this plan
  adds are listed under Data.
- 042_WORLD_COMBAT_PROPS: drains and saves `Stamina` and keeps the limit it gets from
  `StaminaLimitChanged`. 043_WORLD_COMBAT_DAMAGE: `add_server_buff(.., duration)` takes
  `AddServerBuff.secs`.
- 032_GAME_SEAM names `EquipChanged`, `ItemUsed` and `DungeonFinished` as separate events; here
  they are variants of one `PlayerEventKind`, so 032 matches on it. 032 also executes the
  `SubmitAudit` intent below and sends the born nickname's `BornAudit` (the outbound HTTP calls to
  the operator's moderation service).
- 015_SAVE_FORMAT offline ops: the `AuditResult` op (this plan's) carries a moderation verdict; it
  is registered through 022's `GameBuilder::offline_op` and appended by 035's admin API (gRPC
  `RunOp` with `audit_result`, node `admin.player.audit`).
- 030_GAME_RUNTIME: the world preset inserts `AuditRules` and `DailyRules`, built from
  `[game.audit]` and `[game.daily]` with this plan's defaults, before any plugin's `init_world`.
- 039_WORLD_SCENE_CORE: owns the game clock, its lock and `ChangeGameTimeReq`; consumes
  `PauseChanged` through a 032 route.

## Design

### Crate layout

The whole crate, with the plan owning each file:

```
crates/open-shen-player-core/
  Cargo.toml  build.rs  proto/save.proto          054 (each plan adds its messages)
  src/lib.rs            PLUGIN, module list                        054
  src/proto.rs          include of generated save messages         054
  src/event.rs          PlayerEvent, PlayerEventKind               054 (variants from all four)
  src/intent.rs         shared player-to-world intents             054, 055
  src/basic/mod.rs      register, player components, spawn hook    054
  src/basic/profile.rs  Profile, Birthday, handlers                054
  src/basic/audit.rs    ContentAudits, AuditRules, submit, on_result, auto_pass,
                        born_audit, born_verdict                   054
  src/basic/props.rs    PlayerProp, PlayerProps, set_prop, notifies 054
  src/basic/level.rs    add_exp, level locks, world level          054
  src/basic/cond.rs     CondKey, CondTable, register_cond, eval    054
  src/basic/open_state.rs  OpenStates, recheck, SetOpenStateReq    054
  src/basic/resin.rs    ResinRecord, ResinRules, regen, BuyResinReq 054
  src/basic/time.rs     player clock pause, PlayerSetPauseReq, Registration 054
  src/basic/daily.rs    DailyReset, DailyRules, next_boundary      054
  src/basic/guid.rs     GuidSeq, next_guid                         054
  src/basic/born.rs     check_born_data, set_born_data             054
  src/basic/notify.rs   notify_all, player_data_notify             054
  src/basic/persist.rs  BASIC entry                                054
  src/item/...          055     src/avatar/... src/equip/...       056
  src/team/... src/scene_progress/... src/dungeon_records/... src/team/facts.rs   057
```

`Cargo.toml` depends on `open-shen-ecs`, `open-shen-proto`, `open-shen-protobuf`,
`open-shen-resources`, `open-shen-types`, `bevy_ecs` (direct, as 020 requires for the derives),
`thiserror`, `tracing`; build dependency `open-shen-protobuf-compiler`. The save package's
numbering is pinned by the crate's checked-in lock file and its `lock::check` test (007, 010);
each plan adding a save field adds its lock line in the same change.

### The player entity

Spawned by 021's `restore_player`; every component below is inserted by `basic::persist::load`
(empty bytes give the first-login defaults).

| Component | Purpose | Saved |
|---|---|---|
| `Profile` | nickname, signature, head image, name card, birthday, unlocks | yes |
| `ContentAudits` | pending nickname and signature audits, monthly submit counts | yes |
| `PlayerProps` | player-core-owned `PlayerProp` values | yes |
| `OpenStates` | open state id to value | yes |
| `ResinRecord` | regen deadline, purchases today | yes |
| `DailyReset` | last reset boundary passed | yes |
| `Registration` | first login time | yes |
| `PausableClock` (020) | player time, paused in single-player menus | `player_ms` only |
| `GuidSeq` | next object guid | yes |
| `PlayerLevel`, `WorldLevel`, `PlayerCard` | shared (020), rebuilt | no |

### Profile (`profile.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub nickname: String,
    pub signature: String,
    pub head_image: HeadImage,
    pub name_card: ItemId,
    pub birthday: Option<Birthday>,
    pub name_cards: BTreeSet<ItemId>,
    pub pictures: BTreeSet<ProfilePictureId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeadImage { pub avatar_id: AvatarId, pub costume_id: u32, pub picture: ProfilePictureId }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Birthday { month: u8, day: u8 }
impl Birthday {
    /// Rejects month 0, day 0 and days past the month, with February 29 allowed.
    pub fn new(month: u32, day: u32) -> Result<Self, ProfileError>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfilePictureId(pub u32);

pub fn check_nickname(name: &str, limits: NameLimits) -> Result<(), ProfileError>;
pub fn check_signature(text: &str) -> Result<(), ProfileError>;
/// Called by 055 when a name card item is used on gain.
pub fn unlock_name_card(world: &mut World, player: Entity, card: ItemId);
pub fn unlock_picture(world: &mut World, player: Entity, picture: ProfilePictureId);

/// `CONST_VALUE_NICKNAME_MAX_LENGTH`: `[0]` characters (14 in 7.2), `[1]` digits (6 in 7.2).
#[derive(Resource, Clone, Copy, Debug)]
pub struct NameLimits { pub max_chars: usize, pub max_digits: usize }

/// `CONST_VALUE_DEFAULT_NAME_CARD_ID` (210001 in 7.2).
#[derive(Resource, Clone, Copy, Debug)]
pub struct DefaultNameCard(pub ItemId);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProfileError {
    #[error("nickname is empty")]
    EmptyName,
    #[error("nickname has {0} characters, over the limit")]
    NameTooLong(usize),
    #[error("nickname has {0} digits, over the limit")]
    NameTooManyDigits(usize),
    #[error("nickname has a control or 4-byte character")]
    NameBadChar,
    #[error("signature has {0} characters, over 50")]
    SignatureTooLong(usize),
    #[error("signature has a control or 4-byte character")]
    SignatureBadChar,
    #[error("birthday {month}/{day} is not a date")]
    BadBirthday { month: u32, day: u32 },
}
/// `NICKNAME_IS_EMPTY`, `NICKNAME_TOO_LONG` (both too-long errors), `NICKNAME_TOO_MANY_DIGITS`,
/// `NICKNAME_UTF8_ERROR` (both bad-char errors), `BIRTHDAY_FORMAT_ERROR`.
impl ProfileError { pub fn retcode(&self) -> Retcode; }
```

`Retcode` here is the protocol's `open_shen_proto::game::Retcode`, which has every code; 003's
`Retcode` carries only the few its users need.

Rules (agent unless cited): the nickname is checked trimmed, as the official
`PlayerBasicComp::checkNickName` does: empty (`NICKNAME_IS_EMPTY`), then the official
`Hk4eUtils::checkStrUtf8Len` with `max_chars`, then over `max_digits` ASCII digits
(`NICKNAME_TOO_MANY_DIGITS`). `checkStrUtf8Len` walks the characters in order and stops at the
first that fails: a code point at or below `0x1F` or a 4-byte UTF-8 sequence is
`NICKNAME_UTF8_ERROR` (130), the character past `max_chars` is `NICKNAME_TOO_LONG` (131); so
`DEL`, the C1 controls and zero-width or format characters pass, as they do officially. The
signature is checked the same way, trimmed, as the official `onSetPlayerSignatureReq` does: an
empty signature skips the check (it clears the signature), otherwise `checkStrUtf8Len` with the
signature limit, answering the same 130 and 131 (official; `SIGNATURE_ILLEGAL` is only the word
filter's answer, not built). The 50 signature limit is Grasscutter's, since 7.2 data has no
constant for it. These checks always run, audit or not; a nickname or signature that passes them
goes through `audit::submit` below, which sets it, trimmed, at once when no audit service is
configured. `SetPlayerNameRsp.nick_name` is the stored nickname after a success and empty after a
refusal; `SetPlayerSignatureRsp.signature` is the stored signature, empty only when the check
refused the text (official handlers). A birthday can be set once
(`BIRTHDAY_CANNOT_BE_SET_TWICE`). The head image must be an owned avatar (any avatar id the roster
holds, 056 `avatar::by_id`; official `PlayerSocialComp::onSetPlayerHeadImage`, else
`CAN_NOT_FIND_AVATAR`; an avatar 056 hides counts as not owned), with that avatar's costume and
the picture kept. The modern request carries only `profile_picture_id` (Starlight-Protocol V70:
command 1163, field 4; the 7.2 client: command 22526, field 3), which base
`SetPlayerHeadImageReq` holds as field 2 beside the 3.4 `avatar_id`. A non-zero
`profile_picture_id` takes the picture path, which has no 3.4 counterpart (the shape comes from
Starlight-Protocol V70 and the 7.2 client): the picture must be in `Profile.pictures`, else
`PROFILE_PICTURE_NOT_UNLOCKED` with the worn head image (Starlight (kitkat-multiverse)'s profile
cosmetic service); it is worn, and a `ByAvatar` picture also makes its avatar the head avatar,
costume 0, so 3.4-shaped cards match it (agent), while any other picture keeps the avatar and
costume. A zero `profile_picture_id` takes the 3.4 `avatar_id` path (official
`setProfilePicture`). The special pictures the profile picture page lists come from
`GetProfilePictureDataRsp` (base commands 1734 and 1735; the 7.2 client: 21907 and 27386, list at
14; 5 is the head frame list), below. Any profile change rebuilds `PlayerCard` and emits
`PlayerEventKind::ProfileChanged`.
14), below. Any profile change rebuilds `PlayerCard` and emits `PlayerEventKind::ProfileChanged`.

On every `Login`, `DefaultNameCard` is added to the unlocked name cards and worn when no name card
is, silently (official `PlayerSocialComp::onLogin`); the store is `Profile.name_cards`, so this is
player-core's, not 055's.

Profile pictures follow the 7.2 `ProfilePictureExcelConfigData`; 3.4 has no picture table (its
head image is only the avatar and costume). 017's `ProfilePictureRow.unlock_type` reads the
obfuscated `FBFBNKHLFAO` through a serde alias until 018's name map names it `unlockType` (agent:
its values name themselves, `PROFILE_PICTURE_UNLOCK_BY_*`).

```rust
/// Every row of `kind` whose `unlockParam` is `param`; silent, the 7.2 client asks for them.
pub fn unlock_pictures(world: &mut World, player: Entity, kind: ProfilePictureUnlockType, param: u32);
```

Sources: 056's `avatar::obtain` (`ByAvatar`, the avatar id; the born traveler included); 055's
`grant` of a `useOnGain` item with `ITEM_USE_UNLOCK_PROFILE_PICTURE`, whose first param is the
picture id; 058's parent quest finish (`ByParentQuest`, the main quest id). Every `Login` repairs a
save made before these existed (agent, like the default name card): the `ByDefault` rows and each
owned avatar's `ByAvatar` rows here, each finished parent's in 058. `ByCostume` rows (the costume
id) are unlocked by 056's `unlock_costume` and by the `Login` repair for each owned costume. A
head image whose picture is 0 wears the head avatar's unlocked `ByAvatar` picture at
each `PlayerCard` rebuild, so the born traveler's picture is worn, and `SetPlayerHeadImageReq`
wears the chosen avatar's. The 7.x client does not take a pushed list: it asks with
`GetProfilePictureDataReq`, and `GetProfilePictureDataRsp.special_profile_picture_list` holds only
the unlocked `ByItem`, `ByCostume` and `ByParentQuest` pictures, the client working out `ByAvatar`
and `ByDefault` from the roster (Starlight (kitkat-multiverse), its profile cosmetic service and
social module). `GetProfilePictureDataReq` is answered from `Profile.pictures` filtered to those three
kinds by their 7.2 row, in id order. A picture is chosen by `profile_picture_id`, above. An
outfit change moves only the head image's `costume_id` (official `onAvatarCostumeChange`): the
7.2 profile draws `picture_id`, which stays, and a costume's own picture is worn by choosing it
(assumed, not confirmed by a human).

A `useOnGain` name card item (`ITEM_USE_GAIN_NAME_CARD`) unlocks its own item id as a name card
when 055's `grant` adds it (official `internalUseItem`), with `UnlockNameCardNotify`; the
friendship level 10 card arrives that way once 056's fetter rewards exist.

### Nickname and signature audit (`audit.rs`)

The official audit, copied (`PlayerBasicComp::onChangeNickName`,
`PlayerSocialComp::onChangeSignature`, `Player::asyncNicknameSignatureAuditRequest`): with an
audit service configured, a new nickname or signature waits for a verdict before it shows; without
one it is set at once. The official server also runs a remote word filter on renames, signatures
and the born nickname, under its own switch (`is_word_filter_use_remote`, answering
`NICKNAME_WORD_ILLEGAL` or `SIGNATURE_ILLEGAL`); that filter is not built (follow-up), only the
audit is.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditKind { Nickname, Signature }

/// The client's `AuditState`: 0, 1, 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuditState { #[default] None, Waiting, Failed }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentAudit {
    pub content: String,
    pub submit_time: UnixMillis,
    pub submit_count: u32,
    pub state: AuditState,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentAudits {
    pub nickname: ContentAudit,
    pub signature: ContentAudit,
    /// Calendar month (year * 12 + month) the submit counts belong to.
    pub month: u32,
}

/// From `[game.audit]`; `enabled` is true when `url` is set.
#[derive(Resource, Clone, Debug, Default)]
pub struct AuditRules {
    pub enabled: bool,
    pub nickname_monthly_limit: u32,
    pub signature_monthly_limit: u32,
    pub auto_pass: Duration,
}

/// Audit off: sets the text. Audit on: parks it as `Waiting` and pushes `SubmitAudit`.
pub fn submit(world: &mut World, player: Entity, kind: AuditKind, text: &str, now: UnixMillis)
    -> Result<(), Retcode>;
/// A verdict for `content`; ignored unless that exact text is `Waiting`.
pub fn on_result(world: &mut World, player: Entity, kind: AuditKind, content: &str, pass: bool)
    -> AuditOutcome;
/// Passes every `Waiting` audit submitted at least `auto_pass` ago.
pub fn auto_pass(world: &mut World, player: Entity, now: UnixMillis);

#[derive(Debug, PartialEq, Eq)]
pub enum AuditOutcome { Applied, Rejected, NotWaiting, Mismatch }
```

Rules:

- Audit off, `submit`: the text is set trimmed (the official `setNickName` and
  `onChangeSignature` trim it) and `PlayerNicknameNotify` or `PlayerSignatureNotify` is sent. A
  `Waiting` or `Failed` audit of that kind is cleared to `None` first (agent), so a late verdict
  cannot replace the newer text.
- Audit on, `submit`: the text is trimmed; equal to the current value (or, while `Waiting`, to the
  pending text) is `NICKNAME_NOT_CHANGED` or `SIGNATURE_NOT_CHANGED`; `submit_count` at the
  monthly limit is `NICKNAME_MONTHLY_LIMIT` or `SIGNATURE_MONTHLY_LIMIT`. Otherwise the count rises,
  the audit becomes `{ content, submit_time: now, Waiting }`, the request answers success, and
  `SubmitAudit { uid, kind, content, auto_pass_at }` is pushed (`auto_pass_at` is
  `now + auto_pass`), then the audit data notify goes out so the client shows the text under
  review (agent, to verify in-game).
- `on_result` with `pass`: sets the nickname or signature, rebuilds `PlayerCard`, emits
  `ProfileChanged`, sends `PlayerNicknameNotify` or `PlayerSignatureNotify`, clears the audit to
  `None`. Without `pass`: the audit becomes `Failed` and the old text stays. Both send the audit
  data notify.
- `auto_pass` runs on `Login` after the offline ops are applied (official
  `Player::onLoginOfflineMsgDone`), as `on_result(.., pass: true)` for each expired `Waiting` audit,
  and does nothing with the audit off (official `checkAndAutoPassNicknameAudit`). It also runs at
  each daily boundary (agent), so a player online past the auto pass time is not left waiting.
- Submit counts reset at the first daily boundary of a later calendar month (official
  `onMonthlyRefresh` and `onLoginMonthlyRefresh`), in the region's `DailyRules` time zone. An earlier
  month (a clock set back) changes nothing: the stored month and its counts hold until a later
  month, the later clock rule 057 and 064 follow.
- `PlayerNicknameAuditDataNotify` and `PlayerSignatureAuditDataNotify` carry `ContentAuditInfo {
  is_open: enabled, content, submit_count, audit_state, submit_limit }`.
- `[game.audit]` keys: `url` (unset by default, so the audit is off), `timeout_ms` (5000),
  `language` (empty), `nickname_monthly_limit`, `signature_monthly_limit`, `auto_pass_hours`.
  `timeout_ms` and `language` take the official `Config::loadSystemConfig` defaults of the
  `nickname_sign_audit` config: a `timeout` of 5 seconds and an empty `language`. The official
  `monthly_limit` and `auto_pass_hours` are operator switches with no default in the code; Open
  Shen's defaults are 5, 5 and 72 (agent), all configurable.

A verdict is matched to the pending audit by its content, as the official
`onNicknameAuditResult` does (see Open questions).

The verdict reaches the player as the offline op `AuditResult { kind, content, pass }` (015),
appended by 035's admin API, which the operator's moderation service or an operator calls: gRPC
`RunOp` with `audit_result` under node `admin.player.audit`, or the CLI's `player audit-result
<uid> (nickname|signature) <content> (pass|fail)`. 035 appends it through
`R.multi.{part}.offline_op.add` to the partition that owns the uid. That is the official route
(`PlayerOfflineMsgComp::procNicknameAuditResultOp`): the HTTP reply to the callout only
acknowledges, so an offline or moved player still gets the verdict. As 015 says, the op's handler
lives in the game binary, registered through `GameBuilder::offline_op`, and calls `on_result`;
it is a 031/032 follow-up, not part of this crate.

`SubmitAudit` is executed by the game (032) as an outbound HTTPS `POST` of JSON to
`[game.audit] url` with `[game.audit] timeout_ms`, off the world task. The body mirrors the
official `NicknameSignatureAuditData`: `queue_key` (`nickname` or `signature`), `audit_field_list`
with the submitted text and its `auto_pass_time` plus the current nickname and signature, and
`aux_field_list` with `uid`, the account id, `region` and `lang` (`[game.audit] language`). A
failed call is logged and counted on 030's `/metrics`; the audit stays `Waiting` until a verdict or
the auto pass.

The born screen cannot wait for an offline verdict, since the client holds the screen until
`SetPlayerBornDataRsp`. Its nickname takes the shape of the official `onSetPlayerBornDataReq`
route instead: one call whose reply is the verdict. Officially that call is the remote word
filter's, under the word filter switch; here it is made to the audit service, only when one is
configured (agent).

```rust
/// The born nickname call 031 defers; `None` when `[game.audit] url` is unset.
pub fn born_audit(world: &World, player: Entity, nickname: &str) -> Option<BornAudit>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BornAudit { pub uid: Uid, pub nickname: String }

/// The reply's word filter action; `None` when the call failed or timed out.
pub fn born_verdict(action: Option<u32>) -> Result<(), Retcode>;
```

- The game sends a `BornAudit` off the world task, as it sends `SubmitAudit` (032): a `POST` to
  `[game.audit] url` with `[game.audit] timeout_ms`, the same body with `queue_key`
  `born_nickname` and no current nickname, and a reply carrying `action`. Logic crates are pure
  (001), so the call itself never runs in this crate.
- `born_verdict` copies the official handler: action 0 passes; 4 (unchecked) passes and logs the
  nickname as unchecked, as the official `PlayerLogBodyUncheckedNickname` stat log does; any other
  action is `NICKNAME_WORD_ILLEGAL`. A failed or timed-out call counts as unchecked (agent), so a
  moderation outage never blocks account creation.

### Player properties (`props.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum PlayerProp {
    LastChangeAvatarTime = 10001, IsFlyable = 10006, IsWeatherLocked = 10007,
    IsGameTimeLocked = 10008, IsTransferable = 10009, MaxStamina = 10010,
    CurPersistStamina = 10011, CurTemporaryStamina = 10012, PlayerLevel = 10013,
    PlayerExp = 10014, Hcoin = 10015, Scoin = 10016, MpSettingType = 10017,
    IsMpModeAvailable = 10018, WorldLevel = 10019, Resin = 10020, Mcoin = 10025,
    LegendaryKey = 10027, IsHasFirstShare = 10028, ForgePoint = 10029,
    WorldLevelLimit = 10039, WorldLevelAdjustCd = 10040, LegendaryDailyTaskNum = 10041,
    HomeCoin = 10042, IsAutoUnlockSpecificEquip = 10044, GcgCoin = 10045, OnlineTime = 10047,
    MaxSpringVolume = 10002, CurSpringVolume = 10003, IsSpringAutoUse = 10004,
    SpringAutoUsePercent = 10005, CurClimateMeter = 10035, CurClimateType = 10036,
    CurClimateAreaId = 10037, CurClimateAreaClimateType = 10038, IsDiveable = 10048,
    MaxDiveStamina = 10049, CurPersistDiveStamina = 10050, RoleCombatCoin = 10053,
    CurPhlogiston = 10054, MusicGameBookCoin = 10058, BeyondCostumeTransCoin = 10061,
    BeyondCostumeGachaCoin = 10065, WaitSubHcoin = 10022, WaitSubScoin = 10023,
    WaitSubMcoin = 10026, WaitSubHomeCoin = 10043, WaitSubGcgCoin = 10046,
    WaitSubBeyondCostumeTransCoin = 10062, WaitSubBeyondCostumeGachaCoin = 10066,
}
impl PlayerProp {
    pub const fn id(self) -> u32;
    pub fn from_id(id: u32) -> Option<Self>;
    /// The `PROP_*` name without the prefix, case-insensitive (`player_level`); for 034's `/prop`.
    pub fn from_name(name: &str) -> Option<Self>;
    pub const fn owner(self) -> PropOwner;
    /// Inclusive min and max; `None` for an unbounded prop.
    pub const fn bounds(self) -> Option<(i64, i64)>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropOwner { Basic, Currency, Stamina, Feature }

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PlayerProps(BTreeMap<PlayerProp, i64>);

/// Writes a `Basic` or `Feature` prop and queues one `PlayerPropNotify` per settle.
pub fn set_prop(world: &mut World, player: Entity, prop: PlayerProp, value: i64);
pub fn prop(world: &World, player: Entity, prop: PlayerProp) -> i64;
/// Every prop the client gets in `PlayerDataNotify`, whoever owns it.
pub fn all_props(world: &World, player: Entity) -> BTreeMap<PlayerProp, i64>;
/// Shorthands other plans call: the adventure rank and one open state.
pub fn level(world: &World, player: Entity) -> u32;
pub fn is_open(world: &World, player: Entity, id: OpenStateId) -> bool;
```

Ownership: `Basic` props live in `PlayerProps`. `Currency` props (`Hcoin`, `Scoin`, `Mcoin`,
`HomeCoin`, `Resin`, `LegendaryKey`, `GcgCoin`, `MusicGameBookCoin`, the two Beyond coins and the
wait-sub props) are not stored here: they are entries of 055's material map, read through
`item::Currency::from_prop` (human: currencies are part of the map).
`Stamina` props (`CurPersistStamina`, `CurTemporaryStamina`) are read from 020's shared `Stamina`;
`MaxStamina` is a `Basic` prop. `Feature` props (`ForgePoint`, `LegendaryDailyTaskNum`,
`MpSettingType`, `IsGameTimeLocked`) are written by the owning plan through `set_prop`; a first
login starts `MpSettingType` at `ENTER_AFTER_APPLY`, as official `PlayerMpComp::onFirstLogin`
(existing saves keep theirs); 059 writes `IsGameTimeLocked` next to its `LockGameTime` intent, and
the lock itself is 039's. The debt props `WaitSubHcoin`, `WaitSubScoin`, `WaitSubMcoin`,
`WaitSubHomeCoin` and `WaitSubGcgCoin` are `Currency` props too: they read 055's `CurrencyDebt` of
that currency (the official `wait_sub_*`, a balance below zero after a charge-back), and 055 queues
their notify when the debt changes.

The props from `MaxSpringVolume` on in the enum follow Starlight (kitkat-multiverse)
(`Source/Starlight.Game/Player/PlayerProps.cs`). Every name and number was checked by hand
against the `PropType` of Genshin-Reverse's 7.1 client metadata; no 7.2 `PropType` source is in
the repository to pin them against, so the golden list in
`prop_ids_match_the_client_prop_type_numbers` is that hand check, not an external pin.
`IsDiveable`, `MaxDiveStamina` and `CurPersistDiveStamina` are `Basic`
(first login sets 1 and the dive limit twice, without which the client cannot dive; Starlight
(kitkat-multiverse) defaults `IsDiveable` to 1; the limit is `StaminaRules.dive`, the 7.2
`CONST_VALUE_DIVE_STAMINA_LIMIT` 120, so 12000; dive stamina drain is not designed yet, so the
current value stays at its max, agent). The four climate props (`CurClimateMeter` 10035 in
hundredths, `CurClimateType`, `CurClimateAreaId`, `CurClimateAreaClimateType`) are written by
032's seam from 039's `ClimateMeter` through `set_prop`, and read back at login to restore it
(official saves the meter and type in `PlayerBasicCompBin`). The spring props are `Feature` props
with no writer yet, sent as 0; `RoleCombatCoin` (10053) is a `Currency` prop, 055's pose shop
coin 206; 055's on-gain `ITEM_USE_ADD_PHLOGISTON`
writes `CurPhlogiston`, capped at the 7.2 const `CONST_VALUE_PLAYER_PHLOGISTON_LIMIT`, and the
game seam mirrors it onto the team entity's `SGV_PlayerTeam_Phlogiston`, which the 7.2 bar reads.

Bounds (`bounds`, after Starlight (kitkat-multiverse)): `PlayerLevel` 1 to 60, `WorldLevel` and
`WorldLevelLimit` 0 to 9 (the 7.2 `WorldLevelExcelConfigData` has levels 1 to 9),
`MpSettingType` 0 to 2, `Resin` 0 to 2000, `ForgePoint` 0 to 400000
(the 7.2 `CONST_VALUE_FORGE_POINT_DAY_LIMIT`, the value 068 refills to),
`MaxStamina` 0 to 24000, `MaxDiveStamina` and `CurPersistDiveStamina` 0 to 12000 (the dive
limit; a test pins the bound to `StaminaRules::default().dive`),
`MaxSpringVolume` 0 to 8500000, `SpringAutoUsePercent` 0 to 100. `set_prop` clamps to the bounds
and caps a current value at its max (`CurPersistDiveStamina <= MaxDiveStamina`,
`CurSpringVolume <= MaxSpringVolume`); lowering a max lowers its current. A `PropValue` on the
wire carries the value in both `val` and `ival`. 034's `/prop` refuses a value outside `bounds`
before it calls `set_prop`, as Starlight (kitkat-multiverse) refuses one in its prop command.

Notify batching (agent): `set_prop` records the prop in a runtime `PendingPropNotify` component;
a react system in `Phase::Player` sends one `PlayerPropNotify { prop_map }` per player per
settle round and clears it. A value set back to what it was before the round sends nothing.
`PlayerPropChangeReasonNotify` is sent for `PlayerLevel` then `PlayerExp`, as the official
`tryLevelUp` does: the level with the caller's reason (`PROP_CHANGE_PLAYER_ADD_EXP` from
`add_exp`, `PROP_CHANGE_FINISH_QUEST` for the main quest recheck as official
`onFinishParentQuestEvent`, `PROP_CHANGE_NONE` for the rerun after a level-up), the exp with `PROP_CHANGE_AVATAR_UPGRADE` when the
level moved, else the caller's reason. A level-up flushes the queue at once
(`flush_prop_notifies`), so the client gets the new rank before the `OpenStateChangeNotify` it
opens, as official calls `onOpenStateCond` after its prop notifies. Also for
`MaxStamina` with `PROP_CHANGE_CITY_LEVELUP` when a statue level raises it (Starlight
(kitkat-multiverse) `PropsModule.cs`). The reason notify carries the stored (clamped) value and is
queued on `PendingPropNotify`, so it goes out after the round's `PlayerPropNotify`: the official
`addPersistStaminaLimit` sends the prop notify first, then the reason.

### Stamina

Current stamina is 020's shared `Stamina { cur_persist, cur_temporary }` (in `StaminaValue`,
hundredths of a point) on the player entity. world-combat (042) drains it, saves it in its own
player-scope tag and sends `PlayerPropNotify` for the two current values. player-core reads it for
`PlayerDataNotify`, and it is the second writer: on `Spawned` it inserts the
component at the limit when no part loaded one: official `onFirstLogin` starts
`cur_persist_stamina_` at `getMaxStamina`, and this is 042's own rule for a missing part, so a
later world-combat load wins (agent). The fill stays here now that 042 has landed, since
official keeps current stamina in `PlayerBasicComp` (agent).

The limit crosses as an event, not a component. player-core keeps it as `PlayerProp::MaxStamina`
in `PlayerProps` (default `CONST_VALUE_STAMINA_LIMIT` 100, so 10000; read once into the world
resource `StaminaRules { base, max, dive }`, agent) and exposes
`basic::add_stamina_limit(world, player, StaminaValue)`, capped at the stamina limit plus
`CONST_VALUE_EXTRA_STAMINA_LIMIT[0]` (240 points), for the statue offering feature. Every change,
and once on `Spawned` so world-combat starts with the saved limit, emits
`PlayerEventKind::StaminaLimitChanged { limit }`, which 032 routes to world-combat. No copy of
current stamina exists on the player side and 032 has no stamina bridge.

### Adventure rank and world level (`level.rs`)

```rust
/// `ActionReasonType` until 055's `ActionReason` carries `is_by_overflow_transform`.
pub fn add_exp(world: &mut World, player: Entity, exp: u32, reason: ActionReasonType)
    -> ExpOutcome;

#[derive(Debug, PartialEq, Eq)]
pub struct ExpOutcome { pub old_level: u32, pub new_level: u32, pub absorbed: u32,
    pub converted: Vec<ItemCount> }

/// Pure: levels gained, stored exp, and what spills past the game's max total exp.
pub fn apply_exp(table: &Table<PlayerLevelRow>, level: u32, exp: u32, gain: u32, cap: u32)
    -> ExpStep;
#[derive(Debug, PartialEq, Eq)]
pub struct ExpStep {
    pub level: u32,
    pub exp: u32,
    pub spilled: u64,
    /// The player was already at the max total exp before this gain.
    pub was_at_max: bool,
}
/// Pure: `floor(spilled / transformBaseCount)` times each `transformResults` entry.
pub fn overflow_items(row: &OverflowTransformRow, spilled: u64) -> Vec<ItemCount>;

/// Pure, the official `calcWorldLevelLimit`: the world level of the first row whose cap is at
/// least `level`; at that cap, or below it when the next row keeps the same cap (7.2's world
/// level 9, human answer 2026-11-26), one more when the next row's level and quest hold.
pub fn level_limits(locks: &Table<LevelLockRow>, level: u32,
    finished: &dyn Fn(MainQuestId) -> bool) -> LevelLimits;
#[derive(Debug, PartialEq, Eq)]
pub struct LevelLimits { pub level_cap: u32, pub world_level_limit: u32 }

pub fn take_level_reward(world: &mut World, player: Entity, level: u32)
    -> Result<RewardId, Retcode>;
pub fn adjust_world_level(world: &mut World, player: Entity, expect: u32, now: UnixMillis)
    -> Result<AdjustOutcome, Retcode>;
#[derive(Debug, PartialEq, Eq)]
pub struct AdjustOutcome { pub old: u32, pub new: u32, pub cd_over_secs: u32 }

/// `CONST_VALUE_WORLD_LEVEL_ADJUST`: min limit [0] 2, cooldown [1] 24 hours, pace [2] 1.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldLevelAdjustRules { pub pace: u32, pub cooldown: Duration, pub min_limit: u32 }
```

Algorithm of `add_exp`:

1. `limits = level_limits(...)`; the quest check is `cond::eval(CondKey::MainQuestFinished(id))`.
   The world level comes from the level band (7.2: AR 30 with no quest gives world level 3, cap
   35), so a save above a quest lock it never passed (034's `/prop`, an import) keeps its level.
2. `apply_exp` adds the gain to the stored exp, then walks `PlayerLevelExcelConfigData.exp`
   from the current level while the stored exp covers the level's requirement, the level is below
   the table's max level (60) and below the cap (official `PlayerBasicComp::tryLevelUp`). At a
   quest-locked cap the walk stops and all of the exp stays stored, however far past the next
   level's requirement; the client shows a full bar waiting for the ascension quest.
3. Spill is measured only against the max total exp, the sum of `exp` over levels 1 to 59 (the
   level 60 row's cumulative total, official `getPlayerMaxTotalExp`). Whatever puts the level's
   cumulative exp plus the stored exp above it is removed from the stored exp as `spilled`
   (official `internalCheckAndModifyOverflowedExp`). At level 60 every gain is spilled. The walk
   adds in `u64`, so a gain near `u32::MAX` spills whole instead of saturating (agent). A level
   missing from the table stops the walk and keeps the exp stored, with a warning (agent).
4. Spill is converted only when `was_at_max` holds and the reason is not `FORGE_RETURN`,
   `OVERFLOW_TRANSFORM` or itself a transform result (that last check waits for 055's
   `ActionReason` and its `is_by_overflow_transform`; until then `add_exp` takes the bare
   `ActionReasonType`, agent); a gain that crosses the max loses its spill
   unconverted, as the official code does. The conversion is `overflow_items` over the
   `OverflowTransformExcelConfigData` row of item 102 (7.2: base count 1, 10 Mora per exp),
   granted by 055's `item::grant` inside the grant that carried item 102, with
   `ActionReasonType::OVERFLOW_TRANSFORM` and marked `by_overflow_transform`, and listed in
   `ItemAddHintNotify.overflow_transformed_item_list` by 055. `add_exp` itself grants nothing.
   `ExpOutcome.absorbed` is the exp actually kept (the official result lists item 102 with it),
   0 when the level table lacks the player's level and nothing is stored;
   `converted` is the transform grant. `overflow_items` converts nothing, with a warning, for a
   row whose base count is 0, and saturates a count past `u32::MAX` (agent).
5. Each level gained sets `PlayerLevel`, rebuilds `PlayerCard`, emits
   `PlayerEventKind::LevelUp`, then rechecks open states (`CondKey::PlayerLevel`). Rewards are
   taken by `TakePlayerLevelRewardReq` (`rewardId` of the level row, granted with
   `PLAYER_UPGRADE_REWARD`), which adds the level to `LevelRewardsTaken`, the official
   `reward_taken_level_set_` (answered: the store holds the levels whose reward was taken, not the
   pending ones). `PlayerLevelRewardUpdateNotify.level_list` carries that set, in level order.
   Official `takePlayerLevelReward`, in order: a level above the player's answers 140
   (`PLAYER_NOT_ONLINE` in the base enum), a taken one `REWARD_HAS_TAKEN`, a level with no row or
   reward 0 `FAIL`, then `checkGrantReward`'s code (055 `check_grant`, no mail); only then the
   level is inserted and the reward granted. The response carries only `level`, and no
   `PlayerLevelRewardUpdateNotify` follows: official sends it in the login burst only. The items
   come from 017's `reward::items`, official `getItemParamsByRewardIds`: equal ids merged, a
   reward id with no row or a merged count past `u32::MAX` is `FAIL` (official -1).
6. World level: after each walk the limit from `level_limits` is compared with the stored
   `WorldLevelLimit`. Only a higher limit acts (official `tryUpgradeWorldLevel` compares with
   `last_world_level_limit_`): it sets `WorldLevelLimit`, raises `WorldLevel` to the new limit
   minus what the player had lowered it by (official `PlayerWorld::autoAdjustLevel` keeps
   `adjust_level_`), and emits `WorldLevelChanged`. Neither is ever lowered (agent; official
   lowers the limit with a warning, which only a lost quest fact could cause here). A walk that
   moved the level runs again, so exp stored at a lifted cap levels the player up at once; 058's
   `MainQuestFinished` recheck reruns it. The `Login` walk (`refresh`, official `onLogin` calling
   `tryLevelUp(.., is_notify = false)`) is silent: it writes `PlayerProps` without a prop or
   reason notify and skips the open state recheck, since the login burst carries both and
   `recheck_all` runs after it. `AdjustWorldLevelReq` accepts exactly two targets (official
   `PlayerWorld::manualAdjustLevel`): the limit minus the pace `CONST_VALUE_WORLD_LEVEL_ADJUST[2]`
   (1), which stores the pace as the lowering, or the limit itself, which clears it. The current
   level or any other target fails. A cooldown of `[1]` hours (24) is stored in
   `WorldLevelAdjustCd` (`WORLD_LEVEL_ADJUST_CD`, `WORLD_LEVEL_ADJUST_MIN_LEVEL`). In detail, in
   official `manualAdjustLevel` order: a limit below the min limit `[0]` (2) plus the pace is
   `WORLD_LEVEL_ADJUST_MIN_LEVEL`; a now at or before the stored cooldown end
   is `WORLD_LEVEL_ADJUST_CD`; the current level as target, a target with no lock row, or any
   target but the two is `FAIL` (official -1). The value order is a client recovery: the 7.2
   client's world level page offers lowering only at the limit and only when `[0] + [2]` is at
   most the limit (official's `WORLD_LEVEL_ADJUST_MIN_LEVEL` check), and its adjust dialog asks
   for the current level minus `[2]` (lower) or plus `[2]` (raise). So 7.2 lowers by one, to the
   limit minus the pace, and raises back to the limit, both official targets; at a 7.2 limit
   below 3 there is nothing to lower. Either target sets `WorldLevel`, stores now plus the cooldown in
   `WorldLevelAdjustCd` (Unix seconds, the official `getAdjustCDOverTime`, 0 before the first
   adjust; restoring starts it too), queues a `PlayerPropChangeReasonNotify` for `WorldLevel`
   with `MANUAL_ADJUST_WORLD_LEVEL` after the prop notify (official `onLevelChange` with reason 2)
   and emits `WorldLevelChanged`. The limit is the stored
   `WorldLevelLimit`, which every walk keeps equal to `level_limits` (agent: official recomputes
   it, and the lowering here is the stored limit minus `WorldLevel`). The handler first answers
   `FAIL` when `cur_world_level` is not the current level or the target is 0 or the current
   level, `MP_IN_MP_MODE` in co-op and `IS_IN_DUNGEON` in a dungeon (057 `WorldFacts`), as
   official `onAdjustWorldLevelReq`; its match and combat checks need world crates and are left
   out (agent). The response carries `after_world_level` and `cd_over_time`. In co-op the
   host's world level applies; that is the world's reading of the host's `WorldLevel` (039), not
   this crate's concern.
   The 7.2 world level 9 lock row's `BAGMALDCNHD: true` is a client UI flag, recovered
   from the 7.2 client by client analysis: its level lock row class keeps it beside the five
   named fields, and only three UI paths read it. The world level up dialog, opened with the
   band's ascension quest, appends an alternate level info text (keys inferred, not read, medium
   confidence: `UI_PLAYER_LEVEL_INFO_TEXT_03` instead of `_02`, matched by literal order against
   the 6.0 client's literal table); the Paimon menu's ascension quest entry gets its extra
   reminder only when the flag is clear; the world level adjust dialog builds one entry instead
   of two when the player's world level limit row has it. Which of the two entries it drops was
   not recovered. The two entries very likely are official's two targets (lower by the pace,
   restore the limit), so at a flagged limit the 7.2 client offers only one of them; the flag is
   not display-only. Read together, the three paths suggest "this band's ascension is
   optional" (inferred). Whether official raises world level 9 automatically is not in the
   client; step 6 raises it as for any band (human: auto-raise for now). `AdjustWorldLevelReq`
   accepts both official targets at a flagged limit (agent, Open questions), and the flag is not
   read.

### Conditions shared by player-core (`cond.rs`)

Open states, level locks, fetters (056) and expedition slots depend on facts held by crates above
player-core (quests, offerings, city reputation, card game level). Those crates register
evaluators; player-core never names them (agent):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CondKind { PlayerLevel, QuestFinished, MainQuestFinished, OfferingLevel,
    CityReputationLevel, GcgLevel, TribalReputationFinishNum, BeyondLevel }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CondKey { pub kind: CondKind, pub params: [u32; 2] }

pub type CondFn = fn(&World, Entity, [u32; 2]) -> bool;

#[derive(Resource, Default)]
pub struct CondTable(BTreeMap<CondKind, CondFn>);

/// Called from a plugin's `init_world`; a second evaluator for one kind is an `error!` and ignored.
pub fn register_cond(world: &mut World, kind: CondKind, eval: CondFn);
/// Unregistered kinds are false, logged once per kind at `warn!`.
pub fn eval(world: &World, player: Entity, cond: CondKey) -> bool;
```

Each kind has one registering plan:

| `CondKind` | Registered by |
|---|---|
| `PlayerLevel` | 054 (this plan) |
| `QuestFinished`, `MainQuestFinished` | 058 |
| `OfferingLevel`, `CityReputationLevel`, `TribalReputationFinishNum` | 069 |
| `GcgLevel` | 074 |
| `BeyondLevel` | none yet: blocked until a plan owns it, so its states stay closed |

A crate whose facts changed calls `open_state::recheck(world, player, kind)`. There is no other
way to set a cond fact.

### Open states (`open_state.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpenStateId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OpenStates(BTreeMap<OpenStateId, u32>);
impl OpenStates { pub fn is_open(&self, id: OpenStateId) -> bool; }

/// Opens every closed state of `OpenStateConfigData` whose conds mention `kind` and all hold.
pub fn recheck(world: &mut World, player: Entity, kind: CondKind) -> Vec<OpenStateId>;
pub fn recheck_all(world: &mut World, player: Entity) -> Vec<OpenStateId>;
/// Item use `ITEM_USE_SET_OPEN_STATE` and admin commands.
pub fn set(world: &mut World, player: Entity, id: OpenStateId, value: u32);
/// One `OpenStateUpdateNotify` of every stored state, even when nothing changed.
pub fn set_many(
    world: &mut World,
    player: Entity,
    states: impl IntoIterator<Item = (OpenStateId, u32)>,
);
```

- The server opens a closed row by itself when it has `defaultState`, or when it has conds and
  all of them hold; a row with `allowClientOpen` is never opened by the server, `defaultState` or
  not (official `tryUpdateOpenStateCond`; 7.2 row 7 has both flags).
- `Login` hook: `level::refresh`, then `recheck_all`, on every login as the official
  `updateAllOpenStateOnLogin`, so `defaultState` rows open on the first login and data added by a
  pack update opens states for old saves. The states it opens go into `OpenStateUpdateNotify` of
  the burst, not a change notify, but each still emits `OpenStateChanged` (official `setOpenState`
  fires its event whatever `is_notify` is).
- `basic::is_open` is the official `isStateOpen`: a row with `defaultState`, or a row the pack
  lacks, reads open without a stored value. 7.2 has 43 rows with both `defaultState` and
  `allowClientOpen`; they are never stored by the server and still read open.
- Conds pass `[param, param2]` to the evaluator: `OFFERING_LEVEL` and `CITY_REPUTATION_LEVEL`
  carry the offering or city id in `param` and the level in `param2`.
- Cond types map to `CondKind`: `OPEN_STATE_COND_PLAYER_LEVEL` to `PlayerLevel`, `QUEST` to
  `QuestFinished`, `PARENT_QUEST` to `MainQuestFinished`, `OFFERING_LEVEL`, `CITY_REPUTATION_LEVEL`,
  `GCG_LEVEL`, `TRIBAL_REPUTATION_FINISH_NUM` to their kinds, `PLAYER_BEYOND_LEVEL` to
  `BeyondLevel`; an unknown type never holds. `recheck(.., MainQuestFinished)` first reruns the
  level walk with no gain, so a finished ascension quest lifts the cap.
- At runtime, each state set goes out in its own one-entry `OpenStateChangeNotify` and emits
  `OpenStateChanged`, as the official `setOpenState` sends `notifyOpenStateData(key)` per set.
  `set_many` is for admin batches (034's `openstate all`, about 700 rows in 7.2), as official GM
  `OPENSTATE all`: each state is stored without a notify (`setOpenState(.., is_notify 0)`), then
  one `OpenStateUpdateNotify` carries every stored state (`notifyAllOpenStateData`), not only the
  changed ones. It emits an `OpenStateChanged` per state whose last given value differs from the
  stored one; the update goes out even when none does, so a repeat resyncs the client.
  An `OpenStateChangeNotify` holding every state made the 7.2 client react per state (Progress).
  `set` stays one one-entry `OpenStateChangeNotify`, none when the value is unchanged.
- A row with no cond and no `defaultState` stays closed until something sets it.
- `SetOpenStateReq { key, value }` is the official `setOpenStateByClient`: a row missing from the
  pack or without `allowClientOpen` is `FAIL`, any other value is set as sent, and the response
  echoes `key` and `value`. Stricter, off by default (`OpenStateRules.strict_client_open`): value
  0 or 1 and the row's conds holding, else `OPEN_STATE_NOT_OPEN`. No 7.2 row has both
  `allowClientOpen` and conds. The 7.2 request's command id is unrecovered (the
  maintainer-supplied 7.2 version dump has only `SetOpenStateRsp`), so the handler is kept until
  the protocol repository maps it.
- Never closed again, except `set(.., 0)` by a command; the 0 entry stays in the map, as it does
  officially.

### Resin (`resin.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResinRecord { pub next_add_at: Option<UnixMillis>, pub bought_today: u32 }

#[derive(Resource, Clone, Debug)]
pub struct ResinRules {
    pub hard_max: u32,          // CONST_VALUE_RESIN_PARAM[0], 2000
    pub regen_cap: u32,         // [1], 200
    pub regen_every: Duration,  // [2] minutes, 8
    pub buy_amount: u32,        // [3], 60
    pub buy_costs: Vec<u32>,    // [4] in primogems, 50,100,100,150,200,200
}

/// Pure: resin after catching up to `now`, and the next deadline.
pub fn regen(value: u32, next_add_at: Option<UnixMillis>, now: UnixMillis, rules: &ResinRules)
    -> (u32, Option<UnixMillis>);
pub fn buy(world: &mut World, player: Entity) -> Result<u32, Retcode>;
/// The next purchase's Primogems; `RESIN_BOUGHT_COUNT_EXCEEDED` past the day's list.
pub fn purchase_price(world: &World, player: Entity) -> Result<ItemCount, Retcode>;
/// One more purchase today, told to the client; `buy` and a 7.2 Primogem claim (050).
pub fn count_purchase(world: &mut World, player: Entity);
```

The resin count is the material map entry for item 106 (055); this module owns only the regen
state. Rules:

- Below `regen_cap` with no deadline, the next deadline is `now + regen_every`. Each passed
  deadline adds one and moves the deadline by `regen_every`; reaching the cap clears it. Values
  above the cap (refills) never regen and never get clipped below `hard_max`.
- A wall timer (020 `Clock::Wall`, owner the player) is scheduled at the deadline; on fire,
  `regen` runs and the grant goes through 055 with `ActionReasonType::AUTO_RECOVER.into()`,
  which sends `ResinChangeNotify { cur_value, next_add_timestamp, cur_buy_count }` and the prop
  notify.
- On `Spawned`, `regen` catches up for the time the player was offline, then the timer is
  scheduled again (timers do not persist, 020).
- A deadline more than one `regen_every` past `now` can only come from 034's admin clock set back
  since it was stamped; `regen` and the timer follow-up wait one `regen_every` from `now` instead,
  the way the daily reset handles a clock that went back (agent: official cannot set its clock
  back while running). On 020's `WallClockRewound`, `on_clock_rewound` runs `on_changed` for
  every player holding a `ResinRecord`, so the deadline is capped, the timer rescheduled and
  `ResinChangeNotify` resent at once; the rewound timer alone would fire at the old instant,
  add nothing and leave the client a deadline the clock no longer reaches.
- Every resin change from 055 (`pay`, `grant`) calls `resin::on_changed` so the deadline starts
  or stops.
- `on_changed` (`pub fn on_changed(world: &mut World, player: Entity)`, official
  `onAddValue`, `onSubValue` and `onResinChange`): at or past `regen_cap` the deadline clears,
  below it a missing deadline becomes `now + regen_every` and a set one stays; the player's one
  timer (runtime `ResinTimer`) is cancelled and scheduled again at the deadline; the queued prop
  notifies are flushed, then `ResinChangeNotify` goes out at once, the deadline in Unix seconds
  (0 for none), as official sends the resin prop before it. The daily reset calls it too, as
  official `onDailyRefresh` sends `ResinChangeNotify` with the reset count. A regen grant that
  does not land calls it as well, so the fired timer is always followed by a new one.
- The login burst sends `ResinChangeNotify` (`send_change`) at 055's rank, after the store:
  031's silent stage drops the one the `Spawned` catch-up sent, and official `onLogin` sends it
  through `onResinChange`.
- `BuyResinReq`: `bought_today < buy_costs.len()` (`RESIN_BOUGHT_COUNT_EXCEEDED`), pays
  `buy_costs[bought_today]` primogems (`HCOIN_NOT_ENOUGH`), grants `buy_amount` with
  `BUY_RESIN`. The daily reset sets `bought_today` to 0. In official `buyOnce` order: the open
  state, the count, `check_cost` on the primogems, then `check_grant` on the resin
  (`RESIN_EXCEED_LIMIT` past `hard_max`); then pay, count the purchase, grant. `buy` returns the
  resin held after it, which `BuyResinRsp.cur_value` carries on success only (official
  `onBuyResinReq`); `on_buy_resin` answers `BuyResinReq` (base 1774, 7.2 20545) that way. The
  7.2 client checks before it sends the empty request (client static): the resin prop under its
  limit, a purchase left (its price list's length less `cur_buy_count`) and the Primogems (201)
  covering the price at `cur_buy_count`; each refusal is its own message and sends nothing. Its
  `BuyResinRsp` handler reads only the retcode. The client prices the next purchase itself, so
  `ResinChangeNotify.cur_buy_count`, which the login burst already sends, is all the map's resin
  panel needs; in 7.2 it is field 9 and `next_add_timestamp` field 12 (the dump had them
  swapped).
- Gated by open state `OPEN_STATE_RESIN` (45, the official resin proxy's open state; the 7.2 row
  is `defaultState`) when the pack names it (`RESIN_OPENSTATE_OFF`). Regen follows the state too,
  as official `AutoRecoverItemProxy`: `on_changed` starts no deadline while it is closed
  (`onSubValue`), and the timer and the `Spawned` catch-up regen nothing then and drop the
  deadline (`onRefresh`, `onLogin`; agent: official `onLogin` keeps the stale deadline in the
  save, here it is dropped so `ResinChangeNotify` never shows one that will not fire). Closing
  the state stops nothing at once. On `OpenStateChanged` to a non-zero value, official
  `onOpenStateChange` grants `regen_cap` resin with `QUEST_REWARD`, unchecked, unless the held
  resin plus `regen_cap` passes `hard_max`; the grant's `on_changed` sends the change. A first
  login's `recheck_all` opens the 7.2 default state, so a new account starts with 200 resin;
  older saves already hold the state and get nothing. Official gives that gift in `onLogin`,
  before `notifyAllData`, so it rides in the login data: here the event settles after the login
  response, so a player with no avatar yet (on the born screen) gets the resin written straight
  into its stack with the deadline updated and nothing sent, and the born burst carries it; a
  born player gets the grant above.
- Timer tests advance the `WallClock` and run 020's `fire_due`, as the daily reset tests do:
  020's timers read the `WallClock`, not tokio time, so paused tokio time would not move them.

### Player time and registration (`time.rs`)

```rust
/// Always accepted; the clock stops only while 057 `WorldFacts` says the player is not in co-op.
pub fn set_paused(world: &mut World, player: Entity, state: ClockState);

/// Player entity; set once on first login, never changed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registration { pub at: UnixMillis }
/// When the player first logged in; 062 reads it for new-player schedules.
pub fn register_time(world: &World, player: Entity) -> UnixMillis;

/// Official `pivot_client_time_`, `pivot_unix_time_`, `client_total_tick_time_`; 031 moves it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct TickPivot { pub client_secs: f64, pub unix_secs: f64, pub total_tick_secs: f64 }
```

- Player time is the 020 `PausableClock` on the player. `PlayerSetPauseReq` answers success
  whatever the world, as the official `onPlayerSetPauseReq` does; the request is kept in a runtime
  `PauseRequest` and the clock follows it only out of co-op (official `PlayerBasicComp::isPaused`:
  never paused in `isInMpMode`, which is 057's `in_mp()`: `world_mp`, more than one player, or
  not `in_own_world`). A react system on `Changed<WorldFacts>` reapplies it, so a second player
  arriving resumes a paused clock.
  The seam writes `WorldFacts` with `players: 1` when co-op ends and never removes it. Official
  `isPaused` also reads paused for a player who is not connected; that branch is left out (agent),
  as `WorldFacts` carries no connected fact.
  Each change of the clock's state emits `PauseChanged` so world-scene pauses the scene clock, and
  sends `PlayerTimeNotify { is_paused, player_time, server_time }`.
- Game time of day, `ChangeGameTimeReq`, `PlayerGameTimeNotify` and the time lock are 039's.
  Quests reach them through 059's `SetGameTime` and `LockGameTime` intents, executed by 032.
- `Registration.at` is set to the wall clock on `FirstLogin`.

### Daily reset (`daily.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DailyReset { pub last_boundary: UnixMillis }

#[derive(Resource, Clone, Copy, Debug)]
pub struct DailyRules { pub reset_hour: u8, pub timezone: TimeZone }   // 4, [game.daily]

/// Pure: the first reset boundary strictly after `now`.
pub fn next_boundary(now: UnixMillis, rules: DailyRules) -> UnixMillis;
/// Pure: the last reset boundary at or before `at`; not `next_boundary` less 24h on a DST day.
pub fn last_boundary(at: UnixMillis, rules: DailyRules) -> UnixMillis;
/// Pure: whole boundaries crossed in `(last, now]`; 0 for a `last` on a later day.
pub fn boundaries_crossed(last: UnixMillis, now: UnixMillis, rules: DailyRules) -> u32;
```

On `Spawned` and at each wall timer at `next_boundary`: when at least one boundary was crossed,
set `last_boundary`, reset `bought_today`, then emit one `DailyRefresh { boundaries }`, which
items, dungeon records, expeditions and every leaf subscribe to. A player offline for a week gets
one event with `boundaries: 7`, never seven events (agent). The reset is 4:00 in the region's
time zone, `[game.daily] timezone` (an IANA name; unset, the host's zone, `TimeZone::host`, read
once from `TZ` or `/etc/localtime`, UTC when neither names one), matching the official 4 am on
its host's clock with no offset setting; every game server of a region carries the same value, so all players of a region
roll over together. There is no per-player offset. A save that never passed a boundary (a new
account) skips the login refresh, as official `Player::login` skips it for a new player: no
`DailyRefresh`, no `FirstLoginToday`, but `last_boundary` is set to now's and the audit month to
now's, as official `onFirstLogin` sets `last_daily_refresh_time_` to now. A
`Spawned` check that crossed a boundary inserts the runtime marker `FirstLoginToday`, which the
login daily refreshes of other parts read; a refresh from the boundary timer sends
`ServerTimeNotify`. `PlayerDataNotify.is_first_login_today` is official `isFirstLoginToday`
instead: no last login time, or a last login on another calendar day than this one, the day
turning at midnight in the same zone, not at the reset.

A saved `last_boundary` after the current boundary (034's admin clock was set back) holds, the
later clock rule of 048, 049, 057, 061, 064, 070, 074, 075 and the audit month above: the check
warns, refreshes nothing and keeps the saved boundary, and the boundary timer still fires at each
boundary (the audit auto pass runs there) and refreshes at the first one past the saved boundary.
So a `time reset` after a `time shift` never refreshes the shifted day twice; a stamp far ahead,
from a big shift, is waited out (orchestrator assumption q151, answered by the human 11-28-2026:
the hold rule everywhere, never grant twice). Every saved per-day or per-week stamp follows the same rule: `boundaries_crossed` (0 for
a stamp on a later day) where the code counts boundaries, an earlier-than compare where it only
asks. 068's forge points, 069's requests, hunting, Natlan bounties, routines and blossom
sections, 071's match punishments, 060's commissions, encounter points and random tasks, 052's
weekend merchant goods and 064's goods purchases hold this way; a counted stamp written again at
a rewound clock (a random task reward, a goods purchase) keeps the later of the two.

### Guids and born data

```rust
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuidSeq(u32);
/// `(uid << 32) | seq`, seq starting at 1; `None` (and an `error!`) once seq `u32::MAX` is used.
pub fn next_guid(world: &mut World, player: Entity) -> Option<Guid>;

/// No avatar yet, the local nickname checks, then one of the two traveler ids; reads only.
pub fn check_born_data(world: &World, player: Entity, avatar_id: AvatarId, nickname: &str)
    -> Result<(), Retcode>;
pub fn set_born_data(world: &mut World, player: Entity, avatar_id: AvatarId, nickname: &str)
    -> Result<(), Retcode>;
```

The guid layout is the official `PlayerBasicComp::genGuid` (high word uid, low word sequence),
so guids are unique across players as well. 031's `SetPlayerBornDataReq` handler calls
`check_born_data` first, then, with an audit service configured, defers the `born_audit` call and
resumes through `WorldHandle::run` with `born_verdict`, then calls `set_born_data`.
`check_born_data` follows the official `Player::setPlayerBornData` order: a player who already
has an avatar is `REPEAT_SET_PLAYER_BORN_DATA`, then the length and control-character checks of
`profile.rs` on the nickname (the official `PlayerBasicComp::checkNickName`, returning
`ProfileError::retcode`), then only the two avatar ids of `AvatarHeroEntityExcelConfigData`
(10000005 and 10000007 in 7.2) pass, others are `AVATAR_ID_ERROR`.
`set_born_data` runs `check_born_data` again, sets the nickname without an audit (the official
`Player::setPlayerBornData` calls `setNickName` directly), and calls 056
`avatar::obtain(.., ActionReasonType::INIT_AVATAR, AddNotify::Skip)` (the official `setBornAvatar`
sends no `AvatarAddNotify`), stores the new guid as 056's `ChooseAvatar` (official
`setChooseAvatarGuid`), and calls 057's `team::init_first_team` with it, before the nickname, as
official. Any obtain failure answers `AVATAR_ID_ERROR` (115), as official `setPlayerBornData` does
for any `setBornAvatar` failure. It also writes `SPRING_AUTO_USE_PERCENT` (10005) to 50 without a
notify, as official `setBornAvatar` sets `spring_auto_use_percent_`; its
`last_backgroud_avatar_recover_time_` is world-combat's background HP recovery and is not stored
here. `CONST_VALUE_INIT_TEAM_AVATAR` is not read. The born path sets no head image itself, but the
`PlayerCard` rebuild copies official `fillBasicBriefData`: a head image still at avatar 0 takes
the `ChooseAvatar`'s avatar id with costume 0, so the born traveler becomes the head image.

### Events (`event.rs`)

One event type for the whole crate, so a leaf subscribes once and matches; every subscriber sees
every player event, and matching on the kind is cheap. It implements
020's `Event`.

```rust
#[derive(Clone, Debug)]
pub struct PlayerEvent { pub uid: Uid, pub player: Entity, pub kind: PlayerEventKind }

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEventKind {
    // basic (054)
    LevelUp { old: u32, new: u32 },
    WorldLevelChanged { old: u32, new: u32 },
    OpenStateChanged { id: OpenStateId, value: u32 },
    ProfileChanged { field: ProfileField },
    PropChanged { prop: PlayerProp, old: i64, new: i64 },
    DailyRefresh { boundaries: u32 },
    PauseChanged { state: ClockState },
    StaminaLimitChanged { limit: StaminaValue },
    // items (055)
    ItemsObtained { items: Vec<ObtainedItem>, reason: ActionReasonType },
    ItemsLost { items: Vec<ItemCount>, reason: ActionReasonType },
    ItemUsed { item_id: ItemId, count: u32, target: Option<Guid> },
    UseOpOnGain { item_id: ItemId, op: ItemUseOp, params: Vec<String>, count: u32 },
    WeaponUpgraded { guid: Guid, item_id: ItemId, old_level: u32, new_level: u32 },
    WeaponPromoted { guid: Guid, item_id: ItemId, promote_level: u32 },
    WeaponRefined { guid: Guid, item_id: ItemId, refinement: u32 },
    RelicUpgraded { guid: Guid, item_id: ItemId, old_level: u32, new_level: u32 },
    // avatars (056)
    AvatarObtained { guid: Guid, avatar_id: AvatarId, reason: ActionReasonType },
    AvatarRemoved { guid: Guid, avatar_id: AvatarId },
    AvatarLevelUp { guid: Guid, avatar_id: AvatarId, old: u32, new: u32 },
    AvatarPromoted { guid: Guid, avatar_id: AvatarId, promote_level: u32 },
    SkillUpgraded { guid: Guid, skill_id: SkillId, level: u32 },
    TalentUnlocked { guid: Guid, talent_id: TalentId },
    SkillDepotChanged { guid: Guid, depot: SkillDepotId },
    CostumeObtained { costume_id: CostumeId },
    FlycloakObtained { flycloak_id: FlycloakId },
    CostumeChanged { guid: Guid, costume_id: Option<CostumeId> },
    FetterLevelUp { guid: Guid, level: u32 },
    ExpeditionStarted { guid: Guid, expedition_id: ExpeditionId },
    ExpeditionFinished { guid: Guid, expedition_id: ExpeditionId },
    EquipChanged { avatar: Guid, slot: EquipSlot, old: Option<Guid>, new: Option<Guid> },
    // teams and progress (057)
    TeamEdited { team_id: TeamId },
    ActiveTeamChanged { mode: TeamMode },
    CurrentAvatarChanged { old: Option<Guid>, new: Guid },
    SceneUnlocked { scene_id: SceneId },
    SceneLocked { scene_id: SceneId },
    ForceChanged { scene_id: SceneId, force_id: u32, state: ForceState },
    PointUnlocked { scene_id: SceneId, point_id: PointId },
    AreaUnlocked { scene_id: SceneId, area_id: u32 },
    MapAreaOpened { map_area_id: u32 },
    DungeonFinished { dungeon_id: DungeonId, outcome: DungeonOutcome, first_pass: FirstPass },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileField { Nickname, Signature, HeadImage, NameCard, Birthday }

pub fn emit_player(world: &mut World, player: Entity, kind: PlayerEventKind);
```

Types named in variants belong to the plan of their module (`ObtainedItem` 055, `EquipSlot`,
`CostumeId`, `FlycloakId`, `TalentId`, `ExpeditionId` 056, `TeamId`, `TeamMode`, `DungeonOutcome`,
`FirstPass`, `ForceState` 057). Codex, achievement and watcher hooks are these events and nothing
else.

### Shared intents (`intent.rs`)

Requests that several player-side crates push to the world, executed once by the game (032):

```rust
#[derive(Clone, Debug)]
pub struct TransferPlayer { pub uid: Uid, pub dest: TransferDest, pub reason: TransferReason }
#[derive(Clone, Debug, PartialEq)]
pub enum TransferDest {
    Point { scene_id: SceneId, point_id: PointId },
    Position { scene_id: SceneId, pos: Vec3, rot: Vec3 },
    /// A named dummy point of the scene, looked up by 041.
    DummyPoint { scene_id: SceneId, name: Arc<str> },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferReason { Quest, Waypoint, Command, ItemUse, Dungeon }
```

A dungeon is entered only through `EnterDungeon` below, never as a transfer destination.

```rust
#[derive(Clone, Debug)] pub struct HealAvatar { pub avatar: Guid, pub amount: HealAmount }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HealAmount { Flat(f32), MaxHpRatio(f32) }
#[derive(Clone, Debug)] pub struct AddAvatarEnergy { pub avatar: Guid, pub amount: f32 }
#[derive(Clone, Debug)] pub struct ReviveAvatar { pub avatar: Guid, pub hp_ratio: f32 }
#[derive(Clone, Debug)]
/// `secs` is the buff's own duration; 032 passes it to 043's `add_server_buff`.
pub struct AddServerBuff { pub avatar: Guid, pub buff_id: u32, pub secs: f32 }
#[derive(Clone, Debug)] pub struct DelServerBuff { pub avatar: Guid, pub buff_id: u32 }
```

Intents other plans already named, hosted here so any player-side crate can push them:

```rust
/// Save this player now (031's `save_now`); pushed after grants that must not be lost.
#[derive(Clone, Debug)] pub struct RequestSave { pub uid: Uid }
/// Post a nickname or signature to the moderation service (032 executes, see the audit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmitAudit { pub uid: Uid, pub kind: AuditKind, pub content: String,
    pub auto_pass_at: UnixMillis }
/// Mail to any player; defined here, 065 executes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendMail { pub to: Uid, pub mail: OutgoingMail }
/// A whole reward 055's `grant_or_mail` could not place; 065 picks the template from `reason`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendOverflowMail {
    pub uid: Uid,
    pub items: Vec<ItemCount>,
    pub reason: ActionReasonType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingMail {
    pub content: MailContent,
    /// At most 50, 036's `MailError::TooManyItems`.
    pub items: Vec<MailAttachment>,
    /// None: the template's `expireDays` or multi's default.
    pub expire_days: Option<u32>,
    pub importance: MailImportance,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailContent {
    /// `MailExcelConfigData` id.
    Template { config_id: u32, arguments: Vec<String> },
    Text { title: String, content: String, sender: String },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailAttachment {
    pub item: ItemId, pub count: u32, pub level: u32, pub promote_level: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MailImportance { #[default] Normal, Starred }

/// Enter a dungeon from a point (050 executes, through 032).
#[derive(Clone, Debug)]
pub struct EnterDungeon { pub uid: Uid, pub dungeon_id: DungeonId, pub point_id: PointId }
```

Each implements 020's `Intent`.

### Plugin and login burst

```rust
pub const PLUGIN: Plugin = Plugin { name: "player-core", api: 1, build };
fn build(r: &mut Registrar) {
    basic::register(r); item::register(r); avatar::register(r); equip::register(r);
    team::register(r); scene_progress::register(r); dungeon_records::register(r);
}
```

`basic::register` adds `init_world` (inserts `CondTable`, then each of `ResinRules`,
`DailyRules`, `NameLimits`, `StaminaRules`, `DefaultNameCard`, `AuditRules` and `OpenStateRules`
only when the
world has none: 030's world preset
inserts the config-backed ones before any `init_world` runs, so the defaults here fill only a
world built without the preset, as in tests), the `BASIC` entry, the
react system for prop notifies, hooks `Spawned` (rebuild shared components, emit
`StaminaLimitChanged`, insert a missing `Stamina` at the limit, resin catch-up,
daily check, timers) and `Login` (`level::refresh`, the
silent level walk, then `recheck_all`, `audit::auto_pass` and the default name card), and the
handlers listed under Packets. The `AuditResult` offline op handler is the game binary's (015).

`basic::notify_all(world, player)` is called by 031 as part of the data burst, and sends in this
order, the official `Player::notifyAllData` then `PlayerBasicComp::notifyAllData` order:
`PlayerDataNotify { prop_map, nick_name, server_time, is_first_login_today, region_id }`,
`PlayerNicknameAuditDataNotify`, `PlayerLevelRewardUpdateNotify`, `OpenStateUpdateNotify`, then
`PlayerSignatureAuditDataNotify` (the official social component's burst sends it; it goes last
here, to verify in-game). 031 calls 055, 056 and 057's
`notify_all` after it, in that order. `region_id` is the `RegionId` resource, which the world
preset fills from `[game] region_id` (answered: a numeric config key, official
`Config::getRegionId`); unset, and in a bare world, it is 0. `PlayerLevelRewardUpdateNotify`
lists `LevelRewardsTaken`.

## Persistence

Tag `player-core/basic`, scope `Player`, schema 1, `changed` true when
any saved component above changed on the root (`changed_on_root` per component), except the
`PausableClock`, which moves every tick (agent). `TickPivot` counts: a pivot moved alone would
otherwise keep the cached blob and never reach the save. 031 moves `TickPivot` on every ping
whose `total_tick_time` is not 0, checks on or off (human), so such a player is saved every
`save_interval`.

```proto
// crates/open-shen-player-core/proto/save.proto, package open_shen.player_core
message BasicCompBin {
  ProfileBin profile = 1;
  map<uint32, int64> props = 2;          // PlayerProp id to value, owner Basic and Feature only
  map<uint32, uint32> open_states = 3;
  ResinRecordBin resin = 4;
  fixed64 last_daily_boundary_ms = 5;
  reserved 6;                            // was game_time, before 039 took the clock
  uint64 player_time_ms = 7;
  uint32 guid_seq = 8;
  repeated uint32 reward_taken_levels = 9; // official reward_taken_level_set_
  reserved 10;                           // was world_level_adjust_cd_ms, a copy of prop 10040
  fixed64 register_time_ms = 11;
  ContentAuditBin nickname_audit = 12;
  ContentAuditBin signature_audit = 13;
  uint32 audit_month = 14;
  double tick_pivot_client_secs = 15;    // official pivot_client_time
  double tick_pivot_unix_secs = 16;      // official pivot_unix_time
  double client_total_tick_secs = 17;    // official client_total_tick_time, the highest seen
}
message ContentAuditBin {
  string content = 1;  fixed64 submit_time_ms = 2;  uint32 submit_count = 3;  uint32 state = 4;
}
message ProfileBin {
  string nickname = 1;  string signature = 2;
  uint32 head_avatar_id = 3;  uint32 head_costume_id = 4;  uint32 head_picture_id = 5;
  uint32 name_card_id = 6;  uint32 birthday_month = 7;  uint32 birthday_day = 8;
  repeated uint32 name_cards = 9;  repeated uint32 pictures = 10;
}
message ResinRecordBin { fixed64 next_add_ms = 1; uint32 bought_today = 2; }
```

`player_time_ms` restores the `PausableClock` running (a pause never survives a logout). For the
promoted row columns (014: `nickname`, `level`), `basic::summary(&World, Entity) ->
ProfileSummary { nickname, level }` is what 031 reads.

## Events and intents

Publishes `PlayerEvent` (mechanism 1, same-side and leaf subscribers directly; 032 routes
`PauseChanged` to world-scene and `StaminaLimitChanged` to world-combat). Defines the shared intents
above, `SubmitAudit` among them (mechanism 2, executed by 032). Its `AuditResult` offline op (015)
is applied by the game binary's handler calling `audit::on_result`.
Writes shared components `PlayerLevel`, `WorldLevel`,
`PlayerCard`; reads `Stamina`, and inserts a missing one at the limit on `Spawned`
(mechanism 3). The stamina limit crosses as `StaminaLimitChanged`
(mechanism 1). Reads 057's `WorldFacts` (mechanism 6).
Consumes nothing from the world directly.

## Packets

Handled here with `on_request` (all touch only player-core):
`SetPlayerNameReq`, `SetPlayerSignatureReq`, `SetPlayerHeadImageReq`, `SetNameCardReq`,
`SetPlayerBirthdayReq`, `GetAllUnlockNameCardReq`, `GetProfilePictureDataReq`, `SetOpenStateReq`,
`TakePlayerLevelRewardReq`, `AdjustWorldLevelReq`, `BuyResinReq`, `PlayerSetPauseReq`; `SetPlayerNameReq` and
`SetPlayerSignatureReq` go through `audit::submit`. `SetPlayerPropReq` is official
`onSetPlayerPropReq`: a request naming `IS_SPRING_AUTO_USE` or `SPRING_AUTO_USE_PERCENT` while
the player is not in its own world is `NOT_IN_SELF_SCENE` (512) and sets nothing; then, in list
order, `PLAYER_MP_SETTING_TYPE` is set with `set_prop` (its notify queued only on a change, as
official `setMpSettingType`; the shared profile rebuild stands in for `updateMpPlayerInfo`), the
spring switch (as 0 or 1) and percent are set and their `PlayerPropNotify` sent at once, changed
or not, and any other prop is ignored; the answer is `SUCC`. The values keep the bounds table's
clamp (agent: official stores them unchecked). Official's `MATCH_ALREADY_IN_MATCH` (1562) on the
co-op permission while matching is left out until 071 has match state.
`SetPlayerBornDataReq` is 031's; `ChangeGameTimeReq` is 039's. `GetAllUnlockNameCardReq` is 7.2
command 812 (009).

Sent: `PlayerDataNotify`, `PlayerPropNotify`, `PlayerPropChangeReasonNotify`,
`PlayerNicknameAuditDataNotify`, `PlayerSignatureAuditDataNotify`, `PlayerNicknameNotify`,
`PlayerSignatureNotify`,
`OpenStateUpdateNotify`, `OpenStateChangeNotify`, `PlayerLevelRewardUpdateNotify`,
`ResinChangeNotify`, `PlayerTimeNotify`, `ProfilePictureChangeNotify`,
`UnlockNameCardNotify`, `ServerTimeNotify` (on login and after a daily refresh).

Orderings (agent, to verify): on a level up, the batched `PlayerPropNotify`, then
`PlayerPropChangeReasonNotify` (official: the prop notify precedes its reason), then
`OpenStateChangeNotify`, then the request's response. Every notify of a
request precedes its response (020).

## Data

Rows to add in 017 (`excel/player.rs`, area `Avatar`), all present in the 7.2 dump with named
fields unless marked:

- `PlayerLevelExcelConfigData`: `level`, `exp`, `rewardId`, `unlockWorldLevel`,
  `expeditionLimitAdd` (read by 056's expedition slots).
- `PlayerLevelLockExcelConfigData`: `playerLevelUpperLimit`, `unlockPlayerLevel`,
  `unlockMainQuestId`, `worldLevel`; the 7.2 row for world level 9 has an obfuscated flag
  (`BAGMALDCNHD`), a client flag read as marking that band's ascension optional (inferred from
  three UI reads in the 7.2 client, step 6); it is not read.
- `WorldLevelExcelConfigData`: read by world crates; listed for the world level bound 1 to 9.
- `OpenStateConfigData`: `id`, `defaultState`, `allowClientOpen`, `cond[] { condType, param,
  param2 }`. 154 of 710 rows have conds; two obfuscated keys are not read.
- `ConstValueExcelConfigData`, as a `name -> Vec<String>` lookup (017 assumed `ConstValues`):
  `CONST_VALUE_RESIN_PARAM`, `CONST_VALUE_STAMINA_LIMIT`, `CONST_VALUE_EXTRA_STAMINA_LIMIT`,
  `CONST_VALUE_DIVE_STAMINA_LIMIT`, `CONST_VALUE_DEFAULT_NAME_CARD_ID`,
  `CONST_VALUE_NICKNAME_MAX_LENGTH`, `CONST_VALUE_WORLD_LEVEL_ADJUST`,
  `CONST_VALUE_INIT_TEAM_AVATAR`; `CONST_VALUE_FORGE_POINT_DAY_LIMIT` only in the bound test.
- `ProfilePictureExcelConfigData`: `id`, `unlockParam`, and the obfuscated `FBFBNKHLFAO`
  (`PROFILE_PICTURE_UNLOCK_BY_*` values), read as `unlockType` through a serde alias until 018's
  name map names it.
- `OverflowTransformExcelConfigData`: `transformId`, `transformType`, `transformItemLimitType`,
  `transformResults`, and `LMHOIAPIKIF`, which is the 3.4 `transform_base_count` (located through
  the 3.4 column names: it is the one 3.4 column the 7.2 row leaves unnamed; 7.2 value 1). 018's
  name map gets the entry `LMHOIAPIKIF = transformBaseCount`.
- `AvatarHeroEntityExcelConfigData`: the two born avatar ids.

## Tests

Unit tests, in the file they cover:

- `profile.rs`: `a_nickname_of_fourteen_characters_is_accepted_and_fifteen_is_rejected`,
  `an_empty_nickname_is_rejected_with_nickname_is_empty`,
  `february_twenty_ninth_is_a_valid_birthday_and_april_thirty_first_is_not`,
  `a_birthday_cannot_be_set_twice`, `a_head_image_needs_an_owned_avatar`,
  `control_and_four_byte_characters_are_refused_with_nickname_utf8_error`,
  `the_first_failing_character_decides_between_too_long_and_utf8_error`,
  `a_signature_is_checked_trimmed_and_too_long_is_nickname_too_long`,
  `the_name_reply_carries_the_current_nickname_only_on_success`,
  `the_signature_reply_carries_the_current_signature_unless_the_text_is_refused`,
  `login_unlocks_and_wears_the_default_name_card`, `login_keeps_a_worn_name_card`,
  `the_default_name_card_is_read_from_the_7_2_const_values`,
  `obtaining_an_avatar_unlocks_its_picture`,
  `login_backfills_the_default_pictures_and_each_owned_avatars`,
  `a_head_image_wears_the_chosen_avatars_picture`,
  `a_picture_is_worn_by_id_only_once_unlocked`,
  `a_worn_avatar_picture_makes_its_avatar_the_head_image`,
  `the_picture_data_lists_only_the_unlocked_special_pictures`; `born.rs`:
  `born_unlocks_and_wears_the_starting_avatars_picture`.
- `audit.rs`: `with_no_audit_service_a_nickname_is_set_at_once`,
  `with_an_audit_service_a_nickname_waits_and_pushes_submit_audit`,
  `an_unchanged_nickname_is_refused_with_nickname_not_changed`,
  `the_monthly_limit_refuses_with_nickname_monthly_limit`,
  `a_passing_verdict_sets_the_nickname_and_clears_the_audit`,
  `a_failing_verdict_keeps_the_old_text_and_marks_failed`,
  `a_verdict_for_other_text_is_ignored`, `a_waiting_audit_auto_passes_after_the_configured_hours`,
  `submit_counts_reset_in_a_new_month`,
  `a_rewind_to_an_earlier_month_keeps_the_later_month_and_its_counts`,
  `a_long_nickname_is_refused_before_any_audit`,
  `born_audit_is_none_without_an_audit_service`,
  `born_verdict_passes_actions_zero_and_four_and_refuses_the_rest_as_word_illegal`,
  `a_failed_born_audit_call_passes_as_unchecked`,
  `a_text_set_with_the_audit_off_drops_a_pending_audit`, `nothing_auto_passes_with_the_audit_off`.
- `props.rs`: `prop_ids_match_the_client_prop_type_numbers` (golden list),
  `setting_a_prop_twice_in_one_round_sends_one_notify_with_the_last_value`,
  `a_prop_set_back_to_its_old_value_sends_nothing`,
  `currency_props_are_read_from_the_material_map`, `debt_props_are_read_from_currency_debt`,
  `prop_names_resolve_without_the_prefix_in_any_case`, `set_prop_clamps_to_the_bounds_table`,
  `the_forge_point_bound_is_the_7_2_forge_point_day_limit`,
  `lowering_a_max_lowers_its_current`, `first_login_makes_the_player_able_to_dive`,
  `the_stamina_limit_is_emitted_on_spawn_and_on_each_change`,
  `add_stamina_limit_stops_at_the_extra_limit`, `the_stamina_reason_reports_the_clamped_limit`,
  `world_level_reaches_the_7_2_world_level_nine`, `stamina_rules_read_the_7_2_const_values`,
  `the_dive_stamina_bound_is_the_7_2_dive_stamina_limit`.
- `level.rs`: `apply_exp_crosses_each_threshold_of_the_7_2_table` (375, 500, 625 at levels 1
  to 3), `exp_at_a_quest_locked_cap_is_all_kept_past_the_next_level`,
  `exp_kept_at_a_cap_levels_up_when_the_cap_lifts`, `exp_at_level_sixty_is_all_spilled`,
  `a_gain_that_crosses_the_max_total_loses_its_spill`, `a_gain_near_u32_max_is_spilled_whole`,
  `a_gap_in_the_table_stops_the_walk_and_keeps_the_exp`,
  `spill_at_the_max_converts_at_ten_mora_per_exp`, `a_forge_return_spill_is_not_converted`,
  `a_transform_result_never_transforms_again`, `level_limits_need_both_the_level_and_the_quest`,
  `overflow_converts_whole_base_counts_only`,
  `an_overflow_row_without_a_base_count_converts_nothing`,
  `an_overflow_past_u32_max_saturates_the_count`,
  `a_level_up_sends_the_prop_and_reason_notifies_and_opens_states`,
  `exp_past_a_quest_lock_waits_for_the_quest_then_levels_up_twice`,
  `crossing_level_twenty_lifts_the_cap_and_raises_the_world_level`,
  `login_levels_up_exp_kept_at_a_cap_that_lifted_offline`,
  `a_login_with_nothing_to_gain_changes_nothing`,
  `a_login_at_rank_forty_five_without_quests_raises_an_old_save_to_world_level_five`,
  `the_7_2_world_level_nine_row_waits_for_the_level_sixty_cap`,
  `a_login_keeps_a_world_level_lowered_below_its_limit`,
  `a_risen_limit_raises_a_lowered_world_level_by_as_much`,
  `world_level_can_be_lowered_by_one_and_not_again_within_the_cooldown`,
  `world_level_is_restored_to_the_limit_after_the_cooldown`,
  `only_the_limit_and_the_pace_below_it_are_accepted`,
  `a_limit_below_the_min_limit_plus_the_pace_cannot_be_adjusted`,
  `the_adjust_request_is_refused_in_co_op_and_in_a_dungeon`,
  `world_level_adjust_rules_read_the_7_2_const_values`, `a_reached_level_s_reward_is_granted_once`,
  `a_level_above_the_player_s_answers_140`,
  `a_level_without_a_reward_or_its_row_fails`,
  `a_reward_whose_merged_lines_pass_u32_fails_and_grants_nothing`,
  `a_reward_the_bag_check_refuses_stays_untaken`,
  `the_take_request_answers_with_the_level_alone`, `a_taken_level_survives_a_save`; real pack
  (`tests/pack.rs`): `every_7_2_level_reward_item_classifies`.
- `cond.rs`: `an_unregistered_cond_kind_is_false`, `a_second_evaluator_for_a_kind_is_ignored`.
- `open_state.rs`: `default_states_open_on_first_login`,
  `a_state_with_level_and_quest_conds_opens_only_when_both_hold`,
  `recheck_by_kind_skips_states_without_that_kind`,
  `a_reputation_cond_passes_its_level_in_param2_to_the_evaluator`,
  `a_missing_row_reads_open`,
  `set_many_sends_one_update_notify_of_every_stored_state`,
  `set_many_compares_against_the_value_before_the_call`, `set_sends_a_one_entry_change_notify`,
  `set_open_state_req_refuses_a_row_without_allow_client_open`,
  `strict_client_open_needs_the_conds_and_a_value_of_zero_or_one`.
- `resin.rs`: `regen_adds_one_per_interval_and_stops_at_the_cap`,
  `regen_after_eight_hours_offline_adds_sixty`, `resin_over_the_cap_never_regens`,
  `a_deadline_set_before_the_clock_went_back_waits_one_regen_from_now`,
  `spending_below_the_cap_starts_a_deadline`, `buying_charges_the_next_price_in_the_list`,
  `the_buy_request_answers_the_resin_held_on_success_only`,
  `buying_past_the_daily_limit_is_refused`, `the_regen_timer_adds_a_point_and_sends_the_change`,
  `spawn_catches_up_the_offline_regen_and_schedules_the_timer`,
  `a_grant_to_the_cap_stops_the_timer_and_a_payment_restarts_it`,
  `a_regen_grant_that_cannot_land_still_schedules_the_next_timer`,
  `the_login_burst_sends_the_restored_deadline_and_buy_count_after_the_store`,
  `buying_needs_the_resin_open_state`,
  `buying_past_the_hard_max_is_refused_and_charges_nothing`,
  `a_short_purchase_is_refused_with_hcoin_not_enough`, `a_closed_resin_state_starts_no_regen`,
  `a_timer_fired_after_the_state_closed_stops_the_regen`,
  `a_login_while_the_state_is_closed_catches_nothing_up`,
  `opening_the_resin_state_grants_the_regen_cap_as_a_quest_reward`,
  `opening_before_the_born_burst_adds_the_gift_without_a_notify`,
  `opening_grants_nothing_past_the_hard_max_less_the_cap`; in the game's `login/born.rs`,
  `a_new_account_s_resin_gift_rides_in_the_born_burst`.
- `time.rs`: `pausing_alone_stops_the_player_clock_and_tells_the_scene`,
  `a_pause_in_co_op_is_accepted_and_ignored`, `a_second_player_arriving_resumes_a_paused_clock`,
  `register_time_is_set_on_first_login_and_kept_on_later_logins`.
- `daily.rs`: `next_boundary_is_four_in_the_morning_in_the_configured_zone`,
  `the_reset_stays_at_four_local_across_both_dst_changes`,
  `a_week_offline_crosses_seven_boundaries_and_emits_one_refresh`,
  `a_login_on_the_same_day_crosses_nothing`,
  `a_stamp_on_a_later_day_crosses_no_boundary`,
  `a_login_before_a_later_saved_boundary_holds_it_and_refreshes_nothing`,
  `the_boundary_timer_waits_for_the_clock_to_pass_a_later_saved_boundary`,
  `a_relog_after_a_shift_and_a_reset_refreshes_only_once_the_shifted_day_passed`,
  `a_login_in_a_new_month_resets_the_submit_counts`,
  `a_waiting_audit_auto_passes_at_a_boundary_while_online`.
- `guid.rs`: `guids_carry_the_uid_in_the_high_word_and_increase`,
  `the_last_seq_is_handed_out_once_and_then_none`.
- `persist.rs`: `basic_comp_bin_encodes_to_the_golden_bytes`,
  `an_empty_blob_loads_first_login_defaults`, `a_basic_save_round_trips_every_field`,
  `a_tick_pivot_moved_alone_reaches_the_next_save`.
- `mod.rs`: `a_first_login_starts_with_full_stamina`,
  `a_save_without_current_stamina_logs_in_full_at_its_raised_limit`,
  `spawning_keeps_a_current_stamina_already_loaded`.
- `notify.rs`: `the_burst_sends_player_data_first_and_the_signature_audit_last`,
  `the_burst_sends_the_region_id_and_the_taken_level_rewards`.
- `born.rs`: `born_data_accepts_only_the_two_traveler_ids`,
  `check_born_data_refuses_a_long_nickname_and_changes_nothing`,
  `born_data_gives_the_avatar_its_team_and_the_nickname`,
  `born_data_is_refused_once_an_avatar_exists`.

In-game checks live in `docs/CATALOGUE.md` (1, Account, login and the player) under the feature
each proves:

- The born screen: ACC-22.
- Adventure rank, its rewards and the world level: ACC-73, ACC-76, ACC-77, ACC-78.
- The nickname audit: ACC-61.
- Resin: ACC-79, ACC-80, ACC-81, ACC-259.
- The profile and its pictures: ACC-54, ACC-57, ACC-58, ACC-257.
- The pause and the daily reset: ACC-85, ACC-86.

## References

- hk4e-sources: `gameserver/src/player/basic/player_basic_comp.cpp` (`addExp`, `tryLevelUp`,
  `internalCheckAndModifyOverflowedExp`, `calcExpOverflowTransformItem`, `getTotalExp`,
  `onChangeNickName`, `onNicknameAuditResult`, `checkAndAutoPassNicknameAudit`,
  `notifyNicknameAuditData`, `onMonthlyRefresh`, `calcWorldLevelLimit`, `tryUpgradeWorldLevel`,
  `checkSingleOpenStateCond`, `updateAllOpenStateOnLogin`, `setOpenStateByClient`, `genGuid`,
  `onDailyRefresh`, `setIsPaused`, `addPersistStaminaLimit`, `changeCurStamina`,
  `notifyAllData`), `gameserver/src/player/basic/profile_picture.cpp`,
  `gameserver/src/config/config.cpp` (`loadSystemConfig`: the `nickname_sign_audit` `timeout`
  and `language` defaults),
  `gameserver/src/player/item/auto_recover_item_proxy.cpp` (resin regen and purchases),
  `gameserver/src/player/player.cpp` (`notifyAllData`, `notifyPlayerData`,
  `asyncNicknameSignatureAuditRequest`, `onLoginOfflineMsgDone`, `setPlayerBornData`),
  `gameserver/src/handler/player_handler.cpp` (`onSetPlayerBornDataReq`, the remote word filter
  callback),
  `gameserver/src/player/social/player_social_comp.cpp` (`onChangeSignature`,
  `onSignatureAuditResult`), `gameserver/src/player/player_offline_msg_comp.cpp`
  (`procNicknameAuditResultOp`), `hk4e_data/src/txt_data_manual/PlayerExcelConfig.cpp`
  (`getPlayerMaxTotalExp`), `hk4e_common/src/feature_switch_mgr.cpp` (`monthly_limit`,
  `auto_pass_hours`),
  `gameserver/src/player/avatar/avatar.cpp` (`procStaminaInTimer`: the world drains stamina),
  `hk4e_proto/src/server_only/bin.server.pb.cc` (`PlayerBasicCompBin`, `AutoRecoverItemBin`,
  `PlayerSocialCompBin` for signature, name cards and birthday).
- Grasscutter: `src/main/java/emu/grasscutter/game/props/PlayerProperty.java` (prop ids),
  `src/main/java/emu/grasscutter/game/player/Player.java` (exp and level),
  `src/main/java/emu/grasscutter/game/player/PlayerProgressManager.java` (open states),
  `src/main/java/emu/grasscutter/game/managers/ResinManager.java`,
  `src/main/java/emu/grasscutter/game/player/PlayerBirthday.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/managers/ResinManager.java` (purchase price list),
  `src/main/java/emu/grasscutter/game/props/PlayerProperty.java` (7.2 additions 10052 to 10054),
  `src/main/java/emu/grasscutter/server/packet/send/PacketPlayerDataNotify.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_player.proto`, `cmd_social.proto`,
  `cmd_item.proto` (`ResinChangeNotify`), `cmd_misc.proto`.
- animegamedata2: `ExcelBinOutput/ConstValueExcelConfigData.json`,
  `ExcelBinOutput/OpenStateConfigData.json`, `ExcelBinOutput/PlayerLevelLockExcelConfigData.json`.

## Tasks

- [x] Crate skeleton: `Cargo.toml`, `build.rs`, empty `proto/save.proto` with its lock file and
  `lock::check` test, `lib.rs` with `PLUGIN`, workspace member in sorted position, `INDEX.md` for
  the crate and `src/basic/`.
- [x] `event.rs` and `intent.rs` with the types above (no tests; plain data).
- [x] 017 rows for player level, level lock, open state, const values, profile pictures.
- [x] `guid.rs`, `props.rs`: tests, then code, including the batching react system. Built:
  `crates/open-shen-player-core/src/basic/{guid,props}.rs`.
- [x] `profile.rs`: tests, then code and handlers. Built:
  `crates/open-shen-player-core/src/basic/profile.rs`.
  - [x] `ByCostume` pictures and the friendship level 10 name card (through 056's fetter reward
    grant).
- [x] `audit.rs`: tests, then `submit`, `on_result`, `auto_pass`, `born_audit`, `born_verdict`,
  the `AuditResult` offline op handler and the `[game.audit]` rules; hand 032 the `SubmitAudit`
  and `BornAudit` contracts, 031 the born sequence and 035 the verdict command. Built:
  `crates/open-shen-player-core/src/basic/audit.rs`, the `AuditResult` handler registered in
  `src/open-shen-game/src/builder.rs`.
- [x] `cond.rs`, `open_state.rs`: tests, then code and `SetOpenStateReq`. Built:
  `crates/open-shen-player-core/src/basic/{cond,open_state}.rs`.
- [x] `level.rs`: golden table tests, then `apply_exp`, `overflow_items`, `level_limits`,
  `add_exp`, rewards, world level adjust; 018 name map entry for `transformBaseCount`.
- [x] `resin.rs`: pure `regen` tests, timer tests on the `WallClock` with `fire_due`, then code
  (needs 055's `grant` and `pay`; stub them with `todo!()` until 055 lands). Built:
  `crates/open-shen-player-core/src/basic/resin.rs`.
  - [x] Regen, the wall timer, `on_changed`, `buy`, and the regen's stop and restart on
    `OPEN_STATE_RESIN` with the opening gift.
  - [x] The `BuyResinReq` handler, on its 7.2 id 20545.
- [x] `daily.rs`, `time.rs`: tests, then code and handlers. Built:
  `crates/open-shen-player-core/src/basic/{daily,time}.rs`.
- [x] `persist.rs`: golden test, then `BASIC`; `notify.rs`; `born.rs`. Built:
  `crates/open-shen-player-core/src/basic/{persist,notify,born}.rs`.
- [x] Record the in-game items.

## Open questions

- Answered (human answer 2026-11-26): the 7.2 world level 9 lock row has the same cap as world
  level 8 (60) but `unlockPlayerLevel` 58, and world level 9 opens at rank 58 as that row says,
  not at 60 as official's next-row-at-the-cap check in `calcWorldLevelLimit` would have it.
  `level_limits` also checks the next row below the band's cap when that row keeps the band's
  cap, which only the 7.2 world level 9 row does. Pinned by
  `the_7_2_world_level_nine_row_opens_at_rank_fifty_eight` (ranks 57, 58 and 60).
- A verdict is matched to the pending audit by its content only (official). A text submitted,
  replaced, then submitted again takes a verdict meant for its first submission. Matching by a
  submission sequence needs a sequence in `SubmitAudit`, in 015's `AuditResult` op and in 032's
  request body, and a saved counter; none of those plans has it. Keep content matching, or add the
  sequence across 015, 032, 035 and this plan? Answered (human, 11-19-2026): content matching
  only, as official.
- At a world level limit whose lock row has `BAGMALDCNHD` (7.2: world level 9), the 7.2 client's
  adjust dialog offers one target instead of two, very likely one of official's two (the limit
  minus the pace, or the limit); which one was not recovered. Should `AdjustWorldLevelReq` there
  accept only the client's one target (stricter than official, so built but off by default), or
  both official targets? Answered (human, 11-19-2026): keep both official targets, as built.

## Progress

- [11-18-2026] (02:29:31) M1 slice built as far as the crate itself reaches, test-first; no edits
  outside `crates/open-shen-player-core` (run scope), so every part needing a 017 row, 055, 056 or
  057 is left out. Built: the skeleton (manifest, `build.rs`, `proto/save.proto` with the whole
  `BasicCompBin` schema and its lock test, `PLUGIN` registering `basic` only), `event.rs` with the
  basic variants (055 to 057 add theirs), `intent.rs` complete (`SendOverflowMail.reason` is the
  protocol's `ActionReasonType`), `guid.rs`, `props.rs` (enum, names, owners, bounds, `set_prop`
  with clamping and max/current coupling, the batched notify react system, `add_stamina_limit`,
  `StaminaLimitChanged` on spawn and change, `SetPlayerPropReq` answering `FAIL`), `profile.rs`
  (checks, birthday, name cards, the `PlayerCard` rebuild, handlers for name, signature, name card,
  birthday and the name card list), `audit.rs` complete, `cond.rs` complete with the `PlayerLevel`
  evaluator, `open_state.rs` (`OpenStates`, `is_open`, `set`), `level.rs` (`apply_exp` only),
  `resin.rs` (`ResinRecord`, `ResinRules` from `CONST_VALUE_RESIN_PARAM`, pure `regen`),
  `daily.rs` complete, `time.rs` (`Registration` only), `notify.rs`, `persist.rs`, `summary`.
  Prop names were checked against the client's `PropType` names in Genshin-Reverse's 7.1 metadata.
  Deviations, written into the design above: the official digit limit in `checkNickName` and its
  `NICKNAME_TOO_MANY_DIGITS`; `ProfileError::ControlChar` split per field; `StaminaRules`; the
  first reset counting as one boundary; `FirstLoginToday`; audit off sets the untrimmed text;
  `changed` leaves the player clock out. Not built, and why: the 017 rows (`PlayerLevelRow` lacks
  `rewardId`, `OpenStateRow` lacks `defaultState`, `allowClientOpen` and `cond`, and there are no
  level lock, profile picture, overflow transform or hero avatar rows), hence `level_limits`,
  `add_exp`, `overflow_items`, level rewards, world level and `AdjustWorldLevelReq`, open state
  `recheck`, `recheck_all`, first-login default states and `SetOpenStateReq`, and `born.rs`
  (also needs 056 `avatar::obtain`); 055's item map, hence currency and debt props (read as 0 and
  left out of `PlayerDataNotify`), resin's timer, `on_changed`, `BuyResinReq` and
  `ResinChangeNotify`; 056 `avatar::by_id`, hence `SetPlayerHeadImageReq`; 057 `WorldFacts`,
  hence `set_paused` and `PlayerSetPauseReq`. `PlayerDataNotify.region_id` stays 0: no plan names
  where the region id comes from. The 7.2 world level 9 lock row's `BAGMALDCNHD` has no 3.4 column
  to locate it through (3.4 has no world level 9); the cap rule itself reads only named fields
  (`playerLevelUpperLimit`). In-game checks recorded unticked in `src/basic/INDEX.md`. Gate
  passes.
- [11-18-2026] (review fixes) Review findings fixed, test-first, inside the crate only. Checked
  against hk4e-sources before changing code: names and signatures are stored trimmed, audit or not
  (the earlier "untrimmed" deviation was wrong); the checks are the official `checkStrUtf8Len`
  (`NICKNAME_UTF8_ERROR` for a code point at or below `0x1F` or a 4-byte character, first failing
  character wins, `NICKNAME_TOO_LONG` for both fields); zero-width and format characters pass
  officially and still pass here; `auto_pass` does nothing with the audit off; the default name
  card is unlocked and worn at login; replies carry the stored text; `PlayerPropNotify` precedes
  its reason notify; open states notify once per set and keep 0 entries, so the per-round batch
  this plan described was dropped from the design and the code kept. Agent fixes: a direct set
  clears a pending audit; auto pass also at each daily boundary; a backwards month only rewinds; a
  future daily boundary is pulled back with a warning; `next_guid` returns `None` after the last
  seq; the exp walk is `u64` and a table gap keeps the exp; world level bound 9; dive stamina from
  `CONST_VALUE_DIVE_STAMINA_LIMIT` (12000); `world_level_adjust_cd_ms` dropped from the unmerged
  schema (prop 10040 holds it). Still not built: the `AuditResult` offline op handler (game binary,
  015; a 031/032 follow-up), the remote word filter, and
  `the_forge_point_bound_is_the_7_2_forge_point_day_limit` (listed under Tests, not written: the
  bound is a literal and no test reads the 7.2 const yet). Submission matching is an open question.
- [11-18-2026] (02:58:35) 017's rows for this plan are in `open-shen-resources`: `PlayerLevelRow`
  `reward_id`, `unlock_world_level` and `expedition_limit_add`, `OpenStateRow`, `LevelLockRow`,
  `ProfilePictureRow`, `OverflowTransformRow` and `AvatarHeroEntityRow`; that change builds none of
  this plan's code. The 7.2 world level 9 lock row's obfuscated `BAGMALDCNHD: true` is not read (017
  rule 3) and its meaning is unknown; it may mark world level 9 as opt-in, in which case step 6
  would force it on players who reach the row. `ProfilePictureRow.unlock_param` has no unlock type
  until 018 names `FBFBNKHLFAO`.
- [11-18-2026] (03:53:30) `born.rs` and `SetPlayerHeadImageReq` built test-first on 056's `obtain`
  and `by_id` and 057's `init_first_team` (their M1 slices, same branch). Checked against
  hk4e-sources and written into the design above: the born checks run in the official order
  (`REPEAT_SET_PLAYER_BORN_DATA`, nickname, `AVATAR_ID_ERROR`), the born avatar is added without
  `AvatarAddNotify`, no head image is set at born, and a head image of an avatar not owned is
  `CAN_NOT_FIND_AVATAR`. The head image costume is always 0 until 056's wardrobe exists. Not
  built: the picture half of the head image (base `SetPlayerHeadImageReq` has no picture field,
  and the maintainer-supplied 7.2 version dump has no `SetPlayerHeadImageReq` at all, only its
  response, so the 7.2 client's head image request is not recovered and the handler is kept
  harmless, like `GetAllUnlockNameCardReq`). The born in-game check is recorded unticked on
  `born.rs` in `src/basic/INDEX.md`; no head image check is recorded, since the 7.2 client cannot
  send this request.
- [11-18-2026] (04:09:03) From 032 phase 1: `AuditRules` and `DailyRules` come from the game's
  world preset; `SubmitAudit` is executed and `born_action` sends a `BornAudit` for 031's born
  handler. The `AuditResult` handler still waits for 015's offline op types and 022's builder.
- [11-18-2026] (04:29:59) Review fixes, written into the design above. Correction to the entry above: the
  maintainer-supplied 7.2 version dump names `SetPlayerHeadImageRsp` (command 8692) but not the
  request, so the 7.2 request's command id is unrecovered, not absent from the client; Starlight
  (kitkat-multiverse)'s 7.0 protocol has it as command 1163 with only `profile_picture_id` (field
  4). Base `SetPlayerHeadImageReq` has no such field, so the picture path (official
  `setProfilePicture`) is a protocol repository follow-up and the 3.4 avatar id path stays. Built:
  `set_born_data` stores `ChooseAvatar` and writes `SPRING_AUTO_USE_PERCENT` 50 silently; the
  `PlayerCard` rebuild fills an unset head image from `ChooseAvatar` (official
  `fillBasicBriefData`); `Spawned` raises `GuidSeq` past every loaded object. Not built: the
  background avatar recover time, which belongs to world-combat's HP recovery. In-game check
  recorded unticked on `profile.rs` in `src/basic/INDEX.md`.
- [11-18-2026] (12:10:51) From 032's review fixes: the audit body's `queue_key` is the official 3.4
  `hk4e_nickname` or `hk4e_signature` (hk4e-sources `asyncNicknameSignatureAuditRequest`), which
  replaces the `nickname` and `signature` guessed in the design above; `born_nickname` stays.
- [11-18-2026] (13:11:45) From 031 (`feat/game-seam-login`): `check_born_data`, `born_audit`, `born_verdict` and
  `set_born_data` now have their caller, `login/born.rs`; `notify_all` runs at rank 100 in the
  login burst and after born data.
- [11-18-2026] (14:02:58) From 055 (`feat/player-core-grant`): the currency props now read 055's
  item stacks, so `all_props` and `PlayerDataNotify` carry every prop; the debt props still read
  0 until 055's `CurrencyDebt` exists. 055 queues a currency's old value with
  `queue_currency_notify`, so its `PlayerPropNotify` rides this plan's batch. `raise_past_objects`
  also counts stack guids. Still this plan's: `resin::on_changed`, which 055's resin grant and
  pay would call, and `add_exp`, without which 055 loses adventure exp with a `warn!`.
- [11-18-2026] (15:32:36) M1 slice of `open_state.rs`, `time.rs` and `level.rs` built, with 057's
  `team/facts.rs`, after review against official 3.4: `level_limits` is `calcWorldLevelLimit`, the
  world level rises only with its limit and keeps a lowering, the `Login` walk is silent and runs
  before `recheck_all`, the level reason goes before the exp reason and the prop notify before the
  open state notify, conds pass `param2`, and `is_open` reads `defaultState` and missing rows open.
  Not built: resin's timer and `BuyResinReq` (item 106 waits for 055's material map),
  `TakePlayerLevelRewardReq` and the grant of `ExpOutcome.converted` (055's grant),
  `AdjustWorldLevelReq` (official accepts only limit minus the pace or the limit, which the plan
  does not say, and the 7.2 command id is unrecovered). In-game checks recorded unticked in
  `src/basic/INDEX.md`.
- [11-18-2026] (16:37:44) Second review: the main quest recheck sends `PROP_CHANGE_FINISH_QUEST`
  for the level it unlocks (official `onFinishParentQuestEvent`); the rank 45 login test starts
  from world level 0; the 7.2 world level 9 row is pinned at ranks 58 to 60 and listed under Open
  questions; the M1 commit was split into a refactor and one commit per feature. The game crate's
  `test_pack()` lacks avatar tables, so 3 of its `seam::routes` tests panic on the new `Login`
  hook; that one-line fixture is outside this slice and still open. The rank 20 in-game check
  waits for 055 to route item 102 to `add_exp`.
- [11-18-2026] (17:14:33) From 055 (`feat/player-core-item-wiring`): 055's `grant` routes item
  102 to `add_exp` with the grant's reason and grants `ExpOutcome.converted` in the same grant, so
  the rank 20 in-game check no longer waits on 055. Still not built: `resin::on_changed`, which
  055's resin grant and pay would call.
- [11-18-2026] (18:23:36) `BAGMALDCNHD` recovered from the 7.2 client by client analysis, no game
  launch: a bool at the end of the client's level lock row, read only by the world level up dialog
  (alternate rank up text), the Paimon menu (no ascension quest reminder for a flagged band) and
  the world level adjust dialog (one entry instead of two at a flagged limit). Read as marking
  the world level 9 ascension optional (inferred from three UI reads).
  Written into step 6 and the row list. Auto-raise stays (human), and the flag stays unread.
- [11-18-2026] (18:26:20) Human answers built test-first (`feat/player-core-drain2`), written into
  the design above: `PlayerDataNotify.region_id` reads the `RegionId` resource, which the world
  preset fills from the new `[game] region_id` (default 0; the key sits under `[game]`, not
  `[server]`, since `[server]` belongs to the bootstrap crate); save field 9 is
  `reward_taken_levels`, loaded into `LevelRewardsTaken` (the official `reward_taken_level_set_`)
  and listed by `PlayerLevelRewardUpdateNotify.level_list` in the burst. Nothing adds to the set
  yet: `TakePlayerLevelRewardReq` is still not built, so no in-game check of the reward list is
  recorded. The region id in-game check is recorded unticked in `src/basic/INDEX.md`.
- [11-18-2026] (18:38:26) Review fixes to the `BAGMALDCNHD` recovery: the flag changes the adjust
  dialog's offered targets, so it is not display-only (which entry it drops was not recovered);
  the text keys are marked as inferred at medium confidence and the "optional" meaning as an
  inference. The `AdjustWorldLevelReq` choice at a flagged limit is under Open questions.
- [11-18-2026] (18:43:07) Step 6 now states official `manualAdjustLevel`'s `AdjustWorldLevelReq`
  rule (only the limit minus the pace or the limit) instead of "at most the pace below the
  limit". The flagged limit question takes it as the baseline, and its interim pick is both
  official targets.
- [11-18-2026] (19:55:30) The `AuditResult` offline op handler is built in the game's
  `seam/audit.rs` (`on_audit_result`): it maps the op's `AuditKind` and calls `on_result`, and an
  unknown kind is rejected, so it parks; a verdict for text no longer waiting counts as applied.
  Registered for kind 5 by `GameBuilder::stock`. Test:
  `an_audit_result_op_settles_the_waiting_text_it_names`. Open question 2 is untouched: a submission
  sequence would be a new `AuditResult` field. In-game check recorded unticked in `seam/INDEX.md`;
  not run.
- [11-18-2026] (20:48:02) M1 audit gaps (`feat/player-core-level-resin-debt`), test-first, written
  into the design above. Built: `adjust_world_level`, `AdjustOutcome` and `WorldLevelAdjustRules`
  after official `manualAdjustLevel` and `onAdjustWorldLevelReq`, with the `AdjustWorldLevelReq`
  handler (base command only; the 7.2 id is unrecovered), both official targets accepted at a
  flagged limit as the open question's interim pick; resin's `on_changed`, its wall timer, the
  `Spawned` catch-up, `ResinChangeNotify` (also at the daily boundary, as official
  `onDailyRefresh`) and `buy`; the debt props read 055's new `CurrencyDebt`. Not built:
  `take_level_reward` and `TakePlayerLevelRewardReq`, since 017 has no `RewardExcelConfigData` or
  `reward::items` to turn the row's `rewardId` into items (its official checks are written into
  step 5); the `BuyResinReq` handler, since the base message has no command id; the adjust
  handler's match and combat checks and resin's open state stop and restart of regen. Checked
  against hk4e-sources: official sends `PlayerLevelRewardUpdateNotify` only in the login burst,
  not after a take. In-game checks recorded unticked in `src/basic/INDEX.md`.
- [11-18-2026] (21:07:13) Review fixes (`feat/player-core-level-resin-debt`), test-first: the
  world level adjust queues the `MANUAL_ADJUST_WORLD_LEVEL` reason notify after its props; a lost
  regen grant still reschedules the resin timer; the login burst sends `ResinChangeNotify` after
  055's store; 055's `check_cost` refuses a currency with any debt, as official `checkSubScoin`.
  The test list, the resin task line and the in-game list now match the code.
- [11-18-2026] (20:59:36) `PROP_CUR_PERSIST_STAMINA` read 0 in the 7.2 client, so the avatar could
  not sprint: nothing ever inserted the shared `Stamina`, since world-combat (042) is not built.
  `on_spawned` now inserts a missing `Stamina` at the limit it emits (`fill_missing_stamina` in
  `basic/mod.rs`), which repairs existing saves too, as none ever held current stamina. Official
  has no login repair (`fromBin` loads the saved value, `onLogin` leaves it), so a loaded
  `Stamina` is kept as is. Tests: `a_first_login_starts_with_full_stamina`,
  `a_save_without_current_stamina_logs_in_full_at_its_raised_limit`,
  `spawning_keeps_a_current_stamina_already_loaded`. Drain and recovery stay with 042. In-game
  check recorded unticked in `basic/INDEX.md`; not run.
- [11-18-2026] (21:09:09) Review fixes. The Stamina, Plugin and Events sections now name
  player-core's `Spawned` fill as a temporary second writer of `Stamina` until 042 lands, and Tests
  lists the three `mod.rs` tests. Plans 020 and 042 record the second writer and its removal.
- [11-18-2026] (23:14:10) From 031's ping checks (human: persist the tick pivot as official
  `PlayerBasicCompBin` does): `TickPivot` moved from the game's `login/ping.rs` to `basic::time`,
  saved as `BasicCompBin.tick_pivot_client_secs = 15` and `tick_pivot_unix_secs = 16` (doubles,
  as official), restored at every load (zero on a first login) and left out of `changed`, like the
  clock. Schema lock blessed; schema version stays 1, since the fields only add. Tests:
  `a_basic_save_round_trips_every_field` and `an_empty_blob_loads_first_login_defaults` carry the
  pivot, seen failing before `load` read it; the golden bytes add field 15. Field 10 was dropped
  by an earlier change without a `reserved 10`; left as is, reported. In-game check recorded on
  031's `ping.rs`; not run.
- [11-18-2026] (23:29:26) Review fixes on the tick pivot. `TickPivot.total_tick_secs` is official
  `client_total_tick_time`, saved as `BasicCompBin.client_total_tick_secs = 17` (schema lock
  blessed), since official saves it beside the pivot and sends it back at login (031). `TickPivot`
  now counts in `changed`. Tests seen failing first: `a_basic_save_round_trips_every_field` (the
  new field) and `a_tick_pivot_moved_alone_reaches_the_next_save`; the golden bytes add field 17.
- [11-18-2026] (23:57:06) Built two human answers. `BasicCompBin` reserves field 10, the dropped
  `world_level_adjust_cd_ms` reported above, schema lock blessed. 031 now tracks the highest
  `total_tick_time` on every ping, not only with `ping_checks` on, and writes `TickPivot` back
  only when it moved; a player whose pings carry a total is saved every `save_interval`. Nothing
  else in player-core changed.
- [11-19-2026] (02:12:00) From 042 on `fix/world-combat-login-props`: `fill_missing_stamina` stays
  in `basic/mod.rs` (agent pick, kept): official 3.4 keeps `cur_persist_stamina_` in
  `PlayerBasicComp` and starts it at `getMaxStamina` in `onFirstLogin`, and world-combat's
  `set_limit` runs only after the login burst has read `Stamina`.
- [11-19-2026] (21:48:50) Human-reported: the account had no profile pictures and no name cards
  beyond the default, so the profile could not be edited; `unlock_picture` and
  `unlock_name_card` had no caller. Built test-first (`fix/player-core-profile-pictures`), written
  into the profile design above: `ProfilePictureRow.unlock_type` (017) reads the obfuscated
  `FBFBNKHLFAO` through a serde alias (agent pick: 018's name map has no entry yet and adding one
  is outside this change); `unlock_pictures`, called by 056's `obtain` (born included), 055's
  `useOnGain` grant (`ITEM_USE_UNLOCK_PROFILE_PICTURE`) and 058's parent quest finish; the
  `Login` repair of `ByDefault` and owned avatars' pictures (058 repairs finished parents'); the
  head image wears the head avatar's picture when none is worn, and `SetPlayerHeadImageReq` wears
  the chosen avatar's; a `useOnGain` name card item unlocks its card with `UnlockNameCardNotify`.
  Not built: `ByCostume` (056 has no wardrobe), the friendship level 10 card (056 has no fetter
  rewards; it will arrive through the same grant), `GetProfilePictureDataReq`/`Rsp` (the client's
  request for its special picture list; not in base) and asking for a picture by id (base
  `SetPlayerHeadImageReq` has no `profile_picture_id`), so no locked picture can be refused yet.
  The name card list after a relog waits on the 7.2 command id of `GetAllUnlockNameCardReq`. In-game check recorded unticked on `profile.rs` in `src/basic/INDEX.md`.
- [11-19-2026] (22:37:11) Human request from the in-game session: `open_state::set_many` sends one
  `OpenStateChangeNotify` with only the changed entries (none when nothing changed) and emits
  `OpenStateChanged` per changed state; `set` is `set_many` of one entry, so its notify is
  unchanged. Test seen failing on `todo!()` first:
  `set_many_sends_one_notify_holding_only_the_changed_states`. `recheck` still sends one notify per
  opened state, as official `setOpenState` does.
- [11-19-2026] (22:45:00) Review fixes (`fix/player-core-profile-pictures`): the picture design
  names the 7.x `GetProfilePictureDataReq`/`Rsp` and the `profile_picture_id` request instead of a
  login list and unlock notify; neither is in base, so both are protocol follow-ups, as is the 7.2
  command id of `GetAllUnlockNameCardReq`, which a relogged client needs to list its name cards.
  036's `PlayerBrief` gains `head_picture_id` and 066's briefs carry it, so friends see the worn
  picture; 055's `useOnGain` grant emits `ItemUsed`. The `profile.rs` and `grant.rs` in-game checks
  name what they wait on.
- [11-19-2026] (22:59:00) Review fixes: `set_many` compares each state's last given value with
  the value before the call, so `[(30, 1), (30, 0)]` on a closed 30 sends nothing (test
  `set_many_compares_against_the_value_before_the_call`, seen failing first). The session close
  that prompted `set_many`, from the human's session log: gate's `packets_per_window` (300 client
  frames a second by default) counts only client frames. About a second after the 710 one-entry
  notifies, the client sent 287 empty frames of cmd id 6949, which the 7.2 table does not map
  (normally at most 8 a second), within 150 ms, and gate logged `301 frames inside one window,
  closing`. The log does not show whether the client sends that cmd per notify or per opened
  state; if `openstate all` still closes the session, find the flooding cmd in gate's inbound log
  instead of batching further.
- [11-19-2026] (23:12:04) From 009's third static recovery and its review fixes: base
  `SetPlayerHeadImageReq` gains `profile_picture_id` (2), which the 7.2 client sends alone on 22526
  at 3, and base gains `GetProfilePictureDataReq` and `GetProfilePictureDataRsp` (1734, 1735; 7.2
  21907 and 27386, `special_profile_picture_list` at 5). Not built here: `on_set_head_image` still
  reads only `avatar_id`, so every 7.2 picture change is refused with `CAN_NOT_FIND_AVATAR`, and
  nothing answers `GetProfilePictureDataReq`; both belong to the profile picture work in
  player-core. The design above is corrected to match.
- [11-20-2026] (02:37:04) Fix round 2 (`fix/player-core-profile-pictures`, after merging 009's
  recovery): `SetPlayerHeadImageReq` with a non-zero `profile_picture_id` wears an unlocked
  picture, else `PROFILE_PICTURE_NOT_UNLOCKED`; a `ByAvatar` picture also heads its avatar
  (agent). `GetProfilePictureDataReq` lists the unlocked `ByItem`, `ByCostume` and
  `ByParentQuest` pictures. Tests seen failing on `todo!()` first. `PlayerBrief.head_picture_id`
  moved to field 17 (main took 16 for `mp_available`). The `profile.rs` in-game check is split
  into three, none gated; the real-pack tests pass on both 7.2 packs (`FBFBNKHLFAO` and
  `unlockType`).
- [11-20-2026] (02:31:16) `basic/time.rs`'s `FirstLogin` hook sets `IS_GAME_TIME_LOCKED` and
  `IS_WEATHER_LOCKED` to 1, silently (official `PlayerBasicComp::onFirstLogin`); world-scene locks
  the clock and weather to match.
- [11-20-2026] (07:25:28) From 026's `fix/gate-openstate-burst`: the cmd id 6949 frames are
  `GetWidgetQuickSlotListReq`. Measured against the 7.2 client, one `openstate all` on a fresh
  account in the opening quests draws 484 of them within 234 ms; gate now follows official's 500
  frames per 5 s and keeps the session on a flood, so `set_many` needs no further batching.
- [11-20-2026] (11:15:11) In-game report triage (`fix/player-core-basic-ingame`), from the server
  log and static analysis of the 7.2 client; no server code changed.
  - Day clock at 438: official 3.4 behaviour. `onFirstLogin` sets `is_game_time_locked_`, and in
    the 7.2 data only quest 35722 (main quest 357) unlocks it in the prologue; both accounts were
    still in quests 351, 354 and 308 with `IS_GAME_TIME_LOCKED` 1. An unlocked clock gains one
    game minute per real second, as official `updateGameTime`. New in-game check on `time.rs`.
  - Name card shown as "Current" on 210002: the 7.2 name card page reads the worn card from the
    social module's own player record, which `SetNameCardRsp` writes always and
    `GetPlayerSocialDetailRsp` writes only when the detail's uid matches the record's. The client
    switched from uid 100000007 (which wore 210002 at 13:47 UTC) to 100000008 without a restart,
    so the record kept 210002. The server already sends the worn card where official does
    (`SocialDetail`, `OnlinePlayerInfo`, `SetNameCardRsp`). What sets the record's uid at login
    was not recovered; the `profile.rs` name card check now asks for a freshly started client.
  - Item profile pictures not listed: the 7.2 profile picture page takes the unlocked
    `ByItem` and `ByDefault` pictures from `GetProfilePictureDataRsp` field 14, and reads field 5
    as the unlocked head frame list. The protocol repository maps `special_profile_picture_list`
    to 5, so it needs remapping to 14; the design above is corrected. The page also skips a row
    with no `unlockParam`. Outside this plan, reported.
  - Weapon lock: the client sent `is_locked` true a second time at 13:36:39 UTC, so its toggle
    still read unlocked although `StoreItemChangeNotify` (before the response, as official) carried
    `is_locked`. For an item on a client-side list, the client shows a hint instead of sending an
    unlock. Not settled; no server change.
  - Overflow hint: the notify matches official `triggerItemAddEvent` (the converted Mora in both
    lists, merged). The 7.2 client handles reason 38 (`ACTION_REASON_GM`) on a branch of its own;
    whether it shows a popup there was not recovered. Not settled; no server change.
- [11-20-2026] (11:30:16) Correction to the 11-19-2026 (23:12:04) line, from 009's batch 4:
  `GetProfilePictureDataRsp.special_profile_picture_list` is 27386's field 14; field 5 is the head
  frame list, which the client merges with the default frame. v72 now maps the list to 14.
- [11-20-2026] (12:18:27) Built on `fix/game-mp-mode-available`, for 033's co-op availability: a
  first login's props start `MpSettingType` at `ENTER_AFTER_APPLY` (2), as official
  `PlayerMpComp::onFirstLogin` sets `mp_setting_type_`, so a new account's co-op screen no longer
  reads "reject join requests"; existing saves are not migrated. `set_prop_and_notify` writes a prop
  without queuing it and sends its `PlayerPropNotify` at once, for a login burst hook that sends a
  prop whatever its old value (033's `IS_MP_MODE_AVAILABLE`, a `Basic` prop that 033 now writes and
  saves). Test `an_empty_blob_loads_first_login_defaults` extended and seen failing first. In-game
  check added unticked on `persist.rs`: a fresh account's co-op screen reads "Join after approval".
  Not run.
- [11-20-2026] (16:35:59) `feat/player-core-level-reward-and-charge-back`, test-first, written into
  the design above. Built: `take_level_reward` and the `TakePlayerLevelRewardReq` handler (v72
  8154) after official `takePlayerLevelReward`, the reward read from 017's
  `DropTables.rewards`; every 7.2 level reward's items classify (real pack test). Resin regen now
  follows `OPEN_STATE_RESIN` as official `AutoRecoverItemProxy`: no deadline while closed, a timer
  or login while closed drops it, and opening the state grants `regen_cap` resin with
  `QUEST_REWARD` if it fits under `hard_max` (official `onOpenStateChange`); a fresh account
  therefore starts with 200 resin, since its first login opens the 7.2 default state. The resin
  test fixture keeps state 45 shut, so the resin tests open it without the event. Still not
  built: `BuyResinReq` and `AdjustWorldLevelReq` handlers on their 7.2 ids (unrecovered). In-game
  checks recorded unticked in `src/basic/INDEX.md`; not run.
- [11-20-2026] (16:43:10) Coordinator request on the same branch, from an in-game report: the 7.2
  client sends `SetPlayerPropReq { PLAYER_MP_SETTING_TYPE: 2 }` for "Join After Approval", got -1,
  and co-op requests were then refused. The handler is now official `onSetPlayerPropReq`, written
  into Packets above, test-first: `the_client_sets_its_co_op_permission_and_hears_it_back`,
  `spring_props_are_set_and_sent_even_unchanged`,
  `spring_props_away_from_home_refuse_the_whole_request`,
  `a_prop_the_client_may_not_set_is_ignored_and_answered_succ`, each seen failing first.
  Correction: the earlier "client may not set server props" pick was wrong. In-game check recorded
  unticked on `props.rs` in `src/basic/INDEX.md`; not run.
- [11-20-2026] (17:21:07) Review fixes on the same branch, each test seen failing first:
  `take_level_reward` reads its items through `reward::items` as the design said (a merged count
  past `u32::MAX` is `FAIL`); the resin opening gift of a player still on the born screen is
  written silently so the born burst carries it, instead of a grant whose notifies reached the
  client before that burst; the resin comment now credits only `onRefresh` with dropping a closed
  deadline. In-game checks unchanged and not run.
- [11-20-2026] (21:25:50) From 056 on `feat/player-core-avatar-rest`: owning a costume unlocks its
  `ByCostume` pictures, the `Login` repair adds those of owned costumes, the head image follows
  the worn costume, and the friendship level 10 reward's name card unlocks through the same
  `useOnGain` grant. `ProfilePictureChangeNotify` has no base command id, so the client is not
  told of a changed head image yet. In-game check recorded unticked, not run.
- [11-20-2026] (22:07:57) From 056's review fixes on `feat/player-core-avatar-rest`: the design
  now says `ByCostume` pictures are unlocked by `unlock_costume` and the `Login` repair, and the
  costume picture check names the item that grants Aether's costume (340023). In-game checks
  unchanged and not run.
- [11-21-2026] (13:33:35) Design on `fix/player-core-mondstadt-teleport`, from an in-game report:
  the 7.2 client refused every waypoint teleport with "Cannot teleport in Mondstadt's current
  state" (`INFO_CAN_NOT_USE_TRANSPOINT`) and sent no `SceneTransToPointReq`. Client static: the
  map page's teleport and `LoadingManager.RequestSceneTransToPoint` show that text when the
  player is online and the `PROP_IS_TRANSFERABLE` flag is false; the player prop change handler's
  case 10009 writes that flag from the prop value. Official 3.4 starts `is_transferable_` at 1 in the
  `PlayerAvatarComp` constructor, saves it, and sends it as prop 10009 in the login
  `PlayerDataNotify`; only `QUEST_EXEC_SET_IS_TRANSFERABLE` changes it, and no 7.2 quest uses that
  exec. Ours never wrote it, so it went out as 0. Fix: `load` gives `IsTransferable` 1 when the
  saved props have no entry for it (first logins and saves from before this fix); a saved 0 stays
  0. Unit tests in `persist.rs`: `a_save_without_the_transferable_prop_loads_it_open`,
  `a_saved_closed_transferable_prop_stays_closed`, and the first-login defaults test reads it as 1.
  In-game check on `persist.rs`. The prologue's own lock is separate and correct: sub quests
  35302 to 35304 and 35309 to 35312 of main quest 353 carry `BAN_GROUP_TRANSPORT_MAP`, so while
  one is unfinished the client refuses with its quest ban text (`BAN_TRANSPORT` or
  `BAN_TRANSPORT_SHOW_TASK`), not the text above.
- [11-21-2026] (14:02:22) Human request (2026-11-21) on `fix/game-console-openstate-relog`:
  one `OpenStateChangeNotify` holding every state still drew a burst of about 484
  `GetWidgetQuickSlotListReq` in 0.25 s from the 7.2 client, so `set_many` now follows official
  GM `OPENSTATE all` (hk4e-sources `procOpenState`): the states are stored without a notify and
  one `OpenStateUpdateNotify` (`notifyAllOpenStateData`) carries every stored state. `set` keeps
  its one-entry `OpenStateChangeNotify`. Tests seen failing first:
  `set_many_sends_one_update_notify_of_every_stored_state` and the reworked
  `set_many_compares_against_the_value_before_the_call`; `set_sends_a_one_entry_change_notify`
  pins the unchanged single path. The console check in 034 is unticked until it is run again.
- [11-21-2026] (14:24:22) Review fixes on `fix/game-console-openstate-relog`: `set_many` now
  always sends its `OpenStateUpdateNotify`, as official `procOpenState` calls
  `notifyAllOpenStateData` after the loop whatever changed, so a repeated `openstate all`
  resyncs the client; events still fire only for changed states. The official GM key is
  `OPENSTATE`, now cited so. Test seen failing first: the repeat call in
  `set_many_sends_one_update_notify_of_every_stored_state`.
- [11-21-2026] (21:51:36) Human request on `feat/player-core-buy-resin`: the 7.2 client's map
  Buy sent cmd 20545 with an empty body and got nothing. Client static: 20545 is `BuyResinReq`
  (sent by the module that handles `ResinChangeNotify` and `BuyResinRsp`, after its own cap,
  purchases-left and Primogem checks), `BuyResinRsp` is 3194 with retcode 6 and the resin 12,
  and `ResinChangeNotify` reads the buy count at 9 and the deadline at 12, so the login burst
  had been telling the panel the deadline as the buy count. The protocol repository maps and
  pins all three; `on_buy_resin` answers with `buy` (test seen failing first:
  `the_buy_request_answers_the_resin_held_on_success_only`). Cmd 27372 (body `6a 01 47`) is not
  this flow: a request with a packed `repeated uint32` at 13, sent by another module from a
  comma-separated id list. In-game checks unticked, not run.
- [11-21-2026] (21:27:11) Human request (2026-11-21) on `feat/game-region-timezone`: "It should
  probably just take in a timezone." Design: `[game.daily] timezone = "<IANA name>"` (default
  `"UTC"`) replaces `utc_offset_minutes`, no alias. `open_shen_types::TimeZone` is the one type:
  `Copy` (a `&'static` zone leaked once per parse, so `DailyRules` stays `Copy`), parsed by
  `FromStr` and serde from the tz database `jiff` bundles (never the host's zoneinfo), an unknown
  name refused at config load. `to_local(UnixMillis) -> i64` gives wall clock milliseconds at the
  offset in force at that instant, `from_local(i64) -> UnixMillis` turns one back (a skipped hour
  reads as the later side, a repeated hour as the earlier, below the epoch clamps to 0). Every
  day and week computation converts once each way and does its calendar arithmetic on the local
  value, so a 04:00 reset stays 04:00 local across a DST change. `DailyRules.timezone`,
  `RefreshZone.timezone` and `HomeWeekClock.timezone` carry it; `LocalTime::at_offset` becomes
  `in_zone`. Unit tests: the type in `open-shen-types` (DST both ways for `America/New_York`,
  `Etc/GMT+5` matching the old -300, UTC matching 0, unknown name refused), a 04:00 reset across
  both DST changes in `daily.rs`, days offline across a local midnight in feature-social, the
  config refusing an unknown zone; existing offset tests ported. In-game: friend list "Today"
  with `timezone = "Etc/GMT+5"` (feature-social `INDEX.md`), and a daily refresh countdown in
  Mondstadt's general goods with `timezone = "America/New_York"` (feature-shop `INDEX.md`).
- [11-21-2026] (22:13:37) Review fixes on `feat/game-region-timezone`: `TimeZone` gains
  `local_day`, `week_day`, `monday` and `day_start`, and the day and week callers (`daily.rs`,
  `weekly_boss.rs`, feature-shop `refresh.rs`, feature-exploration `daily.rs`, world-home
  `shop.rs`, resources `scene.rs`, script `fns/scene.rs`) use them instead of their own day length
  and epoch Thursday arithmetic. Battle pass cycles step in local days, so a cycle still ends at
  04:00 local across DST (`a_cycle_ends_at_four_local_across_both_dst_changes`). 030's preset now
  inserts `HomeWeekClock` from `[game.daily] timezone`; before, the home limited shop stayed on
  UTC whatever the config said.
- [11-22-2026] (11:10:04) Task boxes synced with main, each built under
  `crates/open-shen-player-core/src/basic/`: `guid.rs` and `props.rs`, `profile.rs`, `audit.rs`
  (with the game's `AuditResult` offline op handler), `cond.rs` and `open_state.rs`, `resin.rs`,
  `daily.rs` and `time.rs`, and `persist.rs`, `notify.rs` and `born.rs` ticked. Left open: the
  in-game items and full gate task, since no gate was run for this sync. Docs only.
- [11-23-2026] (12:53:28) `[game.daily] timezone` defaults to the host's zone instead of UTC,
  as official resets at 4 am on its host's clock with no offset setting. `TimeZone::host` (types,
  `jiff`'s `tz-system` feature) reads `TZ`, else `/etc/localtime`, once per process and falls
  back to UTC; `TimeZone::default` stays UTC for the tests that pin it. An explicit `timezone`
  still overrides. A container sees UTC unless given `TZ` or the host's `/etc/localtime`
  (`docs/wiki/CONFIGURATION.md`). Test: the config default is `TimeZone::host`. In-game check
  recorded on the game crate's `config.rs` entry, not run.
- [11-23-2026] (16:10:12) Lead in-game R02.19: a fresh account's Change Namecard page marks
  "Travel Notes: Catch the Wind" (210002, the first battle pass card) as current, and the
  profile preview shows it, although every packet names 210001 (`GetPlayerSocialDetailRsp`,
  `WorldPlayerInfoNotify`, `ScenePlayerInfoNotify`) and `GetAllUnlockNameCardRsp` lists 210001,
  whose tile shows unlocked. `SocialDetail` field 14 matches the dump's types and the 3.4
  numbering. Where the 7.2 client reads its own current card is a client recovery question;
  nothing built (`fix/game-ingame-r01-r03-fails`).
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: a resin deadline over one regen
  ahead, left by an admin clock set back since, waits one regen from now. Test written before the
  code; failed first and passed the gate.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: the four climate props are
  written by 032's climate seam (`CUR_CLIMATE_METER` as 100 times the meter) and restore 039's meter
  at spawn.
- [11-24-2026] (03:50:00) On `fix/world-dungeon-claim-and-rechallenge`: `resin.rs` gains
  `purchase_price` and `count_purchase`, which `buy` now uses, so 050's Primogem claim (the 7.2
  `HCOIN` cost type) pays the day's purchase price and counts as a purchase (agent pick). Tests
  `a_counted_purchase_moves_the_price_on_and_tells_the_client` and
  `no_purchase_is_priced_past_the_daily_limit`, seen failing first.
- [11-24-2026] (23:52:10) Level reward notify check on `fix/player-quest-fail-comb`: official
  `Player::initAndBeginEnterScene` runs `notifyAllData` on every login, a transfer into a home or
  a host's world included, and nothing else sends `PlayerLevelRewardUpdateNotify`. Ours matches:
  the burst runs at login and transfer logins only, never on a scene change within a world. No
  change. What shows the client's Adventure Rank banner after a transfer is not recovered.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a `last_boundary` on a later
  day now refreshes once instead of being pulled back silently, so an online player whose boundary
  timer is the first check after `time reset` still gets that day's `DailyRefresh`. New pure
  `on_later_day` and `boundaries_since` carry the rule to every saved daily stamp (060, 064, 068,
  069, 071, 052). Tests seen failing first. Gate: fmt, workspace clippy with `-D warnings` and
  workspace tests pass.
- [11-25-2026] (08:54:47) `CONST_VALUE_WORLD_LEVEL_ADJUST` value order fixed to [0] min limit 2,
  [1] cooldown 24 hours, [2] pace 1, read from the 7.2 client: its world level page offers
  lowering only at the limit when `[0] + [2]` is at most the limit, and its adjust dialog asks
  for the current level minus or plus `[2]`. Official's exact-step rule is unchanged, so a limit 3
  player now lowers to 2 (in-game L6-21 was refused with -1) and raises back to 3; a refused
  target stays `FAIL` (official -1). Tests renamed and re-pinned to the 7.2 order, seen failing
  first.
- [11-25-2026] (19:40:00) on `fix/game-clock-shift-time-notify` (L11-9): `time::on_clock_shifted` answers 020's
  `WallClockShifted` (030 queues it on any admin offset change) by sending every player in the
  world what official sends it after login: `ServerTimeNotify { server_time }` (official
  `notifyServerTime`, on `SceneInitFinishReq`) then `PlayerTimeNotify { is_paused, player_time,
  server_time }` (official `notifyPlayerTime`, from `PausableTimerMgr::update` on the first update
  after login), so client countdowns follow the shifted clock without a relog (agent: official
  never moves its offset at runtime). `follow_request` and it share one notify builder. Test
  `a_clock_shift_sends_every_player_the_time_notifies_of_a_login`, seen failing first; gate green.
  Official also resends `PlayerTimeNotify` every 10 s while the clock runs; not built here.
- [11-25-2026] (20:40:00) on `fix/clock-rewind-weekly-and-fish-refresh`: the 10 s resend is built. `time::start_time_resend`
  runs from the `Login` hook and schedules a repeating 10 s timer on the player's own
  `PausableClock` (official `PausableTimerMgr::update` sends `notifyPlayerTime` once 10 s have
  passed since the last one while the clock runs); a relog keeps the timer already running
  (runtime marker `TimeResend`), a paused clock fires nothing and a detached player's send is
  dropped (official `isConnected`). Agent: official counts the 10 s in wall time from the last
  notify of any kind, here it is 10 s of running player clock. Test
  `a_running_clock_resends_the_player_time_every_ten_seconds_and_a_paused_one_never`, seen failing
  first. In-game check under ACC-286, not run.
- [11-25-2026] (22:30:00) on `fix/world-gadget-env-zone-later-day`: `audit::monthly_refresh` moved
  the stored month back on an earlier month, so a `time reset` after a `time shift` into a later
  month zeroed the submit counts a second time once the real clock reached that month. An earlier
  month now changes nothing. Test
  `a_rewind_to_an_earlier_month_keeps_the_later_month_and_its_counts`, seen failing first.
  In-game check under ACC-62, not run.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: the open question "Two clock rewind rules
  disagree" is settled on the later clock rule (orchestrator assumption, banked as q151 for the
  human: never grant twice). `refresh` now holds a saved `last_boundary` on a later day: no
  `DailyRefresh`, no `bought_today` reset and no `FirstLoginToday` until the clock passes it,
  and the boundary timer keeps firing at each boundary (the audit auto pass still runs) and
  refreshes at the first one past it. `on_later_day` and `boundaries_since` are gone;
  `boundaries_crossed` already gives 0 for a later stamp and every caller (068, 069, 071, 060)
  uses it or an earlier-than compare. Tests `a_stamp_on_a_later_day_crosses_no_boundary`,
  `a_login_before_a_later_saved_boundary_holds_it_and_refreshes_nothing`,
  `the_boundary_timer_waits_for_the_clock_to_pass_a_later_saved_boundary` and
  `a_relog_after_a_shift_and_a_reset_refreshes_only_once_the_shifted_day_passed` replace the
  stale rule's three, seen failing first. In-game checks under ACC-86 and QST-113, not run.
- [11-26-2026] (03:43:27) on `fix/player-core-mora-exp-popup-and-focus-field`, in-game failure
  R03-28 (no pickup popup for the Mora a rank 60 exp grant converts): no server change. Official
  3.4's GM item grant (`PlayerGmComp`, `ACTION_REASON_GM`) runs `addItemBatch`, where
  `internalCheckAndModifyOverflowedExp` adds the converted Mora with `OVERFLOW_TRANSFORM` into the
  same result list and `triggerItemAddEvent` sends one `ItemAddHintNotify` with it in
  `overflow_transformed_item_list` and merged into `item_list` (not new), reason 38, after the
  Mora prop; the 102 line is left out once all of it spilled. Open Shen sends exactly that
  (`adventure_exp_at_rank_sixty_is_granted_as_mora_by_overflow_transform`,
  `an_overflow_transform_is_hinted_apart_and_merged_into_the_item_list`,
  `currency_props_precede_the_store_change_and_the_hint`). The 7.2 client shows no popup for a
  plain GM `give 202 1000` either, while a quest reward's Mora shows, so ACC-76's check now
  grants the exp through world quest 21023's reward (100 exp, 4000 Mora). Not run.
- [11-26-2026] (05:09:42) on `fix/player-core-overflow-mora-popup`, in-game failure L15-5 (ACC-76
  rerun: world quest 21023's reward at rank 60 shows only the 20 Primogems, no Mora): the hint
  matched official 3.4's shape (reason 2, Mora 5000 in `item_list` with the 1000 converted merged
  in, 1000 in `overflow_transformed_item_list`), but official's `ParentQuest::finish` also sets
  the reason's `quest_id` to the parent, which the hint carries; Open Shen sent 0.
  `ActionReason` now has `quest_id` (0 by default), `grant` passes it to the hint and the quest
  reward sets the parent (`the_reward_hint_names_its_parent_quest`, seen failing first).
  Client side, static only: the 7.2 hint handler walks `item_list` alone (never the overflow
  list), runs the same per-item filter for Primogem and Mora (both `MATERIAL_ADSORBATE`) and
  queues every surviving line of a reason 2 or 38 hint for the Obtained popup, so nothing read
  statically drops the Mora; the handler and its filter have hotfix hooks, so a patched method
  or the popup itself is left. The v72 mapping matches the 7.2 layout for every mapped field;
  four bools (7, 12, 13, 14; 7 hides the popup) and `ItemHint` field 5 stay unmapped. Rerun
  ACC-76; if the Mora still misses, trace the popup's list at runtime (client recovery). Not run.
- [11-26-2026] (19:23:13) On `feat/feature-widget-build-recovered-fields` (069's
  `IMPROVE_TPS_STAMINA`, FEA-143): `PlayerProp` gains `MaxTpsStamina` (10080) and
  `CurPersistTpsStamina` (10081), recovered from the 7.2 client, both `Basic` and paired like the
  dive stamina (current capped at its max), bounded 0 to 40000 (the 7.2
  `CONST_VALUE_TPS_STAMINA_LIMIT` 200 plus `CONST_VALUE_TPS_EXTRA_STAMINA_LIMIT[0]` 200).
  `StaminaRules::tps` reads the first; every load that lacks the props sets both to it. Tests
  `a_first_login_starts_tps_stamina_full_at_its_base_limit` and
  `the_tps_stamina_bound_is_the_7_2_tps_limit_plus_its_extra`, seen failing first.
- [11-26-2026] (19:08:21) On `feat/world-apply-human-answers-20261126`: world level 9 opens at
  adventure rank 58 with quest 25015 done (human answer 2026-11-26): `level_limits` checks the
  next lock row below the band's cap when that row keeps the cap. Test
  `the_7_2_world_level_nine_row_opens_at_rank_fifty_eight` (rank 57 stays at world level 8, 58
  and 60 reach 9, 58 without the quest stays at 8), seen failing first.
- [11-27-2026] (04:13:25) `fix/player-core-profile-picture-and-namecard`, from in-game report
  lead20 09:04 (ACC-59, ACC-56). ACC-59: after Barbara's outfit change the head image went out
  as avatar 10000014, costume 201401, picture 400, and the 7.2 profile kept drawing picture 400.
  Decided (assumed): the outfit leaves `picture_id`; the costume's picture (401, `ByCostume` of
  201401) is chosen on the picture page. The server already unlocks it when the costume is owned
  (`unlock_costume` and the `Login` repair) and lists it in `GetProfilePictureDataRsp`'s special
  list, the only picture list 7.2 asks for; no code change. Test
  `a_costume_change_leaves_the_worn_picture_alone` pins it (passes as built). ACC-56: official
  3.4 sends `UnlockNameCardNotify` from `internalUseItem` and hints an auto-used item only when
  its row sets `isForceGetHint`, which every name card does; a console `give` and a real grant
  (mail, friendship reward) take the same `addItemBatch` and `grant` path, differing only in the
  reason. Every name card row also sets `noFirstGetHint` (297 of 298 in 7.2, all in 3.4), and the
  7.2 client showed no popup for a GM Mora grant either (ACC-76 above), so the check now claims
  the card from a mail and expects no first-get popup. Both checks reworded, not run.
- [11-28-2026] (08:31:42) Coverage sweep of the 18 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`). No item is a GAP, so no code changed.
  - STALE, the 17 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-22 to ACC-259, where their state lives (most are ticked there). The world
    level copy no longer waits on the protocol repository: `AdjustWorldLevelReq` is mapped and
    ACC-78's check is ticked; the profile picture item copy names 320001, ACC-58's ticked check
    uses 320002. The list now names the catalogue features.
  - DONE, the in-game items are recorded in `docs/CATALOGUE.md`; "run the full gate" is STALE
    and dropped: every branch runs it before it merges.
- [11-29-2026] (12:41:30) On `feat/game-console-daily-refresh`: `daily::force_refresh`, the
  console's `daily refresh` (034), runs `refresh`'s roll over with `boundaries` 1 and saves now's
  boundary over a later one, then sends what `on_boundary` sends and runs the audit auto pass.
  The later clock rule is unchanged: a login or the boundary timer still holds a later saved
  boundary; only an operator's command clears it. `on_boundary` shares the new `roll_over` and
  `announce_refresh` with it. Test
  `a_forced_refresh_pulls_a_later_saved_boundary_back_and_refreshes_once`, seen failing first.
  In-game check under ACC-294, not run.
- [11-30-2026] (05:19:59) `feat/account-items-mail` (FEA-77): `basic/birthday.rs` sends the
  birthday mail as official `tryGrantBirthdayBenefit` (065 System mails); `BirthdayBenefit`, the
  calendar year last mailed, saves in `BasicCompBin.birthday_benefit_year` (20, lock blessed), and
  `daily.rs` gains `local_date`, the local calendar date at midnight.
- [12-04-2026] (09:20:00) `fix/player-core-paimon-menu-shop`, client recovery (7.2 client, static):
  the Paimon menu's Shop entry (entry type 10, the mall) shows only with open state 1
  (`OPEN_STATE_PAIMON`, which every menu entry caches) and 900 (`OPEN_STATE_SHOP_TYPE_MALL`) both
  open, the mall function not forbidden by the region and the player not in a special scene. 900
  opens on quest 2010001 (accepted when 35801 finishes, finished by talk 35801) and 1 only from
  35311's finish exec `SET_OPEN_STATE 1 1`; row 1 allows a client open, but no 7.2 client sent one
  in the test logs. The server already does both, so no code change: the fresh test accounts had
  neither quest done, and the lane set 900 without 1. Two in-game checks under ACC-70, not run.
- [12-04-2026] (09:30:00) Lane A9's "total_tick_time went back about 130 s across a relog"
  (CMB-143): the trace shows it did not. The relog's `PlayerLoginRsp.total_tick_time` was 802.39,
  the last ping's value, and the next ping read 804.85. The 964.28 `penalty_finish_time` it was set
  against counts the player clock, as official `Avatar::getPlayerTime`: `player_time` was 934.28 s
  at the meal while the client's tick time had stalled near 793 for almost two minutes with the
  player clock running. No code change; an unticked check under ACC-15.
- [12-05-2026] (10:11:48) `fix/account-login-release-audit`, review fixes: a new account no longer
  counts as one crossed boundary. Official `Player::login` runs the login daily refresh only for a
  player neither new nor relogging, and `onFirstLogin` sets `last_daily_refresh_time_` to now, so
  `refresh` now stamps a never-passed boundary with now's and sets the audit month, with no
  `DailyRefresh` and no `FirstLoginToday`. The two `FirstLoginToday` readers (h5 activity,
  investigations) only mark that login refresh as queued, so with none they mark nothing.
  `is_first_login_today` still reads the login times and is true on a first login. Test
  `a_new_account_skips_the_login_refresh_but_stamps_today`, seen failing first. Not changed:
  `stamp_login` keeps `cur` at the later of the saved login and now, where official sets now; the
  later clock rule above (q151) needs it, or a login watcher counts a shifted day twice.
- [12-05-2026] (055 knock-on, B-57): `MusicGameBookCoin` (10058, the 7.1 client's
  `PROP_PLAYER_MUSIC_GAME_BOOK_COIN`, after its `PROP_IS_ONLY_MP_WITH_PLATFORM_PLAYER` 10057) is a
  `Currency` prop, the music game book coin 207 of 055's material map.
- [12-05-2026] (055 knock-on, review fixes): the 7.2 client's `PropType` values (not their
  declaration order) confirm `MusicGameBookCoin` at 10058. `BeyondCostumeTransCoin` (10061),
  `BeyondCostumeGachaCoin` (10065) and their wait-sub props (10062, 10066) are `Currency` props:
  055's coins 234 and 232 and what is owed of them.
- [12-05-2026] (055 knock-on, open question 1): `RoleCombatCoin` (10053) is a `Currency` prop,
  the pose shop coin 206 of 055's material map; the Theater's run coin no longer writes it (082
  open question 5). A save still holding 10053 has it dropped at load, as every `Currency` prop.
- [12-07-2026] (19:52:20) On `feat/game-answered-gameplay-decisions-2`: the hold rule (q151) is
  the human's ruling (11-28-2026), everywhere. Rechecked: no `on_later_day` or `boundaries_since`
  is left, so every daily and weekly stamp already holds and no code changed.
- [01-01-2027] `fix/player-core-seen-red-points`, seen red points (ACC-413, design), from a static
  reading of the 7.3 client:
  - Event 5338's dot is red points 509004 and 509005 of `ServerRedPointIdExcelConfigData`, shown
    while their bit is unset (0x14E973180). The bits come from cmd 7248 (0x148006B20), and the
    function that marks one returns at once until the first 7248 arrived (0x1480061E0).
  - A mark sends the changed word whole (0x148005790) in cmd 2782. On its first 7248 the client
    also merges the bits it kept locally. A 7248 whose version is not the client's own makes it
    send 2782 with its version alone (0x148005CF0), so the server keeps and echoes the version.
  - A short or empty list is safe: the client clears its words and copies what it got.
  - `SeenRedPoints` (words, version) is saved in `player-core/basic`. It belongs to the player, as
    the table's 871 rows cover more than activities. The server reads none of the bits.
  - Tests: the empty first login, a mark across a relog, a word replaced, the version kept, forged
    indexes dropped, the wire numbers on 7.2 and 7.3. In-game: ACC-413.
