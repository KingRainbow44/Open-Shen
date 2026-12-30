use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::{ItemLimitKey, NewActivityType, TypeName, TypeNamed};
use open_shen_types::{
    DropId, FightProp, Guid, ItemId, ItemLimitType, ItemType, PointId, RewardId, UnixMillis,
};
use tracing::{error, warn};

use super::equipment::{
    ChosenProps, EnhancedAt, EquipLock, PendingReshape, Reliquary, TrialEquip, Weapon,
};
use super::expire::{DeleteReturns, MaterialDeletes};
use super::limits::drop_count::{
    ActivityCounts, DropCounts, LimitTypeCounts, OutputCounts, RewardCounts,
};
use super::limits::obtain_total::ObtainTotals;
use super::limits::output::{ItemLimitRecord, ItemLimitRecords};
use super::relic::dust::{self, DustProgress};
use super::relic::guarantee::{GuaranteeCount, MainPropGuarantees};
use super::relic::lock::LockAssistance;
use super::relic::offer::ReliquaryOffers;
use super::relic::plan::EquipPlans;
use super::stacks::{
    ActivityCoins, Currency, CurrencyDebt, ItemHistory, ItemStacks, Stack, UsedUnlocks,
};
use super::use_item::cooldown::ItemCooldowns;
use super::weapon::tps::TpsWeapon;
use crate::avatar::shooter;
use crate::proto::{
    ActivityDropCountsBin, DeleteBatchesBin, DropCountsBin, GuaranteeDepotBin, ItemCompBin,
    ItemLimitCountBin, ItemLimitRecordBin, MainPropGuaranteeBin, PendingReshapeBin, ReliquaryBin,
    ReliquaryOfferBin, StackBin, TpsWeaponBin, WeaponBin,
};

pub const ITEMS: PersistEntry = PersistEntry {
    tag: "player-core/items",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<ItemStacks>(cx)
        || changed_on_root::<ItemHistory>(cx)
        || changed_on_root::<CurrencyDebt>(cx)
        || changed_on_root::<ActivityCoins>(cx)
        || changed_on_root::<ItemCooldowns>(cx)
        || changed_on_root::<MaterialDeletes>(cx)
        || changed_on_root::<DeleteReturns>(cx)
        || changed_on_root::<ItemLimitRecords>(cx)
        || changed_on_root::<DropCounts>(cx)
        || changed_on_root::<LimitTypeCounts>(cx)
        || changed_on_root::<RewardCounts>(cx)
        || changed_on_root::<ObtainTotals>(cx)
        || changed_on_root::<MainPropGuarantees>(cx)
        || changed_on_root::<UsedUnlocks>(cx)
        || changed_on_root::<ReliquaryOffers>(cx)
        || changed_on_root::<DustProgress>(cx)
        || changed_on_root::<EquipPlans>(cx)
        || changed_on_root::<LockAssistance>(cx)
        || changed_on_objects::<Weapon>(cx)
        || changed_on_objects::<EnhancedAt>(cx)
        || changed_on_objects::<Reliquary>(cx)
        || changed_on_objects::<TpsWeapon>(cx)
        || changed_on_objects::<ChosenProps>(cx)
        || changed_on_objects::<PendingReshape>(cx)
        || changed_on_objects::<EquipLock>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let weapons = cx
        .objects()
        .filter_map(|(guid, object)| weapon_to_bin(guid, object))
        .collect();
    let reliquaries = cx
        .objects()
        .filter_map(|(guid, object)| reliquary_to_bin(guid, object))
        .collect();
    let tps_weapons = cx
        .objects()
        .filter_map(|(guid, object)| tps_weapon_to_bin(guid, object))
        .collect();
    let lock = root.get::<LockAssistance>();
    ItemCompBin {
        stacks: root
            .get::<ItemStacks>()
            .map(stacks_to_bin)
            .unwrap_or_default(),
        weapons,
        reliquaries,
        history: root
            .get::<ItemHistory>()
            .map(|history| history.0.iter().map(|id| id.0).collect())
            .unwrap_or_default(),
        currency_debt: root
            .get::<CurrencyDebt>()
            .map(debt_to_bin)
            .unwrap_or_default(),
        item_cd_map: root
            .get::<ItemCooldowns>()
            .map(|cooldowns| cooldowns.0.clone())
            .unwrap_or_default(),
        deletes: root
            .get::<MaterialDeletes>()
            .map(deletes_to_bin)
            .unwrap_or_default(),
        deleted_owed: root
            .get::<DeleteReturns>()
            .map(|owed| ids_to_bin(&owed.deleted))
            .unwrap_or_default(),
        returns_owed: root
            .get::<DeleteReturns>()
            .map(|owed| ids_to_bin(&owed.returns))
            .unwrap_or_default(),
        item_limits: root
            .get::<ItemLimitRecords>()
            .map(item_limits_to_bin)
            .unwrap_or_default(),
        drop_counts: root
            .get::<DropCounts>()
            .map(|counts| counts_to_bin(counts, |drop| drop.0)),
        limit_type_counts: root
            .get::<LimitTypeCounts>()
            .map(|counts| counts_to_bin(counts, |limit| limit.0)),
        reward_counts: root
            .get::<RewardCounts>()
            .map(|counts| counts_to_bin(counts, |reward| reward.0)),
        obtain_totals: root
            .get::<ObtainTotals>()
            .map(totals_to_bin)
            .unwrap_or_default(),
        guarantee_depots: root
            .get::<MainPropGuarantees>()
            .map(guarantees_to_bin)
            .unwrap_or_default(),
        activity_coins: root
            .get::<ActivityCoins>()
            .map(|coins| coins.0.iter().map(|(item, held)| (item.0, *held)).collect())
            .unwrap_or_default(),
        used_unlocks: root
            .get::<UsedUnlocks>()
            .map(|unlocks| unlocks.0.iter().map(|id| id.0).collect())
            .unwrap_or_default(),
        reliquary_offer: root.get::<ReliquaryOffers>().map(offers_to_bin),
        dust_progress: root
            .get::<DustProgress>()
            .map(|progress| progress.0)
            .unwrap_or_default(),
        equip_plans: root
            .get::<EquipPlans>()
            .map(EquipPlans::to_bins)
            .unwrap_or_default(),
        lock_options: lock.map(LockAssistance::open_options).unwrap_or_default(),
        lock_closed_sets: lock.map(LockAssistance::closed_sets).unwrap_or_default(),
        lock_plans: lock.map(LockAssistance::to_bins).unwrap_or_default(),
        tps_weapons,
        ..Default::default()
    }
    .encode(out);

    Ok(())
}

/// A guid listed twice, stack or equipment, keeps the first.
///
/// So does an item id with two stacks.
fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = ItemCompBin::decode(bytes)?;
    let mut seen = BTreeSet::new();
    let stacks = stacks_from_bin(bin.stacks, &mut seen);
    let history = ItemHistory(bin.history.into_iter().map(ItemId).collect());
    let debt = debt_from_bin(&bin.currency_debt);
    let cooldowns = ItemCooldowns(bin.item_cd_map.into_iter().collect());
    let deletes = deletes_from_bin(bin.deletes);
    let owed = DeleteReturns {
        deleted: ids_from_bin(bin.deleted_owed),
        returns: ids_from_bin(bin.returns_owed),
    };

    let item_limits = item_limits_from_bin(bin.item_limits);
    let totals = bin.obtain_totals.into_iter();
    let totals = ObtainTotals(totals.map(|(item, count)| (ItemId(item), count)).collect());
    let root = cx.root();
    let mut root = cx.world().entity_mut(root);
    root.insert((stacks, history, debt, cooldowns, deletes, owed, item_limits));
    if let Some(drop_counts) = bin.drop_counts {
        root.insert(counts_from_bin(drop_counts, DropId));
    }

    if let Some(type_counts) = bin.limit_type_counts {
        root.insert(counts_from_bin(type_counts, ItemLimitType));
    }

    if let Some(reward_counts) = bin.reward_counts {
        root.insert(counts_from_bin(reward_counts, RewardId));
    }

    if !totals.0.is_empty() {
        root.insert(totals);
    }

    if !bin.activity_coins.is_empty() {
        let coins = bin.activity_coins.into_iter();
        root.insert(ActivityCoins(
            coins.map(|(item, held)| (ItemId(item), held)).collect(),
        ));
    }

    if !bin.guarantee_depots.is_empty() {
        root.insert(guarantees_from_bin(bin.guarantee_depots));
    }

    if !bin.used_unlocks.is_empty() {
        let unlocks = bin.used_unlocks.into_iter().map(ItemId);
        root.insert(UsedUnlocks(unlocks.collect()));
    }

    if let Some(offer) = bin.reliquary_offer {
        root.insert(offers_from_bin(offer));
    }

    if bin.dust_progress > 0 {
        root.insert(DustProgress(bin.dust_progress));
    }

    if !bin.equip_plans.is_empty() {
        root.insert(EquipPlans::from_bins(bin.equip_plans));
    }

    let lock = LockAssistance::restore(bin.lock_options, bin.lock_closed_sets, bin.lock_plans);
    if lock != LockAssistance::default() {
        root.insert(lock);
    }

    load_weapons(cx, bin.weapons, &mut seen)?;
    load_reliquaries(cx, bin.reliquaries, &mut seen)?;
    load_tps_weapons(cx, &bin.tps_weapons, &mut seen)?;

    Ok(())
}

fn load_tps_weapons(
    cx: &mut LoadCx,
    guns: &[TpsWeaponBin],
    seen: &mut BTreeSet<Guid>,
) -> Result<(), PartError> {
    let was_carried = guns.iter().any(|gun| gun.place > 0);
    let first_gun = shooter::first_gun(&cx.world().resource::<GameData>().0);
    for gun in guns {
        let guid = Guid(gun.guid);
        if !seen.insert(guid) {
            error!("gun guid {guid} is saved twice; keeping the first");
            continue;
        }

        let entity = cx.claim(guid)?;
        let item_id = ItemId(gun.item_id);
        // A server before the places saved the first gun alone, and the shooter carried it.
        let place = if was_carried {
            gun.place.checked_sub(1)
        } else {
            (first_gun == Some(item_id)).then_some(0)
        };
        let gun = TpsWeapon {
            item_id,
            accessories: gun.accessories.clone(),
            carried: place,
        };
        cx.world().entity_mut(entity).insert(gun);
    }

    Ok(())
}

fn load_weapons(
    cx: &mut LoadCx,
    weapons: Vec<WeaponBin>,
    seen: &mut BTreeSet<Guid>,
) -> Result<(), PartError> {
    for weapon in weapons {
        let guid = Guid(weapon.guid);
        if !seen.insert(guid) {
            error!("weapon guid {guid} is saved twice; keeping the first");
            continue;
        }

        let entity = cx.claim(guid)?;
        let lock = lock_of(weapon.locked);
        let mut object = cx.world().entity_mut(entity);
        if !weapon.enhanced_points.is_empty() {
            let points = weapon.enhanced_points.into_iter().map(PointId);
            object.insert(EnhancedAt(points.collect()));
        }

        object.insert((
            Weapon {
                item_id: ItemId(weapon.item_id),
                level: weapon.level,
                exp: weapon.exp,
                promote_level: weapon.promote_level,
                refinement: weapon.refinement,
            },
            lock,
        ));
    }

    Ok(())
}

fn load_reliquaries(
    cx: &mut LoadCx,
    reliquaries: Vec<ReliquaryBin>,
    seen: &mut BTreeSet<Guid>,
) -> Result<(), PartError> {
    for relic in reliquaries {
        let guid = Guid(relic.guid);
        if !seen.insert(guid) {
            error!("artifact guid {guid} is saved twice; keeping the first");
            continue;
        }

        let entity = cx.claim(guid)?;
        let mut object = cx.world().entity_mut(entity);
        if !relic.chosen_props.is_empty() {
            object.insert(ChosenProps(props_from_bin(&relic.chosen_props)));
        }

        if let Some(pending) = relic.pending {
            object.insert(PendingReshape {
                append_props: pending.append_prop_ids,
                chosen: props_from_bin(&pending.chosen_props),
            });
        }

        object.insert((
            Reliquary {
                item_id: ItemId(relic.item_id),
                level: relic.level,
                exp: relic.exp,
                main_prop: relic.main_prop_id,
                append_props: relic.append_prop_ids,
            },
            lock_of(relic.locked),
        ));
    }

    Ok(())
}

fn deletes_to_bin(deletes: &MaterialDeletes) -> BTreeMap<u32, DeleteBatchesBin> {
    let bin = |batches: &BTreeMap<u32, u32>| DeleteBatchesBin {
        count_by_delete_time: batches.clone(),
        ..Default::default()
    };
    deletes
        .0
        .iter()
        .map(|(item, batches)| (item.0, bin(batches)))
        .collect()
}

fn deletes_from_bin(bins: BTreeMap<u32, DeleteBatchesBin>) -> MaterialDeletes {
    let batches = bins
        .into_iter()
        .map(|(item, bin)| (ItemId(item), bin.count_by_delete_time));
    MaterialDeletes(batches.collect())
}

/// Counts in key order, so an unchanged record saves the same bytes.
fn item_limits_to_bin(records: &ItemLimitRecords) -> BTreeMap<u32, ItemLimitRecordBin> {
    let record_bin = |record: &ItemLimitRecord| {
        let mut counts: Vec<ItemLimitCountBin> = record
            .counts
            .iter()
            .map(|(key, &count)| ItemLimitCountBin {
                item_type: key.item_type.code(),
                index_value: key.index,
                count,
                ..Default::default()
            })
            .collect();
        counts.sort_by_key(|bin| (bin.item_type, bin.index_value));
        ItemLimitRecordBin {
            last_refresh_ms: record.last_refresh.0,
            counts,
            ..Default::default()
        }
    };

    records
        .0
        .iter()
        .map(|(limit, record)| (limit.0, record_bin(record)))
        .collect()
}

/// A count of an item type this server does not know is dropped.
fn item_limits_from_bin(bins: BTreeMap<u32, ItemLimitRecordBin>) -> ItemLimitRecords {
    let mut records = BTreeMap::new();
    for (limit, bin) in bins {
        let mut counts = HashMap::with_capacity(bin.counts.len());
        for count in bin.counts {
            let Some(item_type) = ItemType::from_code(count.item_type) else {
                warn!(
                    "item limit {limit} counts unknown item type {}",
                    count.item_type
                );
                continue;
            };
            let key = ItemLimitKey { item_type, index: count.index_value };
            counts.insert(key, count.count);
        }

        let record = ItemLimitRecord {
            last_refresh: UnixMillis(bin.last_refresh_ms),
            counts,
        };

        records.insert(ItemLimitType(limit), record);
    }

    ItemLimitRecords(records)
}

fn guarantees_to_bin(guarantees: &MainPropGuarantees) -> BTreeMap<u32, GuaranteeDepotBin> {
    let mut depots = BTreeMap::new();
    for (&depot, counts) in &guarantees.0 {
        let main_props = counts
            .iter()
            .map(|(&main_prop, count)| {
                let bin = MainPropGuaranteeBin {
                    miss_count: count.miss_count,
                    guarantee_count: count.guarantee_count,
                    ..Default::default()
                };
                (main_prop, bin)
            })
            .collect();
        let bin = GuaranteeDepotBin { main_props, ..Default::default() };
        depots.insert(depot, bin);
    }

    depots
}

fn guarantees_from_bin(bins: BTreeMap<u32, GuaranteeDepotBin>) -> MainPropGuarantees {
    let mut guarantees = BTreeMap::new();
    for (depot, bin) in bins {
        let counts = bin.main_props.into_iter().map(|(main_prop, bin)| {
            let count = GuaranteeCount {
                miss_count: bin.miss_count,
                guarantee_count: bin.guarantee_count,
            };
            (main_prop, count)
        });
        guarantees.insert(depot, counts.collect());
    }

    MainPropGuarantees(guarantees)
}

fn totals_to_bin(totals: &ObtainTotals) -> BTreeMap<u32, u32> {
    totals
        .0
        .iter()
        .map(|(item, &count)| (item.0, count))
        .collect()
}

fn counts_to_bin<K>(counts: &OutputCounts<K>, code: impl Fn(&K) -> u32) -> DropCountsBin
where
    K: std::hash::Hash + Eq + Send + Sync + 'static,
{
    let codes = |held: &HashMap<K, u32>| -> BTreeMap<u32, u32> {
        held.iter()
            .map(|(key, &count)| (code(key), count))
            .collect()
    };
    let activity_bin = |record: &ActivityCounts<K>| ActivityDropCountsBin {
        last_refresh_ms: record.last_refresh.0,
        counts: codes(&record.counts),
        ..Default::default()
    };
    let activities = counts
        .activities
        .iter()
        .map(|(kind, record)| (activity_name(kind).to_owned(), activity_bin(record)))
        .collect();

    DropCountsBin {
        daily_refresh_ms: counts.daily_refresh.0,
        daily: codes(&counts.daily),
        history: codes(&counts.history),
        activities,
        ..Default::default()
    }
}

fn counts_from_bin<K>(bin: DropCountsBin, key: impl Fn(u32) -> K + Copy) -> OutputCounts<K>
where
    K: std::hash::Hash + Eq + Send + Sync + 'static,
{
    let keys = |held: BTreeMap<u32, u32>| -> HashMap<K, u32> {
        held.into_iter()
            .map(|(code, count)| (key(code), count))
            .collect()
    };
    let activity = |(name, record): (String, ActivityDropCountsBin)| {
        let counts = ActivityCounts {
            last_refresh: UnixMillis(record.last_refresh_ms),
            counts: keys(record.counts),
        };
        (activity_type(name), counts)
    };

    OutputCounts {
        daily_refresh: UnixMillis(bin.daily_refresh_ms),
        daily: keys(bin.daily),
        history: keys(bin.history),
        activities: bin.activities.into_iter().map(activity).collect(),
    }
}

fn activity_name(kind: &TypeName<NewActivityType>) -> &str {
    match kind {
        TypeName::Known(known) => known.excel_name(),
        TypeName::Unknown(name) => name,
    }
}

fn activity_type(name: String) -> TypeName<NewActivityType> {
    match NewActivityType::from_excel_name(&name) {
        Some(known) => TypeName::Known(known),
        None => TypeName::Unknown(name.into()),
    }
}

fn ids_to_bin(counts: &BTreeMap<ItemId, u32>) -> BTreeMap<u32, u32> {
    counts
        .iter()
        .map(|(item, &count)| (item.0, count))
        .collect()
}

fn ids_from_bin(counts: BTreeMap<u32, u32>) -> BTreeMap<ItemId, u32> {
    counts
        .into_iter()
        .map(|(item, count)| (ItemId(item), count))
        .collect()
}

fn lock_of(locked: bool) -> EquipLock {
    if locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    }
}

fn stacks_to_bin(stacks: &ItemStacks) -> Vec<StackBin> {
    stacks
        .iter()
        .map(|(item_id, stack)| StackBin {
            item_id: item_id.0,
            guid: stack.guid.0,
            count: stack.count,
            ..Default::default()
        })
        .collect()
}

fn stacks_from_bin(bins: Vec<StackBin>, seen: &mut BTreeSet<Guid>) -> ItemStacks {
    let mut stacks = ItemStacks::default();
    for bin in bins {
        let (item_id, guid) = (ItemId(bin.item_id), Guid(bin.guid));
        if stacks.stack(item_id).is_some() {
            error!("item {item_id} is saved as two stacks; keeping the first");
            continue;
        }

        if !seen.insert(guid) {
            error!("stack guid {guid} is saved twice; keeping the first");
            continue;
        }

        let stack = Stack { guid, count: bin.count };
        stacks.set(item_id, stack);
    }

    stacks
}

fn debt_to_bin(debt: &CurrencyDebt) -> BTreeMap<u32, u32> {
    debt.0
        .iter()
        .map(|(currency, owed)| (currency.item_id().0, *owed))
        .collect()
}

/// Only a debt currency with something owed is kept.
///
/// Anything else is dropped with a warning.
fn debt_from_bin(bins: &BTreeMap<u32, u32>) -> CurrencyDebt {
    let mut debt = CurrencyDebt::default();
    for (&item_id, &owed) in bins {
        let currency = Currency::from_item(ItemId(item_id));
        match currency.filter(|currency| currency.debt_prop().is_some()) {
            Some(currency) if owed > 0 => {
                debt.0.insert(currency, owed);
            }
            _ => warn!("dropped a saved debt of {owed} on item {item_id}, which carries none"),
        }
    }

    debt
}

fn offers_to_bin(offers: &ReliquaryOffers) -> ReliquaryOfferBin {
    ReliquaryOfferBin {
        cycle: offers.cycle,
        half_progress: offers.half_progress,
        elixirs_made: offers.elixirs_made,
        defined: offers.defined.clone().into_iter().collect(),
        ..Default::default()
    }
}

fn offers_from_bin(bin: ReliquaryOfferBin) -> ReliquaryOffers {
    ReliquaryOffers {
        cycle: bin.cycle,
        half_progress: bin.half_progress,
        elixirs_made: bin.elixirs_made,
        defined: bin.defined.into_iter().collect(),
    }
}

/// A code this build doesn't know is dropped.
fn props_from_bin(codes: &[u32]) -> Vec<FightProp> {
    codes
        .iter()
        .filter_map(|&code| FightProp::from_code(code))
        .collect()
}

fn reliquary_to_bin(guid: Guid, object: EntityRef) -> Option<ReliquaryBin> {
    let relic = object
        .get::<Reliquary>()
        .filter(|_| !object.contains::<TrialEquip>())?;
    Some(ReliquaryBin {
        guid: guid.0,
        item_id: relic.item_id.0,
        level: relic.level,
        exp: relic.exp,
        main_prop_id: relic.main_prop,
        append_prop_ids: relic.append_props.clone(),
        locked: object.get::<EquipLock>() == Some(&EquipLock::Locked),
        chosen_props: object
            .get::<ChosenProps>()
            .map(|chosen| dust::codes(&chosen.0))
            .unwrap_or_default(),
        pending: object
            .get::<PendingReshape>()
            .map(|pending| PendingReshapeBin {
                append_prop_ids: pending.append_props.clone(),
                chosen_props: dust::codes(&pending.chosen),
                ..Default::default()
            }),
        ..Default::default()
    })
}

fn tps_weapon_to_bin(guid: Guid, object: EntityRef) -> Option<TpsWeaponBin> {
    let gun = object.get::<TpsWeapon>()?;
    Some(TpsWeaponBin {
        guid: guid.0,
        item_id: gun.item_id.0,
        accessories: gun.accessories.clone(),
        place: gun.carried.map_or(0, |place| place + 1),
        ..Default::default()
    })
}

fn weapon_to_bin(guid: Guid, object: EntityRef) -> Option<WeaponBin> {
    let weapon = object
        .get::<Weapon>()
        .filter(|_| !object.contains::<TrialEquip>())?;
    let locked = object.get::<EquipLock>() == Some(&EquipLock::Locked);

    Some(WeaponBin {
        guid: guid.0,
        item_id: weapon.item_id.0,
        level: weapon.level,
        exp: weapon.exp,
        promote_level: weapon.promote_level,
        refinement: weapon.refinement,
        locked,
        enhanced_points: object
            .get::<EnhancedAt>()
            .map(EnhancedAt::ids)
            .unwrap_or_default(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, BOOK_THEME, DULL_BLADE, Harness, NOW, RELIC, UID};
    use crate::item::{EquipInit, TrialGear, count, grant, grant_equipment, item_proto};

    const MORA: ItemId = ItemId(202);

    fn weapon_bin(guid: Guid, item_id: ItemId) -> WeaponBin {
        WeaponBin {
            guid: guid.0,
            item_id: item_id.0,
            level: 1,
            ..Default::default()
        }
    }

    fn restored(bin: &ItemCompBin) -> Harness {
        let mut envelope = SaveEnvelope::default();
        let blob = StoredBlob {
            schema: SchemaVersion(1),
            data: bin.encode_to_vec().into(),
        };
        envelope.components.insert(ITEMS.tag.to_owned(), blob);

        Harness::restored(&envelope, NOW, false)
    }

    fn weapons(harness: &mut Harness) -> Vec<(Guid, Weapon)> {
        let mut weapons: Vec<_> = harness
            .world
            .query::<(&ObjectGuid, &Weapon)>()
            .iter(&harness.world)
            .map(|(guid, weapon)| (guid.0, *weapon))
            .collect();
        weapons.sort_unstable_by_key(|(guid, _)| *guid);

        weapons
    }

    #[test]
    fn item_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x0a\x0e".as_slice(),
            b"\x08\xca\x01",
            b"\x11\x03\x00\x00\x00\x11\x27\x00\x00",
            b"\x18\x32",
            b"\x12\x12",
            b"\x09\x02\x00\x00\x00\x11\x27\x00\x00",
            b"\x10\xdd\x56",
            b"\x18\x01",
            b"\x30\x02",
            b"\x38\x01",
            b"\x22\x04\xca\x01\xdd\x56",
        ]
        .concat();
        let bin = ItemCompBin::decode(&bytes).unwrap();
        let expected = ItemCompBin {
            stacks: vec![StackBin {
                item_id: MORA.0,
                guid: Guid::new(UID, 3).0,
                count: 50,
                ..Default::default()
            }],
            weapons: vec![WeaponBin {
                refinement: 2,
                locked: true,
                ..weapon_bin(Guid::new(UID, 2), DULL_BLADE)
            }],
            history: vec![MORA.0, DULL_BLADE.0],
            ..Default::default()
        };

        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn weapons_round_trip_with_their_lock() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        for item_id in [DULL_BLADE, AQUILA_FAVONIA] {
            grant_equipment(&mut harness.world, player, item_id, EquipInit::NEW_WEAPON);
        }

        let saved = weapons(&mut harness);
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(weapons(&mut restored), saved);
        let world = &restored.world;
        let aquila = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 2))
            .unwrap();
        assert_eq!(world.get::<EquipLock>(aquila), Some(&EquipLock::Locked));
        assert!(world.get::<EquipSummary>(aquila).is_some());
    }

    #[test]
    fn trial_gear_is_not_saved() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let holder = spawn_object(&mut harness.world, player, Guid::new(UID, 7)).unwrap();
        let weapon = Weapon {
            item_id: DULL_BLADE,
            level: 1,
            exp: 0,
            promote_level: 0,
            refinement: 0,
        };

        let gear = TrialGear::Weapon(weapon);
        crate::item::spawn_trial_equip(&mut harness.world, player, holder, gear).unwrap();
        grant_equipment(
            &mut harness.world,
            player,
            AQUILA_FAVONIA,
            EquipInit::NEW_WEAPON,
        );
        let envelope = harness.snapshot();

        let blob = &envelope.components[ITEMS.tag];
        let bin = ItemCompBin::decode(&blob.data).unwrap();
        let saved: Vec<u32> = bin.weapons.iter().map(|weapon| weapon.item_id).collect();
        assert_eq!(saved, [AQUILA_FAVONIA.0]);
    }

    fn relics(harness: &mut Harness) -> Vec<(Guid, Reliquary, EquipLock)> {
        let mut relics: Vec<_> = harness
            .world
            .query::<(&ObjectGuid, &Reliquary, &EquipLock)>()
            .iter(&harness.world)
            .map(|(guid, relic, lock)| (guid.0, relic.clone(), *lock))
            .collect();
        relics.sort_unstable_by_key(|(guid, _, _)| *guid);

        relics
    }

    #[test]
    fn artifacts_round_trip_with_their_stats_and_lock() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = [ItemCount { item: RELIC, count: 2 }];
        grant(
            &mut harness.world,
            player,
            &batch,
            ActionReasonType::NONE.into(),
        );
        let first = harness
            .world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        harness.world.entity_mut(first).insert(EquipLock::Locked);
        let saved = relics(&mut harness);
        assert_eq!(saved.len(), 2);
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(relics(&mut restored), saved);
        let entity = restored
            .world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 2))
            .unwrap();
        assert!(item_proto(&restored.world, entity).is_some());
    }

    #[test]
    fn an_artifact_missing_from_the_pack_survives_a_load_and_save_unchanged() {
        let bin = ItemCompBin {
            reliquaries: vec![ReliquaryBin {
                guid: Guid::new(UID, 1).0,
                item_id: 42,
                level: 5,
                main_prop_id: 10001,
                append_prop_ids: vec![501021, 501021],
                locked: true,
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut harness = restored(&bin);
        let world = &harness.world;
        let entity = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        assert_eq!(item_proto(world, entity), None);

        let resaved = harness.snapshot();
        let blob = &resaved.components[ITEMS.tag];
        assert_eq!(ItemCompBin::decode(&blob.data).unwrap(), bin);
    }

    #[test]
    fn a_weapon_missing_from_the_pack_survives_a_load_and_save_unchanged() {
        let bin = ItemCompBin {
            weapons: vec![weapon_bin(Guid::new(UID, 1), ItemId(42))],
            ..Default::default()
        };

        let mut harness = restored(&bin);
        let world = &harness.world;
        let entity = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        assert_eq!(item_proto(world, entity), None);

        let resaved = harness.snapshot();
        let blob = &resaved.components[ITEMS.tag];
        assert_eq!(ItemCompBin::decode(&blob.data).unwrap(), bin);
    }

    #[test]
    fn a_guid_listed_twice_keeps_its_first_weapon() {
        let guid = Guid::new(UID, 1);
        let bin = ItemCompBin {
            weapons: vec![
                weapon_bin(guid, DULL_BLADE),
                weapon_bin(guid, AQUILA_FAVONIA),
            ],
            ..Default::default()
        };

        let mut harness = restored(&bin);
        let kept: Vec<_> = weapons(&mut harness)
            .into_iter()
            .map(|(guid, weapon)| (guid, weapon.item_id))
            .collect();
        assert_eq!(kept, [(guid, DULL_BLADE)]);
    }

    #[test]
    fn stacks_and_history_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let items = [
            ItemCount { item: MORA, count: 75 },
            ItemCount { item: DULL_BLADE, count: 1 },
        ];
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::NONE.into(),
        );
        let stacks = harness.world.get::<ItemStacks>(player).cloned().unwrap();
        let history = harness.world.get::<ItemHistory>(player).cloned().unwrap();
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let player = restored.player;
        assert_eq!(world.get::<ItemStacks>(player), Some(&stacks));
        assert_eq!(world.get::<ItemHistory>(player), Some(&history));
        assert_eq!(count(world, player, MORA), 75);
        let guid = stacks.stack(MORA).unwrap().guid;
        assert_eq!(
            world.get::<ItemStacks>(player).unwrap().item_by_guid(guid),
            Some(MORA)
        );
    }

    #[test]
    fn currency_debt_round_trips_and_drops_a_currency_without_debt() {
        let bin = ItemCompBin {
            currency_debt: [(201, 50), (106, 9), (42, 3), (202, 0)].into(),
            ..Default::default()
        };

        let harness = restored(&bin);
        let debt = harness.world.get::<CurrencyDebt>(harness.player).unwrap();
        assert_eq!(debt.0, [(Currency::Primogem, 50)].into());

        let mut harness = Harness::spawned();
        let owed = CurrencyDebt([(Currency::Mora, 7), (Currency::GcgCoin, 2)].into());
        harness
            .world
            .entity_mut(harness.player)
            .insert(owed.clone());
        let envelope = harness.snapshot();
        let saved = ItemCompBin::decode(&envelope.components[ITEMS.tag].data).unwrap();
        assert_eq!(saved.currency_debt, [(202, 7), (205, 2)].into());
        let restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(
            restored.world.get::<CurrencyDebt>(restored.player),
            Some(&owed)
        );
    }

    #[test]
    fn activity_coins_round_trip() {
        let mut harness = Harness::spawned();
        let coins = ActivityCoins([(ItemId(190), 12), (ItemId(115), 3)].into());
        harness
            .world
            .entity_mut(harness.player)
            .insert(coins.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        assert_eq!(
            restored.world.get::<ActivityCoins>(restored.player),
            Some(&coins)
        );
    }

    #[test]
    fn used_unlocks_survive_a_relog() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let theme = [ItemCount { item: BOOK_THEME, count: 1 }];
        grant(
            &mut harness.world,
            player,
            &theme,
            ActionReasonType::SHOP.into(),
        );

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let unlocks = restored.world.get::<UsedUnlocks>(restored.player);
        assert_eq!(unlocks, Some(&UsedUnlocks([BOOK_THEME].into())));
    }

    #[test]
    fn a_save_from_before_used_unlocks_loads_with_none_and_records_the_next() {
        let bin = ItemCompBin { history: vec![MORA.0], ..Default::default() };
        let mut harness = restored(&bin);
        let player = harness.player;
        assert_eq!(harness.world.get::<UsedUnlocks>(player), None);

        let theme = [ItemCount { item: BOOK_THEME, count: 1 }];
        grant(
            &mut harness.world,
            player,
            &theme,
            ActionReasonType::SHOP.into(),
        );
        let resaved = harness.snapshot();

        let saved = ItemCompBin::decode(&resaved.components[ITEMS.tag].data).unwrap();
        assert_eq!(saved.history, [MORA.0, BOOK_THEME.0]);
        assert_eq!(saved.used_unlocks, [BOOK_THEME.0]);
    }

    #[test]
    fn main_prop_guarantees_round_trip() {
        let mut harness = Harness::spawned();
        let count = |miss_count, guarantee_count| GuaranteeCount { miss_count, guarantee_count };
        let depot_1 = [(10004, count(3, 21)), (10007, count(0, 55))];
        let guarantees = MainPropGuarantees([(1, depot_1.into()), (2, BTreeMap::new())].into());
        harness
            .world
            .entity_mut(harness.player)
            .insert(guarantees.clone());

        let envelope = harness.snapshot();
        let saved = ItemCompBin::decode(&envelope.components[ITEMS.tag].data).unwrap();
        assert_eq!(
            saved.guarantee_depots[&1].main_props[&10004].guarantee_count,
            21
        );
        let restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(
            restored.world.get::<MainPropGuarantees>(restored.player),
            Some(&guarantees)
        );
    }

    #[test]
    fn cooldowns_round_trip() {
        let mut harness = Harness::spawned();
        let cooldowns = ItemCooldowns([(98, 300_000), (1, 5_000)].into());
        harness
            .world
            .entity_mut(harness.player)
            .insert(cooldowns.clone());
        let envelope = harness.snapshot();
        let saved = ItemCompBin::decode(&envelope.components[ITEMS.tag].data).unwrap();
        assert_eq!(saved.item_cd_map, [(1, 5_000), (98, 300_000)].into());
        let restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(
            restored.world.get::<ItemCooldowns>(restored.player),
            Some(&cooldowns)
        );
    }

    #[test]
    fn a_guid_shared_by_a_stack_and_a_weapon_keeps_the_stack() {
        let guid = Guid::new(UID, 1);
        let stack = |item_id: ItemId, guid: Guid| StackBin {
            item_id: item_id.0,
            guid: guid.0,
            count: 5,
            ..Default::default()
        };

        let bin = ItemCompBin {
            stacks: vec![
                stack(MORA, guid),
                stack(MORA, Guid::new(UID, 2)),
                stack(ItemId(201), guid),
            ],
            weapons: vec![weapon_bin(guid, DULL_BLADE)],
            ..Default::default()
        };

        let mut harness = restored(&bin);
        let world = &harness.world;
        let stacks = world.get::<ItemStacks>(harness.player).unwrap();
        let kept: Vec<_> = stacks.iter().collect();
        assert_eq!(kept, [(MORA, Stack { guid, count: 5 })]);
        assert!(weapons(&mut harness).is_empty());
    }
}
