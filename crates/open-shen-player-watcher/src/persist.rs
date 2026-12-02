//! The `player-watcher/watchers` save part.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::ResourcePack;
use tracing::warn;

use crate::counters::UpgradeCounters;
use crate::proto::{RecordValueBin, RelicLevelCountsBin, WatcherCompBin, WatcherProgressBin};
use crate::push_tips::{PushTips, PushTipsState};
use crate::state::{Saved, WatcherId, WatcherKind, Watchers};
use crate::stats::Records;

pub const WATCHERS: PersistEntry = PersistEntry {
    tag: "player-watcher/watchers",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Watchers>(cx) || changed_on_root::<PushTips>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let watchers = root.get::<Watchers>().cloned().unwrap_or_default();
    let tips = root.get::<PushTips>().cloned().unwrap_or_default();
    to_bin(&watchers, &tips).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let bin = WatcherCompBin::decode(bytes)?;
    let data = world.resource::<GameData>().0.clone();
    let (watchers, tips) = from_bin(bin, &data)?;
    world.entity_mut(root).insert((watchers, tips));
    Ok(())
}

pub(crate) fn to_bin(watchers: &Watchers, tips: &PushTips) -> WatcherCompBin {
    let live = watchers
        .active
        .iter()
        .map(|(id, state)| (*id, state.cur, &state.vars));
    let dormant = watchers
        .dormant
        .iter()
        .map(|(id, saved)| (*id, saved.cur, &saved.vars));
    WatcherCompBin {
        progress: live
            .chain(dormant)
            .map(|(id, cur, vars)| WatcherProgressBin {
                kind: id.kind.code(),
                id: id.id,
                cur,
                vars: vars.iter().map(|(&key, &value)| (key, value)).collect(),
                ..Default::default()
            })
            .collect(),
        finished_global: watchers.finished_global.iter().copied().collect(),
        taken_world_watcher: watchers.taken_world.iter().copied().collect(),
        push_tips: tips
            .0
            .iter()
            .map(|(&tip, &state)| (tip, state.code()))
            .collect(),
        records: Some(records_to_bin(watchers.records)),
        ..counters_to_bin(&watchers.counters)
    }
}

fn records_to_bin(records: Records) -> RecordValueBin {
    RecordValueBin {
        max_dash_time_ms: records.max_dash_ms,
        max_fly_time_ms: records.max_fly_ms,
        max_fly_map_distance: records.max_fly_distance,
        max_critical_damage: records.max_critical_damage,
        ..Default::default()
    }
}

fn records_from_bin(bin: Option<RecordValueBin>) -> Records {
    let bin = bin.unwrap_or_default();
    Records {
        max_dash_ms: bin.max_dash_time_ms,
        max_fly_ms: bin.max_fly_time_ms,
        max_fly_distance: bin.max_fly_map_distance,
        max_critical_damage: bin.max_critical_damage,
    }
}

/// The counter fields of a `WatcherCompBin`, every other field empty.
fn counters_to_bin(counters: &UpgradeCounters) -> WatcherCompBin {
    WatcherCompBin {
        weapon_levels: counters.weapon_levels.clone(),
        weapon_promote_levels: counters.weapon_promote_levels.clone(),
        relic_levels: counters
            .relic_levels
            .iter()
            .map(|(&rank, levels)| RelicLevelCountsBin {
                rank,
                levels: levels.clone(),
                ..Default::default()
            })
            .collect(),
        gadget_interacts: counters.gadget_interacts.clone(),
        ..Default::default()
    }
}

fn counters_from_bin(bin: &WatcherCompBin) -> UpgradeCounters {
    UpgradeCounters {
        weapon_levels: bin.weapon_levels.clone(),
        weapon_promote_levels: bin.weapon_promote_levels.clone(),
        relic_levels: bin
            .relic_levels
            .iter()
            .map(|relic| (relic.rank, relic.levels.clone()))
            .collect(),
        gadget_interacts: bin.gadget_interacts.clone(),
    }
}

/// Every watcher loads dormant; official `init` drops tips the pack lost and finishes odd states.
pub(crate) fn from_bin(
    bin: WatcherCompBin,
    data: &ResourcePack,
) -> Result<(Watchers, PushTips), PartError> {
    let mut watchers = Watchers {
        counters: counters_from_bin(&bin),
        records: records_from_bin(bin.records),
        ..Watchers::default()
    };
    for saved in bin.progress {
        let kind = WatcherKind::from_code(saved.kind).ok_or(PartError::Invalid("watcher kind"))?;
        let progress = Saved {
            cur: saved.cur,
            vars: saved.vars.into_iter().collect(),
        };
        watchers
            .dormant
            .insert(WatcherId::new(kind, saved.id), progress);
    }
    watchers.finished_global = bin.finished_global.into_iter().collect();
    watchers.taken_world = bin.taken_world_watcher.into_iter().collect();

    let mut tips = BTreeMap::new();
    for (tip, code) in bin.push_tips {
        if !data.watcher().push_tips.contains(tip) {
            warn!("saved push tip {tip} has no row in this pack, dropped");
            continue;
        }
        let state = PushTipsState::from_code(code).unwrap_or(PushTipsState::Finish);
        tips.insert(tip, state);
    }
    Ok((watchers, PushTips(tips)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::WatcherTriggerType;

    use super::*;
    use crate::state::{Vars, WatcherState};
    use crate::testing::{TIP, config, test_pack};

    fn sample() -> (Watchers, PushTips) {
        let mut watchers = Watchers::default();
        let live = WatcherState {
            config: Arc::new(config(
                WatcherTriggerType::ObtainMaterialNum,
                ["900001", "", "", "", ""],
                10,
            )),
            cur: 3,
            vars: Vars::from([(21_010_101, 0)]),
            added_at: None,
        };
        watchers
            .active
            .insert(WatcherId::new(WatcherKind::Achievement, 81001), live);
        let saved = Saved {
            cur: 7,
            vars: Vars::from([(2, -4)]),
        };
        watchers
            .dormant
            .insert(WatcherId::new(WatcherKind::Activity, 81001), saved);
        watchers.finished_global.insert(1001);
        watchers.taken_world.insert(100_001_001);
        watchers.counters.add_weapon_levels(1, 3);
        watchers.counters.add_weapon_promote_levels(0, 1);
        watchers.counters.add_relic_levels(4, 1, 2);
        watchers.counters.add_gadget_interact(70_360_041);
        watchers.records = Records {
            max_dash_ms: 15_000.0,
            max_fly_ms: 80_500.0,
            max_fly_distance: 512.5,
            max_critical_damage: 3_004.25,
        };
        let tips = PushTips(BTreeMap::from([(TIP, PushTipsState::Read)]));
        (watchers, tips)
    }

    fn round_trip(bin: WatcherCompBin) -> Result<(Watchers, PushTips), PartError> {
        let mut bytes = Vec::new();
        bin.encode(&mut bytes);
        from_bin(WatcherCompBin::decode(&bytes).unwrap(), &test_pack())
    }

    #[test]
    fn watchers_round_trip_through_their_save_bin() {
        let (watchers, tips) = sample();

        let (loaded, loaded_tips) = round_trip(to_bin(&watchers, &tips)).unwrap();

        assert_eq!(loaded.finished_global, watchers.finished_global);
        assert_eq!(loaded.taken_world, watchers.taken_world);
        assert_eq!(loaded_tips, tips);
        assert_eq!(loaded.dormant.len(), 2);
    }

    #[test]
    fn the_upgrade_counters_round_trip() {
        let (watchers, tips) = sample();

        let (loaded, _) = round_trip(to_bin(&watchers, &tips)).unwrap();

        assert_eq!(loaded.counters, watchers.counters);
        assert_eq!(loaded.counters.relic_levelups(4, 2), 1);
    }

    #[test]
    fn the_records_round_trip_and_an_old_save_loads_none() {
        let (watchers, tips) = sample();
        let mut old = to_bin(&watchers, &tips);
        old.records = None;

        let (loaded, _) = round_trip(to_bin(&watchers, &tips)).unwrap();
        let (from_old, _) = round_trip(old).unwrap();

        assert_eq!(loaded.records, watchers.records);
        assert_eq!(from_old.records, Records::default());
    }

    #[test]
    fn loaded_progress_is_dormant_until_re_added() {
        let (watchers, tips) = sample();

        let (loaded, _) = round_trip(to_bin(&watchers, &tips)).unwrap();

        assert!(loaded.active.is_empty());
        let id = WatcherId::new(WatcherKind::Achievement, 81001);
        assert_eq!(loaded.dormant[&id].cur, 3);
    }

    #[test]
    fn a_watcher_s_vars_are_saved_with_its_progress() {
        let (watchers, tips) = sample();

        let (loaded, _) = round_trip(to_bin(&watchers, &tips)).unwrap();

        let live = WatcherId::new(WatcherKind::Achievement, 81001);
        let dormant = WatcherId::new(WatcherKind::Activity, 81001);
        assert_eq!(loaded.dormant[&live].vars, Vars::from([(21_010_101, 0)]));
        assert_eq!(loaded.dormant[&dormant].vars, Vars::from([(2, -4)]));
    }

    #[test]
    fn a_dormant_watcher_no_owner_re_adds_is_saved_again() {
        let (watchers, tips) = sample();
        let (loaded, loaded_tips) = round_trip(to_bin(&watchers, &tips)).unwrap();

        let (again, _) = round_trip(to_bin(&loaded, &loaded_tips)).unwrap();

        let id = WatcherId::new(WatcherKind::Activity, 81001);
        assert_eq!(again.dormant[&id].cur, 7);
    }

    #[test]
    fn an_unknown_kind_code_fails_the_part() {
        let (watchers, tips) = sample();
        let mut bin = to_bin(&watchers, &tips);
        bin.progress[0].kind = 99;

        assert!(matches!(round_trip(bin), Err(PartError::Invalid(_))));
    }

    #[test]
    fn a_push_tip_in_an_unknown_state_loads_finished() {
        let (watchers, tips) = sample();
        let mut bin = to_bin(&watchers, &tips);
        bin.push_tips.insert(TIP, 9);

        let (_, loaded) = round_trip(bin).unwrap();

        assert_eq!(loaded.state(TIP), PushTipsState::Finish);
    }
}
