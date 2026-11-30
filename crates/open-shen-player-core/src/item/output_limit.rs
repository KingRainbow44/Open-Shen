use std::collections::{BTreeMap, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_resources::drop::{self, DropError};
use open_shen_resources::{ItemLimitKey, ItemLimitRefresh, OutputLimit, ResourcePack};
use open_shen_types::{DropId, ItemCount, ItemId, ItemLimitType, ItemType, UnixMillis};
use tracing::debug;

use super::ActionReason;
use super::drop_count;
use super::obtain_total::{Obtain, cut_to_totals};
use crate::basic::daily::{DailyRules, last_boundary, local_month, local_week};

/// Official `item_limit_record_map_`: per limit type, what it handed out since its last refresh.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemLimitRecords(pub BTreeMap<ItemLimitType, ItemLimitRecord>);

/// Official `ItemLimitRecord`; only keys the limit type caps are counted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemLimitRecord {
    pub last_refresh: UnixMillis,
    pub counts: HashMap<ItemLimitKey, u32>,
}

/// Official `checkOutputLimitBeforeCheckAddItemBatch`: each line alone against the counts.
pub(super) fn check_output_limit(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let Some(limit) = output_limit(&data, reason.item_limit) else {
        return Ok(());
    };

    let forbid_all = forbids_all(&data);
    let refused = with_record(world, player, reason.item_limit, limit.refresh, |record| {
        let forbidden = |line: &ItemCount| {
            capped(&data, limit, line.item)
                .is_some_and(|key| forbids(limit, record, key, line.count, forbid_all))
        };
        items.iter().any(forbidden)
    });
    if refused {
        return Err(Retcode::ITEM_EXCEED_OUTPUT_LIMIT);
    }

    Ok(())
}

/// Official `checkOutputLimitAndModifyItemParams`: cut to the totals, forbidden lines out, counted.
pub(super) fn limit_output(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> (Vec<ItemCount>, Vec<ItemCount>) {
    let (items, mut lost) = cut_to_totals(world, player, items, reason.item_limit, Obtain::Granted);
    let data = world.resource::<GameData>().0.clone();
    let Some(limit) = output_limit(&data, reason.item_limit) else {
        return (items, lost);
    };

    let forbid_all = forbids_all(&data);
    with_record(world, player, reason.item_limit, limit.refresh, |record| {
        let mut kept = Vec::new();
        for line in items {
            let Some(key) = capped(&data, limit, line.item) else {
                kept.push(line);
                continue;
            };
            if forbids(limit, record, key, line.count, forbid_all) {
                debug!(
                    "{} of item {} past twice its output cap",
                    line.count, line.item
                );
                lost.push(line);
                continue;
            }
            if alerts(limit, record, key, line.count) {
                debug!(
                    "output alert: {} of item {} pass its cap under {}",
                    line.count, line.item, reason.item_limit
                );
            }

            let counted = record.counts.entry(key).or_default();
            *counted = counted.saturating_add(line.count);
            kept.push(line);
        }

        (kept, lost)
    })
}

/// Counts every capped line, forbidding none: for a grant already checked, so nothing is lost.
pub fn count_output(world: &mut World, player: Entity, items: &[ItemCount], limit: ItemLimitType) {
    let data = world.resource::<GameData>().0.clone();
    let Some(output) = output_limit(&data, limit) else {
        return;
    };

    with_record(world, player, limit, output.refresh, |record| {
        for line in items {
            if let Some(key) = capped(&data, output, line.item) {
                let counted = record.counts.entry(key).or_default();
                *counted = counted.saturating_add(line.count);
            }
        }
    });
}

/// Official `dropItems` fails both ways, so a refused roll stays as much a failure as a broken one.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RollError {
    #[error(transparent)]
    Drop(#[from] DropError),
    #[error("drop {0} refused: the rolls pass its row's counts")]
    Refused(DropId),
}

/// Official `DropUtils::dropItems`: the roll at `level`, none past its row's counts, filtered.
pub fn roll_drop(
    world: &mut World,
    player: Entity,
    drop: DropId,
    count: u32,
    level: u32,
    limit: ItemLimitType,
) -> Result<Vec<ItemCount>, RollError> {
    let data = world.resource::<GameData>().0.clone();
    let rolled = {
        let mut rng = world.resource_mut::<WorldRng>();
        drop::roll(&data, drop, count, level, &mut |bound| rng.below(bound))?
    };
    if !drop_count::check_and_record(world, player, drop, count, limit) {
        return Err(RollError::Refused(drop));
    }

    Ok(limit_drop(world, player, &rolled, limit))
}

/// Official `checkOutputLimitAndModifyItemParamsOnDrop`: cut to the totals, forbidden lines out.
pub fn limit_drop(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    limit: ItemLimitType,
) -> Vec<ItemCount> {
    let (items, _) = cut_to_totals(world, player, items, limit, Obtain::Dropped);
    let data = world.resource::<GameData>().0.clone();
    let Some(output) = output_limit(&data, limit) else {
        return items;
    };

    let forbid_all = forbids_all(&data);
    with_record(world, player, limit, output.refresh, |record| {
        let allowed = |line: &&ItemCount| {
            capped(&data, output, line.item)
                .is_none_or(|key| !forbids(output, record, key, line.count, forbid_all))
        };
        items.iter().filter(allowed).copied().collect()
    })
}

/// Official `isNeedCheckItemLimit` then `findOutputLimitConfig`; one capping nothing is skipped.
fn output_limit(data: &ResourcePack, limit: ItemLimitType) -> Option<&OutputLimit> {
    let unchecked = [
        ItemLimitType::NONE,
        ItemLimitType::UNLIMITED,
        ItemLimitType::GM,
    ];
    if unchecked.contains(&limit) {
        return None;
    }
    let limit = data.item().item_limits.get(limit)?;
    (!limit.caps.is_empty()).then_some(limit)
}

/// Official `getItemIndexKey`, kept only when the limit type caps it.
fn capped(data: &ResourcePack, limit: &OutputLimit, item: ItemId) -> Option<ItemLimitKey> {
    let tables = data.item();
    let key = |item_type, index| ItemLimitKey { item_type, index };
    let key = if let Some(row) = data.weapon().weapons.get(item) {
        key(ItemType::Weapon, row.rank_level)
    } else if let Some(row) = tables.reliquaries.get(item) {
        key(ItemType::Reliquary, row.rank_level)
    } else if let Some(row) = tables.materials.get(item) {
        key(row.item_type, item.0)
    } else if tables.furniture.contains(item) {
        key(ItemType::Furniture, item.0)
    } else {
        return None;
    };
    limit.caps.contains_key(&key).then_some(key)
}

/// Official `checkIsItemLimitValid` then `isCanForbidItemOutput`: past the cap alone only alerts.
fn forbids(
    limit: &OutputLimit,
    record: &ItemLimitRecord,
    key: ItemLimitKey,
    count: u32,
    forbid_all: bool,
) -> bool {
    let past = count > 0 && held_after(record, key, count) > cap(limit, key).saturating_mul(2);
    past && (forbid_all || limit.forbiddable.contains(&key))
}

/// Official `checkIsItemLimitValid`'s grant alarm: past the cap but not twice it, row not quiet.
fn alerts(limit: &OutputLimit, record: &ItemLimitRecord, key: ItemLimitKey, count: u32) -> bool {
    let cap = cap(limit, key);
    let held = held_after(record, key, count);
    count > 0 && held > cap && held <= cap.saturating_mul(2) && !limit.alert_free.contains(&key)
}

fn cap(limit: &OutputLimit, key: ItemLimitKey) -> u32 {
    limit.caps.get(&key).copied().unwrap_or(u32::MAX)
}

fn held_after(record: &ItemLimitRecord, key: ItemLimitKey, count: u32) -> u32 {
    record
        .counts
        .get(&key)
        .copied()
        .unwrap_or(0)
        .saturating_add(count)
}

/// Official `getIsOutputLimitCanForbid`: `CONST_VALUE_OUTPUT_LIMIT_SWITCH`, empty (off) in 7.2.
fn forbids_all(data: &ResourcePack) -> bool {
    data.item()
        .const_values
        .u32_at(OUTPUT_LIMIT_SWITCH, 0)
        .is_some_and(|on| on != 0)
}

const OUTPUT_LIMIT_SWITCH: &str = "CONST_VALUE_OUTPUT_LIMIT_SWITCH";

/// Runs `f` on the player's record for `limit_type`, refreshed first as official does on each use.
fn with_record<R>(
    world: &mut World,
    player: Entity,
    limit_type: ItemLimitType,
    refresh: ItemLimitRefresh,
    f: impl FnOnce(&mut ItemLimitRecord) -> R,
) -> R {
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<ItemLimitRecords>().or_default().into_mut();
    let record = records.0.entry(limit_type).or_default();
    if refreshes(refresh, record.last_refresh, now, rules) {
        *record = ItemLimitRecord {
            last_refresh: now,
            counts: HashMap::new(),
        };
    }

    f(record)
}

/// Official `refreshItemLimitRecord`: true when `now` falls in a later period than `last`.
fn refreshes(
    refresh: ItemLimitRefresh,
    last: UnixMillis,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let month = |at| local_month(last_boundary(at, rules), rules);
    match refresh {
        ItemLimitRefresh::Daily => last_boundary(last, rules) != last_boundary(now, rules),
        ItemLimitRefresh::Weekly => local_week(last, rules) != local_week(now, rules),
        ItemLimitRefresh::Monthly => month(last) != month(now),
        ItemLimitRefresh::None | ItemLimitRefresh::Persistent => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::TimeZone;

    use super::*;
    use crate::basic::testing::{
        DAILY_LIMIT, DULL_BLADE, FINE_ORE, HUNTERS_BOW, Harness, LOOT_CHEST_DROP, MYSTIC_ORE, NOW,
        ORE, PERSISTENT_LIMIT, UID, UNCAPPED_LIMIT, const_values_and, test_pack_with,
    };
    use crate::intent::SendOverflowMail;
    use crate::item::{GrantOrMail, check_grant, count, count_output, grant, grant_or_mail};

    const REASON: ActionReasonType = ActionReasonType::GM;
    const DAY: Duration = Duration::from_secs(86_400);

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn limited(limit: ItemLimitType) -> ActionReason {
        ActionReason::limited(REASON, limit)
    }

    fn counted(harness: &Harness, limit: ItemLimitType, key: ItemLimitKey) -> Option<u32> {
        let records = harness.world.get::<ItemLimitRecords>(harness.player)?;
        records.0.get(&limit)?.counts.get(&key).copied()
    }

    fn material(item: ItemId) -> ItemLimitKey {
        ItemLimitKey {
            item_type: ItemType::Material,
            index: item.0,
        }
    }

    #[test]
    fn a_line_past_twice_its_cap_on_a_forbidding_row_is_lost_whole_and_left_uncounted() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = limited(PERSISTENT_LIMIT);

        grant(&mut harness.world, player, &[line(ORE, 150)], reason);
        let report = grant(&mut harness.world, player, &[line(ORE, 60)], reason);
        assert_eq!(report.lost, [line(ORE, 60)]);
        assert!(report.obtained.is_empty());
        let report = grant(&mut harness.world, player, &[line(ORE, 50)], reason);
        assert!(report.lost.is_empty());

        assert_eq!(count(&harness.world, player, ORE), 200);
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(ORE)),
            Some(200)
        );
    }

    #[test]
    fn the_forbid_all_switch_makes_a_cap_whose_row_does_not_forbid_forbid() {
        let values = const_values_and(OUTPUT_LIMIT_SWITCH, &["1"]);
        let mut harness =
            Harness::restored_on(test_pack_with(values), &Default::default(), NOW, true);
        let player = harness.player;
        let reason = limited(PERSISTENT_LIMIT);

        let report = grant(&mut harness.world, player, &[line(FINE_ORE, 3)], reason);
        let refused = check_grant(&mut harness.world, player, &[line(FINE_ORE, 3)], reason);

        assert_eq!(report.lost, [line(FINE_ORE, 3)]);
        assert_eq!(refused, Err(Retcode::ITEM_EXCEED_OUTPUT_LIMIT));
    }

    #[test]
    fn lines_of_one_batch_count_in_turn_before_equal_ids_merge() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = [line(ORE, 150), line(ORE, 60), line(ORE, 40)];

        let report = grant(
            &mut harness.world,
            player,
            &batch,
            limited(PERSISTENT_LIMIT),
        );

        assert_eq!(report.lost, [line(ORE, 60)]);
        assert_eq!(count(&harness.world, player, ORE), 190);
    }

    #[test]
    fn a_cap_whose_row_does_not_forbid_only_counts() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let report = grant(
            &mut harness.world,
            player,
            &[line(FINE_ORE, 5)],
            limited(PERSISTENT_LIMIT),
        );

        assert!(report.lost.is_empty());
        assert_eq!(count(&harness.world, player, FINE_ORE), 5);
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(FINE_ORE)),
            Some(5)
        );
    }

    #[test]
    fn two_weapons_of_one_rank_share_its_count() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = limited(PERSISTENT_LIMIT);
        let rank_1 = ItemLimitKey {
            item_type: ItemType::Weapon,
            index: 1,
        };

        grant(&mut harness.world, player, &[line(DULL_BLADE, 1)], reason);
        grant(&mut harness.world, player, &[line(HUNTERS_BOW, 1)], reason);
        let report = grant(&mut harness.world, player, &[line(DULL_BLADE, 1)], reason);

        assert_eq!(report.lost, [line(DULL_BLADE, 1)]);
        assert_eq!(counted(&harness, PERSISTENT_LIMIT, rank_1), Some(2));
    }

    #[test]
    fn count_output_counts_a_line_past_twice_its_cap_and_adds_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = [line(ORE, 150), line(ORE, 60), line(MYSTIC_ORE, 5)];

        count_output(&mut harness.world, player, &batch, PERSISTENT_LIMIT);
        count_output(&mut harness.world, player, &batch, ItemLimitType::NONE);

        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(ORE)),
            Some(210)
        );
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(MYSTIC_ORE)),
            None
        );
        assert_eq!(count(&harness.world, player, ORE), 0);
        let records = harness.world.get::<ItemLimitRecords>(player).unwrap();
        assert!(!records.0.contains_key(&ItemLimitType::NONE));
    }

    #[test]
    fn a_drop_leaves_out_a_line_past_twice_its_cap_and_counts_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &[line(ORE, 150)],
            limited(PERSISTENT_LIMIT),
        );
        let roll = [line(ORE, 51), line(FINE_ORE, 5), line(ORE, 50)];

        let dropped = limit_drop(&mut harness.world, player, &roll, PERSISTENT_LIMIT);

        assert_eq!(dropped, [line(FINE_ORE, 5), line(ORE, 50)]);
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(ORE)),
            Some(150)
        );
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(FINE_ORE)),
            None
        );
    }

    #[test]
    fn a_drop_under_no_limit_type_or_after_the_refresh_keeps_every_line() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &[line(ORE, 20)],
            limited(DAILY_LIMIT),
        );
        let roll = [line(ORE, 1)];

        let unlimited = limit_drop(&mut harness.world, player, &roll, ItemLimitType::NONE);
        assert_eq!(unlimited, roll);
        assert!(limit_drop(&mut harness.world, player, &roll, DAILY_LIMIT).is_empty());
        harness.set_now(NOW.saturating_add(DAY));
        let refreshed = limit_drop(&mut harness.world, player, &roll, DAILY_LIMIT);

        assert_eq!(refreshed, roll);
        assert_eq!(counted(&harness, DAILY_LIMIT, material(ORE)), None);
    }

    #[test]
    fn a_zero_count_line_is_never_forbidden_even_past_twice_its_cap() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = limited(PERSISTENT_LIMIT);
        count_output(
            &mut harness.world,
            player,
            &[line(ORE, 201)],
            PERSISTENT_LIMIT,
        );
        let empty = [line(ORE, 0)];

        let dropped = limit_drop(&mut harness.world, player, &empty, PERSISTENT_LIMIT);
        let checked = check_grant(&mut harness.world, player, &empty, reason);

        assert_eq!(dropped, empty);
        assert_eq!(checked, Ok(()));
    }

    #[test]
    fn roll_drop_rolls_then_leaves_out_what_the_cap_forbids() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut roll = |count| {
            roll_drop(
                &mut harness.world,
                player,
                LOOT_CHEST_DROP,
                count,
                1,
                DAILY_LIMIT,
            )
        };

        assert_eq!(roll(10), Ok(vec![line(ORE, 20)]));
        assert_eq!(roll(11), Ok(Vec::new()));
        assert!(roll(0).is_err());
    }

    #[test]
    fn check_grant_refuses_a_forbidden_line_with_item_exceed_output_limit_and_counts_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = limited(PERSISTENT_LIMIT);

        let refused = check_grant(&mut harness.world, player, &[line(ORE, 201)], reason);
        assert_eq!(refused, Err(Retcode::ITEM_EXCEED_OUTPUT_LIMIT));
        let each_alone = [line(ORE, 200), line(ORE, 200)];
        let passed = check_grant(&mut harness.world, player, &each_alone, reason);
        assert_eq!(passed, Ok(()));

        assert_eq!(counted(&harness, PERSISTENT_LIMIT, material(ORE)), None);
    }

    #[test]
    fn no_limit_type_an_unknown_one_and_one_capping_nothing_neither_cut_nor_record() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let unrecorded = [ItemLimitType::NONE, ItemLimitType(99_999), UNCAPPED_LIMIT];

        for limit in unrecorded {
            let report = grant(
                &mut harness.world,
                player,
                &[line(ORE, 1000)],
                limited(limit),
            );
            assert!(report.lost.is_empty());
        }
        let report = grant(
            &mut harness.world,
            player,
            &[line(MYSTIC_ORE, 1000)],
            limited(PERSISTENT_LIMIT),
        );
        assert!(report.lost.is_empty());

        assert_eq!(count(&harness.world, player, ORE), 3000);
        let records = harness.world.get::<ItemLimitRecords>(player).unwrap();
        let recorded = |limit: &ItemLimitType| records.0.contains_key(limit);
        assert!(!unrecorded.iter().any(recorded));
        assert_eq!(
            counted(&harness, PERSISTENT_LIMIT, material(MYSTIC_ORE)),
            None
        );
    }

    #[test]
    fn grant_or_mail_mails_a_line_past_its_cap_whole_with_the_limit_type_for_the_claim() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let batch = [line(ORE, 201)];

        let outcome = grant_or_mail(
            &mut harness.world,
            player,
            &batch,
            limited(PERSISTENT_LIMIT),
        );

        assert_eq!(outcome, GrantOrMail::Mailed);
        let mailed = SendOverflowMail {
            uid: UID,
            items: batch.to_vec(),
            reason: REASON,
            item_limit: PERSISTENT_LIMIT,
            mail_config_id: 0,
        };
        assert_eq!(harness.mailed(), [mailed]);
        assert_eq!(counted(&harness, PERSISTENT_LIMIT, material(ORE)), None);
    }

    #[test]
    fn a_daily_count_starts_again_after_the_reset_and_a_persistent_one_never() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (daily, persistent) = (limited(DAILY_LIMIT), limited(PERSISTENT_LIMIT));
        grant(&mut harness.world, player, &[line(ORE, 20)], daily);
        grant(&mut harness.world, player, &[line(ORE, 150)], persistent);
        let report = grant(&mut harness.world, player, &[line(ORE, 1)], daily);
        assert_eq!(report.lost, [line(ORE, 1)]);

        harness.set_now(NOW.saturating_add(DAY));
        let report = grant(&mut harness.world, player, &[line(ORE, 20)], daily);
        assert!(report.lost.is_empty());
        let report = grant(&mut harness.world, player, &[line(ORE, 60)], persistent);
        assert_eq!(report.lost, [line(ORE, 60)]);

        assert_eq!(counted(&harness, DAILY_LIMIT, material(ORE)), Some(20));
    }

    #[test]
    fn a_weekly_record_turns_at_monday_s_reset_and_a_monthly_one_at_the_first_s() {
        let rules = DailyRules {
            reset_hour: 4,
            timezone: TimeZone::default(),
        };
        let sunday_noon = UnixMillis(1_795_348_800_000);
        let monday_3am = UnixMillis(1_795_402_800_000);
        let monday_5am = UnixMillis(1_795_410_000_000);
        let november_30 = UnixMillis(1_796_040_000_000);
        let december_1_3am = UnixMillis(1_796_094_000_000);
        let december_1_5am = UnixMillis(1_796_101_200_000);
        let weekly = |last, now| refreshes(ItemLimitRefresh::Weekly, last, now, rules);
        let monthly = |last, now| refreshes(ItemLimitRefresh::Monthly, last, now, rules);

        assert!(!weekly(sunday_noon, monday_3am));
        assert!(weekly(sunday_noon, monday_5am));
        assert!(!monthly(november_30, december_1_3am));
        assert!(monthly(november_30, december_1_5am));
        for refresh in [ItemLimitRefresh::None, ItemLimitRefresh::Persistent] {
            assert!(!refreshes(refresh, UnixMillis(0), december_1_5am, rules));
        }
    }

    #[test]
    fn the_counts_survive_a_save() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &[line(ORE, 150), line(DULL_BLADE, 1)],
            limited(PERSISTENT_LIMIT),
        );
        let records = harness.world.get::<ItemLimitRecords>(player).cloned();

        let restored = Harness::restored(&harness.snapshot(), NOW, false);

        let reloaded = restored.world.get::<ItemLimitRecords>(restored.player);
        assert_eq!(reloaded.cloned(), records);
        assert!(records.is_some_and(|records| records.0[&PERSISTENT_LIMIT].counts.len() == 2));
    }
}
