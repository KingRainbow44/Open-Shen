use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PlayerPropChangeReasonNotify, PlayerPropNotify, PropChangeReason, PropValue, Retcode,
    SetPlayerPropReq, SetPlayerPropRsp, prop_value,
};
use open_shen_resources::ConstValues;
use tracing::warn;

use super::open_state::{OpenStateId, OpenStates};
use super::profile;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{Currency, CurrencyDebt, count};
use crate::team::facts::WorldFacts;

/// The client's `PropType` numbers, named after the `PROP_*` names of the 7.x client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum PlayerProp {
    LastChangeAvatarTime = 10001,
    MaxSpringVolume = 10002,
    CurSpringVolume = 10003,
    IsSpringAutoUse = 10004,
    SpringAutoUsePercent = 10005,
    IsFlyable = 10006,
    IsWeatherLocked = 10007,
    IsGameTimeLocked = 10008,
    IsTransferable = 10009,
    MaxStamina = 10010,
    CurPersistStamina = 10011,
    CurTemporaryStamina = 10012,
    PlayerLevel = 10013,
    PlayerExp = 10014,
    Hcoin = 10015,
    Scoin = 10016,
    MpSettingType = 10017,
    IsMpModeAvailable = 10018,
    WorldLevel = 10019,
    Resin = 10020,
    WaitSubHcoin = 10022,
    WaitSubScoin = 10023,
    Mcoin = 10025,
    WaitSubMcoin = 10026,
    LegendaryKey = 10027,
    IsHasFirstShare = 10028,
    ForgePoint = 10029,
    CurClimateMeter = 10035,
    CurClimateType = 10036,
    CurClimateAreaId = 10037,
    CurClimateAreaClimateType = 10038,
    WorldLevelLimit = 10039,
    WorldLevelAdjustCd = 10040,
    LegendaryDailyTaskNum = 10041,
    HomeCoin = 10042,
    WaitSubHomeCoin = 10043,
    IsAutoUnlockSpecificEquip = 10044,
    GcgCoin = 10045,
    WaitSubGcgCoin = 10046,
    OnlineTime = 10047,
    IsDiveable = 10048,
    MaxDiveStamina = 10049,
    CurPersistDiveStamina = 10050,
    IsAutoLockFiveStarReliquary = 10052,
    RoleCombatCoin = 10053,
    CurPhlogiston = 10054,
    ReliquaryTemporaryExp = 10055,
    MusicGameBookCoin = 10058,
    BeyondCostumeTransCoin = 10061,
    WaitSubBeyondCostumeTransCoin = 10062,
    BeyondCostumeGachaCoin = 10065,
    WaitSubBeyondCostumeGachaCoin = 10066,
    MaxTpsStamina = 10080,
    CurPersistTpsStamina = 10081,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropOwner {
    /// Stored in `PlayerProps`.
    Basic,
    /// An entry of the item map, read there and never stored here.
    Currency,
    /// The shared `Stamina` component world-combat writes.
    Stamina,
    /// Stored in `PlayerProps`, written by the plan owning the feature.
    Feature,
}

impl PlayerProp {
    pub const ALL: [Self; 54] = [
        Self::LastChangeAvatarTime,
        Self::MaxSpringVolume,
        Self::CurSpringVolume,
        Self::IsSpringAutoUse,
        Self::SpringAutoUsePercent,
        Self::IsFlyable,
        Self::IsWeatherLocked,
        Self::IsGameTimeLocked,
        Self::IsTransferable,
        Self::MaxStamina,
        Self::CurPersistStamina,
        Self::CurTemporaryStamina,
        Self::PlayerLevel,
        Self::PlayerExp,
        Self::Hcoin,
        Self::Scoin,
        Self::MpSettingType,
        Self::IsMpModeAvailable,
        Self::WorldLevel,
        Self::Resin,
        Self::WaitSubHcoin,
        Self::WaitSubScoin,
        Self::Mcoin,
        Self::WaitSubMcoin,
        Self::LegendaryKey,
        Self::IsHasFirstShare,
        Self::ForgePoint,
        Self::CurClimateMeter,
        Self::CurClimateType,
        Self::CurClimateAreaId,
        Self::CurClimateAreaClimateType,
        Self::WorldLevelLimit,
        Self::WorldLevelAdjustCd,
        Self::LegendaryDailyTaskNum,
        Self::HomeCoin,
        Self::WaitSubHomeCoin,
        Self::IsAutoUnlockSpecificEquip,
        Self::GcgCoin,
        Self::WaitSubGcgCoin,
        Self::OnlineTime,
        Self::IsDiveable,
        Self::MaxDiveStamina,
        Self::CurPersistDiveStamina,
        Self::IsAutoLockFiveStarReliquary,
        Self::RoleCombatCoin,
        Self::CurPhlogiston,
        Self::ReliquaryTemporaryExp,
        Self::MusicGameBookCoin,
        Self::BeyondCostumeTransCoin,
        Self::WaitSubBeyondCostumeTransCoin,
        Self::BeyondCostumeGachaCoin,
        Self::WaitSubBeyondCostumeGachaCoin,
        Self::MaxTpsStamina,
        Self::CurPersistTpsStamina,
    ];

    pub const fn id(self) -> u32 {
        self as u32
    }

    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|prop| prop.id() == id)
    }

    /// The `PROP_*` name without the prefix, case-insensitive (`player_level`), for `/prop`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|prop| prop.name().eq_ignore_ascii_case(name))
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::LastChangeAvatarTime => "LAST_CHANGE_AVATAR_TIME",
            Self::MaxSpringVolume => "MAX_SPRING_VOLUME",
            Self::CurSpringVolume => "CUR_SPRING_VOLUME",
            Self::IsSpringAutoUse => "IS_SPRING_AUTO_USE",
            Self::SpringAutoUsePercent => "SPRING_AUTO_USE_PERCENT",
            Self::IsFlyable => "IS_FLYABLE",
            Self::IsWeatherLocked => "IS_WEATHER_LOCKED",
            Self::IsGameTimeLocked => "IS_GAME_TIME_LOCKED",
            Self::IsTransferable => "IS_TRANSFERABLE",
            Self::MaxStamina => "MAX_STAMINA",
            Self::CurPersistStamina => "CUR_PERSIST_STAMINA",
            Self::CurTemporaryStamina => "CUR_TEMPORARY_STAMINA",
            Self::PlayerLevel => "PLAYER_LEVEL",
            Self::PlayerExp => "PLAYER_EXP",
            Self::Hcoin => "PLAYER_HCOIN",
            Self::Scoin => "PLAYER_SCOIN",
            Self::MpSettingType => "PLAYER_MP_SETTING_TYPE",
            Self::IsMpModeAvailable => "IS_MP_MODE_AVAILABLE",
            Self::WorldLevel => "PLAYER_WORLD_LEVEL",
            Self::Resin => "PLAYER_RESIN",
            Self::WaitSubHcoin => "PLAYER_WAIT_SUB_HCOIN",
            Self::WaitSubScoin => "PLAYER_WAIT_SUB_SCOIN",
            Self::Mcoin => "PLAYER_MCOIN",
            Self::WaitSubMcoin => "PLAYER_WAIT_SUB_MCOIN",
            Self::LegendaryKey => "PLAYER_LEGENDARY_KEY",
            Self::IsHasFirstShare => "IS_HAS_FIRST_SHARE",
            Self::ForgePoint => "PLAYER_FORGE_POINT",
            Self::CurClimateMeter => "CUR_CLIMATE_METER",
            Self::CurClimateType => "CUR_CLIMATE_TYPE",
            Self::CurClimateAreaId => "CUR_CLIMATE_AREA_ID",
            Self::CurClimateAreaClimateType => "CUR_CLIMATE_AREA_CLIMATE_TYPE",
            Self::WorldLevelLimit => "PLAYER_WORLD_LEVEL_LIMIT",
            Self::WorldLevelAdjustCd => "PLAYER_WORLD_LEVEL_ADJUST_CD",
            Self::LegendaryDailyTaskNum => "PLAYER_LEGENDARY_DAILY_TASK_NUM",
            Self::HomeCoin => "PLAYER_HOME_COIN",
            Self::WaitSubHomeCoin => "PLAYER_WAIT_SUB_HOME_COIN",
            Self::IsAutoUnlockSpecificEquip => "IS_AUTO_UNLOCK_SPECIFIC_EQUIP",
            Self::GcgCoin => "PLAYER_GCG_COIN",
            Self::WaitSubGcgCoin => "PLAYER_WAIT_SUB_GCG_COIN",
            Self::OnlineTime => "PLAYER_ONLINE_TIME",
            Self::IsDiveable => "IS_DIVEABLE",
            Self::MaxDiveStamina => "MAX_DIVE_STAMINA",
            Self::CurPersistDiveStamina => "CUR_PERSIST_DIVE_STAMINA",
            Self::IsAutoLockFiveStarReliquary => "IS_AUTO_LOCK_FIVE_STAR_RELIQUARY",
            Self::RoleCombatCoin => "PLAYER_ROLE_COMBAT_COIN",
            Self::CurPhlogiston => "CUR_PHLOGISTON",
            Self::ReliquaryTemporaryExp => "RELIQUARY_TEMPORARY_EXP",
            Self::MusicGameBookCoin => "PLAYER_MUSIC_GAME_BOOK_COIN",
            Self::BeyondCostumeTransCoin => "PLAYER_BEYOND_COSTUME_TRANS_COIN",
            Self::WaitSubBeyondCostumeTransCoin => "PLAYER_BEYOND_WAIT_SUB_COSTUME_TRANS_COIN",
            Self::BeyondCostumeGachaCoin => "PLAYER_BEYOND_COSTUME_GACHA_COIN",
            Self::WaitSubBeyondCostumeGachaCoin => "PLAYER_BEYOND_WAIT_SUB_COSTUME_GACHA_COIN",
            Self::MaxTpsStamina => "MAX_TPS_STAMINA",
            Self::CurPersistTpsStamina => "CUR_PERSIST_TPS_STAMINA",
        }
    }

    pub const fn owner(self) -> PropOwner {
        match self {
            Self::Hcoin
            | Self::Scoin
            | Self::Mcoin
            | Self::HomeCoin
            | Self::Resin
            | Self::LegendaryKey
            | Self::GcgCoin
            | Self::RoleCombatCoin
            | Self::MusicGameBookCoin
            | Self::BeyondCostumeTransCoin
            | Self::BeyondCostumeGachaCoin
            | Self::WaitSubHcoin
            | Self::WaitSubScoin
            | Self::WaitSubMcoin
            | Self::WaitSubHomeCoin
            | Self::WaitSubGcgCoin
            | Self::WaitSubBeyondCostumeTransCoin
            | Self::WaitSubBeyondCostumeGachaCoin => PropOwner::Currency,
            Self::CurPersistStamina | Self::CurTemporaryStamina => PropOwner::Stamina,
            Self::ForgePoint
            | Self::LegendaryDailyTaskNum
            | Self::MpSettingType
            | Self::IsGameTimeLocked
            | Self::MaxSpringVolume
            | Self::CurSpringVolume
            | Self::IsSpringAutoUse
            | Self::SpringAutoUsePercent
            | Self::CurClimateMeter
            | Self::CurClimateType
            | Self::CurClimateAreaId
            | Self::CurClimateAreaClimateType
            | Self::CurPhlogiston => PropOwner::Feature,
            _ => PropOwner::Basic,
        }
    }

    /// Inclusive min and max, `None` for an unbounded prop.
    pub const fn bounds(self) -> Option<(i64, i64)> {
        match self {
            Self::PlayerLevel => Some((1, 60)),
            Self::WorldLevel | Self::WorldLevelLimit => Some((0, 9)),
            Self::MpSettingType => Some((0, 2)),
            Self::Resin => Some((0, 2000)),
            // CONST_VALUE_FORGE_POINT_DAY_LIMIT in 7.2.
            Self::ForgePoint => Some((0, 400_000)),
            Self::MaxStamina => Some((0, 24_000)),
            Self::MaxDiveStamina | Self::CurPersistDiveStamina => Some((0, 12_000)),
            // CONST_VALUE_TPS_STAMINA_LIMIT plus CONST_VALUE_TPS_EXTRA_STAMINA_LIMIT[0] in 7.2.
            Self::MaxTpsStamina | Self::CurPersistTpsStamina => Some((0, 40_000)),
            Self::MaxSpringVolume => Some((0, 8_500_000)),
            Self::SpringAutoUsePercent => Some((0, 100)),
            _ => None,
        }
    }

    const fn max_of(self) -> Option<Self> {
        match self {
            Self::CurPersistDiveStamina => Some(Self::MaxDiveStamina),
            Self::CurPersistTpsStamina => Some(Self::MaxTpsStamina),
            Self::CurSpringVolume => Some(Self::MaxSpringVolume),
            _ => None,
        }
    }

    const fn current_of(self) -> Option<Self> {
        match self {
            Self::MaxDiveStamina => Some(Self::CurPersistDiveStamina),
            Self::MaxTpsStamina => Some(Self::CurPersistTpsStamina),
            Self::MaxSpringVolume => Some(Self::CurSpringVolume),
            _ => None,
        }
    }
}

/// `Basic` and `Feature` props, where an absent prop reads 0.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PlayerProps(pub(crate) BTreeMap<PlayerProp, i64>);

impl PlayerProps {
    pub fn get(&self, prop: PlayerProp) -> i64 {
        self.0.get(&prop).copied().unwrap_or(0)
    }

    pub fn iter(&self) -> impl Iterator<Item = (PlayerProp, i64)> + '_ {
        self.0.iter().map(|(prop, value)| (*prop, *value))
    }
}

/// Runtime only: pre-round values, then the reasons sent after the round's `PlayerPropNotify`.
#[derive(Component, Default)]
pub(crate) struct PendingPropNotify {
    before: BTreeMap<PlayerProp, i64>,
    reasons: Vec<PlayerPropChangeReasonNotify>,
}

/// From `CONST_VALUE_STAMINA_LIMIT`, `CONST_VALUE_EXTRA_STAMINA_LIMIT[0]`,
/// `CONST_VALUE_DIVE_STAMINA_LIMIT` and `CONST_VALUE_TPS_STAMINA_LIMIT`, in hundredths.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaminaRules {
    pub base: StaminaValue,
    pub max: StaminaValue,
    pub dive: StaminaValue,
    pub tps: StaminaValue,
}

impl Default for StaminaRules {
    fn default() -> Self {
        Self {
            base: StaminaValue(10_000),
            max: StaminaValue(24_000),
            dive: StaminaValue(12_000),
            tps: StaminaValue(20_000),
        }
    }
}

impl StaminaRules {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let base = consts.u32("CONST_VALUE_STAMINA_LIMIT")?;
        let extra = consts.u32("CONST_VALUE_EXTRA_STAMINA_LIMIT")?;
        let dive = consts.u32("CONST_VALUE_DIVE_STAMINA_LIMIT")?;
        let tps = consts.u32("CONST_VALUE_TPS_STAMINA_LIMIT")?;

        Some(Self {
            base: StaminaValue(base * 100),
            max: StaminaValue((base + extra) * 100),
            dive: StaminaValue(dive * 100),
            tps: StaminaValue(tps * 100),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PropNotify {
    Queued,
    /// For the login walks, whose values the login burst already carries.
    Silent,
}

/// Writes a `Basic` or `Feature` prop, clamped, and queues one `PlayerPropNotify` per settle.
pub fn set_prop(world: &mut World, player: Entity, prop: PlayerProp, value: i64) {
    write_prop(world, player, prop, value, PropNotify::Queued);
}

/// Writes `prop` like `set_prop`, then sends its `PlayerPropNotify` now, changed or not.
pub fn set_prop_and_notify(world: &mut World, player: Entity, prop: PlayerProp, value: i64) {
    write_prop(world, player, prop, value, PropNotify::Silent);

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let value = self::prop(world, player, prop);
    let notify = PlayerPropNotify {
        prop_map: BTreeMap::from([(prop.id(), prop_value(prop, value))]),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn write_prop(
    world: &mut World,
    player: Entity,
    prop: PlayerProp,
    value: i64,
    notify: PropNotify,
) {
    if !matches!(prop.owner(), PropOwner::Basic | PropOwner::Feature) {
        warn!("refused to set {prop:?}, which player-core does not store");
        return;
    }

    let Some(props) = world.get::<PlayerProps>(player) else {
        return;
    };

    let mut value = clamp(prop, value);
    if let Some(max) = prop.max_of() {
        value = value.min(props.get(max));
    }

    let mut changes = vec![(prop, props.get(prop), value)];
    if let Some(current) = prop.current_of() {
        let current_value = props.get(current);
        if current_value > value {
            changes.push((current, current_value, value));
        }
    }

    changes.retain(|(_, old, new)| old != new);
    if changes.is_empty() {
        return;
    }

    let mut props = world.get_mut::<PlayerProps>(player).expect("checked above");
    for (prop, _, new) in &changes {
        props.0.insert(*prop, *new);
    }

    if notify == PropNotify::Queued {
        let mut entity = world.entity_mut(player);
        let mut pending = entity.entry::<PendingPropNotify>().or_default().into_mut();
        for (prop, old, _) in &changes {
            pending.before.entry(*prop).or_insert(*old);
        }
    }

    for (prop, old, new) in changes {
        after_change(world, player, prop, old, new);
    }
}

fn clamp(prop: PlayerProp, value: i64) -> i64 {
    match prop.bounds() {
        Some((min, max)) => value.clamp(min, max),
        None => value,
    }
}

fn after_change(world: &mut World, player: Entity, prop: PlayerProp, old: i64, new: i64) {
    emit_player(
        world,
        player,
        PlayerEventKind::PropChanged { prop, old, new },
    );
    match prop {
        PlayerProp::MaxStamina => {
            let limit = StaminaValue(new.max(0) as u32);
            emit_player(
                world,
                player,
                PlayerEventKind::StaminaLimitChanged { limit },
            );
        }
        PlayerProp::PlayerLevel | PlayerProp::WorldLevel | PlayerProp::MpSettingType => {
            profile::rebuild_shared(world, player);
        }
        _ => {}
    }
}

/// Currency props read the item map, the debt props its `CurrencyDebt`.
pub fn prop(world: &World, player: Entity, prop: PlayerProp) -> i64 {
    match prop.owner() {
        PropOwner::Basic | PropOwner::Feature => world
            .get::<PlayerProps>(player)
            .map_or(0, |props| props.get(prop)),
        PropOwner::Stamina => {
            let stamina = world.get::<Stamina>(player).copied().unwrap_or_default();
            match prop {
                PlayerProp::CurTemporaryStamina => i64::from(stamina.cur_temporary.0),
                _ => i64::from(stamina.cur_persist.0),
            }
        }
        PropOwner::Currency => {
            if let Some(currency) = Currency::from_debt_prop(prop) {
                let debt = world.get::<CurrencyDebt>(player);
                return i64::from(debt.map_or(0, |debt| debt.get(currency)));
            }
            Currency::from_prop(prop).map_or(0, |currency| {
                i64::from(count(world, player, currency.item_id()))
            })
        }
    }
}

/// Every prop `PlayerDataNotify` carries.
pub fn all_props(world: &World, player: Entity) -> BTreeMap<PlayerProp, i64> {
    PlayerProp::ALL
        .into_iter()
        .map(|prop_id| (prop_id, prop(world, player, prop_id)))
        .collect()
}

/// Queues a currency prop for the round's `PlayerPropNotify`.
///
/// `old` is its value before the change.
pub(crate) fn queue_currency_notify(world: &mut World, player: Entity, prop: PlayerProp, old: i64) {
    let mut entity = world.entity_mut(player);
    let mut pending = entity.entry::<PendingPropNotify>().or_default().into_mut();
    pending.before.entry(prop).or_insert(old);
}

/// The adventure rank.
pub fn level(world: &World, player: Entity) -> u32 {
    prop(world, player, PlayerProp::PlayerLevel).max(0) as u32
}

/// A row the pack lacks, or one with `defaultState`, reads open unstored.
pub fn is_open(world: &World, player: Entity, id: OpenStateId) -> bool {
    let data = &world.resource::<GameData>().0;
    match data.avatar().open_states.get(id.0) {
        Some(row) if !row.default_state => world
            .get::<OpenStates>(player)
            .is_some_and(|states| states.is_open(id)),
        _ => true,
    }
}

const STAMINA_HUNDREDTHS: i64 = 100;

/// Capped at the extra limit, the prop sent even unchanged.
pub fn add_stamina_limit(
    world: &mut World,
    player: Entity,
    add: StaminaValue,
    reason: PropChangeReason,
) {
    let max = i64::from(world.resource::<StaminaRules>().max.0);
    let old = prop(world, player, PlayerProp::MaxStamina);
    let wanted = old.saturating_add(i64::from(add.0)).min(max).max(old);
    set_prop_and_notify(world, player, PlayerProp::MaxStamina, wanted);

    let new = prop(world, player, PlayerProp::MaxStamina);
    if new == old {
        return;
    }

    // The prop is in hundredths but the change is reported in shown stamina.
    let (old, new) = (old / STAMINA_HUNDREDTHS, new / STAMINA_HUNDREDTHS);
    queue_reason(world, player, PlayerProp::MaxStamina, old, new, reason);
    flush_prop_notifies(world, player);
}

/// Sent after the round's `PlayerPropNotify`.
///
/// The client wants a prop before its reason.
pub(crate) fn queue_reason(
    world: &mut World,
    player: Entity,
    prop: PlayerProp,
    old: i64,
    new: i64,
    reason: PropChangeReason,
) {
    let notify = PlayerPropChangeReasonNotify {
        old_value: old as f32,
        cur_value: new as f32,
        prop_type: prop.id(),
        reason,
        ..Default::default()
    };
    let mut entity = world.entity_mut(player);
    let mut pending = entity.entry::<PendingPropNotify>().or_default().into_mut();
    pending.reasons.push(notify);
}

pub(crate) fn prop_value(prop: PlayerProp, value: i64) -> PropValue {
    PropValue {
        r#type: prop.id(),
        val: value,
        value: Some(prop_value::Value::Ival(value)),
        ..Default::default()
    }
}

pub(crate) fn player_level_at_least(world: &World, player: Entity, params: [u32; 2]) -> bool {
    level(world, player) >= params[0]
}

/// React system: one `PlayerPropNotify` per player per settle round, unchanged props left out.
pub(crate) fn send_prop_notifies(
    world: &mut World,
    pending: &mut QueryState<Entity, With<PendingPropNotify>>,
) {
    let players: Vec<Entity> = pending.iter(world).collect();
    for player in players {
        flush_prop_notifies(world, player);
    }
}

/// Sends the player's queued props and reasons now instead of at the next settle.
pub(crate) fn flush_prop_notifies(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let queued = world
        .get::<PendingPropNotify>(player)
        .is_some_and(|notify| !notify.before.is_empty() || !notify.reasons.is_empty());
    if !queued {
        return;
    }

    let mut notify = world
        .get_mut::<PendingPropNotify>(player)
        .expect("checked above");
    let PendingPropNotify { before, reasons } = std::mem::take(&mut *notify);
    let prop_map: BTreeMap<u32, PropValue> = before
        .into_iter()
        .filter_map(|(prop_id, old)| {
            let now = prop(world, player, prop_id);
            (now != old).then(|| (prop_id.id(), prop_value(prop_id, now)))
        })
        .collect();
    if !prop_map.is_empty() {
        send(
            world,
            Recipient::Player(uid),
            PlayerPropNotify { prop_map, ..Default::default() },
        );
    }

    for reason in reasons {
        send(world, Recipient::Player(uid), reason);
    }
}

/// Handles co-op permission and the spring props, ignoring the rest.
pub(crate) fn on_set_player_prop(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetPlayerPropReq,
) -> SetPlayerPropRsp {
    let retcode = set_from_client(world, ctx.player, &req.prop_list);
    SetPlayerPropRsp { retcode: retcode.0, ..Default::default() }
}

/// The match check on the co-op permission is left out: no match state exists yet.
fn set_from_client(world: &mut World, player: Entity, props: &[PropValue]) -> Retcode {
    let is_spring = |value: &PropValue| {
        matches!(
            PlayerProp::from_id(value.r#type),
            Some(PlayerProp::IsSpringAutoUse | PlayerProp::SpringAutoUsePercent)
        )
    };

    if props.iter().any(is_spring) && !WorldFacts::of(world, player).in_own_world {
        return Retcode::NOT_IN_SELF_SCENE;
    }

    for value in props {
        let ival = match value.value {
            Some(prop_value::Value::Ival(ival)) => ival,
            _ => 0,
        };
        match PlayerProp::from_id(value.r#type) {
            Some(prop @ PlayerProp::MpSettingType) => set_prop(world, player, prop, ival),
            Some(prop @ PlayerProp::IsSpringAutoUse) => {
                set_prop_and_notify(world, player, prop, i64::from(ival != 0));
            }
            Some(prop @ PlayerProp::SpringAutoUsePercent) => {
                set_prop_and_notify(world, player, prop, ival);
            }
            _ => {}
        }
    }

    Retcode::SUCC
}

#[cfg(test)]
mod tests {
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::ConstValueRow;
    use open_shen_types::{ItemCount, ItemId};

    use super::*;
    use crate::basic::testing::Harness;

    // Not needless: the row type is still growing fields.
    #[allow(clippy::needless_update)]
    fn const_row(name: &str, value: &str) -> ConstValueRow {
        ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
            ..Default::default()
        }
    }

    fn prop_notifies(packets: &[Packet]) -> Vec<BTreeMap<u32, PropValue>> {
        packets
            .iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .map(|packet| PlayerPropNotify::try_from(packet.clone()).unwrap().prop_map)
            .collect()
    }

    #[test]
    fn prop_ids_match_the_client_prop_type_numbers() {
        let golden = [
            ("LAST_CHANGE_AVATAR_TIME", 10001),
            ("MAX_SPRING_VOLUME", 10002),
            ("CUR_SPRING_VOLUME", 10003),
            ("IS_SPRING_AUTO_USE", 10004),
            ("SPRING_AUTO_USE_PERCENT", 10005),
            ("IS_FLYABLE", 10006),
            ("IS_WEATHER_LOCKED", 10007),
            ("IS_GAME_TIME_LOCKED", 10008),
            ("IS_TRANSFERABLE", 10009),
            ("MAX_STAMINA", 10010),
            ("CUR_PERSIST_STAMINA", 10011),
            ("CUR_TEMPORARY_STAMINA", 10012),
            ("PLAYER_LEVEL", 10013),
            ("PLAYER_EXP", 10014),
            ("PLAYER_HCOIN", 10015),
            ("PLAYER_SCOIN", 10016),
            ("PLAYER_MP_SETTING_TYPE", 10017),
            ("IS_MP_MODE_AVAILABLE", 10018),
            ("PLAYER_WORLD_LEVEL", 10019),
            ("PLAYER_RESIN", 10020),
            ("PLAYER_WAIT_SUB_HCOIN", 10022),
            ("PLAYER_WAIT_SUB_SCOIN", 10023),
            ("PLAYER_MCOIN", 10025),
            ("PLAYER_WAIT_SUB_MCOIN", 10026),
            ("PLAYER_LEGENDARY_KEY", 10027),
            ("IS_HAS_FIRST_SHARE", 10028),
            ("PLAYER_FORGE_POINT", 10029),
            ("CUR_CLIMATE_METER", 10035),
            ("CUR_CLIMATE_TYPE", 10036),
            ("CUR_CLIMATE_AREA_ID", 10037),
            ("CUR_CLIMATE_AREA_CLIMATE_TYPE", 10038),
            ("PLAYER_WORLD_LEVEL_LIMIT", 10039),
            ("PLAYER_WORLD_LEVEL_ADJUST_CD", 10040),
            ("PLAYER_LEGENDARY_DAILY_TASK_NUM", 10041),
            ("PLAYER_HOME_COIN", 10042),
            ("PLAYER_WAIT_SUB_HOME_COIN", 10043),
            ("IS_AUTO_UNLOCK_SPECIFIC_EQUIP", 10044),
            ("PLAYER_GCG_COIN", 10045),
            ("PLAYER_WAIT_SUB_GCG_COIN", 10046),
            ("PLAYER_ONLINE_TIME", 10047),
            ("IS_DIVEABLE", 10048),
            ("MAX_DIVE_STAMINA", 10049),
            ("CUR_PERSIST_DIVE_STAMINA", 10050),
            ("IS_AUTO_LOCK_FIVE_STAR_RELIQUARY", 10052),
            ("PLAYER_ROLE_COMBAT_COIN", 10053),
            ("CUR_PHLOGISTON", 10054),
            ("RELIQUARY_TEMPORARY_EXP", 10055),
            ("PLAYER_MUSIC_GAME_BOOK_COIN", 10058),
            ("PLAYER_BEYOND_COSTUME_TRANS_COIN", 10061),
            ("PLAYER_BEYOND_WAIT_SUB_COSTUME_TRANS_COIN", 10062),
            ("PLAYER_BEYOND_COSTUME_GACHA_COIN", 10065),
            ("PLAYER_BEYOND_WAIT_SUB_COSTUME_GACHA_COIN", 10066),
            ("MAX_TPS_STAMINA", 10080),
            ("CUR_PERSIST_TPS_STAMINA", 10081),
        ];
        let ours: Vec<_> = PlayerProp::ALL
            .into_iter()
            .map(|prop| (prop.name(), prop.id()))
            .collect();
        assert_eq!(ours, golden);
        for (name, id) in golden {
            assert_eq!(PlayerProp::from_id(id).map(PlayerProp::name), Some(name));
        }

        assert_eq!(PlayerProp::from_id(10021), None);
    }

    #[test]
    fn currency_props_are_read_from_the_material_map() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mora = ItemCount { item: ItemId(202), count: 300 };
        let reason = open_shen_proto::game::ActionReasonType::GADGET_INTERACT.into();
        crate::item::grant(&mut harness.world, player, &[mora], reason);
        harness.settle();

        assert_eq!(prop(&harness.world, player, PlayerProp::Scoin), 300);
        assert_eq!(prop(&harness.world, player, PlayerProp::Hcoin), 0);
        assert_eq!(prop(&harness.world, player, PlayerProp::WaitSubScoin), 0);
        assert_eq!(all_props(&harness.world, player)[&PlayerProp::Scoin], 300);
        assert_eq!(
            all_props(&harness.world, player).len(),
            PlayerProp::ALL.len()
        );
        let notifies = prop_notifies(&harness.sent());
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0][&10016], prop_value(PlayerProp::Scoin, 300));
    }

    #[test]
    fn debt_props_are_read_from_currency_debt() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let debt = BTreeMap::from([(Currency::Mora, 70), (Currency::GcgCoin, 5)]);
        harness.world.entity_mut(player).insert(CurrencyDebt(debt));

        let world = &harness.world;
        assert_eq!(prop(world, player, PlayerProp::WaitSubScoin), 70);
        assert_eq!(prop(world, player, PlayerProp::WaitSubGcgCoin), 5);
        assert_eq!(prop(world, player, PlayerProp::WaitSubHcoin), 0);
        assert_eq!(prop(world, player, PlayerProp::Scoin), 0);
        assert_eq!(all_props(world, player)[&PlayerProp::WaitSubScoin], 70);
    }

    #[test]
    fn prop_names_resolve_without_the_prefix_in_any_case() {
        assert_eq!(
            PlayerProp::from_name("player_level"),
            Some(PlayerProp::PlayerLevel)
        );
        assert_eq!(
            PlayerProp::from_name("Is_Diveable"),
            Some(PlayerProp::IsDiveable)
        );
        assert_eq!(PlayerProp::from_name("PROP_PLAYER_LEVEL"), None);
        assert_eq!(PlayerProp::from_name("level"), None);
    }

    #[test]
    fn setting_a_prop_twice_in_one_round_sends_one_notify_with_the_last_value() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::IsFlyable, 1);
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::LastChangeAvatarTime,
            5,
        );
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::LastChangeAvatarTime,
            9,
        );
        harness.settle();

        let notifies = prop_notifies(&harness.sent());
        assert_eq!(notifies.len(), 1);
        let ids: Vec<_> = notifies[0].keys().copied().collect();
        assert_eq!(ids, [10001, 10006]);
        assert_eq!(
            notifies[0][&10001],
            prop_value(PlayerProp::LastChangeAvatarTime, 9)
        );
        assert_eq!(notifies[0][&10001].val, 9);
    }

    #[test]
    fn a_prop_set_back_to_its_old_value_sends_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::IsFlyable, 1);
        set_prop(&mut harness.world, player, PlayerProp::IsFlyable, 0);
        harness.settle();

        assert!(prop_notifies(&harness.sent()).is_empty());
    }

    #[test]
    fn set_prop_clamps_to_the_bounds_table() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 99);
        set_prop(&mut harness.world, player, PlayerProp::WorldLevel, -3);
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::LastChangeAvatarTime,
            -3,
        );

        let world = &harness.world;
        assert_eq!(prop(world, player, PlayerProp::PlayerLevel), 60);
        assert_eq!(prop(world, player, PlayerProp::WorldLevel), 0);
        assert_eq!(prop(world, player, PlayerProp::LastChangeAvatarTime), -3);
        assert_eq!(world.get::<PlayerLevel>(player), Some(&PlayerLevel(60)));
    }

    #[test]
    fn world_level_reaches_the_7_2_world_level_nine() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::WorldLevel, 9);
        set_prop(&mut harness.world, player, PlayerProp::WorldLevelLimit, 12);

        let world = &harness.world;
        assert_eq!(prop(world, player, PlayerProp::WorldLevel), 9);
        assert_eq!(prop(world, player, PlayerProp::WorldLevelLimit), 9);
        assert_eq!(world.get::<WorldLevel>(player), Some(&WorldLevel(9)));
    }

    #[test]
    fn lowering_a_max_lowers_its_current() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let current = PlayerProp::CurPersistDiveStamina;
        assert_eq!(prop(&harness.world, player, current), 12_000);

        set_prop(
            &mut harness.world,
            player,
            PlayerProp::MaxDiveStamina,
            6_000,
        );
        assert_eq!(prop(&harness.world, player, current), 6_000);
        set_prop(&mut harness.world, player, current, 9_000);
        assert_eq!(prop(&harness.world, player, current), 6_000);
    }

    #[test]
    fn first_login_makes_the_player_able_to_dive() {
        let harness = Harness::spawned();
        let world = &harness.world;
        let player = harness.player;
        assert_eq!(prop(world, player, PlayerProp::IsDiveable), 1);
        assert_eq!(prop(world, player, PlayerProp::MaxDiveStamina), 12_000);
        assert_eq!(
            prop(world, player, PlayerProp::CurPersistDiveStamina),
            12_000
        );
        assert_eq!(prop(world, player, PlayerProp::PlayerLevel), 1);
        assert_eq!(prop(world, player, PlayerProp::MaxStamina), 10_000);
    }

    #[test]
    fn a_first_login_starts_tps_stamina_full_at_its_base_limit() {
        let harness = Harness::spawned();
        let world = &harness.world;
        let player = harness.player;
        assert_eq!(prop(world, player, PlayerProp::MaxTpsStamina), 20_000);
        assert_eq!(
            prop(world, player, PlayerProp::CurPersistTpsStamina),
            20_000
        );
    }

    #[test]
    fn stamina_rules_read_the_7_2_const_values() {
        let rows = [
            ("CONST_VALUE_STAMINA_LIMIT", "100"),
            ("CONST_VALUE_EXTRA_STAMINA_LIMIT", "140"),
            ("CONST_VALUE_DIVE_STAMINA_LIMIT", "120"),
            ("CONST_VALUE_TPS_STAMINA_LIMIT", "200"),
        ]
        .into_iter()
        .map(|(name, value)| const_row(name, value))
        .collect();
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap();
        let rules = StaminaRules::from_consts(&consts).unwrap();
        assert_eq!(rules, StaminaRules::default());
        assert_eq!(rules.dive, StaminaValue(12_000));
        assert_eq!(rules.tps, StaminaValue(20_000));
    }

    #[test]
    fn the_tps_stamina_bound_is_the_7_2_tps_limit_plus_its_extra() {
        let bound = Some((0, 40_000));
        assert_eq!(PlayerProp::MaxTpsStamina.bounds(), bound);
        assert_eq!(PlayerProp::CurPersistTpsStamina.bounds(), bound);
    }

    #[test]
    fn the_dive_stamina_bound_is_the_7_2_dive_stamina_limit() {
        let dive = i64::from(StaminaRules::default().dive.0);
        assert_eq!(PlayerProp::MaxDiveStamina.bounds(), Some((0, dive)));
        assert_eq!(PlayerProp::CurPersistDiveStamina.bounds(), Some((0, dive)));
    }

    #[test]
    fn the_stamina_limit_is_emitted_on_spawn_and_on_each_change() {
        let mut harness = Harness::spawned();
        harness.settle();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::MaxStamina, 12_000);
        harness.settle();

        let limits: Vec<_> = harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::StaminaLimitChanged { limit } => Some(limit),
                _ => None,
            })
            .collect();
        assert_eq!(limits, [StaminaValue(10_000), StaminaValue(12_000)]);
    }

    #[test]
    fn add_stamina_limit_stops_at_the_extra_limit() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        add_stamina_limit(
            &mut harness.world,
            player,
            StaminaValue(10_000),
            PropChangeReason::CITY_LEVELUP,
        );
        assert_eq!(prop(&harness.world, player, PlayerProp::MaxStamina), 20_000);
        add_stamina_limit(
            &mut harness.world,
            player,
            StaminaValue(10_000),
            PropChangeReason::CITY_LEVELUP,
        );
        assert_eq!(prop(&harness.world, player, PlayerProp::MaxStamina), 24_000);
        harness.settle();

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(Packet::kind).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::PlayerPropNotify,
                MessageKind::PlayerPropChangeReasonNotify,
                MessageKind::PlayerPropNotify,
                MessageKind::PlayerPropChangeReasonNotify,
            ]
        );
        assert_eq!(
            reasons(sent),
            [
                (100.0, 200.0, PropChangeReason::CITY_LEVELUP),
                (200.0, 240.0, PropChangeReason::CITY_LEVELUP),
            ]
        );
    }

    #[test]
    fn add_stamina_limit_at_the_extra_limit_still_sends_the_prop_but_no_reason() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::MaxStamina, 24_000);
        harness.settle();
        harness.sent();

        add_stamina_limit(
            &mut harness.world,
            player,
            StaminaValue(1_000),
            PropChangeReason::ITEM,
        );
        harness.settle();

        let sent = harness.sent();
        let max_stamina = PlayerProp::MaxStamina.id();
        assert_eq!(
            prop_notifies(&sent),
            [BTreeMap::from([(
                max_stamina,
                prop_value(PlayerProp::MaxStamina, 24_000)
            )])]
        );
        assert!(reasons(sent).is_empty());
    }

    #[test]
    fn the_stamina_reason_reports_the_clamped_limit() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.resource_mut::<StaminaRules>().max = StaminaValue(30_000);
        add_stamina_limit(
            &mut harness.world,
            player,
            StaminaValue(20_000),
            PropChangeReason::CITY_LEVELUP,
        );
        harness.settle();

        assert_eq!(prop(&harness.world, player, PlayerProp::MaxStamina), 24_000);
        assert_eq!(
            reasons(harness.sent()),
            [(100.0, 240.0, PropChangeReason::CITY_LEVELUP)]
        );
    }

    fn reasons(packets: Vec<Packet>) -> Vec<(f32, f32, PropChangeReason)> {
        packets
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerPropChangeReasonNotify)
            .map(|packet| PlayerPropChangeReasonNotify::try_from(packet).unwrap())
            .map(|notify| (notify.old_value, notify.cur_value, notify.reason))
            .collect()
    }

    fn client_prop(prop: PlayerProp, ival: i64) -> PropValue {
        PropValue {
            r#type: prop.id(),
            value: Some(prop_value::Value::Ival(ival)),
            ..Default::default()
        }
    }

    fn set_by_client(harness: &mut Harness, props: Vec<PropValue>) -> i32 {
        let ctx = harness.ctx();
        let req = SetPlayerPropReq { prop_list: props, ..Default::default() };

        on_set_player_prop(&mut harness.world, &ctx, req).retcode
    }

    #[test]
    fn the_client_sets_its_co_op_permission_and_hears_it_back() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::MpSettingType, 0);
        harness.settle();
        harness.sent();

        let after_apply = client_prop(PlayerProp::MpSettingType, 2);
        assert_eq!(set_by_client(&mut harness, vec![after_apply]), 0);
        assert_eq!(prop(&harness.world, player, PlayerProp::MpSettingType), 2);
        harness.settle();
        let sent = prop_notifies(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][&PlayerProp::MpSettingType.id()].val, 2);
    }

    #[test]
    fn spring_props_are_set_and_sent_even_unchanged() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let spring = || {
            vec![
                client_prop(PlayerProp::IsSpringAutoUse, 1),
                client_prop(PlayerProp::SpringAutoUsePercent, 50),
            ]
        };

        assert_eq!(set_by_client(&mut harness, spring()), 0);
        let world = &harness.world;
        assert_eq!(prop(world, player, PlayerProp::IsSpringAutoUse), 1);
        assert_eq!(prop(world, player, PlayerProp::SpringAutoUsePercent), 50);
        harness.settle();
        harness.sent();

        assert_eq!(set_by_client(&mut harness, spring()), 0);
        harness.settle();
        let sent = prop_notifies(&harness.sent());
        let ids: Vec<_> = sent
            .iter()
            .flat_map(|props| props.keys().copied())
            .collect();
        let expected = [
            PlayerProp::IsSpringAutoUse,
            PlayerProp::SpringAutoUsePercent,
        ];
        assert_eq!(ids, expected.map(PlayerProp::id));
    }

    #[test]
    fn spring_props_away_from_home_refuse_the_whole_request() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let guest = WorldFacts {
            players: 2,
            in_own_world: false,
            ..Default::default()
        };

        harness.world.entity_mut(player).insert(guest);
        let mixed = vec![
            client_prop(PlayerProp::MpSettingType, 1),
            client_prop(PlayerProp::IsSpringAutoUse, 1),
        ];
        let retcode = set_by_client(&mut harness, mixed);
        assert_eq!(retcode, 512);
        assert_eq!(retcode, Retcode::NOT_IN_SELF_SCENE.0);
        let world = &harness.world;
        assert_eq!(prop(world, player, PlayerProp::MpSettingType), 2);
        assert_eq!(prop(world, player, PlayerProp::IsSpringAutoUse), 0);
    }

    #[test]
    fn a_prop_the_client_may_not_set_is_ignored_and_answered_succ() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let sixty = vec![client_prop(PlayerProp::PlayerLevel, 60)];
        assert_eq!(set_by_client(&mut harness, sixty), 0);
        assert_eq!(level(&harness.world, player), 1);
    }
}
