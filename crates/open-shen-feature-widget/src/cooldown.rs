//! `Cooldowns` by cooldown group, as official `group_cool_down_info_map_`.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{WidgetCoolDownData, WidgetCoolDownNotify};
use open_shen_resources::WidgetTables;
use open_shen_types::{ItemId, PermissionNode, PermissionSet, Retcode, UnixMillis};
use tracing::debug;

use crate::config::{CdGroupId, WidgetConfig};
use crate::kind::WidgetKind;
use crate::send_to;

/// Lets `is_force_ignore_cd` skip the cooldown check.
pub const IGNORE_CD_NODE: &str = "testing.widget.ignore_cd";

/// Official defaults for a group with no config row.
const DEFAULT_SUCCESS: Duration = Duration::from_secs(60);
const DEFAULT_FAIL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseOutcome {
    Success,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CooldownEntry {
    pub last_use: UnixMillis,
    pub outcome: UseOutcome,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooldowns {
    pub groups: BTreeMap<CdGroupId, CooldownEntry>,
}

pub fn duration(tables: &WidgetTables, group: CdGroupId, outcome: UseOutcome) -> Duration {
    let Some(row) = tables.cd_group(group.0) else {
        return match outcome {
            UseOutcome::Success => DEFAULT_SUCCESS,
            UseOutcome::Fail => DEFAULT_FAIL,
        };
    };
    let seconds = match outcome {
        UseOutcome::Success => row.success_s,
        UseOutcome::Fail => row.fail_s,
    };

    Duration::from_secs_f32(seconds.max(0.0))
}

/// `None` for a group never used.
pub fn ready_at(cd: &Cooldowns, tables: &WidgetTables, group: CdGroupId) -> Option<UnixMillis> {
    let entry = cd.groups.get(&group)?;
    let length = duration(tables, group, entry.outcome).as_millis() as u64;
    Some(UnixMillis(entry.last_use.0 + length))
}

/// Official `checkWidgetGroupCoolDown`: a group with no config row is `NOT_FOUND_CONFIG`.
pub fn check(
    cd: &Cooldowns,
    tables: &WidgetTables,
    group: CdGroupId,
    now: UnixMillis,
) -> Result<(), Retcode> {
    if tables.cd_group(group.0).is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    match ready_at(cd, tables, group) {
        Some(ready) if now < ready => Err(Retcode::ITEM_IN_COOLDOWN),
        _ => Ok(()),
    }
}

pub fn start(cd: &mut Cooldowns, group: CdGroupId, now: UnixMillis, outcome: UseOutcome) {
    let entry = CooldownEntry {
        last_use: now,
        outcome,
    };
    cd.groups.insert(group, entry);
}

/// The flag counts only for a holder of `IGNORE_CD_NODE`; anyone else's is logged and dropped.
pub fn may_ignore(requested: bool, permissions: &PermissionSet) -> bool {
    if !requested {
        return false;
    }
    let node = PermissionNode::parse(IGNORE_CD_NODE).expect("the ignore cd node is valid");
    let allowed = permissions.allows(&node);
    if !allowed {
        debug!("is_force_ignore_cd without {IGNORE_CD_NODE}, ignored");
    }

    allowed
}

pub(crate) fn to_client(
    cd: &Cooldowns,
    tables: &WidgetTables,
    group: CdGroupId,
) -> Option<WidgetCoolDownData> {
    let entry = cd.groups.get(&group)?;
    let ready = ready_at(cd, tables, group)?;
    Some(WidgetCoolDownData {
        id: group.0,
        cool_down_time: ready.0,
        is_success: entry.outcome == UseOutcome::Success,
        ..WidgetCoolDownData::default()
    })
}

pub(crate) fn all_to_client(cd: &Cooldowns, tables: &WidgetTables) -> Vec<WidgetCoolDownData> {
    let groups = cd.groups.keys();
    groups
        .filter_map(|&group| to_client(cd, tables, group))
        .collect()
}

/// Official `updateWidgetGroupCoolDown`: starts the group and sends it alone.
pub fn start_and_notify(world: &mut World, player: Entity, group: CdGroupId, outcome: UseOutcome) {
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let mut entity = world.entity_mut(player);
    let mut cd = entity.entry::<Cooldowns>().or_default().into_mut();
    start(&mut cd, group, now, outcome);
    let Some(entry) = to_client(&cd, data.widget(), group) else {
        return;
    };

    let notify = WidgetCoolDownNotify {
        group_cool_down_data_list: vec![entry],
        ..WidgetCoolDownNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `setClientDetectorCoolDownResult`: `NOT_FOUND_CONFIG` unless the widget detects.
pub fn set_detector_result(
    world: &mut World,
    player: Entity,
    material: ItemId,
    outcome: UseOutcome,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, material)
        .filter(|config| config.kind == Some(WidgetKind::ClientDetector))
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    start_and_notify(world, player, config.group, outcome);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::CdGroupRow;

    use super::*;
    use crate::testing::{
        CLIENT_DETECTOR, CLIENT_DETECTOR_GROUP, DETECTOR, Harness, NOW as LOGIN, PLAIN, UNRESOLVED,
    };

    const GROUP: CdGroupId = CdGroupId(1);
    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn tables() -> WidgetTables {
        let mut tables = WidgetTables::default();
        let detector = CdGroupRow {
            success_s: 300.0,
            fail_s: 5.0,
            is_under_time_scale: false,
        };
        tables.cd_groups.insert(GROUP.0, detector);
        tables
    }

    fn at(offset: Duration) -> UnixMillis {
        UnixMillis(NOW.0 + offset.as_millis() as u64)
    }

    #[test]
    fn a_group_cooldown_blocks_every_widget_of_the_group() {
        let tables = tables();
        let mut cd = Cooldowns::default();

        start(&mut cd, GROUP, NOW, UseOutcome::Success);

        let blocked = check(&cd, &tables, GROUP, at(Duration::from_secs(299)));
        let ready = check(&cd, &tables, GROUP, at(Duration::from_secs(300)));
        assert_eq!(blocked, Err(Retcode::ITEM_IN_COOLDOWN));
        assert_eq!(ready, Ok(()));
    }

    #[test]
    fn a_failed_detection_uses_the_fail_cooldown() {
        let tables = tables();
        let mut cd = Cooldowns::default();

        start(&mut cd, GROUP, NOW, UseOutcome::Fail);

        assert_eq!(
            ready_at(&cd, &tables, GROUP),
            Some(at(Duration::from_secs(5)))
        );
        let data = to_client(&cd, &tables, GROUP).unwrap();
        assert_eq!((data.id, data.cool_down_time), (1, NOW.0 + 5000));
        assert!(!data.is_success);
    }

    #[test]
    fn a_group_without_a_config_row_is_not_found() {
        let tables = tables();
        let unknown = CdGroupId(99);

        let checked = check(&Cooldowns::default(), &tables, unknown, NOW);

        assert_eq!(checked, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(
            duration(&tables, unknown, UseOutcome::Success),
            DEFAULT_SUCCESS
        );
        assert_eq!(duration(&tables, unknown, UseOutcome::Fail), DEFAULT_FAIL);
    }

    #[test]
    fn a_detector_result_starts_the_detector_group_with_its_outcome() {
        let mut harness = Harness::new();

        let result = set_detector_result(
            &mut harness.world,
            harness.player,
            CLIENT_DETECTOR,
            UseOutcome::Fail,
        );

        assert_eq!(result, Ok(()));
        let group = CdGroupId(CLIENT_DETECTOR_GROUP);
        let cd = harness.world.get::<Cooldowns>(harness.player).unwrap();
        let entry = cd.groups[&group];
        assert_eq!((entry.last_use, entry.outcome), (LOGIN, UseOutcome::Fail));
        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();
        assert_eq!((data.id, data.cool_down_time), (group.0, LOGIN.0 + 5_000));
        assert!(!data.is_success);
    }

    #[test]
    fn a_detector_result_for_a_widget_that_is_no_detector_is_not_found() {
        let mut harness = Harness::new();

        for material in [DETECTOR, PLAIN, UNRESOLVED] {
            let result = set_detector_result(
                &mut harness.world,
                harness.player,
                material,
                UseOutcome::Success,
            );
            assert_eq!(result, Err(Retcode::NOT_FOUND_CONFIG), "{material:?}");
        }
        let cd = harness.world.get::<Cooldowns>(harness.player);
        assert!(cd.is_none_or(|cd| cd.groups.is_empty()));
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn force_ignore_cd_is_ignored_without_the_testing_node() {
        let held = PermissionSet::parse("command.heal").unwrap();

        assert!(!may_ignore(true, &held));
        assert!(!may_ignore(true, &PermissionSet::empty()));
    }

    #[test]
    fn force_ignore_cd_skips_the_cooldown_for_a_holder_of_the_testing_node() {
        let held = PermissionSet::parse("testing.*").unwrap();

        assert!(may_ignore(true, &held));
        assert!(!may_ignore(false, &held));
    }

    #[test]
    fn a_negated_testing_node_withholds_force_ignore_cd() {
        let held = PermissionSet::parse("testing.*,-testing.widget.ignore_cd").unwrap();

        assert!(!may_ignore(true, &held));
    }
}
