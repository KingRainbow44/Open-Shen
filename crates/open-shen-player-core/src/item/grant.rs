use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_resources::drop;
use open_shen_resources::{
    ItemUse, ItemUseOp, MaterialRow, MaterialType, ResourcePack, SpecialFurnitureType,
};
use open_shen_types::{AvatarId, DropId, Guid, ItemCount, ItemId, ItemLimitType, ItemType};
use tracing::{debug, error, warn};

use super::equipment::{
    ChosenProps, EquipInit, ItemError, Reliquary, place_reliquary, spawn_equipment,
};
use super::limits::output::{check_output_limit, limit_output, roll_drop};
use super::limits::{LegendaryKeyLimit, relic_count, stack_kinds, weapon_count};
use super::notify::{
    BagCheck, Exceeded, queue_change, queue_hint, queue_stack_change, send_exceed_limit,
    send_store_change,
};
use super::stacks::{
    ActivityCoins, CurrencyDebt, ItemHistory, ItemStacks, Stack, UsedUnlocks, count,
};
use super::use_item::added_item;
use super::weapon::tps::grant_tps_weapon;
use super::{
    ActionReason, AppliedVirtual, BagLimits, Currency, ItemClass, RoguelikeCoin, classify,
    stack_limit,
};
use crate::avatar::{self, shooter};
use crate::basic::guid::next_guid;
use crate::basic::level::add_exp;
use crate::basic::profile::{self, ProfilePictureId};
use crate::basic::props::{self, PlayerProp, queue_currency_notify};
use crate::basic::resin::{self, ResinRules};
use crate::event::{PlayerEventKind, emit_player};
use crate::intent::{SendOverflowMail, UseGainedItem};
use crate::team::facts::WorldFacts;
use crate::team::team_product_avatars;

const PHLOGISTON_LIMIT: &str = "CONST_VALUE_PLAYER_PHLOGISTON_LIMIT";
const MULTI_PLAY_FETTER_EXP_RATIO: &str = "CONST_VALUE_MULTI_PLAY_FETTER_EXP_RATIO";
/// Applies to a field share of this many or fewer.
const MULTI_PLAY_FETTER_SHARE: usize = 2;
const PLAIN_FETTER_EXP_RATIO: f32 = 1.0;
/// No cap in the data, so this one stops a cycle of on-gain items from overflowing the stack.
const MAX_GAIN_DEPTH: u32 = 8;
/// The on-gain ops that act on the player's team in the world, which the game applies.
const WORLD_GAIN_OPS: [ItemUseOp; 4] = [
    ItemUseOp::AddElemEnergy,
    ItemUseOp::AddAllEnergy,
    ItemUseOp::AddCurHp,
    ItemUseOp::AddServerBuff,
];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct GrantReport {
    pub obtained: Vec<ObtainedItem>,
    /// Past a cap, or refused: logged and gone.
    pub lost: Vec<ItemCount>,
    pub unknown: Vec<ItemId>,
    /// On-gain grants running inside one another right now.
    nested: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum GrantOrMail {
    Granted(GrantReport),
    Mailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObtainedItem {
    pub item_id: ItemId,
    pub count: u32,
    /// Equipment only, as stack guids are never sent.
    pub guid: Option<Guid>,
    /// First time the player obtains this id.
    pub new: bool,
    /// Converted from a spill, hinted in its own list too.
    pub by_overflow_transform: bool,
}

impl ObtainedItem {
    /// `new` is `mark_new`'s to set.
    pub(super) fn equipment(world: &World, item_id: ItemId, entity: Entity) -> Self {
        Self {
            item_id,
            count: 1,
            guid: world.get::<ObjectGuid>(entity).map(|guid| guid.0),
            new: false,
            by_overflow_transform: false,
        }
    }
}

/// Adds all but lines past an output cap, bag checks are the caller's.
pub fn grant(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> GrantReport {
    if world.get::<PlayerUid>(player).is_none() {
        error!("dropped a grant for {player}, which is not a player entity");
        return GrantReport::default();
    }

    let mut report = GrantReport::default();
    let (items, forbidden) = limit_output(world, player, items, reason);
    report.lost.extend(forbidden);
    let data = world.resource::<GameData>().0.clone();
    let (furniture, rest): (Vec<ItemCount>, Vec<ItemCount>) = items
        .iter()
        .partition(|line| classify(&data, line.item) == Some(ItemClass::Furniture));
    let (mut lines, past_u32) = merge(&rest);
    // A batch merges nothing, so each later furniture line clips at the stack.
    lines.extend(furniture.into_iter().filter(|line| line.count > 0));
    for line in past_u32 {
        warn!(
            "{} of item {} lost past the u32 range",
            line.count, line.item
        );
        report.lost.push(line);
    }

    add_lines(world, player, &lines, reason.reason_type, &mut report);
    announce_obtained(world, player, reason, &mut report);

    report
}

/// Marks the first of each item, queues the hint and emits `ItemsObtained`.
pub(super) fn announce_obtained(
    world: &mut World,
    player: Entity,
    reason: ActionReason,
    report: &mut GrantReport,
) {
    if report.obtained.is_empty() {
        return;
    }

    let quest_id = reason.quest_id;
    let reason = reason.reason_type;
    mark_new(world, player, &mut report.obtained);
    queue_hint(world, player, reason, quest_id, &report.obtained);
    let items = report.obtained.clone();
    let added: Vec<ItemId> = items.iter().map(|item| item.item_id).collect();
    emit_player(
        world,
        player,
        PlayerEventKind::ItemsObtained { items, reason },
    );
    super::expire::check_material_delete(world, player, &added);
}

/// Each material or furniture line is cut to its stack room.
pub fn grant_with_stack_limit(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> GrantReport {
    let (kept, dropped) = clip_to_stacks(world, player, items);

    let mut report = if kept.is_empty() {
        GrantReport::default()
    } else {
        grant(world, player, &kept, reason)
    };
    report.lost.extend(dropped);

    report
}

/// `grant_with_stack_limit`'s cut, in order: the lines it adds, then what it drops.
pub fn clip_to_stacks(
    world: &World,
    player: Entity,
    items: &[ItemCount],
) -> (Vec<ItemCount>, Vec<ItemCount>) {
    let data = world.resource::<GameData>().0.clone();
    let mut kept = Vec::with_capacity(items.len());
    let mut dropped = Vec::new();
    for &line in items {
        let Some(limit) = clipped_stack_limit(&data, line.item) else {
            kept.push(line);
            continue;
        };

        let held = count(world, player, line.item);
        if held.saturating_add(line.count) <= limit {
            kept.push(line);
            continue;
        }

        let room = limit.saturating_sub(held);
        debug!(
            "item {} clipped from {} to {room} at its stack limit",
            line.item, line.count
        );
        dropped.push(ItemCount { item: line.item, count: line.count - room });
        if room > 0 {
            kept.push(ItemCount { item: line.item, count: room });
        }
    }

    (kept, dropped)
}

/// A furniture row clips at any limit, 0 included, and a material only at a nonzero one.
fn clipped_stack_limit(data: &ResourcePack, item: ItemId) -> Option<u32> {
    let tables = data.item();
    if let Some(material) = tables.materials.get(item) {
        let clips = material.item_type == ItemType::Material && material.stack_limit > 0;
        return clips.then_some(material.stack_limit);
    }

    tables.furniture.get(item).map(|row| row.stack_limit)
}

/// Grants equipment past every bag limit: store change at once, no hint.
pub fn grant_equipment(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
    init: EquipInit,
) -> GrantReport {
    let mut report = GrantReport::default();
    match spawn_equipment(world, player, item_id, init) {
        Ok(entity) => {
            send_store_change(world, player, entity);
            let mut obtained = [ObtainedItem::equipment(world, item_id, entity)];
            mark_new(world, player, &mut obtained);
            report.obtained.extend(obtained);
        }
        Err(ItemError::Unknown(item_id)) => {
            warn!("item {item_id} is not a weapon the pack knows; nothing granted");
            report.unknown.push(item_id);
        }
        Err(error) => error!("equipment {item_id} not granted: {error}"),
    }

    report
}

/// Adds a defined artifact and hints it, as a rolled one would be.
///
/// The bag check is the caller's.
pub(super) fn grant_defined(
    world: &mut World,
    player: Entity,
    relic: Reliquary,
    chosen: ChosenProps,
    reason: ActionReasonType,
) {
    let item_id = relic.item_id;
    let entity = match place_reliquary(world, player, relic) {
        Ok(entity) => entity,
        Err(error) => {
            error!("defined artifact {item_id} not granted: {error}");
            return;
        }
    };

    world.entity_mut(entity).insert(chosen);
    send_store_change(world, player, entity);

    let mut obtained = [ObtainedItem {
        item_id,
        count: 1,
        guid: world.get::<ObjectGuid>(entity).map(|guid| guid.0),
        new: false,
        by_overflow_transform: false,
    }];
    mark_new(world, player, &mut obtained);
    queue_hint(world, player, reason, 0, &obtained);
    let items = obtained.to_vec();
    emit_player(
        world,
        player,
        PlayerEventKind::ItemsObtained { items, reason },
    );
}

/// Genesis cannot be granted: the check fails and `grant` loses it.
const REFUSED_GENESIS: ItemClass = ItemClass::Currency(Currency::Genesis);
/// Home exp cannot be granted: the check fails and `grant` loses it.
const REFUSED_HOME_EXP: ItemClass = ItemClass::Applied(AppliedVirtual::HomeExp);
/// Lets the mail feature pick the overflow mail by grant reason.
const NO_MAIL_CONFIG: u32 = 0;

/// Only the batch check refuses it: "virtual furniture cannot add to bag".
fn virtual_furniture(data: &ResourcePack, item: ItemId) -> bool {
    let row = data.item().furniture.get(item);
    row.is_some_and(|row| row.special_furniture_type == SpecialFurnitureType::Virtual)
}

/// The batch plus what its on-gain items would add, which needs room too.
fn with_added_items(data: &ResourcePack, items: &[ItemCount]) -> Vec<ItemCount> {
    let mut lines = items.to_vec();
    for line in items {
        if classify(data, line.item) != Some(ItemClass::UsedOnGain) {
            continue;
        }
        let Some(row) = data.item().materials.get(line.item) else {
            continue;
        };

        let used = use_count(row, line.count);
        let adds = row
            .item_use
            .iter()
            .filter(|item_use| item_use.use_op == ItemUseOp::AddItem);
        let added = adds.filter_map(|item_use| added_item(item_use, used));
        lines.extend(added.filter(|line| classify(data, line.item).is_some()));
    }

    lines
}

/// Strict, all or nothing: an exceed code past an output cap, soft limit or cap.
///
/// Bad ids fail with `FAIL`.
pub fn check_grant(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    check_output_limit(world, player, items, reason)?;
    let data = world.resource::<GameData>().0.clone();
    let mut equipment = EquipmentSums::default();
    let mut new_kinds = StackKinds::default();
    let mut exceeded = Exceeded::default();
    let (lines, past_u32) = merge(&with_added_items(&data, items));
    for ItemCount { item, count } in lines {
        let overflowed = past_u32.iter().any(|line| line.item == item);
        match classify(&data, item) {
            None | Some(REFUSED_GENESIS | REFUSED_HOME_EXP) => return Err(Retcode::FAIL),
            Some(ItemClass::Furniture) if virtual_furniture(&data, item) => {
                return Err(Retcode::FAIL);
            }
            Some(ItemClass::Currency(currency))
                if overflowed || count > check_room(world, player, currency) =>
            {
                return Err(currency.exceed_limit());
            }
            Some(class @ (ItemClass::Weapon | ItemClass::Reliquary)) => {
                equipment.add(class, count, overflowed);
            }
            Some(ItemClass::Applied(AppliedVirtual::RoguelikeCoin(coin))) => {
                check_roguelike_coin(world, player, coin, count, overflowed)?;
            }
            Some(_) if overflowed => return Err(Retcode::ITEM_EXCEED_LIMIT),
            Some(ItemClass::Applied(AppliedVirtual::SlabToken)) => {
                check_slab_tokens(world, player, count)?;
            }
            Some(ItemClass::Applied(
                AppliedVirtual::VintagePopularity
                | AppliedVirtual::VintageCoinA
                | AppliedVirtual::VintageCoinB
                | AppliedVirtual::VintageCoinC,
            )) => check_vintage_coins(world, player, item, count)?,
            Some(ItemClass::Applied(AppliedVirtual::AsterCredit | AppliedVirtual::AsterToken)) => {
                check_aster_currency(world, player, item, count)?;
            }
            Some(ItemClass::Applied(AppliedVirtual::ActivityCoin(_)))
                if super::count(world, player, item)
                    .checked_add(count)
                    .is_none() =>
            {
                return Err(Retcode::ITEM_EXCEED_LIMIT);
            }
            Some(class @ (ItemClass::Material | ItemClass::Furniture)) => {
                let held = super::count(world, player, item);
                if held.saturating_add(count) > stack_limit(&data, item) {
                    exceeded.items.insert(item);
                }

                if held == 0 {
                    new_kinds.add(class);
                }
            }
            Some(_) => {}
        }
    }

    mark_full_stores(world, player, &data, &new_kinds, &equipment, &mut exceeded);
    if exceeded.is_empty() {
        return Ok(());
    }

    send_exceed_limit(world, player, reason, BagCheck::Strict, &exceeded);

    Err(Retcode::ITEM_EXCEED_LIMIT)
}

/// Marks each store the checked grant overflows past its soft limit or room.
fn mark_full_stores(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    new_kinds: &StackKinds,
    equipment: &EquipmentSums,
    exceeded: &mut Exceeded,
) {
    let limits = *world.resource::<BagLimits>();
    for (class, store, new) in [
        (ItemClass::Material, ItemType::Material, new_kinds.materials),
        (
            ItemClass::Furniture,
            ItemType::Furniture,
            new_kinds.furniture,
        ),
    ] {
        let soft = limits.kinds(class).map_or(0, |limit| limit.soft);
        if stack_kinds(world, player, data, class).saturating_add(new) > soft {
            exceeded.store(store);
        }
    }

    if equipment.weapons_past_u32 || equipment.weapons > weapon_room(world, player) {
        exceeded.store(ItemType::Weapon);
    }

    if equipment.relics_past_u32 || equipment.relics > relic_room(world, player) {
        exceeded.store(ItemType::Reliquary);
    }
}

/// The item 122 check, installed by feature-activity.
#[derive(Resource, Clone, Copy)]
pub struct SlabTokenCheck(pub fn(&World, Entity, u32) -> Result<(), Retcode>);

/// Passes when no feature installed a check.
fn check_slab_tokens(world: &World, player: Entity, count: u32) -> Result<(), Retcode> {
    let check = world.get_resource::<SlabTokenCheck>();
    check.map_or(Ok(()), |check| (check.0)(world, player, count))
}

/// The items 147 to 150 check, installed by feature-activity.
#[derive(Resource, Clone, Copy)]
pub struct VintageCoinCheck(pub fn(&World, Entity, ItemId, u32) -> Result<(), Retcode>);

/// Passes when no feature installed a check.
fn check_vintage_coins(
    world: &World,
    player: Entity,
    item: ItemId,
    count: u32,
) -> Result<(), Retcode> {
    let check = world.get_resource::<VintageCoinCheck>();
    check.map_or(Ok(()), |check| (check.0)(world, player, item, count))
}

/// Roguelike activity coins for items 132 to 134.
#[derive(Resource, Clone, Copy)]
pub struct RoguelikeCoinGrant {
    /// `None` while no roguelike is open.
    pub held: fn(&World, Entity, RoguelikeCoin) -> Option<u32>,
    /// False when nothing was added: no roguelike open, or past `u32`.
    pub add: fn(&mut World, Entity, RoguelikeCoin, u32) -> bool,
}

/// `None` while no roguelike is open or no feature installed `RoguelikeCoinGrant`.
pub(super) fn roguelike_coin(world: &World, player: Entity, coin: RoguelikeCoin) -> Option<u32> {
    let grant = world.get_resource::<RoguelikeCoinGrant>()?;
    (grant.held)(world, player, coin)
}

/// Items 0x84 to 0x86: the roguelike open, then the activity coin check.
fn check_roguelike_coin(
    world: &World,
    player: Entity,
    coin: RoguelikeCoin,
    count: u32,
    overflowed: bool,
) -> Result<(), Retcode> {
    let held = roguelike_coin(world, player, coin).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if overflowed || held.checked_add(count).is_none() {
        return Err(coin.exceed_limit());
    }

    Ok(())
}

/// The items 109 and 110 check, installed by feature-activity.
#[derive(Resource, Clone, Copy)]
pub struct AsterCurrencyCheck(pub fn(&World, Entity, ItemId, u32) -> Result<(), Retcode>);

/// Refuses while no feature installed a check, with no Aster opening.
fn check_aster_currency(
    world: &World,
    player: Entity,
    item: ItemId,
    count: u32,
) -> Result<(), Retcode> {
    let check = world
        .get_resource::<AsterCurrencyCheck>()
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    (check.0)(world, player, item, count)
}

/// Pieces asked for per equipment store, summed saturating into the store count.
#[derive(Default)]
struct EquipmentSums {
    weapons: u32,
    weapons_past_u32: bool,
    relics: u32,
    relics_past_u32: bool,
}

impl EquipmentSums {
    fn add(&mut self, class: ItemClass, count: u32, overflowed: bool) {
        let (sum, past_u32) = match class {
            ItemClass::Weapon => (&mut self.weapons, &mut self.weapons_past_u32),
            _ => (&mut self.relics, &mut self.relics_past_u32),
        };
        *sum = sum.saturating_add(count);
        *past_u32 |= overflowed;
    }
}

#[derive(Default)]
struct StackKinds {
    materials: u32,
    furniture: u32,
}

impl StackKinds {
    fn add(&mut self, class: ItemClass) {
        match class {
            ItemClass::Material => self.materials += 1,
            _ => self.furniture += 1,
        }
    }
}

/// Loose, for world pickups: `ITEM_EXCEED_LIMIT` only when a needed store is already full.
pub fn check_loose(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    let exceeded = loose_exceeded(world, player, items)?;
    if exceeded.is_empty() {
        return Ok(());
    }

    send_exceed_limit(world, player, reason, BagCheck::Loose, &exceeded);

    Err(Retcode::ITEM_EXCEED_LIMIT)
}

/// `check_loose` on all `drop` could give, unrolled.
pub fn check_drop_loose(
    world: &mut World,
    player: Entity,
    drop: DropId,
    reason: ActionReason,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    if !data.drops().drops.contains(drop) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let reachable: Vec<ItemCount> = drop::reachable_items(&data, drop)
        .into_iter()
        .map(|item| ItemCount { item, count: 1 })
        .collect();

    check_loose(world, player, &reachable, reason)
}

/// `check_loose`'s sets with no notify, empty when the batch fits, `FAIL` for an unknown id.
pub fn loose_exceeded(
    world: &World,
    player: Entity,
    items: &[ItemCount],
) -> Result<Exceeded, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let limits = *world.resource::<BagLimits>();
    let kinds_full = |class| {
        let soft = limits.kinds(class).map_or(0, |limit| limit.soft);
        stack_kinds(world, player, &data, class) >= soft
    };

    let materials_full = kinds_full(ItemClass::Material);
    let furniture_full = kinds_full(ItemClass::Furniture);
    let mut exceeded = Exceeded::default();
    for line in merge(&with_added_items(&data, items)).0 {
        match classify(&data, line.item) {
            None => return Err(Retcode::FAIL),
            Some(class @ (ItemClass::Material | ItemClass::Furniture)) => {
                let (full, store) = match class {
                    ItemClass::Material => (materials_full, ItemType::Material),
                    _ => (furniture_full, ItemType::Furniture),
                };
                let held = super::count(world, player, line.item);
                if held == 0 && full {
                    exceeded.store(store);
                } else if held >= stack_limit(&data, line.item) {
                    exceeded.items.insert(line.item);
                }
            }
            Some(ItemClass::Weapon) if weapon_room(world, player) == 0 => {
                exceeded.store(ItemType::Weapon);
            }
            Some(ItemClass::Reliquary) if relic_room(world, player) == 0 => {
                exceeded.store(ItemType::Reliquary);
            }
            Some(_) => {}
        }
    }

    Ok(exceeded)
}

/// The whole batch to the bag when `check_grant` passes, else to mail, never the exceed notify.
pub fn grant_or_mail(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> GrantOrMail {
    grant_or_send_mail(world, player, items, NO_MAIL_CONFIG, reason)
}

/// `grant_or_mail`, a refused batch mailed as `mail_config_id`.
pub fn grant_or_send_mail(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    mail_config_id: u32,
    reason: ActionReason,
) -> GrantOrMail {
    let silent = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..reason
    };

    if check_grant(world, player, items, silent).is_ok() {
        return GrantOrMail::Granted(grant(world, player, items, reason));
    }

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        error!("dropped a reward for {player}, which is not a player entity");
        return GrantOrMail::Granted(GrantReport::default());
    };

    let (mut items, past_u32) = merge(items);
    items.extend(past_u32);
    let mail = SendOverflowMail {
        uid,
        items,
        reason: reason.reason_type,
        item_limit: reason.item_limit,
        mail_config_id,
    };

    request(world, mail);

    GrantOrMail::Mailed
}

/// How many more of `item` fit under its soft limit or cap.
///
/// 0 for an id `check_grant` refuses.
pub fn room_for(world: &World, player: Entity, item: ItemId) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    match classify(&data, item) {
        None | Some(REFUSED_GENESIS | REFUSED_HOME_EXP) => 0,
        Some(ItemClass::Furniture) if virtual_furniture(&data, item) => 0,
        Some(ItemClass::Currency(currency)) => check_room(world, player, currency),
        Some(ItemClass::Applied(AppliedVirtual::RoguelikeCoin(coin))) => {
            roguelike_coin(world, player, coin).map_or(0, |held| u32::MAX - held)
        }
        Some(ItemClass::Applied(_) | ItemClass::UsedOnGain) => u32::MAX,
        Some(class @ (ItemClass::Material | ItemClass::Furniture)) => {
            stack_room(world, player, item, class)
        }
        Some(ItemClass::Weapon) => weapon_room(world, player),
        Some(ItemClass::Reliquary) => relic_room(world, player),
        Some(ItemClass::TpsWeapon) => u32::from(!shooter::owns_gun(world, player, item)),
    }
}

fn stack_room(world: &World, player: Entity, item: ItemId, class: ItemClass) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let held = count(world, player, item);
    let soft = world
        .resource::<BagLimits>()
        .kinds(class)
        .map_or(0, |limit| limit.soft);
    if held == 0 && stack_kinds(world, player, &data, class) >= soft {
        return 0;
    }

    stack_limit(&data, item).saturating_sub(held)
}

/// Equal ids summed in first-appearance order, zero counts dropped.
///
/// What passes `u32` is split off.
pub(super) fn merge(items: &[ItemCount]) -> (Vec<ItemCount>, Vec<ItemCount>) {
    let mut merged: Vec<ItemCount> = Vec::new();
    let mut past_u32 = Vec::new();
    for line in items.iter().filter(|line| line.count > 0) {
        let Some(kept) = merged.iter_mut().find(|kept| kept.item == line.item) else {
            merged.push(*line);
            continue;
        };

        let room = u32::MAX - kept.count;
        if line.count > room {
            past_u32.push(ItemCount { item: line.item, count: line.count - room });
        }

        kept.count = kept.count.saturating_add(line.count);
    }

    (merged, past_u32)
}

fn currency_room(world: &World, player: Entity, currency: Currency) -> u32 {
    let cap = match currency {
        Currency::Resin => world.resource::<ResinRules>().hard_max,
        _ => u32::MAX,
    };
    cap.saturating_sub(count(world, player, currency.item_id()))
}

/// The checks' cap.
///
/// `grant` adds Legendary Key past its limit.
fn check_room(world: &World, player: Entity, currency: Currency) -> u32 {
    match currency {
        Currency::LegendaryKey => {
            let limit = world.resource::<LegendaryKeyLimit>().0;
            limit.saturating_sub(count(world, player, currency.item_id()))
        }
        _ => currency_room(world, player, currency),
    }
}

fn weapon_room(world: &World, player: Entity) -> u32 {
    let soft = world.resource::<BagLimits>().weapons.soft;
    soft.saturating_sub(weapon_count(world, player))
}

fn relic_room(world: &World, player: Entity) -> u32 {
    let soft = world.resource::<BagLimits>().relics.soft;
    soft.saturating_sub(relic_count(world, player))
}

/// Recharge only: debt first, then the balance, with a props notify and no hint.
pub fn add_mcoin(world: &mut World, player: Entity, mcoin: u32) {
    let mut report = GrantReport::default();
    store_currency(world, player, Currency::Genesis, mcoin, &mut report);
}

fn add_currency(
    world: &mut World,
    player: Entity,
    currency: Currency,
    wanted: u32,
    report: &mut GrantReport,
) {
    if currency == Currency::Genesis {
        warn!("{wanted} genesis crystals lost: official `addVirtualItem` never adds them");
        report
            .lost
            .push(ItemCount { item: currency.item_id(), count: wanted });
        return;
    }

    store_currency(world, player, currency, wanted, report);
}

/// Debt first, then the balance, with a props notify and no hint.
pub(super) fn add_hcoin(world: &mut World, player: Entity, hcoin: u32) {
    let mut report = GrantReport::default();
    store_currency(world, player, Currency::Primogem, hcoin, &mut report);
}

/// Repays debt, then stores the rest up to the cap.
fn store_currency(
    world: &mut World,
    player: Entity,
    currency: Currency,
    wanted: u32,
    report: &mut GrantReport,
) {
    let item = currency.item_id();
    let added = wanted.min(currency_room(world, player, currency));
    if added < wanted {
        let count = wanted - added;
        warn!("{count} of currency {item} lost past its cap");
        report.lost.push(ItemCount { item, count });
    }

    if added == 0 {
        return;
    }

    let old = count(world, player, item);
    let stored = added - repay_debt(world, player, currency, added);
    if stored > 0 && !add_to_stack(world, player, item, stored) {
        report.lost.push(ItemCount { item, count: stored });
        return;
    }

    queue_currency_notify(world, player, currency.prop(), i64::from(old));
    if currency == Currency::Resin {
        resin::on_changed(world, player);
    }

    report.obtained.push(ObtainedItem {
        item_id: item,
        count: added,
        guid: None,
        new: false,
        by_overflow_transform: false,
    });
}

/// What is owed is paid first, the part repaid is returned.
fn repay_debt(world: &mut World, player: Entity, currency: Currency, added: u32) -> u32 {
    let Some(debt_prop) = currency.debt_prop() else {
        return 0;
    };

    let Some(mut debt) = world.get_mut::<CurrencyDebt>(player) else {
        return 0;
    };

    let owed = debt.get(currency);
    let repaid = owed.min(added);
    if repaid == 0 {
        return 0;
    }

    if owed == repaid {
        debt.0.remove(&currency);
    } else {
        debt.0.insert(currency, owed - repaid);
    }

    queue_currency_notify(world, player, debt_prop, i64::from(owed));

    repaid
}

/// Unchecked and silent.
///
/// False when the player has no guid left for a new stack.
pub(crate) fn add_to_stack(world: &mut World, player: Entity, item: ItemId, added: u32) -> bool {
    let existing = world
        .get::<ItemStacks>(player)
        .and_then(|stacks| stacks.stack(item));
    let stack = match existing {
        Some(stack) => Stack { count: stack.count.saturating_add(added), ..stack },
        None => {
            let Some(guid) = next_guid(world, player) else {
                return false;
            };
            Stack { guid, count: added }
        }
    };

    let mut entity = world.entity_mut(player);
    let mut stacks = entity.entry::<ItemStacks>().or_default().into_mut();
    stacks.set(item, stack);

    true
}

fn add_lines(
    world: &mut World,
    player: Entity,
    lines: &[ItemCount],
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let data = world.resource::<GameData>().0.clone();
    for &ItemCount { item, count } in lines {
        match classify(&data, item) {
            Some(ItemClass::Currency(currency)) => {
                add_currency(world, player, currency, count, report);
            }
            Some(ItemClass::Applied(applied)) => {
                apply(world, player, applied, count, reason, report);
            }
            Some(class @ (ItemClass::Material | ItemClass::Furniture)) => {
                add_stack(world, player, item, count, class, report);
            }
            Some(ItemClass::Weapon) => {
                add_equipment(world, player, item, count, EquipInit::NEW_WEAPON, report);
            }
            Some(ItemClass::Reliquary) => {
                add_equipment(world, player, item, count, EquipInit::NEW_RELIQUARY, report);
            }
            Some(ItemClass::TpsWeapon) => add_tps_weapon(world, player, item, count, report),
            Some(ItemClass::UsedOnGain) => use_on_gain(world, player, item, count, reason, report),
            None => {
                warn_unknown(item);
                report.unknown.push(item);
            }
        }
    }
}

/// One of a kind is all a player has, so any other is lost.
fn add_tps_weapon(
    world: &mut World,
    player: Entity,
    item: ItemId,
    count: u32,
    report: &mut GrantReport,
) {
    let mut lost = count;
    if !shooter::owns_gun(world, player, item) {
        match grant_tps_weapon(world, player, item) {
            Ok(entity) => {
                lost -= 1;
                let obtained = ObtainedItem::equipment(world, item, entity);
                report.obtained.push(obtained);
                shooter::guns_changed(world, player);
            }
            Err(error) => error!("shooter weapon {item} not granted: {error}"),
        }
    }

    if lost > 0 {
        report.lost.push(ItemCount { item, count: lost });
    }
}

fn apply(
    world: &mut World,
    player: Entity,
    applied: AppliedVirtual,
    count: u32,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let item = applied.item_id();
    match applied {
        AppliedVirtual::AdventureExp => add_adventure_exp(world, player, count, reason, report),
        AppliedVirtual::GcgExp
        | AppliedVirtual::TreasureMapToken
        | AppliedVirtual::ChessExp
        | AppliedVirtual::ChessCoin
        | AppliedVirtual::SlabToken
        | AppliedVirtual::FleurFairToken
        | AppliedVirtual::VintagePopularity
        | AppliedVirtual::VintageCoinA
        | AppliedVirtual::VintageCoinB
        | AppliedVirtual::VintageCoinC
        | AppliedVirtual::AsterCredit
        | AppliedVirtual::AsterToken
        | AppliedVirtual::CityReputationExp(_)
        | AppliedVirtual::TribeExp(_) => {
            report.obtained.push(ObtainedItem {
                item_id: item,
                count,
                guid: None,
                new: false,
                by_overflow_transform: false,
            });
        }
        AppliedVirtual::ActivityCoin(_) => {
            let mut entity = world.entity_mut(player);
            let mut coins = entity.entry::<ActivityCoins>().or_default().into_mut();
            let held = coins.get(item);
            coins.0.insert(item, held.saturating_add(count));
            report.obtained.push(ObtainedItem {
                item_id: item,
                count,
                guid: None,
                new: false,
                by_overflow_transform: false,
            });
        }
        AppliedVirtual::RoguelikeCoin(coin) => {
            add_roguelike_coin(world, player, coin, count, report);
        }
        AppliedVirtual::HomeExp => {
            warn!("{count} home exp lost: official `addVirtualItem` never adds it");
            report.lost.push(ItemCount { item, count });
        }
        AppliedVirtual::AvatarExp => {
            for avatar in team_product_avatars(world, player) {
                if avatar::is_formal(world, avatar) {
                    avatar::add_exp(world, avatar, count);
                }
            }
            report.obtained.push(ObtainedItem {
                item_id: item,
                count,
                guid: None,
                new: false,
                by_overflow_transform: false,
            });
        }
        AppliedVirtual::FetterExp => {
            let count = co_op_fetter_exp(world, player, count);
            avatar::fetter::add_team_exp(world, player, count);
            report.obtained.push(ObtainedItem {
                item_id: item,
                count,
                guid: None,
                new: false,
                by_overflow_transform: false,
            });
        }
    }
}

/// Fetter exp in co-op: with others here, a share of two or less gains more.
fn co_op_fetter_exp(world: &World, player: Entity, count: u32) -> u32 {
    let facts = WorldFacts::of(world, player);
    let alone_at_home = facts.in_own_world && facts.players == 1;
    // In co-op: own field avatars, the per-player count the scene team keeps.
    let share = team_product_avatars(world, player).len();
    if !facts.in_mp() || alone_at_home || share == 0 || share > MULTI_PLAY_FETTER_SHARE {
        return count;
    }

    let consts = &world.resource::<GameData>().0.item().const_values;
    let ratio = consts
        .get(MULTI_PLAY_FETTER_EXP_RATIO)
        .and_then(|values| values.first()?.parse::<f32>().ok())
        .filter(|ratio| *ratio > 0.0)
        .unwrap_or(PLAIN_FETTER_EXP_RATIO);

    (count as f32 * ratio + f32::EPSILON) as u32
}

/// Items 0x84 to 0x86: lost while no roguelike is open, or past `u32`.
fn add_roguelike_coin(
    world: &mut World,
    player: Entity,
    coin: RoguelikeCoin,
    count: u32,
    report: &mut GrantReport,
) {
    let item = coin.item_id();
    let grant = world.get_resource::<RoguelikeCoinGrant>().copied();
    if !grant.is_some_and(|grant| (grant.add)(world, player, coin, count)) {
        let why = match roguelike_coin(world, player, coin) {
            Some(_) => "it would pass u32",
            None => "no roguelike open to take it",
        };
        warn!("{count} of roguelike coin {item} lost: {why}");
        report.lost.push(ItemCount { item, count });
        return;
    }

    report.obtained.push(ObtainedItem {
        item_id: item,
        count,
        guid: None,
        new: false,
        by_overflow_transform: false,
    });
}

/// Minus the bag: up to `use_count` is used and the rest is lost.
fn use_on_gain(
    world: &mut World,
    player: Entity,
    item: ItemId,
    count: u32,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let data = world.resource::<GameData>().0.clone();
    let row = data.item().materials.get(item);
    let used = row.map_or(count, |row| use_count(row, count));
    let uses = row.map(|row| &row.item_use);
    for item_use in uses.into_iter().flatten() {
        apply_use_op(world, player, item, item_use, used, reason, report);
    }

    let on_world = |item_use: &ItemUse| WORLD_GAIN_OPS.contains(&item_use.use_op);
    if uses.into_iter().flatten().any(on_world)
        && let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0)
    {
        request(world, UseGainedItem { uid, item, count: used });
    }

    if count > used {
        let lost = count - used;
        warn!("{lost} of item {item} lost: official `autoUseItem` stores the unused remainder");
        report.lost.push(ItemCount { item, count: lost });
    }

    let event = PlayerEventKind::ItemUsed { item, count: used };
    emit_player(world, player, event);

    report.obtained.push(ObtainedItem {
        item_id: item,
        count: used,
        guid: None,
        new: false,
        by_overflow_transform: false,
    });
}

/// Runs one `use_op` of an item with `useOnGain` set, `used` being its share of the grant.
fn apply_use_op(
    world: &mut World,
    player: Entity,
    item: ItemId,
    item_use: &ItemUse,
    used: u32,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let first_param = item_use.use_param.first().and_then(|id| id.parse().ok());
    match item_use.use_op {
        ItemUseOp::GainNameCard => profile::unlock_name_card(world, player, item),
        ItemUseOp::UnlockProfilePicture => {
            let picture = item_use.use_param.first().and_then(|id| id.parse().ok());
            match picture {
                Some(id) => profile::unlock_picture(world, player, ProfilePictureId(id)),
                None => warn!("item {item} names no profile picture; nothing unlocked"),
            }
        }
        ItemUseOp::GainAvatar => {
            avatar::gain_from_card(world, player, item, &item_use.use_param, reason);
        }
        ItemUseOp::AddWeaponSkin => {
            let skins = weapon_skins(item_use.use_param.first());
            avatar::unlock_weapon_skins(world, player, &skins);
        }
        ItemUseOp::UnlockAvatarTrace => match first_param {
            Some(trace) => {
                avatar::unlock_trace_effect(world, player, avatar::TraceEffectId(trace));
            }
            None => warn!("item {item} names no trace effect; nothing unlocked"),
        },
        ItemUseOp::UnlockPhotographPose => match first_param {
            Some(pose) => {
                let pose = avatar::PhotographPoseId(pose);
                avatar::fetter::unlock_photograph_pose(world, player, pose);
            }
            None => warn!("item {item} names no photograph pose; nothing unlocked"),
        },
        ItemUseOp::GainCostume => match first_param {
            Some(costume) => {
                avatar::unlock_costume(world, player, avatar::CostumeId(costume));
            }
            None => warn!("item {item} names no costume; nothing unlocked"),
        },
        ItemUseOp::GainFlycloak => match first_param {
            Some(flycloak) => {
                avatar::unlock_flycloak(world, player, avatar::FlycloakId(flycloak));
            }
            None => warn!("item {item} names no flycloak; nothing unlocked"),
        },
        ItemUseOp::GainAvatarTalentMaterial => match first_param {
            Some(avatar_id) => {
                let avatar_id = AvatarId(avatar_id);
                avatar::add_talent_material(world, player, avatar_id, used, reason);
            }
            None => warn!("item {item} names no avatar; no talent material added"),
        },
        ItemUseOp::AddAvatarExtraProperty => {
            let hero = avatar::choose_avatar(world, player)
                .and_then(|guid| avatar::by_guid(world, player, guid));
            match (first_param, hero) {
                (Some(id), Some(hero)) => avatar::add_extra_prop(world, hero, id, used),
                _ => warn!("item {item}: no extra prop id or chosen avatar; nothing added"),
            }
        }
        ItemUseOp::OpenRandomChest => match first_param {
            Some(drop) => open_chest(world, player, DropId(drop), used, reason, report),
            None => warn!("item {item} names no drop; nothing rolled"),
        },
        ItemUseOp::AddItem => match added_item(item_use, used) {
            Some(line) => add_gained(
                world,
                player,
                &[line],
                ItemLimitType::USE_ITEM,
                reason,
                report,
            ),
            None => warn!("item {item} names no item to add; nothing granted"),
        },
        ItemUseOp::AddPhlogiston => match first_param {
            Some(amount) => add_phlogiston(world, player, amount, used),
            None => warn!("item {item} names no phlogiston amount; nothing added"),
        },
        ItemUseOp::MusicGameBookUnlockTheme
        | ItemUseOp::UnlockProfileFrame
        | ItemUseOp::AddAlchemySimItem
        | ItemUseOp::UnlockIceCreatureGadget => {
            let mut entity = world.entity_mut(player);
            let mut unlocks = entity.entry::<UsedUnlocks>().or_default().into_mut();
            unlocks.0.insert(item);
        }
        _ => {}
    }
}

/// The roll counts as a random chest and joins this grant.
fn open_chest(
    world: &mut World,
    player: Entity,
    drop: DropId,
    count: u32,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let limit = ItemLimitType::RANDOM_CHEST;
    let level = crate::basic::level(world, player);
    let rolled = match roll_drop(world, player, drop, count, level, limit) {
        Ok(rolled) => rolled,
        Err(error) => {
            warn!("{error}; the gained chest gives nothing");
            return;
        }
    };

    add_gained(world, player, &rolled, limit, reason, report);
}

/// Adds what an on-gain item gave to the grant that gained it, under the op's own limit.
fn add_gained(
    world: &mut World,
    player: Entity,
    lines: &[ItemCount],
    limit: ItemLimitType,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    if report.nested >= MAX_GAIN_DEPTH {
        warn!("on-gain items nest past {MAX_GAIN_DEPTH}; {lines:?} not added");
        return;
    }

    let limited = ActionReason::limited(reason, limit);
    let (kept, forbidden) = limit_output(world, player, lines, limited);
    report.lost.extend(forbidden);

    report.nested += 1;
    add_lines(world, player, &kept, reason, report);
    report.nested -= 1;
}

/// 3.4 has no phlogiston, so the 7.2 const caps it.
///
/// Without the row nothing is added.
fn add_phlogiston(world: &mut World, player: Entity, amount: u32, count: u32) {
    let data = world.resource::<GameData>().0.clone();
    let limit = data.item().const_values.u32(PHLOGISTON_LIMIT).unwrap_or(0);
    let current = props::prop(world, player, PlayerProp::CurPhlogiston);
    let wanted = current
        .saturating_add(i64::from(amount) * i64::from(count))
        .min(i64::from(limit));

    if wanted > current {
        props::set_prop(world, player, PlayerProp::CurPhlogiston, wanted);
    }
}

/// `"310001,320001"`.
///
/// An id that does not parse is skipped.
fn weapon_skins(param: Option<&String>) -> Vec<avatar::WeaponSkinId> {
    param
        .into_iter()
        .flat_map(|list| list.split(','))
        .filter_map(|id| id.trim().parse().ok())
        .map(avatar::WeaponSkinId)
        .collect()
}

/// An avatar card is used once, anything else up to its stack limit.
fn use_count(row: &MaterialRow, count: u32) -> u32 {
    let count = if row.material_type == MaterialType::Avatar {
        count.min(1)
    } else {
        count
    };
    count.min(row.stack_limit)
}

/// The spill's conversion is added first, then item 102 with the exp kept.
fn add_adventure_exp(
    world: &mut World,
    player: Entity,
    exp: u32,
    reason: ActionReasonType,
    report: &mut GrantReport,
) {
    let outcome = add_exp(world, player, exp, reason);
    let converted_from = report.obtained.len();
    let transform = ActionReasonType::OVERFLOW_TRANSFORM;
    add_lines(world, player, &outcome.converted, transform, report);
    for item in &mut report.obtained[converted_from..] {
        item.by_overflow_transform = true;
    }

    if outcome.absorbed > 0 {
        report.obtained.push(ObtainedItem {
            item_id: AppliedVirtual::AdventureExp.item_id(),
            count: outcome.absorbed,
            guid: None,
            new: false,
            by_overflow_transform: false,
        });
    }
}

/// Held furniture clips at `stackLimit`, anything else is obtained whole.
fn add_stack(
    world: &mut World,
    player: Entity,
    item: ItemId,
    added: u32,
    class: ItemClass,
    report: &mut GrantReport,
) {
    let data = world.resource::<GameData>().0.clone();
    let held = count(world, player, item);
    let hard = world
        .resource::<BagLimits>()
        .kinds(class)
        .map_or(0, |limit| limit.hard);
    if held == 0 && stack_kinds(world, player, &data, class) >= hard {
        warn!("{added} of item {item} lost: its kinds are at the hard limit {hard}");
        report.lost.push(ItemCount { item, count: added });
        return;
    }

    let limit = stack_limit(&data, item);
    let kept = if class == ItemClass::Furniture && held > 0 {
        limit.saturating_sub(held).min(added)
    } else {
        added
    };

    if kept < added {
        warn!(
            "{} of furniture {item} lost past its stack limit {limit}",
            added - kept
        );
    }

    if kept > 0 && !add_to_stack(world, player, item, kept) {
        report.lost.push(ItemCount { item, count: added });
        return;
    }

    if class == ItemClass::Material {
        let stored = count(world, player, item) - held;
        super::expire::record_batch(world, player, item, stored);
    }

    if held.saturating_add(kept) > limit {
        debug!("item {item} kept past its stack limit {limit}");
    }

    queue_stack_change(world, player, item);
    report.obtained.push(ObtainedItem {
        item_id: item,
        count: added,
        guid: None,
        new: false,
        by_overflow_transform: false,
    });
}

pub(super) fn add_equipment(
    world: &mut World,
    player: Entity,
    item: ItemId,
    wanted: u32,
    init: EquipInit,
    report: &mut GrantReport,
) {
    let limits = *world.resource::<BagLimits>();
    let (hard, held) = match init {
        EquipInit::Weapon { .. } => (limits.weapons.hard, weapon_count(world, player)),
        EquipInit::Reliquary { .. } => (limits.relics.hard, relic_count(world, player)),
    };

    let fits = hard.saturating_sub(held).min(wanted);
    let mut placed = 0;
    while placed < fits {
        let entity = match spawn_equipment(world, player, item, init) {
            Ok(entity) => entity,
            Err(error) => {
                error!("equipment {item} not granted: {error}");
                break;
            }
        };
        placed += 1;
        queue_change(world, player, entity);
        report
            .obtained
            .push(ObtainedItem::equipment(world, item, entity));
    }

    if placed < wanted {
        let count = wanted - placed;
        warn!("{count} of equipment {item} lost past the hard limit {hard}");
        report.lost.push(ItemCount { item, count });
    }
}

fn mark_new(world: &mut World, player: Entity, obtained: &mut [ObtainedItem]) {
    let mut entity = world.entity_mut(player);
    let mut history = entity.entry::<ItemHistory>().or_default().into_mut();
    for item in obtained {
        item.new = history.0.insert(item.item_id);
    }
}

fn warn_unknown(item: ItemId) {
    static UNKNOWN: AtomicU32 = AtomicU32::new(0);
    let seen = UNKNOWN.fetch_add(1, Ordering::Relaxed) + 1;
    if seen == 1 || seen.is_power_of_two() {
        warn!("item {item} is not one the pack classifies; not granted ({seen} so far)");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use open_shen_proto::game::check_add_item_exceed_limit_notify::ItemExceedLimitMsgType;
    use open_shen_proto::game::{
        AddNoGachaAvatarCardNotify, CheckAddItemExceedLimitNotify, Furniture, Item,
        ItemAddHintNotify, Material, StoreItemChangeNotify, StoreType, equip, item,
    };
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::AvatarTables;
    use open_shen_types::{ItemLimitType, MainQuestId, QuestId};

    use super::*;
    use crate::avatar::{AddNotify, AvatarCore, AvatarExtraProps, by_id, obtain};
    use crate::basic::born::set_born_data;
    use crate::basic::guid::GuidSeq;
    use crate::basic::profile::Profile;
    use crate::basic::props::{PlayerProp, level, prop, set_prop};
    use crate::basic::resin::ResinRules;
    use crate::basic::testing::{
        AETHER, AQUILA_FAVONIA, BOOK, BOOK_THEME, CAND_DEPOT_AVATAR, CHAIR, CONSTELLATION,
        COSTUME_ITEM, CYCLE_CHEST, DROPLESS_CHEST, DULL_BLADE, ELECTRIC_GUN, EXTRA_PROP,
        EXTRA_PROP_GAIN_ITEM, GAIN_CHEST, GCG_CARD, Harness, ITEM_PICTURE, LEVEL_5_CARD,
        LIGHT_STONE_ENERGY, LUMINE, LUMINE_TRIAL, NAME_CARD_ITEM, ON_GAIN, ORE, ORE_POUCH,
        OTHER_AVATAR, OTHER_CARD, OTHER_COSTUME, OTHER_TRACE, PHLOGISTON, PICTURE_ITEM, RELIC,
        SCARLET_QUARTZ, SINGLE, SKIN_ITEM, STARLIT, STARLIT_ITEM, SWORD_SKIN, TALENT_MATERIAL_ITEM,
        TRACE_ITEM, UID, UNWEIGHTED_RELIC, VIRTUAL_CHAIR, const_values_and, test_pack_with,
    };
    use crate::event::PlayerEventKind;
    use crate::intent::{SendOverflowMail, UseGainedItem};
    use crate::item::{BagLimits, Currency, LegendaryKeyLimit, Limit, Reliquary, Weapon, count};
    use crate::team::facts::FieldAvatars;

    const MORA: ItemId = ItemId(202);
    const PRIMOGEM: ItemId = ItemId(201);
    const RESIN: ItemId = ItemId(106);
    const INVOKATION_EXP: ItemId = ItemId(146);
    const ADVENTURE_EXP: ItemId = ItemId(102);
    const AVATAR_EXP: ItemId = ItemId(101);
    const HOME_EXP: ItemId = ItemId(121);
    const LEGENDARY_KEY: ItemId = ItemId(107);
    /// In no table of the test pack.
    const UNCLASSIFIED: ItemId = ItemId(104_014);

    fn items(list: &[(ItemId, u32)]) -> Vec<ItemCount> {
        list.iter()
            .map(|(item, count)| ItemCount { item: *item, count: *count })
            .collect()
    }

    fn weapons(harness: &mut Harness) -> usize {
        harness
            .world
            .query::<&Weapon>()
            .iter(&harness.world)
            .count()
    }

    fn small_material_bag(harness: &mut Harness, soft: u32, hard: u32) {
        let limits = BagLimits {
            material_kinds: Limit { soft, hard },
            ..BagLimits::default()
        };
        harness.world.insert_resource(limits);
    }

    fn small_relic_bag(harness: &mut Harness, soft: u32, hard: u32) {
        let limits = BagLimits {
            relics: Limit { soft, hard },
            ..BagLimits::default()
        };
        harness.world.insert_resource(limits);
    }

    fn small_furniture_bag(harness: &mut Harness, soft: u32, hard: u32) {
        let limits = BagLimits {
            furniture_kinds: Limit { soft, hard },
            ..BagLimits::default()
        };
        harness.world.insert_resource(limits);
    }

    fn relics(harness: &mut Harness) -> Vec<Reliquary> {
        let mut relics = harness.world.query::<&Reliquary>();
        relics.iter(&harness.world).cloned().collect()
    }

    fn store_changes(harness: &mut Harness) -> Vec<StoreItemChangeNotify> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .map(|packet| StoreItemChangeNotify::try_from(packet).unwrap())
            .collect()
    }

    fn small_weapon_bag(harness: &mut Harness, soft: u32, hard: u32) {
        let limits = BagLimits {
            weapons: Limit { soft, hard },
            ..BagLimits::default()
        };
        harness.world.insert_resource(limits);
    }

    fn give(harness: &mut Harness, list: &[(ItemId, u32)]) -> GrantReport {
        let player = harness.player;
        let reason = ActionReasonType::GADGET_INTERACT.into();

        grant(&mut harness.world, player, &items(list), reason)
    }

    fn strict(harness: &mut Harness, batch: &[ItemCount]) -> Result<(), Retcode> {
        let player = harness.player;
        let reason = ActionReasonType::SHOP.into();

        check_grant(&mut harness.world, player, batch, reason)
    }

    fn loose(harness: &mut Harness, batch: &[ItemCount]) -> Result<(), Retcode> {
        let player = harness.player;
        let reason = ActionReasonType::GADGET_INTERACT.into();

        check_loose(&mut harness.world, player, batch, reason)
    }

    fn reward(harness: &mut Harness, batch: &[ItemCount]) -> GrantOrMail {
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD.into();

        grant_or_mail(&mut harness.world, player, batch, reason)
    }

    fn exceed_notifies(harness: &mut Harness) -> Vec<CheckAddItemExceedLimitNotify> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::CheckAddItemExceedLimitNotify)
            .map(|packet| CheckAddItemExceedLimitNotify::try_from(packet).unwrap())
            .collect()
    }

    #[test]
    fn granting_a_weapon_sends_one_store_change_with_it() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let report = grant_equipment(&mut harness.world, player, DULL_BLADE, init);
        let guid = Guid::new(UID, 1);
        let obtained = ObtainedItem {
            item_id: DULL_BLADE,
            count: 1,
            guid: Some(guid),
            new: true,
            by_overflow_transform: false,
        };

        assert_eq!(report.obtained, [obtained]);
        assert!(report.unknown.is_empty());

        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let change = StoreItemChangeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(change.store_type, StoreType::PACK);
        let items: Vec<_> = change
            .item_list
            .iter()
            .map(|item| (item.item_id, item.guid))
            .collect();
        assert_eq!(items, [(DULL_BLADE.0, guid.0)]);
    }

    #[test]
    fn a_weapon_from_grant_equipment_is_not_new_to_a_later_grant() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        grant_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        );
        harness.sent();
        let report = give(&mut harness, &[(DULL_BLADE, 1)]);
        assert!(!report.obtained[0].new);

        harness.settle();
        let hints: Vec<_> = harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::ItemAddHintNotify)
            .flat_map(|packet| ItemAddHintNotify::try_from(packet).unwrap().item_list)
            .map(|hint| (hint.item_id, hint.is_new))
            .collect();
        assert_eq!(hints, [(DULL_BLADE.0, false)]);
    }

    #[test]
    fn an_unknown_item_id_is_reported_and_nothing_else_changes() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let report = grant_equipment(&mut harness.world, player, ItemId(42), init);
        assert!(report.obtained.is_empty());
        assert_eq!(report.unknown, [ItemId(42)]);
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(0)));
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(!kinds.contains(&MessageKind::StoreItemChangeNotify));
    }

    #[test]
    fn a_grant_of_an_unknown_id_reports_it_and_stores_nothing() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(ItemId(42), 3), (MORA, 10)]);
        assert_eq!(report.unknown, [ItemId(42)]);
        assert!(report.lost.is_empty());
        let player = harness.player;
        assert_eq!(count(&harness.world, player, ItemId(42)), 0);
        assert_eq!(count(&harness.world, player, MORA), 10);
    }

    #[test]
    fn granting_equal_ids_merges_them_into_one_change() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(MORA, 100), (PRIMOGEM, 0), (MORA, 50)]);
        let obtained = ObtainedItem {
            item_id: MORA,
            count: 150,
            guid: None,
            new: true,
            by_overflow_transform: false,
        };

        assert_eq!(report.obtained, [obtained]);
        let player = harness.player;
        assert_eq!(count(&harness.world, player, MORA), 150);
        assert_eq!(count(&harness.world, player, PRIMOGEM), 0);

        harness.settle();
        let events: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|event| matches!(event, PlayerEventKind::ItemsObtained { .. }))
            .collect();
        let expected = PlayerEventKind::ItemsObtained {
            items: vec![obtained],
            reason: ActionReasonType::GADGET_INTERACT,
        };

        assert_eq!(events, [expected]);

        let again = give(&mut harness, &[(MORA, 1)]);
        assert!(!again.obtained[0].new);
    }

    #[test]
    fn a_grant_to_a_despawned_player_reports_nothing() {
        let mut harness = Harness::spawned();
        harness.world.despawn(harness.player);
        let report = give(&mut harness, &[(INVOKATION_EXP, 30), (MORA, 10)]);
        assert_eq!(report, GrantReport::default());
    }

    #[test]
    fn each_granted_weapon_is_its_own_entity_with_a_guid() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(DULL_BLADE, 2), (AQUILA_FAVONIA, 1)]);
        let guids: Vec<_> = report.obtained.iter().map(|item| item.guid).collect();
        let guid = |seq| Some(Guid::new(UID, seq));
        assert_eq!(guids, [guid(1), guid(2), guid(3)]);
        let news: Vec<_> = report.obtained.iter().map(|item| item.new).collect();
        assert_eq!(news, [true, false, true]);
        assert_eq!(weapons(&mut harness), 3);
    }

    #[test]
    fn a_gun_is_granted_once_as_a_piece_of_its_own() {
        let mut harness = Harness::spawned();
        let first = give(&mut harness, &[(ELECTRIC_GUN, 2)]);
        let obtained = ObtainedItem {
            item_id: ELECTRIC_GUN,
            count: 1,
            guid: Some(Guid::new(UID, 1)),
            new: true,
            by_overflow_transform: false,
        };
        assert_eq!(first.obtained, [obtained]);
        assert_eq!(first.lost, items(&[(ELECTRIC_GUN, 1)]));

        harness.settle();
        let sent = harness.sent().into_iter();
        let mut stored = sent.filter_map(|packet| StoreItemChangeNotify::try_from(packet).ok());
        let detail = stored.next().unwrap().item_list.remove(0).detail;
        assert!(matches!(detail, Some(item::Detail::TpsWeapon(_))));

        let again = give(&mut harness, &[(ELECTRIC_GUN, 1)]);
        assert!(again.obtained.is_empty());
        assert_eq!(again.lost, items(&[(ELECTRIC_GUN, 1)]));
    }

    #[test]
    fn a_reward_with_a_gun_already_held_still_fits_the_bag() {
        let mut harness = Harness::spawned();
        let gun = items(&[(ELECTRIC_GUN, 1)]);
        let player = harness.player;
        let reason = ActionReasonType::OPEN_CHEST.into();
        assert_eq!(room_for(&harness.world, player, ELECTRIC_GUN), 1);
        give(&mut harness, &[(ELECTRIC_GUN, 1)]);

        assert_eq!(room_for(&harness.world, player, ELECTRIC_GUN), 0);
        let world = &mut harness.world;
        assert_eq!(check_grant(world, player, &gun, reason), Ok(()));
        assert_eq!(check_loose(world, player, &gun, reason), Ok(()));
    }

    #[test]
    fn grant_loses_equipment_past_the_hard_limit() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 2);
        let report = give(&mut harness, &[(DULL_BLADE, 3)]);
        assert_eq!(report.obtained.len(), 2);
        assert_eq!(report.lost, items(&[(DULL_BLADE, 1)]));
        assert_eq!(weapons(&mut harness), 2);
    }

    #[test]
    fn resin_is_capped_at_the_hard_max() {
        let mut harness = Harness::spawned();
        harness
            .world
            .insert_resource(ResinRules { hard_max: 300, ..ResinRules::default() });
        give(&mut harness, &[(RESIN, 200)]);
        let report = give(&mut harness, &[(RESIN, 160)]);
        assert_eq!(report.obtained[0].count, 100);
        assert_eq!(report.lost, items(&[(RESIN, 60)]));
        assert_eq!(count(&harness.world, harness.player, RESIN), 300);
    }

    #[test]
    fn a_currency_refuses_only_a_u32_overflow() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(MORA, u32::MAX - 5)]);
        let report = give(&mut harness, &[(MORA, 10)]);
        assert_eq!(report.obtained[0].count, 5);
        assert_eq!(report.lost, items(&[(MORA, 5)]));
        assert_eq!(count(&harness.world, harness.player, MORA), u32::MAX);
    }

    #[test]
    fn a_merged_count_past_u32_is_lost_by_grant_and_mailed_whole_by_grant_or_mail() {
        let mut harness = Harness::spawned();
        let batch = items(&[(MORA, u32::MAX), (MORA, 5)]);
        assert_eq!(
            strict(&mut harness, &batch),
            Err(Retcode::SCOIN_EXCEED_LIMIT)
        );
        assert_eq!(reward(&mut harness, &batch), GrantOrMail::Mailed);
        assert_eq!(harness.mailed()[0].items, batch);

        let report = give(&mut harness, &[(MORA, u32::MAX), (MORA, 5)]);
        assert_eq!(report.obtained[0].count, u32::MAX);
        assert_eq!(report.lost, items(&[(MORA, 5)]));
    }

    #[test]
    fn check_grant_refuses_a_non_currency_sum_past_u32_so_grant_or_mail_mails_it() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, u32::MAX, u32::MAX);
        let weapons = items(&[(DULL_BLADE, u32::MAX), (DULL_BLADE, 1)]);
        assert_eq!(
            strict(&mut harness, &weapons),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let exp = items(&[(INVOKATION_EXP, u32::MAX), (INVOKATION_EXP, 1)]);
        assert_eq!(strict(&mut harness, &exp), Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(reward(&mut harness, &exp), GrantOrMail::Mailed);
        assert_eq!(harness.mailed()[0].items, exp);
    }

    #[test]
    fn genesis_crystals_and_home_exp_are_refused() {
        let mut harness = Harness::spawned();
        let genesis = Currency::Genesis.item_id();
        let report = give(&mut harness, &[(genesis, 60), (ItemId(121), 10)]);
        assert!(report.obtained.is_empty());
        assert_eq!(report.lost, items(&[(genesis, 60), (ItemId(121), 10)]));
        assert_eq!(count(&harness.world, harness.player, genesis), 0);
    }

    #[test]
    fn invokation_exp_is_reported_as_obtained_and_not_stored() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(INVOKATION_EXP, 30)]);
        let obtained = ObtainedItem {
            item_id: INVOKATION_EXP,
            count: 30,
            guid: None,
            new: true,
            by_overflow_transform: false,
        };

        assert_eq!(report.obtained, [obtained]);
        let stacks = harness.world.get::<ItemStacks>(harness.player);
        assert!(stacks.is_none_or(|stacks| stacks.count(INVOKATION_EXP) == 0));
    }

    #[test]
    fn adventure_exp_goes_to_the_player_level() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(ADVENTURE_EXP, 375 + 10)]);
        let obtained = ObtainedItem {
            item_id: ADVENTURE_EXP,
            count: 385,
            guid: None,
            new: true,
            by_overflow_transform: false,
        };

        assert_eq!(report.obtained, [obtained]);
        assert!(report.lost.is_empty());
        let player = harness.player;
        assert_eq!(level(&harness.world, player), 2);
        assert_eq!(prop(&harness.world, player, PlayerProp::PlayerExp), 10);
    }

    #[test]
    fn adventure_exp_at_rank_sixty_is_granted_as_mora_by_overflow_transform() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 60);
        let report = give(&mut harness, &[(MORA, 5), (ADVENTURE_EXP, 100)]);
        let mora = |count, new, by_overflow_transform| ObtainedItem {
            item_id: MORA,
            count,
            guid: None,
            new,
            by_overflow_transform,
        };

        let obtained = [mora(5, true, false), mora(1_000, false, true)];
        assert_eq!(report.obtained, obtained);
        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, player, MORA), 1_005);
        assert_eq!(prop(&harness.world, player, PlayerProp::PlayerExp), 0);
    }

    #[test]
    fn adventure_exp_on_a_level_the_table_lacks_is_not_reported_obtained() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut bare = ResourcePack::for_tests("7.2.0");
        bare.set_avatar(AvatarTables::default());
        harness.world.insert_resource(GameData(Arc::new(bare)));
        let report = give(&mut harness, &[(ADVENTURE_EXP, 100)]);
        assert!(report.obtained.is_empty());
        assert_eq!(prop(&harness.world, player, PlayerProp::PlayerExp), 0);
    }

    #[test]
    fn fetter_exp_goes_to_the_active_team_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let other = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let guid = harness.world.get::<ObjectGuid>(other).unwrap().0;
        crate::team::append_to_current(&mut harness.world, player, guid);

        let list = [(ItemId(105), 1200)];
        let report = give(&mut harness, &list);

        assert_eq!(obtained(&report), list);
        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, player, ItemId(105)), 0);
        let fetter = harness.world.get::<avatar::AvatarFetter>(other).unwrap();
        assert_eq!((fetter.level, fetter.exp), (2, 200));
    }

    #[test]
    fn avatar_exp_goes_to_the_players_own_field_avatars() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut avatars = Vec::new();
        for avatar_id in [OTHER_AVATAR, AETHER, LUMINE] {
            let reason = ActionReasonType::ADD_AVATAR;
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
            avatars.push(by_id(&harness.world, player, avatar_id).unwrap());
        }

        let [first, second, benched] = avatars[..] else {
            unreachable!()
        };

        let field = FieldAvatars(vec![first, second]);
        harness.world.insert_resource(field);

        let report = give(&mut harness, &[(AVATAR_EXP, 1_000 + 5)]);

        let obtained = ObtainedItem {
            item_id: AVATAR_EXP,
            count: 1_005,
            guid: None,
            new: true,
            by_overflow_transform: false,
        };

        assert_eq!(report.obtained, [obtained]);
        assert!(report.lost.is_empty());
        let core = |avatar| *harness.world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!((core(first).level, core(first).exp), (2, 5));
        assert_eq!((core(second).level, core(second).exp), (2, 5));
        assert_eq!((core(benched).level, core(benched).exp), (1, 0));
    }

    /// The born traveler and two more, all on the active team, led by the first returned.
    fn party_of_three(harness: &mut Harness) -> [Entity; 3] {
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        for avatar_id in [OTHER_AVATAR, CAND_DEPOT_AVATAR] {
            let reason = ActionReasonType::ADD_AVATAR;
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }

        let by = |avatar_id| by_id(&harness.world, player, avatar_id).unwrap();
        let party = [by(OTHER_AVATAR), by(CAND_DEPOT_AVATAR), by(AETHER)];

        let team = ActiveTeam { avatars: party.to_vec(), current: party[0] };
        harness.world.entity_mut(player).insert(team);

        party
    }

    /// Another player in the world, `field` the player's share, the 7.2 fetter ratio of 2.
    fn in_co_op(harness: &mut Harness, field: &[Entity]) {
        let consts = const_values_and(MULTI_PLAY_FETTER_EXP_RATIO, &["2"]);
        let data = GameData(Arc::new(test_pack_with(consts)));
        let facts = WorldFacts {
            players: 2,
            world_mp: true,
            ..WorldFacts::default()
        };

        harness.world.insert_resource(data);
        harness.world.insert_resource(FieldAvatars(field.to_vec()));
        harness.world.entity_mut(harness.player).insert(facts);
    }

    fn fetter(harness: &Harness, avatar: Entity) -> (u32, u32) {
        let fetter = harness.world.get::<avatar::AvatarFetter>(avatar).unwrap();
        (fetter.level, fetter.exp)
    }

    #[test]
    fn fetter_exp_in_co_op_doubles_for_a_share_of_two() {
        let mut harness = Harness::spawned();
        let [led, _, traveler] = party_of_three(&mut harness);
        in_co_op(&mut harness, &[led, traveler]);

        let report = give(&mut harness, &[(ItemId(105), 600)]);

        assert_eq!(obtained(&report), [(ItemId(105), 1200)]);
        assert_eq!(fetter(&harness, led), (2, 200));
    }

    #[test]
    fn fetter_exp_in_co_op_stays_whole_for_a_share_of_three() {
        let mut harness = Harness::spawned();
        let party = party_of_three(&mut harness);
        in_co_op(&mut harness, &party);

        let report = give(&mut harness, &[(ItemId(105), 1200)]);

        assert_eq!(obtained(&report), [(ItemId(105), 1200)]);
        assert_eq!(fetter(&harness, party[0]), (2, 200));
    }

    #[test]
    fn fetter_exp_stays_whole_for_a_host_alone_in_its_multiplayer_world() {
        let mut harness = Harness::spawned();
        let [led, ..] = party_of_three(&mut harness);
        in_co_op(&mut harness, &[led]);
        harness
            .world
            .entity_mut(harness.player)
            .insert(WorldFacts { world_mp: true, ..WorldFacts::default() });

        let report = give(&mut harness, &[(ItemId(105), 1200)]);

        assert_eq!(obtained(&report), [(ItemId(105), 1200)]);
        assert_eq!(fetter(&harness, led), (2, 200));
    }

    #[test]
    fn fetter_exp_doubles_for_a_guest_with_a_share_of_two() {
        let mut harness = Harness::spawned();
        let [led, other, _] = party_of_three(&mut harness);
        in_co_op(&mut harness, &[led, other]);
        harness.world.entity_mut(harness.player).insert(WorldFacts {
            players: 2,
            in_own_world: false,
            is_host: false,
            ..WorldFacts::default()
        });

        let report = give(&mut harness, &[(ItemId(105), 600)]);

        assert_eq!(obtained(&report), [(ItemId(105), 1200)]);
        assert_eq!(fetter(&harness, led), (2, 200));
    }

    #[test]
    fn fetter_exp_in_co_op_stays_whole_with_none_on_the_field() {
        let mut harness = Harness::spawned();
        let [led, ..] = party_of_three(&mut harness);
        in_co_op(&mut harness, &[]);

        let report = give(&mut harness, &[(ItemId(105), 1200)]);

        assert_eq!(obtained(&report), [(ItemId(105), 1200)]);
        assert_eq!(fetter(&harness, led), (1, 0));
    }

    #[test]
    fn a_trial_avatar_on_the_field_gains_no_avatar_exp() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let trial = avatar::trial::grant(
            &mut harness.world,
            player,
            LUMINE_TRIAL,
            avatar::TrialGrant::Quest { main: MainQuestId(306), quest: QuestId(30602) },
            avatar::GrantMode::Force,
        )
        .unwrap()
        .unwrap();
        let trial = avatar::by_guid_with_trials(&harness.world, player, trial).unwrap();
        harness.world.insert_resource(FieldAvatars(vec![trial]));
        let before = *harness.world.get::<AvatarCore>(trial).unwrap();

        give(&mut harness, &[(AVATAR_EXP, 1_000 + 5)]);

        assert_eq!(harness.world.get::<AvatarCore>(trial), Some(&before));
    }

    #[test]
    fn grant_with_stack_limit_drops_the_excess_and_skips_a_full_stack() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(ORE, 99_990), (SINGLE, 1)]);
        let player = harness.player;
        let list = [
            (ORE, 20),
            (SINGLE, 2),
            (CHAIR, 5),
            (VIRTUAL_CHAIR, 1),
            (MORA, 10),
        ];
        let reason = ActionReasonType::GADGET_INTERACT.into();

        let report = grant_with_stack_limit(&mut harness.world, player, &items(&list), reason);

        let granted: Vec<(ItemId, u32)> = report
            .obtained
            .iter()
            .map(|item| (item.item_id, item.count))
            .collect();
        assert_eq!(granted, [(ORE, 9), (MORA, 10), (CHAIR, 2)]);
        let lost = [(ORE, 11), (SINGLE, 2), (CHAIR, 3), (VIRTUAL_CHAIR, 1)];
        assert_eq!(report.lost, items(&lost));
        assert_eq!(count(&harness.world, player, ORE), 99_999);
        assert_eq!(count(&harness.world, player, SINGLE), 1);
        assert_eq!(count(&harness.world, player, CHAIR), 2);
    }

    #[test]
    fn grant_with_stack_limit_grants_nothing_when_every_line_is_full() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(SINGLE, 1)]);
        harness.settle();
        harness.sent();
        let player = harness.player;
        let reason = ActionReasonType::GADGET_INTERACT.into();

        let batch = items(&[(SINGLE, 1)]);
        let report = grant_with_stack_limit(&mut harness.world, player, &batch, reason);

        assert!(report.obtained.is_empty());
        assert_eq!(report.lost, batch);
        harness.settle();
        assert!(store_changes(&mut harness).is_empty());
    }

    #[test]
    fn check_grant_refuses_the_whole_batch_when_one_item_passes_a_soft_limit() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 2, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        let fits = items(&[(MORA, 100), (DULL_BLADE, 1)]);
        assert_eq!(strict(&mut harness, &fits), Ok(()));
        let over = items(&[(MORA, 100), (DULL_BLADE, 1), (AQUILA_FAVONIA, 1)]);
        assert_eq!(strict(&mut harness, &over), Err(Retcode::ITEM_EXCEED_LIMIT));
    }

    #[test]
    fn check_grant_answers_the_currency_s_own_code_past_its_cap() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(MORA, u32::MAX - 5)]);
        let too_much_mora = items(&[(MORA, 6)]);
        assert_eq!(
            strict(&mut harness, &too_much_mora),
            Err(Retcode::SCOIN_EXCEED_LIMIT)
        );
        let too_much_resin = items(&[(RESIN, ResinRules::default().hard_max + 1)]);
        assert_eq!(
            strict(&mut harness, &too_much_resin),
            Err(Retcode::RESIN_EXCEED_LIMIT)
        );
    }

    #[test]
    fn check_grant_refuses_the_whole_batch_on_the_slab_token_check() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let token = AppliedVirtual::SlabToken.item_id();
        let batch = |tokens| items(&[(MORA, 10), (token, tokens)]);
        assert_eq!(strict(&mut harness, &batch(6)), Ok(()));

        harness.world.insert_resource(SlabTokenCheck(|_, _, count| {
            if count > 5 {
                Err(Retcode::CHANNELLER_SLAB_TOKEN_EXCEED_LIMIT)
            } else {
                Ok(())
            }
        }));

        let refused = Err(Retcode::CHANNELLER_SLAB_TOKEN_EXCEED_LIMIT);
        assert_eq!(strict(&mut harness, &batch(6)), refused);
        assert_eq!(strict(&mut harness, &batch(5)), Ok(()));
        assert_eq!(reward(&mut harness, &batch(6)), GrantOrMail::Mailed);
        assert_eq!(count(&harness.world, player, MORA), 0);
    }

    #[test]
    fn aster_credit_and_token_are_checked_by_the_installed_check_else_refused() {
        let mut harness = Harness::spawned();
        let credit = AppliedVirtual::AsterCredit.item_id();
        let token = AppliedVirtual::AsterToken.item_id();
        let closed = Err(Retcode::ACTIVITY_CLOSE);
        assert_eq!(strict(&mut harness, &items(&[(credit, 1)])), closed);

        harness
            .world
            .insert_resource(AsterCurrencyCheck(|_, _, item, count| {
                if item == AppliedVirtual::AsterToken.item_id() && count > 5 {
                    Err(Retcode::ASTER_TOKEN_EXCEED_LIMIT)
                } else {
                    Ok(())
                }
            }));

        assert_eq!(strict(&mut harness, &items(&[(credit, 6)])), Ok(()));
        let refused = Err(Retcode::ASTER_TOKEN_EXCEED_LIMIT);
        assert_eq!(strict(&mut harness, &items(&[(token, 6)])), refused);
    }

    const ROGUELIKE_COINS: [(ItemId, Retcode); 3] = [
        (ItemId(132), Retcode::ROGUELIKE_COIN_A_EXCEED_LIMIT),
        (ItemId(133), Retcode::ROGUELIKE_COIN_B_EXCEED_LIMIT),
        (ItemId(134), Retcode::ROGUELIKE_COIN_C_EXCEED_LIMIT),
    ];

    /// Coins A, B and C in that order, `None` while no roguelike is open.
    #[derive(Resource)]
    struct HeldCoins(Option<[u32; 3]>);

    fn install_coins(harness: &mut Harness, held: Option<[u32; 3]>) {
        harness.world.insert_resource(HeldCoins(held));
        harness.world.insert_resource(RoguelikeCoinGrant {
            held: |world, _, coin| {
                let held = world.resource::<HeldCoins>().0;
                held.map(|held| held[coin as usize])
            },
            add: |world, _, coin, count| {
                let mut coins = world.resource_mut::<HeldCoins>();
                let Some(held) = coins.0.as_mut() else {
                    return false;
                };

                let Some(added) = held[coin as usize].checked_add(count) else {
                    return false;
                };

                held[coin as usize] = added;

                true
            },
        });
    }

    #[test]
    fn roguelike_coins_are_refused_and_lost_while_no_roguelike_is_open() {
        for (coin, _) in ROGUELIKE_COINS {
            let mut harness = Harness::spawned();
            let player = harness.player;
            let closed = Err(Retcode::ACTIVITY_CLOSE);
            let uninstalled = strict(&mut harness, &items(&[(coin, 1)]));
            let uninstalled_room = room_for(&harness.world, player, coin);
            install_coins(&mut harness, None);

            let report = give(&mut harness, &[(coin, 3)]);

            assert_eq!(uninstalled, closed);
            assert_eq!(uninstalled_room, 0);
            assert_eq!(strict(&mut harness, &items(&[(coin, 1)])), closed);
            assert_eq!(room_for(&harness.world, player, coin), 0);
            assert_eq!(report.lost, items(&[(coin, 3)]));
            assert!(report.obtained.is_empty());
            assert_eq!(count(&harness.world, player, coin), 0);
        }
    }

    #[test]
    fn each_roguelike_coin_is_added_counted_and_capped_through_the_installed_grant() {
        const START: [u32; 3] = [10, 20, 30];
        for (index, (coin, exceed_limit)) in ROGUELIKE_COINS.into_iter().enumerate() {
            let mut harness = Harness::spawned();
            let player = harness.player;
            install_coins(&mut harness, Some(START));
            let past_u32 = strict(&mut harness, &items(&[(coin, u32::MAX - START[index] + 1)]));
            let room = room_for(&harness.world, player, coin);

            let report = give(&mut harness, &[(coin, 5)]);

            let held = ROGUELIKE_COINS.map(|(item, _)| count(&harness.world, player, item));
            let mut expected = START;
            expected[index] += 5;
            assert_eq!(past_u32, Err(exceed_limit));
            assert_eq!(room, u32::MAX - START[index]);
            assert_eq!(strict(&mut harness, &items(&[(coin, room - 5)])), Ok(()));
            assert_eq!(report.obtained.len(), 1);
            assert_eq!(report.obtained[0].item_id, coin);
            assert_eq!(report.obtained[0].count, 5);
            assert_eq!(held, expected);
        }
    }

    #[test]
    fn the_bag_checks_refuse_an_id_the_pack_does_not_classify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = items(&[(MORA, 10), (UNCLASSIFIED, 1)]);
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(reward(&mut harness, &batch), GrantOrMail::Mailed);
        assert_eq!(count(&harness.world, player, MORA), 0);
    }

    #[test]
    fn check_grant_refuses_genesis_and_home_exp_so_a_reward_with_them_is_mailed() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        for refused in [Currency::Genesis.item_id(), HOME_EXP] {
            let batch = items(&[(refused, 60), (MORA, 100)]);
            assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
            assert_eq!(loose(&mut harness, &batch), Ok(()));
            assert_eq!(reward(&mut harness, &batch), GrantOrMail::Mailed);
        }

        assert_eq!(count(&harness.world, player, MORA), 0);
        assert_eq!(harness.mailed().len(), 2);
    }

    #[test]
    fn check_loose_passes_a_batch_that_goes_past_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 2, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        let batch = items(&[(DULL_BLADE, 3), (MORA, 10)]);
        assert_eq!(loose(&mut harness, &batch), Ok(()));
    }

    #[test]
    fn check_loose_refuses_a_weapon_when_weapons_are_already_at_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 2, 5);
        give(&mut harness, &[(DULL_BLADE, 2)]);
        let with_weapon = items(&[(MORA, 10), (DULL_BLADE, 1)]);
        assert_eq!(
            loose(&mut harness, &with_weapon),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        assert_eq!(loose(&mut harness, &items(&[(MORA, 10)])), Ok(()));
    }

    #[test]
    fn grant_or_mail_mails_the_whole_reward_when_any_part_does_not_fit() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        let player = harness.player;
        let batch = items(&[(MORA, 100), (DULL_BLADE, 1)]);
        assert_eq!(reward(&mut harness, &batch), GrantOrMail::Mailed);
        assert_eq!(count(&harness.world, player, MORA), 0);
        assert_eq!(weapons(&mut harness), 1);
        let mailed = SendOverflowMail {
            uid: UID,
            items: batch.clone(),
            reason: ActionReasonType::QUEST_REWARD,
            item_limit: ItemLimitType::NONE,
            mail_config_id: 0,
        };

        assert_eq!(harness.mailed(), [mailed]);

        let fits = items(&[(MORA, 100)]);
        let outcome = reward(&mut harness, &fits);
        assert!(matches!(outcome, GrantOrMail::Granted(report) if report.obtained.len() == 1));
        assert_eq!(count(&harness.world, player, MORA), 100);
        assert!(harness.mailed().is_empty());
    }

    #[test]
    fn grant_or_send_mail_mails_a_refused_batch_under_the_callers_mail() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        let player = harness.player;
        let batch = items(&[(DULL_BLADE, 1)]);
        let reason = ActionReasonType::BATTLE_PASS_PAID_REWARD.into();

        let outcome = grant_or_send_mail(&mut harness.world, player, &batch, 6, reason);

        assert_eq!(outcome, GrantOrMail::Mailed);
        let mailed = harness.mailed();
        assert_eq!(mailed.len(), 1);
        assert_eq!(mailed[0].mail_config_id, 6);
        assert_eq!(mailed[0].reason, ActionReasonType::BATTLE_PASS_PAID_REWARD);
    }

    #[test]
    fn check_loose_sets_is_drop_and_check_grant_does_not() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let player = harness.player;
        let batch = items(&[(MORA, 10), (DULL_BLADE, 1)]);
        let dialog = ActionReason {
            item_exceed_msg_type: ItemExceedLimitMsgType::DIALOG,
            ..ActionReasonType::GADGET_INTERACT.into()
        };

        let refused = check_loose(&mut harness.world, player, &batch, dialog);
        assert_eq!(refused, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(
            strict(&mut harness, &batch),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );

        let expected =
            |is_drop, msg_type, reason: ActionReasonType| CheckAddItemExceedLimitNotify {
                exceeded_item_type_list: vec![4],
                is_drop,
                msg_type,
                reason: reason.0 as u32,
                ..Default::default()
            };

        let loose_notify = expected(
            true,
            ItemExceedLimitMsgType::DIALOG,
            ActionReasonType::GADGET_INTERACT,
        );
        let strict_notify = expected(
            false,
            ItemExceedLimitMsgType::DEFAULT,
            ActionReasonType::SHOP,
        );
        assert_eq!(exceed_notifies(&mut harness), [loose_notify, strict_notify]);
    }

    #[test]
    fn a_reason_that_hides_the_exceed_notify_refuses_without_sending_it() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let player = harness.player;
        let hidden = ActionReason {
            is_show_check_add_item_exceed_limit_notify: false,
            ..ActionReasonType::GADGET_INTERACT.into()
        };

        let batch = items(&[(DULL_BLADE, 1)]);
        let world = &mut harness.world;
        let refused = Err(Retcode::ITEM_EXCEED_LIMIT);
        assert_eq!(check_grant(world, player, &batch, hidden), refused);
        assert_eq!(check_loose(world, player, &batch, hidden), refused);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn loose_exceeded_names_the_full_store_without_a_notify() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let player = harness.player;

        let world = &harness.world;
        let full = loose_exceeded(world, player, &items(&[(MORA, 10), (DULL_BLADE, 1)]));
        let fits = loose_exceeded(world, player, &items(&[(MORA, 10)]));
        let unknown = loose_exceeded(world, player, &items(&[(UNCLASSIFIED, 1)]));

        let weapons_full = Exceeded {
            stores: BTreeSet::from([ItemType::Weapon.code()]),
            ..Exceeded::default()
        };

        assert_eq!(full, Ok(weapons_full));
        assert_eq!(fits, Ok(Exceeded::default()));
        assert_eq!(unknown, Err(Retcode::FAIL));
        harness.settle();
        assert!(exceed_notifies(&mut harness).is_empty());
    }

    #[test]
    fn a_currency_past_its_cap_refuses_without_the_exceed_notify() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(MORA, u32::MAX), (DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let batch = items(&[(MORA, 1), (DULL_BLADE, 1)]);
        assert_eq!(
            strict(&mut harness, &batch),
            Err(Retcode::SCOIN_EXCEED_LIMIT)
        );
        assert!(exceed_notifies(&mut harness).is_empty());
    }

    #[test]
    fn an_unclassified_id_fails_before_a_full_weapon_store_sends_the_exceed_notify() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let batch = items(&[(DULL_BLADE, 1), (UNCLASSIFIED, 1)]);
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::FAIL));
        assert!(exceed_notifies(&mut harness).is_empty());
    }

    #[test]
    fn grant_or_mail_refuses_without_the_exceed_notify() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1)]);
        harness.settle();
        harness.sent();
        let batch = items(&[(DULL_BLADE, 1)]);
        assert_eq!(reward(&mut harness, &batch), GrantOrMail::Mailed);
        assert!(exceed_notifies(&mut harness).is_empty());
    }

    #[test]
    fn check_grant_refuses_legendary_keys_past_the_configured_limit() {
        let mut harness = Harness::spawned();
        assert_eq!(
            *harness.world.resource::<LegendaryKeyLimit>(),
            LegendaryKeyLimit(3)
        );
        give(&mut harness, &[(LEGENDARY_KEY, 2)]);
        let player = harness.player;
        assert_eq!(strict(&mut harness, &items(&[(LEGENDARY_KEY, 1)])), Ok(()));
        assert_eq!(
            strict(&mut harness, &items(&[(LEGENDARY_KEY, 2)])),
            Err(Retcode::LEGENDARY_KEY_EXCEED_LIMIT)
        );
        assert_eq!(room_for(&harness.world, player, LEGENDARY_KEY), 1);

        harness.world.insert_resource(LegendaryKeyLimit(5));
        assert_eq!(room_for(&harness.world, player, LEGENDARY_KEY), 3);
        assert_eq!(strict(&mut harness, &items(&[(LEGENDARY_KEY, 3)])), Ok(()));
    }

    #[test]
    fn grant_adds_legendary_keys_past_the_limit() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(LEGENDARY_KEY, 5)]);
        assert_eq!(report.obtained[0].count, 5);
        assert!(report.lost.is_empty());
        let player = harness.player;
        assert_eq!(count(&harness.world, player, LEGENDARY_KEY), 5);
        assert_eq!(room_for(&harness.world, player, LEGENDARY_KEY), 0);
    }

    #[test]
    fn room_for_returns_the_count_left_under_the_item_cap() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 3, 5);
        give(&mut harness, &[(DULL_BLADE, 1), (RESIN, 150), (MORA, 7)]);
        let player = harness.player;
        let world = &harness.world;
        let hard_max = ResinRules::default().hard_max;
        assert_eq!(room_for(world, player, AQUILA_FAVONIA), 2);
        assert_eq!(room_for(world, player, RESIN), hard_max - 150);
        assert_eq!(room_for(world, player, MORA), u32::MAX - 7);
        assert_eq!(room_for(world, player, Currency::Genesis.item_id()), 0);
        assert_eq!(room_for(world, player, HOME_EXP), 0);
        assert_eq!(room_for(world, player, INVOKATION_EXP), u32::MAX);
        assert_eq!(room_for(world, player, ItemId(42)), 0);
    }

    #[test]
    fn granting_a_material_stacks_it_and_sends_its_store_change() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let first = give(&mut harness, &[(ORE, 3)]);
        assert_eq!(first.obtained.len(), 1);
        assert!(first.obtained[0].new);
        give(&mut harness, &[(ORE, 2)]);
        assert_eq!(count(&harness.world, player, ORE), 5);
        harness.settle();

        let changes: Vec<_> = harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .map(|packet| StoreItemChangeNotify::try_from(packet).unwrap())
            .collect();
        assert_eq!(changes.len(), 1);
        let guid = harness
            .world
            .get::<ItemStacks>(player)
            .unwrap()
            .stack(ORE)
            .unwrap()
            .guid;
        let expected = Item {
            item_id: ORE.0,
            guid: guid.0,
            detail: Some(item::Detail::Material(Material {
                count: 5,
                ..Default::default()
            })),
            ..Default::default()
        };

        assert_eq!(changes[0].item_list, [expected]);
    }

    #[test]
    fn grant_keeps_a_material_past_its_stack_limit() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(SINGLE, 3)]);
        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, harness.player, SINGLE), 3);
    }

    #[test]
    fn grant_loses_a_new_material_kind_past_the_hard_kind_limit() {
        let mut harness = Harness::spawned();
        small_material_bag(&mut harness, 1, 1);
        give(&mut harness, &[(ORE, 1), (MORA, 10)]);
        let report = give(&mut harness, &[(SINGLE, 1), (ORE, 1)]);
        let player = harness.player;
        assert_eq!(report.lost, items(&[(SINGLE, 1)]));
        assert_eq!(count(&harness.world, player, SINGLE), 0);
        assert_eq!(count(&harness.world, player, ORE), 2);
    }

    fn obtained(report: &GrantReport) -> Vec<(ItemId, u32)> {
        let obtained = report.obtained.iter();
        obtained.map(|item| (item.item_id, item.count)).collect()
    }

    #[test]
    fn a_name_card_item_unlocks_its_card_on_gain_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert_eq!(strict(&mut harness, &items(&[(NAME_CARD_ITEM, 1)])), Ok(()));

        let report = give(&mut harness, &[(NAME_CARD_ITEM, 1)]);
        assert_eq!(obtained(&report), [(NAME_CARD_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, NAME_CARD_ITEM), 0);
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.name_cards.contains(&NAME_CARD_ITEM));
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(kinds.contains(&MessageKind::UnlockNameCardNotify));
    }

    #[test]
    fn a_profile_picture_item_unlocks_its_picture_on_gain() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(PICTURE_ITEM, 1)]);
        assert_eq!(obtained(&report), [(PICTURE_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, PICTURE_ITEM), 0);
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.pictures.contains(&ITEM_PICTURE));
    }

    #[test]
    fn a_weapon_skin_item_unlocks_its_known_skins_on_gain_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(SKIN_ITEM, 1)]);

        assert_eq!(obtained(&report), [(SKIN_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, SKIN_ITEM), 0);
        let wardrobe = harness.world.get::<avatar::Wardrobe>(player).unwrap();
        let skins: Vec<_> = wardrobe.weapon_skins.iter().copied().collect();
        assert_eq!(skins, [SWORD_SKIN, crate::basic::testing::BOW_SKIN]);
    }

    #[test]
    fn a_trace_effect_item_unlocks_its_trace_effect_on_gain_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(TRACE_ITEM, 1)]);

        assert_eq!(obtained(&report), [(TRACE_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, TRACE_ITEM), 0);
        let wardrobe = harness.world.get::<avatar::Wardrobe>(player).unwrap();
        assert!(wardrobe.trace_effects.contains(&OTHER_TRACE));
    }

    #[test]
    fn a_costume_item_unlocks_its_costume_on_gain_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(COSTUME_ITEM, 1)]);

        assert_eq!(obtained(&report), [(COSTUME_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, COSTUME_ITEM), 0);
        let wardrobe = harness.world.get::<avatar::Wardrobe>(player).unwrap();
        assert!(wardrobe.costumes.contains(&OTHER_COSTUME));
    }

    #[test]
    fn a_flycloak_item_unlocks_its_glider_on_gain_and_is_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(STARLIT_ITEM, 1)]);

        assert_eq!(obtained(&report), [(STARLIT_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, STARLIT_ITEM), 0);
        let wardrobe = harness.world.get::<avatar::Wardrobe>(player).unwrap();
        assert!(wardrobe.flycloaks.contains(&STARLIT));
    }

    #[test]
    fn a_talent_material_item_turns_into_its_avatar_s_constellation_material() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(TALENT_MATERIAL_ITEM, 3)]);

        assert_eq!(obtained(&report)[0], (TALENT_MATERIAL_ITEM, 3));
        assert_eq!(count(&harness.world, player, TALENT_MATERIAL_ITEM), 0);
        assert_eq!(count(&harness.world, player, CONSTELLATION), 3);
    }

    #[test]
    fn a_book_is_used_on_gain_up_to_its_stack_limit_and_not_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert_eq!(strict(&mut harness, &items(&[(BOOK, 6)])), Ok(()));

        let report = give(&mut harness, &[(BOOK, 6)]);
        harness.settle();

        assert_eq!(obtained(&report), [(BOOK, 5)]);
        assert_eq!(report.lost, items(&[(BOOK, 1)]));
        assert_eq!(count(&harness.world, player, BOOK), 0);
        let used = PlayerEventKind::ItemUsed { item: BOOK, count: 5 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_card_game_card_passes_both_bag_checks_and_is_used_on_gain() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = items(&[(GCG_CARD, 2)]);
        assert_eq!(strict(&mut harness, &batch), Ok(()));
        assert_eq!(loose(&mut harness, &batch), Ok(()));

        let report = give(&mut harness, &[(GCG_CARD, 2)]);
        harness.settle();

        assert_eq!(obtained(&report), [(GCG_CARD, 1)]);
        assert_eq!(report.lost, items(&[(GCG_CARD, 1)]));
        assert_eq!(count(&harness.world, player, GCG_CARD), 0);
        let used = PlayerEventKind::ItemUsed { item: GCG_CARD, count: 1 };
        assert!(harness.events().contains(&used));
    }

    fn give_card(harness: &mut Harness, card: ItemId) -> GrantReport {
        let player = harness.player;
        let reason = ActionReasonType::QUEST_ITEM.into();

        grant(&mut harness.world, player, &items(&[(card, 1)]), reason)
    }

    fn card_notify(sent: &[Packet]) -> AddNoGachaAvatarCardNotify {
        sent.iter()
            .find_map(|packet| AddNoGachaAvatarCardNotify::try_from(packet.clone()).ok())
            .unwrap()
    }

    #[test]
    fn a_use_on_gain_avatar_card_creates_the_avatar_and_stores_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.sent();
        assert_eq!(strict(&mut harness, &items(&[(OTHER_CARD, 1)])), Ok(()));

        let report = give_card(&mut harness, OTHER_CARD);

        assert_eq!(obtained(&report), [(OTHER_CARD, 1)]);
        assert_eq!(count(&harness.world, player, OTHER_CARD), 0);
        assert!(by_id(&harness.world, player, OTHER_AVATAR).is_some());
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let added = kinds
            .iter()
            .position(|kind| *kind == MessageKind::AvatarAddNotify);
        let card = kinds
            .iter()
            .position(|kind| *kind == MessageKind::AddNoGachaAvatarCardNotify);
        assert!(added.unwrap() < card.unwrap());
        let notify = card_notify(&sent);
        assert_eq!(notify.item_id, OTHER_CARD.0);
        assert_eq!(notify.avatar_id, OTHER_AVATAR.0);
        assert_eq!((notify.initial_level, notify.initial_promote_level), (1, 0));
        assert!(!notify.is_transfer_to_item);
        assert_eq!(notify.reason, ActionReasonType::QUEST_ITEM.0 as u32);
    }

    #[test]
    fn a_second_avatar_card_turns_into_the_constellation_material_and_names_the_card() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give_card(&mut harness, OTHER_CARD);
        harness.sent();

        let report = give_card(&mut harness, OTHER_CARD);

        assert_eq!(obtained(&report), [(OTHER_CARD, 1)]);
        assert_eq!(crate::avatar::count(&harness.world, player), 1);
        assert_eq!(count(&harness.world, player, OTHER_CARD), 0);
        assert_eq!(count(&harness.world, player, CONSTELLATION), 1);
        let notify = card_notify(&harness.sent());
        assert_eq!(notify.item_id, OTHER_CARD.0);
        assert_eq!(notify.avatar_id, 0);
        assert!(notify.is_transfer_to_item);
        let transfer = &notify.transfer_item_list[0];
        assert_eq!((transfer.item_id, transfer.count), (CONSTELLATION.0, 1));
    }

    #[test]
    fn a_card_with_an_initial_level_raises_the_new_avatar_to_it() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        give_card(&mut harness, LEVEL_5_CARD);

        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let core = harness.world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!(core.level, 5);
        assert_eq!(card_notify(&harness.sent()).initial_level, 5);
    }

    #[test]
    fn an_avatar_card_line_of_two_is_used_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(OTHER_CARD, 2)]);
        harness.settle();

        assert_eq!(report.lost, items(&[(OTHER_CARD, 1)]));
        let card = report
            .obtained
            .iter()
            .find(|line| line.item_id == OTHER_CARD);
        assert_eq!(card.map(|line| line.count), Some(1));
        assert_eq!(crate::avatar::count(&harness.world, player), 1);
        assert_eq!(count(&harness.world, player, CONSTELLATION), 0);
        let used = PlayerEventKind::ItemUsed { item: OTHER_CARD, count: 1 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_use_on_gain_item_is_reported_used_up_to_its_stack_limit() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(PICTURE_ITEM, 1_001)]);
        harness.settle();

        assert_eq!(report.lost, items(&[(PICTURE_ITEM, 1)]));
        let used = PlayerEventKind::ItemUsed { item: PICTURE_ITEM, count: 1_000 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_use_on_gain_extra_prop_item_raises_the_hero_s_extra_props_and_stores_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();

        let report = give(&mut harness, &[(EXTRA_PROP_GAIN_ITEM, 1)]);

        assert_eq!(obtained(&report), [(EXTRA_PROP_GAIN_ITEM, 1)]);
        assert_eq!(count(&harness.world, player, EXTRA_PROP_GAIN_ITEM), 0);
        let hero = by_id(&harness.world, player, AETHER).unwrap();
        let extra = harness.world.get::<AvatarExtraProps>(hero).unwrap();
        assert_eq!(extra.0, [(EXTRA_PROP, 1)].into());
    }

    #[test]
    fn a_regional_play_var_material_is_used_on_gain_and_never_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(LIGHT_STONE_ENERGY, 3)]);
        harness.settle();

        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, player, LIGHT_STONE_ENERGY), 0);
        let used = PlayerEventKind::ItemUsed { item: LIGHT_STONE_ENERGY, count: 3 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_gained_scarlet_quartz_is_used_on_the_world_and_never_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = items(&[(SCARLET_QUARTZ, 1)]);
        assert_eq!(strict(&mut harness, &batch), Ok(()));

        let report = give(&mut harness, &[(SCARLET_QUARTZ, 1)]);
        harness.settle();

        assert_eq!(obtained(&report), [(SCARLET_QUARTZ, 1)]);
        assert_eq!(count(&harness.world, player, SCARLET_QUARTZ), 0);
        let used = UseGainedItem { uid: UID, item: SCARLET_QUARTZ, count: 1 };
        assert_eq!(harness.used_on_world(), [used]);
    }

    #[test]
    fn a_gained_item_with_no_world_op_asks_nothing_of_the_world() {
        let mut harness = Harness::spawned();

        give(&mut harness, &[(LIGHT_STONE_ENERGY, 1)]);
        harness.settle();

        assert_eq!(harness.used_on_world(), []);
    }

    #[test]
    fn a_gained_pouch_adds_its_item_times_the_count_in_the_same_grant() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(ORE_POUCH, 2)]);

        assert_eq!(obtained(&report), [(ORE, 6), (ORE_POUCH, 2)]);
        assert_eq!(count(&harness.world, player, ORE), 6);
        assert_eq!(count(&harness.world, player, ORE_POUCH), 0);
    }

    #[test]
    fn a_pouch_whose_item_has_no_room_is_refused_by_both_checks() {
        let mut harness = Harness::spawned();
        small_material_bag(&mut harness, 1, 1);
        give(&mut harness, &[(SINGLE, 1)]);
        let pouch = items(&[(ORE_POUCH, 1)]);

        let full = Err(Retcode::ITEM_EXCEED_LIMIT);
        assert_eq!(strict(&mut harness, &pouch), full);
        assert_eq!(loose(&mut harness, &pouch), full);

        small_material_bag(&mut harness, 2, 2);
        assert_eq!(strict(&mut harness, &pouch), Ok(()));
        assert_eq!(loose(&mut harness, &pouch), Ok(()));
    }

    #[test]
    fn a_gained_random_chest_rolls_its_drop_as_a_random_chest_in_the_same_grant() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(GAIN_CHEST, 2)]);
        harness.settle();

        assert!(report.unknown.is_empty() && report.lost.is_empty());
        let ores: u32 = report
            .obtained
            .iter()
            .filter(|item| item.item_id == ORE)
            .map(|item| item.count)
            .sum();
        assert_eq!(ores, 2);
        assert_eq!(count(&harness.world, player, ORE), 2);
        assert_eq!(count(&harness.world, player, GAIN_CHEST), 0);
        let used = PlayerEventKind::ItemUsed { item: GAIN_CHEST, count: 2 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_gained_phlogiston_item_adds_its_param_times_the_count_up_to_the_limit() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let first = give(&mut harness, &[(PHLOGISTON, 2)]);
        let raised = prop(&harness.world, player, PlayerProp::CurPhlogiston);
        give(&mut harness, &[(PHLOGISTON, 4)]);

        assert!(first.unknown.is_empty() && first.lost.is_empty());
        assert_eq!(raised, 40);
        assert_eq!(prop(&harness.world, player, PlayerProp::CurPhlogiston), 100);
        assert_eq!(count(&harness.world, player, PHLOGISTON), 0);
    }

    #[test]
    fn a_gained_chest_whose_drop_no_table_has_is_refused_and_never_used() {
        let mut harness = Harness::spawned();
        let batch = items(&[(DROPLESS_CHEST, 1)]);
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(
            give(&mut harness, &[(DROPLESS_CHEST, 1)]).unknown,
            [DROPLESS_CHEST]
        );
    }

    #[test]
    fn a_gained_chest_cycle_stops_after_eight_nested_chests() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = give(&mut harness, &[(CYCLE_CHEST, 1)]);

        assert!(report.unknown.is_empty());
        assert_eq!(count(&harness.world, player, ORE), 8);
        assert_eq!(count(&harness.world, player, CYCLE_CHEST), 0);
    }

    #[test]
    fn a_music_game_book_theme_is_granted_used_and_never_stored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = items(&[(BOOK_THEME, 1)]);
        assert_eq!(strict(&mut harness, &batch), Ok(()));

        let report = give(&mut harness, &[(BOOK_THEME, 1)]);
        harness.settle();

        assert!(report.unknown.is_empty());
        assert_eq!(obtained(&report), [(BOOK_THEME, 1)]);
        assert_eq!(count(&harness.world, player, BOOK_THEME), 0);
        let used = PlayerEventKind::ItemUsed { item: BOOK_THEME, count: 1 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn a_7_2_only_unlock_used_on_gain_is_recorded() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        give(&mut harness, &[(BOOK_THEME, 1)]);
        harness.settle();

        let unlocks = harness.world.get::<UsedUnlocks>(player);
        assert_eq!(unlocks, Some(&UsedUnlocks([BOOK_THEME].into())));
    }

    #[test]
    fn a_use_on_gain_material_is_not_classified_until_item_use_exists() {
        let mut harness = Harness::spawned();
        let batch = items(&[(ON_GAIN, 1)]);
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(give(&mut harness, &[(ON_GAIN, 1)]).unknown, [ON_GAIN]);
    }

    #[test]
    fn check_loose_refuses_a_material_already_at_its_stack_limit() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(SINGLE, 1), (ORE, 5)]);
        harness.sent();
        assert_eq!(loose(&mut harness, &items(&[(ORE, 99_999)])), Ok(()));
        assert_eq!(
            loose(&mut harness, &items(&[(ORE, 1), (SINGLE, 1)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].exceeded_item_list, [SINGLE.0]);
        assert!(notifies[0].exceeded_item_type_list.is_empty());
        assert!(notifies[0].is_drop);
    }

    #[test]
    fn check_loose_refuses_a_new_material_kind_with_material_kinds_at_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_material_bag(&mut harness, 1, 5);
        give(&mut harness, &[(ORE, 1), (MORA, 10)]);
        harness.sent();
        assert_eq!(loose(&mut harness, &items(&[(ORE, 10), (MORA, 1)])), Ok(()));
        assert_eq!(
            loose(&mut harness, &items(&[(SINGLE, 1)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert!(notifies[0].exceeded_item_list.is_empty());
        assert_eq!(notifies[0].exceeded_item_type_list, [2]);
    }

    #[test]
    fn check_loose_names_every_full_store_in_one_notify() {
        let mut harness = Harness::spawned();
        small_weapon_bag(&mut harness, 1, 5);
        give(&mut harness, &[(DULL_BLADE, 1), (SINGLE, 1)]);
        harness.sent();
        let batch = items(&[(DULL_BLADE, 1), (SINGLE, 1)]);
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::ITEM_EXCEED_LIMIT));
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].exceeded_item_list, [SINGLE.0]);
        assert_eq!(notifies[0].exceeded_item_type_list, [4]);
    }

    #[test]
    fn check_grant_refuses_a_material_past_its_stack_limit() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(ORE, 5)]);
        harness.sent();
        assert_eq!(strict(&mut harness, &items(&[(ORE, 99_994)])), Ok(()));
        assert_eq!(
            strict(&mut harness, &items(&[(ORE, 99_995)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].exceeded_item_list, [ORE.0]);
        assert!(!notifies[0].is_drop);
    }

    #[test]
    fn check_grant_refuses_new_material_kinds_past_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_material_bag(&mut harness, 1, 5);
        let two_kinds = items(&[(ORE, 1), (SINGLE, 1)]);
        assert_eq!(
            strict(&mut harness, &two_kinds),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies[0].exceeded_item_type_list, [2]);
        assert_eq!(strict(&mut harness, &items(&[(ORE, 1)])), Ok(()));
    }

    #[test]
    fn room_for_a_material_is_its_stack_limit_left_or_nothing_for_a_new_kind_at_the_limit() {
        let mut harness = Harness::spawned();
        small_material_bag(&mut harness, 2, 5);
        give(&mut harness, &[(ORE, 5)]);
        let player = harness.player;
        assert_eq!(room_for(&harness.world, player, ORE), 99_994);
        assert_eq!(room_for(&harness.world, player, SINGLE), 1);
        give(&mut harness, &[(SINGLE, 1)]);
        assert_eq!(room_for(&harness.world, player, SINGLE), 0);
        small_material_bag(&mut harness, 1, 5);
        assert_eq!(room_for(&harness.world, player, ORE), 99_994);
    }

    #[test]
    fn a_granted_artifact_reaches_the_store_change_with_its_rolled_stats() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(RELIC, 2)]);
        let guids: Vec<_> = report.obtained.iter().map(|item| item.guid).collect();
        assert_eq!(guids, [Some(Guid::new(UID, 1)), Some(Guid::new(UID, 2))]);
        let relics = relics(&mut harness);
        assert_eq!(relics.len(), 2);
        harness.settle();

        let changes = store_changes(&mut harness);
        assert_eq!(changes.len(), 1);
        let sent: Vec<_> = changes[0]
            .item_list
            .iter()
            .map(|item| {
                let Some(item::Detail::Equip(equip)) = &item.detail else {
                    panic!("not equipment: {item:?}");
                };

                let Some(equip::Detail::Reliquary(relic)) = &equip.detail else {
                    panic!("not an artifact: {equip:?}");
                };

                (
                    item.item_id,
                    relic.level,
                    relic.main_prop_id,
                    relic.append_prop_id_list.len(),
                )
            })
            .collect();
        let expected: Vec<_> = relics
            .iter()
            .map(|relic| (RELIC.0, 1, relic.main_prop, 2))
            .collect();
        assert_eq!(sent, expected);
    }

    #[test]
    fn an_artifact_the_pack_cannot_roll_is_refused_and_never_granted() {
        let mut harness = Harness::spawned();
        let batch = items(&[(UNWEIGHTED_RELIC, 1)]);
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::FAIL));
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        let report = give(&mut harness, &[(UNWEIGHTED_RELIC, 1)]);
        assert_eq!(report.unknown, [UNWEIGHTED_RELIC]);
        assert!(relics(&mut harness).is_empty());
    }

    #[test]
    fn grant_loses_artifacts_past_the_hard_limit() {
        let mut harness = Harness::spawned();
        small_relic_bag(&mut harness, 1, 2);
        let report = give(&mut harness, &[(RELIC, 3), (DULL_BLADE, 1)]);
        assert_eq!(report.obtained.len(), 3);
        assert_eq!(report.lost, items(&[(RELIC, 1)]));
        assert_eq!(relics(&mut harness).len(), 2);
    }

    #[test]
    fn check_loose_refuses_an_artifact_when_artifacts_are_already_at_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_relic_bag(&mut harness, 2, 5);
        give(&mut harness, &[(RELIC, 1)]);
        assert_eq!(loose(&mut harness, &items(&[(RELIC, 4)])), Ok(()));
        give(&mut harness, &[(RELIC, 1)]);
        harness.sent();
        let batch = items(&[(MORA, 10), (RELIC, 1)]);
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::ITEM_EXCEED_LIMIT));
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].exceeded_item_type_list, [3]);
        assert_eq!(loose(&mut harness, &items(&[(DULL_BLADE, 1)])), Ok(()));
    }

    #[test]
    fn check_grant_refuses_artifacts_past_the_soft_limit() {
        let mut harness = Harness::spawned();
        small_relic_bag(&mut harness, 2, 5);
        give(&mut harness, &[(RELIC, 1)]);
        harness.sent();
        assert_eq!(strict(&mut harness, &items(&[(RELIC, 1)])), Ok(()));
        assert_eq!(
            strict(&mut harness, &items(&[(RELIC, 2)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies[0].exceeded_item_type_list, [3]);
    }

    #[test]
    fn furniture_stacks_and_reaches_the_store_change_as_furniture() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, &[(CHAIR, 1)]);
        let report = give(&mut harness, &[(CHAIR, 1)]);
        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, player, CHAIR), 2);
        harness.settle();

        let changes = store_changes(&mut harness);
        let guid = harness
            .world
            .get::<ItemStacks>(player)
            .unwrap()
            .stack(CHAIR)
            .unwrap()
            .guid;
        let expected = Item {
            item_id: CHAIR.0,
            guid: guid.0,
            detail: Some(item::Detail::Furniture(Furniture {
                count: 2,
                ..Default::default()
            })),
            ..Default::default()
        };

        assert_eq!(changes[0].item_list, [expected]);
    }

    #[test]
    fn furniture_added_to_a_held_stack_is_clipped_but_reported_whole() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, &[(CHAIR, 1)]);
        let report = give(&mut harness, &[(CHAIR, 3)]);
        assert_eq!(count(&harness.world, player, CHAIR), 2);
        assert_eq!(report.obtained.len(), 1);
        assert_eq!(report.obtained[0].count, 3);
        assert!(report.lost.is_empty());
        harness.settle();
        harness.sent();

        let report = give(&mut harness, &[(CHAIR, 1)]);
        assert_eq!(report.obtained.len(), 1);
        assert_eq!(report.obtained[0].count, 1);
        assert!(report.lost.is_empty());
        harness.settle();
        let changes = store_changes(&mut harness);
        let detail = changes[0].item_list[0].detail.clone();
        let expected = item::Detail::Furniture(Furniture { count: 2, ..Default::default() });
        assert_eq!(detail, Some(expected));
    }

    #[test]
    fn furniture_lines_of_one_id_are_added_in_turn_so_later_ones_clip() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(CHAIR, 1), (CHAIR, 2)]);
        assert_eq!(count(&harness.world, harness.player, CHAIR), 2);
        let counts: Vec<u32> = report.obtained.iter().map(|item| item.count).collect();
        assert_eq!(counts, [1, 2]);
        assert!(report.lost.is_empty());
    }

    #[test]
    fn a_new_furniture_stack_keeps_a_count_past_its_stack_limit() {
        let mut harness = Harness::spawned();
        let report = give(&mut harness, &[(CHAIR, 3)]);
        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, harness.player, CHAIR), 3);
    }

    #[test]
    fn check_grant_fails_virtual_furniture_and_check_loose_finds_it_at_stack_limit_0() {
        let mut harness = Harness::spawned();
        let batch = items(&[(VIRTUAL_CHAIR, 1)]);
        assert_eq!(strict(&mut harness, &batch), Err(Retcode::FAIL));
        assert!(exceed_notifies(&mut harness).is_empty());
        assert_eq!(loose(&mut harness, &batch), Err(Retcode::ITEM_EXCEED_LIMIT));
        let notifies = exceed_notifies(&mut harness);
        assert_eq!(notifies[0].exceeded_item_list, [VIRTUAL_CHAIR.0]);
        assert_eq!(room_for(&harness.world, harness.player, VIRTUAL_CHAIR), 0);
    }

    #[test]
    fn the_bag_checks_hold_furniture_to_its_stack_limit_and_its_own_kind_limit() {
        let mut harness = Harness::spawned();
        small_furniture_bag(&mut harness, 1, 1);
        assert_eq!(
            strict(&mut harness, &items(&[(CHAIR, 3)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        assert_eq!(
            exceed_notifies(&mut harness)[0].exceeded_item_list,
            [CHAIR.0]
        );
        give(&mut harness, &[(CHAIR, 2)]);
        harness.sent();
        assert_eq!(
            loose(&mut harness, &items(&[(CHAIR, 1)])),
            Err(Retcode::ITEM_EXCEED_LIMIT)
        );
        assert_eq!(loose(&mut harness, &items(&[(ORE, 1)])), Ok(()));
        assert_eq!(strict(&mut harness, &items(&[(ORE, 1)])), Ok(()));
        assert_eq!(material_kinds_held(&mut harness), 0);
    }

    fn material_kinds_held(harness: &mut Harness) -> u32 {
        let data = harness.world.resource::<GameData>().0.clone();
        let player = harness.player;

        stack_kinds(&harness.world, player, &data, ItemClass::Material)
    }

    #[test]
    fn a_new_furniture_kind_past_the_hard_kind_limit_is_lost() {
        let mut harness = Harness::spawned();
        small_furniture_bag(&mut harness, 0, 0);
        let report = give(&mut harness, &[(CHAIR, 1), (ORE, 1)]);
        assert_eq!(report.lost, items(&[(CHAIR, 1)]));
        assert_eq!(count(&harness.world, harness.player, ORE), 1);
    }

    #[test]
    fn room_for_furniture_is_its_stack_room_and_for_artifacts_the_soft_limit_left() {
        let mut harness = Harness::spawned();
        small_relic_bag(&mut harness, 3, 5);
        give(&mut harness, &[(CHAIR, 1), (RELIC, 1)]);
        let player = harness.player;
        assert_eq!(room_for(&harness.world, player, CHAIR), 1);
        assert_eq!(room_for(&harness.world, player, RELIC), 2);
        assert_eq!(room_for(&harness.world, player, UNWEIGHTED_RELIC), 0);
    }
}
