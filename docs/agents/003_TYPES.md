# Human - Types

"World / player / features"

"One entity, components from both sides"

"Permissions on accounts + API tokens"

"Ticket + first-packet fallback, mixed worlds allowed"

"7.2: add V72 first"

- Entity id layout: "The entity ID bitshift is 27 for 7.2. This bitshift changes between versions,
  so it has to be defined in the protocol."
- Entity ids across versions: "Whenever a packet goes to write the ID to a message, it should call
  some kind of entity ID getter which will appropriately shift the ID to the correct version."

---

# Agent - Types

## Scope

Builds `crates/open-shen-types`, the bottom of the dependency graph: id newtypes, the
version-neutral entity id and its conversion to a client layout, `Vec2` and `Vec3`, the shared
enums the excel data and the wire both name (`FightProp`, `ElementType`, `WeaponType`, `ItemType`,
`SceneType`, `LifeState`, `PlayerDieType`, `EntityCategory`), `Retcode`, the session values every layer passes around (`ClientSeq`,
`CloseReason`), `UnixMillis`, the region `TimeZone`, `ItemCount`, `PermissionSet`, and the serde
policy for all of them.

Left to other plans: `ServerId`, `Region`, `Incarnation` (011_TRANSPORT_BROKER); `SessionId`,
`SessionKey` (013_TRANSPORT_TUNNEL); `Version`, `MessageKind`, `CmdId` (006, 007, 008); each
client version's entity id layout: shift, index width and client mark (008_PROTO_REPO's
manifest) and the generated code that applies them at the gate (007_PROTOBUF_COMPILER); entity id
allocation, wrap and reuse inside a scene (039_WORLD_SCENE_CORE); guid sequence allocation per
player (054_PLAYER_BASIC); formulas over fight props (042_WORLD_COMBAT_PROPS); table rows that use
these types (017_RESOURCES_TABLES); the permission node names each command or admin operation
requires (034_GAME_COMMANDS, 035_ADMIN).

## Depends on

- Nothing in the workspace (001 section 2).
- External: `serde` 1.0 with `derive`, optional behind the `serde` feature (017 enables it);
  `thiserror` 2.0; `jiff` 0.2 with default features off and `std` plus `tzdb-bundle-always`, so
  the tz database is compiled in and the host's zoneinfo is never read (054's region time zone).
- Dev only: `open-shen-proto` (the retcode pin test, no version features), `serde_json`.
- Reconciliations this plan asks of others, all name-preserving:
  - 013_TRANSPORT_TUNNEL: `ClientSeq` and `CloseReason` move here; `tunnel/ids.rs` keeps the
    names with `pub use open_shen_types::{ClientSeq, CloseReason};`. `CloseReason` gains the
    codes 013 left out; every value 013 lists is unchanged. The KCP crate (005) needs the enum
    and may not depend on transport, which is why it lives here.
  - 032_GAME_SEAM says `Vector3`; the name is `Vec3`, as 017 and 019 assume.
  - 020_ECS_CORE describes the runtime entity id as `type << 24 | seq` and gives it to 039. The
    type is `EntityId` here, version-neutral with the category at bit 27; 039 still owns
    allocation.

## Design

### Module layout

```
crates/open-shen-types/
  Cargo.toml            [features] serde = ["dep:serde"]
  src/lib.rs            re-exports only
  src/macros.rs         id! and code_enum!, crate-private
  src/ids.rs            Uid, AccountId, Guid, PeerId and the config id newtypes, AbilityHash
  src/entity.rs         EntityId, EntityCategory, EntityIdError
  src/math.rs           Vec2, Vec3
  src/time.rs           UnixMillis, TimeZone, UnknownTimeZone
  src/item.rs           ItemCount
  src/fight_prop.rs     FightProp
  src/enums.rs          ElementType, WeaponType, ItemType, SceneType, LifeState, PlayerDieType
  src/retcode.rs        Retcode
  src/session.rs        ClientSeq, CloseReason
  src/permission.rs     PermissionNode, PermissionSet, PermissionError
  tests/retcode_matches_protocol.rs
```

### Id newtypes

One macro, so every id has the same derives and conversions (agent):

```rust
macro_rules! id {
    ($(#[$meta:meta])* $name:ident($inner:ty)) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[cfg_attr(feature = "serde", serde(transparent))]
        pub struct $name(pub $inner);
        // plus Display (the bare number), From<$inner> for $name, From<$name> for $inner
    };
}
```

The field is public (agent): ids are values decoded from data and the wire. Validation (non-zero,
exists in a table) happens where a value enters, per `rust.md`'s trust boundary rule. `Default` is
the 0 value because 017's rows use `#[serde(default)]`; absence is `Option<Id>`, never 0, in every
API.

| Type | Inner | Meaning |
|---|---|---|
| `Uid` | `u32` | Player id, allocated by dbgate from `first_uid` (014) |
| `AccountId` | `u32` | sdk account (014, 023) |
| `Guid` | `u64` | Owned object id, `uid << 32 \| seq` |
| `PeerId` | `u32` | Co-op seat in one world, 1 to 4 |
| `AvatarId`, `ItemId`, `MonsterId`, `GadgetId`, `NpcId` | `u32` | Excel ids (`ItemId`: any item) |
| `SceneId`, `BlockId`, `GroupId`, `DungeonId` | `u32` | Scene structure ids |
| `ConfigId` | `u32` | Unique inside one group only |
| `PointId` | `u32` | Unique inside one scene only |
| `QuestId`, `MainQuestId`, `ChapterId`, `TalkId` | `u32` | Quest ids (`ChapterId`: quest chapter) |
| `SkillDepotId`, `SkillId` | `u32` | Avatar skills |
| `DropId`, `RewardId` | `u32` | Drop and reward tables (017) |
| `AbilityHash` | `u32` | Hash of an ability or modifier name |

```rust
impl Guid {
    pub const fn new(owner: Uid, seq: u32) -> Self;   // (owner.0 as u64) << 32 | seq as u64
    pub const fn owner(self) -> Uid;
    pub const fn seq(self) -> u32;
}

impl AbilityHash {
    /// The client's name hash: h = h * 131 + byte, wrapping, over the UTF-8 bytes.
    pub const fn of(name: &str) -> Self;
}
```

`Guid` follows the official and Grasscutter layout (owner uid in the high word). `AbilityHash::of`
is Grasscutter's `Utils.abilityHash`; ability names are ASCII, so bytes and chars agree.

### Entity ids

The client derives an entity's category from its runtime id, and the bit the category starts at
changes between client versions (human). So logic never sees a client layout:

- `EntityId` is version-neutral: a category and an index, packed as `category << 27 | index`.
  Base messages carry this neutral value. 27 (agent) leaves every index a 7.2 client can put into
  an id it creates itself (048) intact, and 5 category bits hold every `ProtEntityType` code.
- Each client version's shift is a constant of the protocol repository: `entity_id_shift` on its
  `[[version]]` entry in `protocol.toml` (008). 7.2's is 27 (human). This crate holds no
  per-version value.
- The base schema marks every entity id field with a field option (008), and 007 emits the
  conversion in each version's serializer: encode is `to_wire(shift)`, decode `from_wire(shift)`.
  Every id a packet writes goes through that per-version getter (human), and the gate is the only
  place a client layout exists.
- Players on versions with different layouts share a world: each receiver's serializer writes the
  id in its own layout. Nothing requires the enabled versions to agree.
- Ids inside invoke payload bytes are converted the same way wherever 007 maps the payload type.
  An unmapped entry keeps the sender's raw bytes and reaches only receivers on the sender's
  version (007), which share its layout.
- 039 allocates indexes at or below `open_shen_proto::ENTITY_MAX_INDEX` (008): the largest index
  every manifest version can carry, taken over every version, enabled or not, since game crates
  enable no versions, and kept below the client mark. 007 derives it from the smallest
  `entity_index_bits`; it is `0x1F_FFFF` today, from the narrowest layout (21 index bits).
- The generated encoder never fails and never truncates: a neutral id that does not fit a
  receiver's layout would name another entity there, so it is left out and counted (007). The
  generated decoder fails a message with `DecodeError::InvalidEntityId` only when the wire
  category exceeds 31.
- A client marks the ids it allocates itself with a non-zero peer field in the index. The
  version's `client_entity_mark` (008) is an any-bit mask over that field: an id is
  client-allocated when its index sets at least one mask bit (human: "PEER NON-ZERO via per-version
  any-bit mask in 003/008 (7.2: 0x7E00000), as official"). The index passes the gate's conversion
  unchanged, so the neutral id keeps the peer, and every non-zero mask in the manifest is equal.
  `is_client_allocated` tests for it given the sender version's mark,
  `open_shen_proto::client_entity_mark(name)`, with `ENTITY_CLIENT_MARK` as the fallback for a
  sender of unknown version (048); with a zero mask nothing counts as client-allocated. 3.4 puts its peer above its 24-bit layout
  (`entity_id >> 29`); the 7.2 client allocates `category << 27 | peer << 21 | 0x100000 | sequence`
  (048), so its mask is 0x7E00000, the six peer bits.
- Lua holds the neutral value as an integer (019, 053): `i64::from(id)` and `EntityId::try_from`
  round-trip it, so the per-version layout exists only in the gate's serializer.

Layouts on record:

| Source | Layout | Index bits |
|---|---|---|
| hk4e-sources 3.4, `EntityUtils::getEntityId` | `category << 24 \| index` | 24 |
| 7.2 (human); AstaPS `ENTITY_ID_BIT_SHIFT`, which also gives 21 for 7.1 | `category << 27 \| index` | 27 |
| Community research outside the allowed list, 7.1 | `peer << 26 \| category << 21 \| index` | 21 |
| Starlight (kitkat-multiverse), 7.0, `World::NextEntityId` | `category << 21 \| index` | 21 |

The manifest describes a layout by `entity_id_shift`, `entity_index_bits` and
`client_entity_mark` (008), not the shift alone. A version with the peer layout needs that entry
extended before it is enabled; 7.2 does not.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EntityCategory {                 // ProtEntityType numbers
    Avatar = 1, Monster = 2, Npc = 3, Gadget = 4, Region = 5, Weapon = 6, Weather = 7,
    Scene = 8, Team = 9, MassiveEntity = 10, MpLevel = 11, PlayTeamEntity = 12, EyePoint = 13,
}

impl EntityCategory {
    pub const fn code(self) -> u8;
    pub const fn from_code(code: u8) -> Option<Self>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(transparent))]
pub struct EntityId(u32);

impl EntityId {
    /// Neutral layout only; client layouts come from the protocol repository's manifest.
    pub const NEUTRAL_SHIFT: u32 = 27;
    pub const MAX_INDEX: u32 = (1 << Self::NEUTRAL_SHIFT) - 1;

    pub const fn new(category: EntityCategory, index: u32) -> Result<Self, EntityIdError>;
    /// Neutral values as base messages carry them; `category` tells whether they make sense.
    pub const fn from_raw(raw: u32) -> Self;
    pub const fn raw(self) -> u32;
    pub const fn category(self) -> Option<EntityCategory>;
    pub const fn index(self) -> u32;
    /// `category << shift | index`; None when the index or category does not fit that layout.
    pub const fn to_wire(self, shift: u32) -> Option<u32>;
    /// The inverse; None when the category exceeds 31 or the index exceeds MAX_INDEX.
    pub const fn from_wire(wire: u32, shift: u32) -> Option<Self>;
    /// `index & mark != 0`; `mark` is a version's `client_entity_mark`, an any-bit mask.
    pub const fn is_client_allocated(self, mark: u32) -> bool;
}

impl From<EntityId> for i64 { /* raw() zero-extended: always 0..=u32::MAX */ }
impl TryFrom<i64> for EntityId { type Error = std::num::TryFromIntError; /* u32, then from_raw */ }

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EntityIdError {
    #[error("entity index 0 is reserved")]
    ZeroIndex,
    #[error("entity index {0} exceeds {max}", max = EntityId::MAX_INDEX)]
    IndexTooLarge(u32),
}
```

`to_wire` and `from_wire` are the reference for the arithmetic 007 emits through 006's
`entity_id` module. Both are pinned to the same golden values here, in 006's tests and in 008's
(`(Avatar, 1)` is `0x0800_0001` at shift 27 and `0x0020_0001` at shift 21), so neither crate
depends on the other for it. A wire id whose decode
returns None fails the message's decode like any malformed field (026 counts it).

### Math

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct Vec3 { pub x: f32, pub y: f32, pub z: f32 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct Vec2 { pub x: f32, pub y: f32 }

impl Vec3 {
    pub const ZERO: Self;
    pub const fn new(x: f32, y: f32, z: f32) -> Self;
    pub fn length(self) -> f32;
    pub fn distance(self, other: Self) -> f32;
    pub fn distance_squared(self, other: Self) -> f32;
    pub const fn xz(self) -> Vec2;        // ground plane, what block rects and areas use
}
// Add, Sub, Neg, Mul<f32> and Div<f32> for both; Vec2 mirrors length and distance.
```

Rotations are Euler angles in degrees held in a `Vec3`, as the client sends them (agent: no
quaternion type until a plan needs one). `serde(default)` is what lets BinOutput omit zero axes
(017). No `Eq` or `Hash`: they are floats. Conversion to and from the protocol `Vector` lives in
`open-shen-ecs`, which sees both crates.

### Time and items

```rust
/// Wall-clock milliseconds since the Unix epoch, as saves and the wire carry them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(transparent))]
pub struct UnixMillis(pub u64);

impl UnixMillis {
    pub fn now() -> Self;                                   // SystemTime, clamps before 1970 to 0
    pub const fn saturating_add(self, duration: Duration) -> Self;
    pub const fn saturating_since(self, earlier: Self) -> Duration;
    pub const fn as_secs(self) -> u64;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ItemCount { pub item: ItemId, pub count: u32 }
```

`TimeZone` is the region's IANA zone (054's `[game.daily] timezone`). Every day and week boundary
goes through it, at the offset in force at the instant asked about, so a DST zone keeps its 04:00
local reset across both changes. Local readings are wall clock milliseconds since 1970-01-01
00:00 local.

```rust
/// `Copy` over a leaked `&'static jiff::tz::TimeZone`; config parses it once per process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize), serde(try_from = "String"))]
pub struct TimeZone(&'static jiff::tz::TimeZone);   // Default: UTC

#[derive(Debug, thiserror::Error)]
pub struct UnknownTimeZone(pub String);             // FromStr and TryFrom<String> refuse with it

impl TimeZone {
    pub fn to_local(self, at: UnixMillis) -> i64;
    /// A skipped hour reads as after the jump, a repeated one as its first pass, before 1970 as 0.
    pub fn from_local(self, local: i64) -> UnixMillis;
    /// Local days since the epoch, each turning `day_start_ms` past local midnight.
    pub fn local_day(self, at: UnixMillis, day_start_ms: i64) -> i64;
    pub fn week_day(self, at: UnixMillis, day_start_ms: i64) -> u32;   // Monday 1 to Sunday 7
    pub fn monday(self, at: UnixMillis, day_start_ms: i64) -> i64;     // local day opening the week
    pub fn day_start(self, day: i64, day_start_ms: i64) -> UnixMillis;
}
```

### Shared enums

Every shared enum has three spellings that must agree: a Rust variant, the client's numeric code,
and the excel string. One table per enum generates all three (agent):

```rust
code_enum! {
    /// Fight property; codes match the client's FightPropType.
    pub enum FightProp: u32 {
        None = 0 => "FIGHT_PROP_NONE",
        BaseHp = 1 => "FIGHT_PROP_BASE_HP",
        Hp = 2 => "FIGHT_PROP_HP",
        HpPercent = 3 => "FIGHT_PROP_HP_PERCENT",
        // ... every entry of Grasscutter's FightProperty, in code order
        CurHp = 1010 => "FIGHT_PROP_CUR_HP",
        MaxHp = 2000 => "FIGHT_PROP_MAX_HP",
        CurHpDebts = 2004 => "FIGHT_PROP_CUR_HP_DEBTS",
        CurHpPaidDebts = 2005 => "FIGHT_PROP_CUR_HP_PAID_DEBTS",
    }
}
```

The macro emits the enum plus an `Unknown` variant, and:

```rust
impl FightProp {
    pub const ALL: &'static [Self];                     // known variants, code order
    pub const fn code(self) -> u32;                     // Unknown encodes as the 0 value
    pub const fn from_code(code: u32) -> Option<Self>;  // never returns Unknown
    pub const fn excel_name(self) -> &'static str;      // Unknown is "UNKNOWN"
    pub fn from_excel_name(name: &str) -> Self;         // unmatched strings become Unknown
}
// serde (feature): Deserialize from the excel string via from_excel_name, Serialize to it.
```

`Unknown` is 017's contract: a new client string never fails a pack load (017 rule 5). It encodes
as the enum's 0 value (`FIGHT_PROP_NONE`, `LIFE_NONE`), which the client ignores (agent).

Codes and the 7.2 excel strings (animegamedata2 `ExcelBinOutput`) per enum:

- `FightProp`: codes from Grasscutter `game/props/FightProperty.java`; strings `FIGHT_PROP_*`.
  7.2 also uses `FIGHT_PROP_HP_PERCENT_A`, `ATTACK_PERCENT_A`, `DEFENSE_PERCENT_A` and
  `ELEMENT_ADD_HURT`, which Grasscutter lacks. The HP debt props `CurHpDebts` 2004 and
  `CurHpPaidDebts` 2005 (042, 043) are not in Grasscutter either; their codes come from Starlight
  (kitkat-multiverse) `Game/Starlight.Game.Resources/FightProperty.cs`.
- `ElementType`: Grasscutter `ElementType.java` (None 0, Fire 1, Water 2, Grass 3, Electric 4,
  Ice 5, Frozen 6, Wind 7, Rock 8, AntiFire 9); strings `Fire`, `Water`, `Grass`, `Electric`,
  `Ice`, `Wind`, `Rock`.
- `WeaponType`: Grasscutter `WeaponType.java` (sword 1 to pole 13); strings
  `WEAPON_SWORD_ONE_HAND`, `WEAPON_CLAYMORE`, `WEAPON_POLE`, `WEAPON_BOW`, `WEAPON_CATALYST`,
  `WEAPON_CROSSBOW`.
- `ItemType`: official `ITEM_NONE` 0 to `ITEM_FURNITURE` 6; strings `ITEM_VIRTUAL`,
  `ITEM_MATERIAL`, `ITEM_RELIQUARY`, `ITEM_WEAPON`, `ITEM_DISPLAY`, `ITEM_FURNITURE`.
- `SceneType`: Grasscutter `SceneType.java` (world 1 to activity 6); strings `SCENE_WORLD`,
  `SCENE_DUNGEON`, `SCENE_ROOM`, `SCENE_HOME_WORLD`, `SCENE_HOME_ROOM`.
- `LifeState`: Grasscutter `LifeState.java` (none 0, alive 1, dead 2, revive 3); strings
  `LIFE_NONE`, `LIFE_ALIVE`, `LIFE_DEAD`, `LIFE_REVIVE`.
- `PlayerDieType` (041's `TeamDeath`, 043's death events): Starlight-Protocol `define.proto`
  `PlayerDieType` (none 0, kill by monster 1, kill by gear 2, fall 3, drawn 4, abyss 5, GM 6,
  climate cold 7, storm lighting 8); strings `PLAYER_DIE_NONE`, `PLAYER_DIE_KILL_BY_MONSTER`,
  `PLAYER_DIE_KILL_BY_GEAR`, `PLAYER_DIE_FALL`, `PLAYER_DIE_DRAWN`, `PLAYER_DIE_ABYSS`,
  `PLAYER_DIE_GM`, `PLAYER_DIE_CLIMATE_COLD`, `PLAYER_DIE_STORM_LIGHTING` (the 7.2 excel data
  uses codes 1 to 5).

The four `FIGHT_PROP_*_A` style names and the 7.2 strings `ITEM_BEYOND_MATERIAL`,
`ITEM_BEYOND_HALL_FACILITY`, `SCENE_HALL_WORLD`, `SCENE_BEYOND_EDIT`,
`PLAYER_DIE_DIRTY_WATER_EROSION` and `PLAYER_DIE_LIQUID_PHLOGISTON` have no known numeric code.
They stay `Unknown` until 009_PROTO_V72 or the 7.2 client gives a code; a plan that needs one is
blocked on that, not on a guess.

### Retcode

```rust
/// Client-visible result code; numbers come from retcode.proto in open-shen-proto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(transparent))]
pub struct Retcode(pub i32);

retcodes! {
    SUCC = 0, FAIL = -1, SVR_ERROR = 1, UNKNOWN_ERROR = 2, FREQUENT = 3, NOT_FOUND_CONFIG = 5,
    SYSTEM_BUSY = 6, FORBIDDEN = 8, STOP_REGISTER = 10, STOP_SERVER = 11,
    ACCOUNT_VEIRFY_ERROR = 12, ACCOUNT_FREEZE = 13, REPEAT_LOGIN = 14, CLIENT_VERSION_ERROR = 15,
    TOKEN_ERROR = 16, ACCOUNT_NOT_EXIST = 17, WAIT_OTHER_LOGIN = 18, ANOTHER_LOGIN = 19,
    CLIENT_FORCE_UPDATE = 20, BLACK_UID = 21, LOGIN_DB_FAIL = 22, LOGIN_INIT_FAIL = 23,
    TOKEN_PARAM_ERROR = 35, CAN_NOT_FIND_AVATAR = 104, DUPLICATE_AVATAR = 106,
    PLAYER_LEVEL_LESS_THAN = 117, PLAYER_NOT_ONLINE = 140, OPEN_STATE_NOT_OPEN = 141,
    FEATURE_CLOSED = 142,
    ITEM_IN_COOLDOWN = 608, RECIPE_LOCKED = 612, FORGE_POINT_NOT_ENOUGH = 674,
    MP_NOT_IN_MY_WORLD = 1201, MP_IN_MP_MODE = 1202, MP_WORLD_IS_FULL = 1208,
    MP_PLAYER_NOT_ALLOW_ENTER = 1209, MP_OWNER_NOT_ENTER = 1212, MP_ALLOW_ENTER_PLAYER_FULL = 1213,
    MP_TARGET_ENTERING_OTHER = 1215, MP_OTHER_ENTERING = 1216, MP_OPEN_STATE_FAIL = 1223,
    MP_PLAYER_IN_BLACKLIST = 1224, MP_QUIT_MP_INVALID = 1230, MP_PLAYER_IN_DUNGEON = 1236,
    TOWER_NOT_OPEN = 1521, TOWER_TEAM_NUM_ERROR = 1525, TOWER_FLOOR_NOT_OPEN = 1526,
    TOWER_NO_FLOOR_STAR_RECORD = 1527, NOT_IN_TOWER_LEVEL = 1530,
    TOWER_PREV_FLOOR_NOT_FINISH = 1532, TOWER_STAR_NOT_ENOUGH = 1533, MATCH_ALREADY_IN_MATCH = 1562,
    RPIVATE_CHAT_INVALID_CONTENT_TYPE = 8901, PRIVATE_CHAT_TARGET_IS_NOT_FRIEND = 8902,
    PRIVATE_CHAT_CONTENT_NOT_SUPPORTED = 8903, PRIVATE_CHAT_CONTENT_TOO_LONG = 8904,
    PRIVATE_CHAT_READ_NOT_FRIEND = 8907,
    HOME_TARGE_PLAYER_HAS_NO_HOME = 9703, HOME_HOME_REFUSE_GUEST_ENTER = 9717,
    HOME_OWNER_OFFLINE = 9719, UGC_NOT_OPEN = 11158, GCG_MATCH_IN_PUNISH = 12115,
    GCG_BAN_MATCH = 12147,
}

impl Retcode {
    pub const KNOWN: &'static [(&'static str, Retcode)];   // emitted by retcodes!
    pub const fn is_success(self) -> bool;
}
```

Source (human: a hand-kept subset pinned by a test): the 1 809 values live in the base
`retcode.proto` (008), which this crate does not depend on outside its tests. Names are the proto names without `RETCODE_`, spelled exactly as the generated
`open_shen_proto::game::Retcode` constants, typos included (`ACCOUNT_VEIRFY_ERROR`). Each plan adds
the codes it uses to this list in its first task; the pin test catches a misspelling.
`CLIENT_FORCE_UPDATE` is listed now because 025 needs it at M1. The codes 027 (`TOKEN_PARAM_ERROR`),
033 (`MP_*`, `HOME_*`), 066 (the private chat codes) and 068 to 074 name are listed too; every other plan adds its codes in its
first task. Numbers are Starlight-Protocol `retcode.proto`'s.
`tests/retcode_matches_protocol.rs` asserts, for every `KNOWN` entry,
`game::Retcode(code.0).name() == Some(name)`. A newtype rather than an enum because the client
accepts any number and a broker reply may carry one this build does not list.

### Session values

```rust
/// The client's client_sequence_id; a response echoes its request's. 0 = none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClientSeq(pub u32);

impl ClientSeq { pub const NONE: Self = Self(0); }

/// Disconnect reason codes the client understands (official ENET_* numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CloseReason {
    Timeout = 0, ClientClose = 1, ClientRebindFail = 2, ClientShutdown = 3, ServerRelogin = 4,
    ServerKick = 5, ServerShutdown = 6, NotFoundSession = 7, LoginUnfinished = 8,
    PacketFreqTooHigh = 9, PingTimeout = 10, TransferFailed = 11, ServerKillClient = 12,
    CheckMoveSpeed = 13, AccountPasswordChange = 14, SecurityKick = 15, LuaShellTimeout = 16,
    SdkFailKick = 17, PacketCostTime = 18, PacketUnionFreq = 19, WaitSndMax = 20,
    AccountTypeBlockLogin = 21,
}

impl CloseReason {
    pub const fn code(self) -> u32;
    pub const fn from_code(code: u32) -> Option<Self>;
}
```

Values: hk4e-sources `hk4e_proto/src/define.pb.h` and Starlight `Libraries/Starlight.Kcp/
Handshake.cs`, which agree.

### Permissions

The model follows Grasscutter's permission nodes (agent), plus negated nodes (human): dotted
lowercase words, a trailing `*` matching everything below it, `*` alone matching everything, and a
leading `-` that denies what the rest of the node matches.

```
node     = [ "-" ] pattern
pattern  = "*" | word *( "." word ) [ ".*" ]
word     = lower *( lower | digit | "_" )
limits   = 64 bytes per node (the "-" included), 64 nodes per set
```

A pattern names a set of concrete nodes: `player.kick` itself, `player.*` everything strictly
below `player`, `*` everything. `allows(required)` holds when some plain node's pattern contains
`required` and no negated node's pattern does: a negation always wins, whatever the order or
specificity. `*,-admin.*` is "everything except admin"; `-*` denies everything.

`covers` is the check behind 035's "grant only nodes you hold": every plain node of `other` must
be contained in one plain node of `self` and share no concrete node with any negated node of
`self`. Two patterns share a concrete node exactly when one contains the other. Negated nodes of
`other` only narrow it and are always covered.

```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PermissionNode(Box<str>);

impl PermissionNode {
    pub fn parse(text: &str) -> Result<Self, PermissionError>;
    pub fn as_str(&self) -> &str;                // canonical text, "-" included
    pub fn is_wildcard(&self) -> bool;
    pub fn is_negated(&self) -> bool;
    /// Pattern containment, sign ignored: `player.*` contains `player.kick` and `player.item.*`,
    /// never `player` itself.
    pub fn contains(&self, other: &PermissionNode) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionSet(BTreeSet<PermissionNode>);

impl PermissionSet {
    pub fn empty() -> Self;
    pub fn all() -> Self;                                     // { "*" }
    /// Comma separated, whitespace around nodes ignored, "" is the empty set.
    pub fn parse(text: &str) -> Result<Self, PermissionError>;
    /// Canonical form for the accounts table (014): sorted, deduplicated, ",", no spaces.
    pub fn to_db_string(&self) -> String;
    /// A wildcard or negated `required` is a caller bug and is refused.
    pub fn allows(&self, required: &PermissionNode) -> bool;
    /// Whether a holder of `self` may hand out `other` (035).
    pub fn covers(&self, other: &PermissionSet) -> bool;
    pub fn insert(&mut self, node: PermissionNode) -> Result<bool, PermissionError>;
    pub fn remove(&mut self, node: &PermissionNode) -> bool;
    pub fn iter(&self) -> impl Iterator<Item = &PermissionNode>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PermissionError {
    #[error("permission node {0:?} is not dotted lowercase words with an optional - and trailing *")]
    BadNode(String),
    #[error("permission node is {} bytes, over {}", .0.len(), PermissionNode::MAX_LEN)]
    NodeTooLong(String),
    #[error("permission set has {} nodes, over {}", .0, PermissionSet::MAX_NODES)]
    TooManyNodes(usize),
}
```

With the `serde` feature both serialize as their canonical string, so the gRPC token table in
config (035) is written `permissions = "player.*,server.announce"` or `permissions = "*,-admin.*"`.

### Serde policy

- `serde` is an optional dependency behind the feature of the same name; this crate never needs
  it itself (agent; 017 assumed the feature).
- Ids, `EntityId`, `UnixMillis` and `Retcode` are `#[serde(transparent)]` numbers.
- Shared enums are excel strings with `Unknown` for anything else; their numeric codes are for
  the wire only and never appear in serde forms.
- `Vec2` and `Vec3` are structs with `#[serde(default)]`.
- `PermissionNode` and `PermissionSet` are strings validated by `parse`; a bad value is a
  deserialize error, never silently dropped.
- `ClientSeq` and `CloseReason` derive nothing: they never appear in files.

## Persistence

None. This crate defines no saved state; 015 and the owning crates decide which of these types a
blob carries. `PermissionSet::to_db_string` is the only stored form defined here, and its format
must not change without a data migration in 014.

## Events and intents

None.

## Packets

None handled. `EntityId`, `CloseReason`, `Retcode` and the enum codes are wire values; the crates
that build packets convert them.

## Data

The enum tables are pinned against animegamedata2 7.2 `ExcelBinOutput` strings (listed above). No
resource pack table is read at runtime.

## Tests

Unit tests:

- `ids.rs`: `guid_packs_the_owner_uid_into_the_high_word`, `guid_round_trips_owner_and_seq`,
  `ability_hash_of_the_empty_name_is_zero`,
  `ability_hash_matches_the_grasscutter_formula_on_known_names` (vectors from the formula:
  `Avatar_DefaultAbility_VisionReplaceDieInvincible` is 2306062007, `Avatar_HDMesh_Controller` is
  3531639848), `ids_serialize_as_bare_numbers`.
- `entity.rs`: `entity_id_packs_the_category_at_bit_27`,
  `entity_id_round_trips_every_category`, `entity_index_zero_is_rejected`,
  `entity_index_above_the_mask_is_rejected`, `raw_id_with_an_unknown_category_reports_none`,
  `category_codes_match_prot_entity_type` (the numbers in the table above),
  `to_wire_matches_the_golden_values_at_shift_27_and_21`,
  `to_wire_refuses_an_index_the_layout_cannot_hold`,
  `from_wire_inverts_to_wire_for_every_category`, `from_wire_refuses_a_category_above_31`,
  `client_allocated_needs_any_mark_bit_in_the_index`,
  `every_7_2_peer_is_client_allocated_and_no_server_index_is`, `mark_zero_marks_nothing`,
  `entity_id_round_trips_through_i64`, `i64_outside_u32_is_refused`.
- `math.rs`: `vec3_distance_matches_the_euclidean_formula`, `vec3_xz_drops_the_height`,
  `vec3_deserializes_missing_axes_as_zero`.
- `time.rs`: `unix_millis_saturates_instead_of_wrapping`, `as_secs_truncates_the_milliseconds`,
  `utc_is_the_default_and_leaves_instants_alone`, `a_fixed_zone_reads_the_old_minus_300_offset`,
  `a_four_am_reading_keeps_its_wall_clock_across_both_dst_changes`,
  `a_skipped_hour_reads_after_the_jump_and_a_repeated_one_reads_first`,
  `a_local_day_turns_at_its_start_in_the_zone`,
  `a_day_start_stays_at_four_local_across_both_dst_changes`,
  `a_week_runs_monday_to_sunday_from_the_day_start`,
  `a_fixed_zone_counts_days_as_the_old_minus_300_offset`,
  `a_reading_before_the_epoch_clamps_to_zero`, `an_unknown_name_is_refused`.
- `fight_prop.rs` and `enums.rs`: `every_known_variant_round_trips_through_its_code`,
  `every_known_variant_round_trips_through_its_excel_name`,
  `unknown_excel_name_becomes_unknown`, `unknown_encodes_as_the_zero_code`,
  `from_code_never_returns_unknown`, `fight_prop_codes_match_grasscutter_for_hp_and_energy`
  (`BaseHp` 1, `CurFireEnergy` 1000, `CurHp` 1010, `MaxHp` 2000),
  `player_die_type_codes_match_the_protocol` (`Drawn` 4, `Abyss` 5).
- `retcode.rs`: `known_retcode_names_are_unique`, and in `tests/`:
  `every_known_retcode_matches_the_protocol_enum`.
- `session.rs`: `close_reason_codes_match_the_client_numbers` (all 22),
  `unknown_close_code_is_none`, `client_seq_default_is_none`.
- `permission.rs`: `parse_accepts_dotted_words_and_a_trailing_wildcard`,
  `parse_rejects_uppercase_empty_words_and_inner_wildcards`, `star_alone_grants_everything`,
  `trailing_wildcard_grants_descendants_but_not_the_prefix`,
  `concrete_node_grants_only_itself`, `allows_refuses_a_wildcard_or_negated_requirement`,
  `parse_accepts_a_leading_minus_and_rejects_one_elsewhere`,
  `negated_node_denies_inside_a_wildcard_grant`, `negation_wins_over_an_equal_plain_node`,
  `negated_star_denies_everything`, `contains_is_pattern_containment_ignoring_the_sign`,
  `covers_accepts_a_subset_of_the_holders_grants`,
  `covers_refuses_a_wildcard_the_holder_has_carved_out`,
  `covers_refuses_a_node_broader_than_any_the_holder_has`,
  `covers_ignores_negated_nodes_of_the_grant`,
  `db_string_is_sorted_and_deduplicated`, `db_string_round_trips_through_parse`,
  `empty_string_parses_to_the_empty_set`, `set_over_64_nodes_is_rejected`.

In-game checks live in `docs/CATALOGUE.md` (14.18 Shared types) under PLT-196 (avatar, team,
monster and gadget ids at shift 27).

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gameserver/src/entity/entity_mgr.h` (`EntityUtils::getEntityId`, `getEntityType`: 3.4 layout),
  `gameserver/src/scene/scene.cpp` (`Scene::genNewEntityId`, index rewind at `0xFFFFFE`),
  `hk4e_proto/src/define.pb.h` (`ENET_*` reasons).
- AstaPS: `src/main/java/emu/grasscutter/GameConstants.java` (`ENTITY_ID_BIT_SHIFT = 27`),
  `src/main/java/emu/grasscutter/game/world/World.java` (`getNextEntityId`),
  `src/main/java/emu/grasscutter/game/props/EntityIdType.java`. AstaPS agrees with the human's
  value for 7.2.
- Grasscutter: `src/main/java/emu/grasscutter/game/props/FightProperty.java`, `ElementType.java`,
  `WeaponType.java`, `SceneType.java`, `LifeState.java`; `src/main/java/emu/grasscutter/game/
  Account.java` (permission nodes and `permissionMatchesWildcard`);
  `src/main/java/emu/grasscutter/utils/Utils.java` (`abilityHash`).
- Starlight-Protocol: `Starlight.Protocol.Base/define.proto` (`ProtEntityType`, `PlayerDieType`),
  `Starlight.Protocol.Base/retcode.proto`.
- Starlight: `Libraries/Starlight.Kcp/Handshake.cs` (`DisconnectReason`).
- Starlight (kitkat-multiverse): `Game/Starlight.Game.World/World.cs` (`NextEntityId`, the 7.0
  `<< 21` layout), pinned by `Tests/Starlight.Tests/World/WorldTests.cs`.
- animegamedata2: `ExcelBinOutput/AvatarExcelConfigData.json`, `WeaponExcelConfigData.json`,
  `SceneExcelConfigData.json`, `AvatarSkillExcelConfigData.json`,
  `DieTypeTipsExcelConfigData.json` (the 7.2 strings).

## Tasks

- [x] Create `crates/open-shen-types` with `Cargo.toml`, `src/lib.rs` and an `INDEX.md` from the
  agent-index template in one change; add it to `[workspace.dependencies]` in sorted position.
- [x] `macros.rs` and `ids.rs`: tests with `todo!()` bodies for `Guid` and `AbilityHash`, watch
  them fail, implement; then the plain ids.
- [x] `entity.rs`: layout, wire conversion, client mark and `i64` tests first, then `EntityId`
  with `NEUTRAL_SHIFT = 27`, `to_wire`, `from_wire`, `is_client_allocated` and the `i64`
  conversions.
- [x] `math.rs` and `time.rs`, tests first.
- [x] `code_enum!` with `FightProp`, then the six enums in `enums.rs`; fill the `FightProp`
  table from Grasscutter and check every 7.2 excel string against it.
- [x] `retcode.rs` plus `tests/retcode_matches_protocol.rs` (lands once 008's crate builds).
- [x] `session.rs`; in the same change switch 013's `tunnel/ids.rs` to re-export, if 013 has
  landed (otherwise 013's task picks it up).
- [x] `permission.rs`: grammar, matching, negation and `covers` tests, then the implementation.
- [x] Serde feature tests with `serde_json`.
- [x] Record the in-game checks in `crates/open-shen-types/src/INDEX.md`; run the full gate.

## Open questions

None.

## Progress

- [11-16-2026] (05:53:04) M0 and M1 slice built on `feat/types-core`. Not built: the
  `open-shen-proto` dev-dependency and `tests/retcode_matches_protocol.rs`, which wait for 008's
  crate; `tunnel/ids.rs` re-export, since 013 has not landed. The `code_enum!` enums derive
  `Default` as their zero-code variant, which 017's `#[derive(Default)]` rows need. Beyond the
  strings listed above, 7.2 also uses `ITEM_TPS_WEAPON` (`TpsWeaponExcelConfigData`) and the
  element strings `Wood` and `Overdose` (`ElementStateExcelConfigData`); they read as `Unknown`.
- [11-16-2026] (06:03:07) Review fixes: `known_retcodes_have_distinct_numbers` guards the
  hand-kept list until the pin test lands; `#[must_use]` on `allows`, `covers`, `to_wire` and
  `from_wire`. 7.2 also uses the element string `Frozen` (`ElementStateExcelConfigData`), which
  maps to code 6.
- [11-16-2026] (06:16:59) Cross-branch review: `to_wire` and `from_wire` refuse shift 32 like 006's
  `entity_id`; `thiserror` is spelled `"2"` as on the other branches.
- [11-18-2026] (02:34:37) 039 added `IN_TRANSFER` (170), `POINT_TOO_FAR` (502),
  `ENTER_SCENE_TOKEN_INVALID` (521), `CUR_SCENE_IS_NULL` (555), `AREA_NOT_IN_SCENE` (559) and
  `INVALID_SCENE_ID` (561) to `retcodes!`; the list above does not show them. Their numbers are
  pinned by `scene_retcodes_match_the_protocol` in `open-shen-world-scene`, since
  `tests/retcode_matches_protocol.rs` does not exist.
- [11-18-2026] (20:00:35) `tests/retcode_matches_protocol.rs` landed on
  `feat/protobuf-compiler-runtime-schema`: `every_known_retcode_matches_the_protocol_enum` checks
  each `Retcode::KNOWN` name and number against `open_shen_proto::game::Retcode` (dev-dependency
  without version features), 039's scene retcodes included. Seen failing with `FAIL` set to -2.
- [11-20-2026] (13:24:34) Human answer (2026-11-20), "PEER NON-ZERO via per-version any-bit mask in
  003/008 (7.2: 0x7E00000), as official", built on `feat/proto-client-mark-any-bit`:
  `is_client_allocated` is `index & mark != 0`. Tests
  `client_allocated_needs_any_mark_bit_in_the_index` and
  `every_7_2_peer_is_client_allocated_and_no_server_index_is` (peers 1 to 63, networked or not,
  under `Gadget` and the client's category 20), both seen failing against the all-bits rule.
- [11-20-2026] (23:24:10) From 072's `feat/feature-widget-quick-use`: the widget retcodes join
  `retcodes!` in `retcode.rs`: `INVALID_SCENE_TO_USE_ANCHOR_POINT` (553), `ITEM_COUNT_IS_ZERO`
  (647), `WIDGET_ANCHOR_POINT_FULL` (675), `WIDGET_ANCHOR_POINT_NOT_FOUND` (676),
  `LUNCH_BOX_DATA_ERROR` (679), `INVALID_QUICK_USE_WIDGET` (680), `INVALID_WIDGET_MATERIAL_ID`
  (684), `WIDGET_DETECTOR_NO_HINT_TO_CLEAR` (685), `WIDGET_NOT_SET_QUICK_USE` (689),
  `WIDGET_QUICK_USE_REQ_PARAM_ERROR` (1585), `WIDGET_NOT_ACTIVE` (1587) and
  `WIDGET_SKY_CRYSTAL_NO_HINT_TO_CLEAR` (1596); the design listing above is the owner's to update.
- [11-21-2026] (02:44:33) From 068's `feat/feature-craft-social-leftovers`: the craft retcodes join
  `retcodes!` in `retcode.rs`: `RECIPE_NOT_EXIST` (611), `COMPOUND_QUEUE_FULL` (614),
  `COMPOUND_NOT_FINISH` (615), `RECIPE_NOT_AUTO_QTE` (620), `COMPOUND_BUSY_QUEUE` (621),
  `FORGE_QUEUE_FULL` (634), `FORGE_QUEUE_CAPACITY` (635), `FORGE_QUEUE_NOT_FOUND` (636),
  `FORGE_QUEUE_EMPTY` (637), `AVATAR_CAN_NOT_COOK` (666), `FORGE_WORLD_LEVEL_NOT_MATCH` (673),
  `FORGE_IS_LOCKED` (692), `COMBINE_IS_LOCKED` (693), `FORGE_OUTPUT_STACK_LIMIT` (694),
  `COMPOUND_BOOST_ITEM_NOT_EXIST` (11201) and `COMPOUND_BOOST_TARGET_NOT_EXIST` (11202); the
  design listing above is the owner's to update.
- [11-21-2026] (03:50:51) From 071's `feat/feature-match`: the match and draft retcodes join
  `retcodes!` in `retcode.rs`: `ACTIVITY_CLOSE` (860), `DUNGEON_ENTER_LEVEL_LIMIT` (1117),
  `MP_MATCH_IN_PUNISH` (1239), `MATCH_INCORRECT_SCENE` (1565), `DRAFT_HAS_ACTIVE_DRAFT` (9651),
  `DRAFT_NOT_IN_MY_WORLD` (9652), `DRAFT_PLAYER_NOT_ENOUGH` (9654), `DRAFT_INCORRECT_SCENE`
  (9655), `DRAFT_GUEST_NOT_IN_DRAFT_SCENE` (9658), `DRAFT_INVITE_OVER_TIME` (9659) and
  `DRAFT_TWICE_CONFIRM_OVER_TIMER` (9660); the design listing above is the owner's to update.
- [11-21-2026] (05:11:17) From 069's `feat/feature-exploration-handbook`: the handbook and
  reputation retcodes join `retcodes!` in `retcode.rs`: `NOT_IN_SELF_SCENE` (512),
  `INVESTIGAITON_NOT_IN_PROGRESS` (1501), `INVESTIGAITON_UNCOMPLETE` (1502),
  `INVESTIGAITON_REWARD_TAKEN` (1503), `INVESTIGAITON_TARGET_STATE_ERROR` (1504),
  `CITY_REPUTATION_NOT_OPEN` (7101), `CITY_REPUTATION_LEVEL_TAKEN` (7102),
  `CITY_REPUTATION_LEVEL_NOT_REACH` (7103), `CITY_REPUTATION_PARENT_QUEST_TAKEN` (7104),
  `CITY_REPUTATION_PARENT_QUEST_UNFINISH` (7105), `CITY_REPUTATION_ENTRANCE_NOT_OPEN` (7109),
  `CITY_REPUTATION_TAKEN_EXPLORE_REWARD` (7113) and `CITY_REPUTATION_EXPLORE_NOT_REACH` (7114); the
  design listing above is the owner's to update.
- [11-21-2026] (05:31:07) 064 added the shop and battle pass retcodes: `REWARD_HAS_TAKEN`, `HCOIN_NOT_ENOUGH`,
  `SCOIN_NOT_ENOUGH`, `GOODS_NOT_EXIST`, `GOODS_NOT_IN_TIME`, `GOODS_BUY_NUM_NOT_ENOUGH`,
  `GOODS_BUY_NUM_ERROR`, `SHOP_NOT_OPEN`, `SHOP_CONTENT_NOT_MATCH`, `SHOP_BATCH_BUY_SHOP_LIMIT`,
  `SHOP_BATCH_BUY_COUNT_LIMIT`, `GOODS_PRECONDITION_NOT_SATISFIED`, `BATTLE_PASS_NO_SCHEDULE` and
  `BATTLE_PASS_LEVEL_OVERFLOW`.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: `is_client_allocated` is now given
  the sender's version mark, `open_shen_proto::client_entity_mark(name)` (008), with
  `ENTITY_CLIENT_MARK` only as the fallback for a sender whose version is unknown.
- [11-21-2026] (22:13:37) From 054's `[game.daily] timezone` (`feat/game-region-timezone`):
  `time.rs` gains `TimeZone` and `UnknownTimeZone` over `jiff`'s bundled tz database, with
  `local_day`, `week_day`, `monday` and `day_start`, so callers stop copying day and week
  arithmetic.
- [11-23-2026] (04:56:02) From 072's `feat/feature-widget-rest`: `WIDGET_CLIENT_COLLECTOR_NEED_POINTS`
  (687), `WIDGET_CAPTURE_ANIMAL_NOT_EXIST` (1590), `WIDGET_CAPTURE_ANIMAL_DROP_BAG_LIMIT` (1591) and
  `WIDGET_CAPTURE_ANIMAL_CAN_NOT_CAPTURE` (1592) join the `retcodes!` list.
- [11-28-2026] (09:57:37) Coverage sweep of the 4 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 3 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-196, where their state lives (the spawn and chest checks are ticked there;
    none was run in this task). The list now names the catalogue feature.
  - STALE, removed: "Once 039 and 041 can spawn entities, run the entity in-game checks". Both
    have spawned entities since M1, and running a check is the catalogue's business (PLT-196),
    not a plan task.
- [11-30-2026] (05:13:31) From 072's `feat/features-misc-gaps`: the light stone retcodes join
  `retcodes!` in `retcode.rs`: `WIDGET_SKY_CRYSTAL_ALL_COLLECTED` (1593),
  `WIDGET_SKY_CRYSTAL_HINT_ALREADY_EXIST` (1594), `WIDGET_SKY_CRYSTAL_NOT_FOUND` (1595),
  `WIDGET_LIGHT_STONE_ENERGY_NOT_ENOUGH` (1597) and `WIDGET_LIGHT_STONE_LEVEL_NOT_ENOUGH` (1599);
  the design listing above is the owner's to update.
- [11-30-2026] (05:54:52) From 068's `feat/features-misc-gaps`: `ESCOFFIER_SKILL_COOK_OVER_LIMIT`
  (14241) joins `retcodes!` for the Escoffier cook's weekly cap (FEA-106).
