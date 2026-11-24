use super::Cx;
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::{WatcherConfig, Watchers};
use crate::stats::{Activity, Record};

/// Official `FlyWatcher`.
pub(super) fn fly(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    interval(event, Activity::Fly)
}

/// Official `DashWatcher`.
pub(super) fn dash(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    interval(event, Activity::Dash)
}

/// Official `ClimbWatcher`.
pub(super) fn climb(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    interval(event, Activity::Climb)
}

/// Official `CurAvatarHurtWatcher`.
pub(super) fn cur_avatar_hurt(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    interval(event, Activity::Hurt)
}

fn interval(event: &WatcherEvent, activity: Activity) -> Option<Step> {
    (*event == WatcherEvent::Interval(activity)).then_some(Step::Add(1))
}

/// Official `CurAvatarAbilityStateWatcher`: p0 a 3.4 `AbilityState` bit.
pub(super) fn cur_avatar_ability_state(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::IntervalAbilityStates { codes } = event else {
        return None;
    };
    let state = config.param(0)?;
    codes.contains(&state).then_some(Step::Add(1))
}

/// Official `CurAvatarHurtBySpecificAbilityWatcher`: p0 the ability names.
pub(super) fn cur_avatar_hurt_by_specific_ability(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::IntervalHurtByAbility(ability) = event else {
        return None;
    };
    lists(config, ability).then_some(Step::Add(1))
}

/// Official `KilledBySpecificAbilityWatcher`: p0 the ability names.
pub(super) fn killed_by_specific_ability(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::KilledByAbility { ability } = event else {
        return None;
    };
    lists(config, ability).then_some(Step::Add(1))
}

/// Every 7.2 row names one ability; `;` and `,` both read as separators, as `id_set`.
fn lists(config: &WatcherConfig, ability: &str) -> bool {
    config.params[0]
        .split([';', ','])
        .any(|name| name.trim() == ability)
}

/// Official `MaxDashTimeWatcher`: progress follows the record, on its event and on add.
pub(super) fn max_dash_time(cx: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    raised(event, Record::DashTime)?;
    max_dash_time_refresh(cx, config)
}

pub(super) fn max_dash_time_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    follow(cx, Record::DashTime)
}

/// Official `MaxFlyTimeWatcher`.
pub(super) fn max_fly_time(cx: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    raised(event, Record::FlyTime)?;
    max_fly_time_refresh(cx, config)
}

pub(super) fn max_fly_time_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    follow(cx, Record::FlyTime)
}

/// Official `MaxFlyMapDistanceWatcher`: as the others, but only once the record is above 0.
pub(super) fn max_fly_map_distance(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    raised(event, Record::FlyDistance)?;
    max_fly_map_distance_refresh(cx, config)
}

pub(super) fn max_fly_map_distance_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let watchers = cx.world.get::<Watchers>(cx.player)?;
    if watchers.records.max_fly_distance <= 0.0 {
        return None;
    }
    follow(cx, Record::FlyDistance)
}

/// Official `MaxCriticalDamageWatcher`: as the fly distance, once the record is above 0.
/// Official `AbilityStatePassTimeWatcher`: p0 the 3.4 state bit, p1 the least hold in ms.
pub(super) fn ability_state_pass_time(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AbilityStatePassed {
        state,
        pass_time_ms,
    } = *event
    else {
        return None;
    };
    let least_ms = u64::from(config.param(1).unwrap_or(0));

    (pass_time_ms >= least_ms && config.param(0) == Some(state)).then_some(Step::Add(1))
}

pub(super) fn max_critical_damage(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    raised(event, Record::CriticalDamage)?;
    max_critical_damage_refresh(cx, config)
}

pub(super) fn max_critical_damage_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let watchers = cx.world.get::<Watchers>(cx.player)?;
    if watchers.records.max_critical_damage <= 0.0 {
        return None;
    }
    follow(cx, Record::CriticalDamage)
}

fn raised(event: &WatcherEvent, record: Record) -> Option<()> {
    (*event == WatcherEvent::RecordRaised(record)).then_some(())
}

/// Official `tryCorrectProgress`: the record's whole part, which may also lower progress.
fn follow(cx: &Cx, record: Record) -> Option<Step> {
    let value = cx.world.get::<Watchers>(cx.player)?.records.get(record);
    Some(Step::Set(value as u32))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind, Watchers};
    use open_shen_resources::AbilityState;

    use crate::stats::{Activity, Record, Records, ability_state_passed};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Achievement, 81022);

    fn set_records(harness: &mut Harness, records: Records) {
        harness.run(|world, player| {
            let mut entity = world.entity_mut(player);
            entity.entry::<Watchers>().or_default().into_mut().records = records;
        });
    }

    #[test]
    fn each_interval_kind_counts_only_its_own_activity() {
        let mut harness = Harness::new();
        let kinds = [
            WatcherTriggerType::Fly,
            WatcherTriggerType::Dash,
            WatcherTriggerType::Climb,
            WatcherTriggerType::CurAvatarHurt,
        ];
        for (index, kind) in (0..).zip(kinds) {
            let id = WatcherId::new(WatcherKind::Activity, 5_006_001 + index);
            harness.add(id, &config(kind, ["", "", "", "", ""], 9));
        }

        harness.feed(WatcherEvent::Interval(Activity::Dash));
        harness.feed(WatcherEvent::Interval(Activity::Hurt));
        harness.feed(WatcherEvent::Interval(Activity::Hurt));

        let cur = |index: u32| {
            let id = WatcherId::new(WatcherKind::Activity, 5_006_001 + index);
            harness.progress(id).unwrap().cur
        };
        assert_eq!([cur(0), cur(1), cur(2), cur(3)], [0, 1, 0, 2]);
    }

    #[test]
    fn cur_avatar_ability_state_counts_a_tick_holding_its_state_bit() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::CurAvatarAbilityState,
            ["4194304", "", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::IntervalAbilityStates {
            codes: vec![1, 4_194_304],
        });
        harness.feed(WatcherEvent::IntervalAbilityStates { codes: vec![512] });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn the_specific_ability_kinds_count_only_a_listed_ability() {
        let mut harness = Harness::new();
        let storm = WatcherId::new(WatcherKind::Achievement, 81045);
        let cold = WatcherId::new(WatcherKind::Achievement, 81033);
        let names = ["SceneObj_Storm_Lightning;Other", "", "", "", ""];
        harness.add(
            storm,
            &config(WatcherTriggerType::CurAvatarHurtBySpecificAbility, names, 9),
        );
        let names = ["Other,ClimateAbility_Cold", "", "", "", ""];
        harness.add(
            cold,
            &config(WatcherTriggerType::KilledBySpecificAbility, names, 9),
        );

        harness.feed(WatcherEvent::IntervalHurtByAbility(
            "SceneObj_Storm_Lightning",
        ));
        harness.feed(WatcherEvent::IntervalHurtByAbility("ClimateAbility_Cold"));
        let killed = |ability: &str| WatcherEvent::KilledByAbility {
            ability: ability.to_owned(),
        };
        harness.feed(killed("ClimateAbility_Cold"));
        harness.feed(killed("SceneObj_Storm_Lightning"));

        assert_eq!(harness.progress(storm).unwrap().cur, 1);
        assert_eq!(harness.progress(cold).unwrap().cur, 1);
    }

    #[test]
    fn the_record_watchers_follow_their_record_on_add_and_on_each_rise() {
        let mut harness = Harness::new();
        set_records(
            &mut harness,
            Records {
                max_dash_ms: 4_200.9,
                ..Records::default()
            },
        );
        let fly = WatcherId::new(WatcherKind::Achievement, 81021);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::MaxDashTime,
                ["", "", "", "", ""],
                15_000,
            ),
        );
        harness.add(
            fly,
            &config(WatcherTriggerType::MaxFlyTime, ["", "", "", "", ""], 80_000),
        );
        assert_eq!(harness.progress(ID).unwrap().cur, 4_200);

        set_records(
            &mut harness,
            Records {
                max_dash_ms: 4_200.9,
                max_fly_ms: 9_000.0,
                max_fly_distance: 0.0,
                max_critical_damage: 0.0,
            },
        );
        harness.feed(WatcherEvent::RecordRaised(Record::FlyTime));

        assert_eq!(harness.progress(fly).unwrap().cur, 9_000);
        assert_eq!(harness.progress(ID).unwrap().cur, 4_200);
    }

    #[test]
    fn max_fly_map_distance_waits_for_a_distance_above_0() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::MaxFlyMapDistance,
            ["", "", "", "", ""],
            500,
        );
        harness.add(ID, &watcher);
        harness.feed(WatcherEvent::RecordRaised(Record::FlyDistance));
        assert_eq!(harness.progress(ID).unwrap().cur, 0);

        set_records(
            &mut harness,
            Records {
                max_fly_distance: 120.5,
                ..Records::default()
            },
        );
        harness.feed(WatcherEvent::RecordRaised(Record::FlyDistance));

        assert_eq!(harness.progress(ID).unwrap().cur, 120);
    }

    fn pass(harness: &mut Harness, state: AbilityState, pass_time_ms: u64) {
        harness.run(|world, player| ability_state_passed(world, player, state, pass_time_ms));
    }

    #[test]
    fn ability_state_pass_time_counts_a_hold_of_its_state_bit_at_least_p1_long() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::AbilityStatePassTime,
            ["65536", "10000", "", "", ""],
            9,
        );
        harness.add(ID, &watcher);

        pass(&mut harness, AbilityState::ElementFreeze, 10_000);
        pass(&mut harness, AbilityState::ElementFreeze, 9_999);
        pass(&mut harness, AbilityState::ElementFrozen, 20_000);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn a_hold_of_three_seconds_or_less_reaches_no_watcher() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::AbilityStatePassTime,
            ["65536", "0", "", "", ""],
            9,
        );
        harness.add(ID, &watcher);

        pass(&mut harness, AbilityState::ElementFreeze, 2_999);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        pass(&mut harness, AbilityState::ElementFreeze, 3_000);
        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
