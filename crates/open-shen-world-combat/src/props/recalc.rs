//! Recalculation of fight props from `PropSources`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_types::FightProp;
use tracing::warn;

use super::formula::{self, hp_ratio, normalise_hp};
use super::notify::{diff, send_diff, send_full_avatar_props};
use super::{CUR, FightProps, Layer, PropTable};
use crate::props::init::restore_saved;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub enum CombatSet {
    Recalc,
    Notify,
}

/// On an avatar while world-ability's `AvatarCombatMixin` reports combat.
///
/// world-ability writes it.
#[derive(Component, Clone, Copy, Debug)]
pub struct InCombat;

#[derive(Clone, Debug, PartialEq)]
pub struct Refresh {
    pub before: BTreeMap<u32, f32>,
    pub after: BTreeMap<u32, f32>,
}

/// A creature with no max HP yet starts full, one at 0 HP stays there, any other keeps 1 HP.
pub fn refresh(props: &mut FightProps, sources: &PropSources) -> Refresh {
    let before = props.appear_map();
    let old_max = props.max_hp();
    let old_ratio = hp_ratio(props.cur_hp(), old_max);

    sum_sources(props, sources);
    props.derived_base = derive(props, Layer::Base);
    props.derived = derive(props, Layer::WithAbility);
    clamp_burst_energy(props);
    refit_hp(props, old_max, old_ratio);

    Refresh { before, after: props.appear_map() }
}

/// Rebuilds both layers from the sources.
///
/// A source naming a current prop is ignored.
fn sum_sources(props: &mut FightProps, sources: &PropSources) {
    props.base.clear();
    props.ability.clear();
    for (source, map) in sources.iter() {
        let layer = match source {
            PropSource::Ability | PropSource::Creator => &mut props.ability,
            _ => &mut props.base,
        };

        for (prop, value) in &map.0 {
            if CUR.contains(prop) {
                warn_cur_prop(source, *prop);
                continue;
            }
            layer.add(*prop, *value);
        }
    }
}

fn clamp_burst_energy(props: &mut FightProps) {
    let Some((max, cur)) = props.burst_pool() else {
        return;
    };

    let limit = props.layered(max, Layer::WithAbility);
    let energy = props.cur.get(cur).min(limit);
    props.cur.set(cur, energy);
}

/// Keeps the HP ratio across a max HP change.
fn refit_hp(props: &mut FightProps, old_max: f32, old_ratio: f32) {
    let max_hp = props.max_hp();
    let hp = if old_max.abs() <= f32::EPSILON {
        max_hp
    } else if old_ratio != 0.0 {
        normalise_hp((max_hp * old_ratio).max(1.0).min(max_hp))
    } else {
        props.cur_hp()
    };

    props.cur.set(FightProp::CurHp, hp);
}

fn derive(props: &FightProps, layer: Layer) -> PropTable {
    let lookup = |prop| props.layered(prop, layer);
    let mut derived = PropTable::default();
    derived.set(FightProp::MaxHp, formula::max_hp(&lookup));
    derived.set(FightProp::CurAttack, formula::cur_attack(&lookup));
    derived.set(FightProp::CurDefense, formula::cur_defense(&lookup));
    derived.set(FightProp::CurSpeed, formula::cur_speed(&lookup));
    derived.set(
        FightProp::ChargeEfficiency,
        formula::charge_efficiency(&lookup),
    );

    derived
}

fn warn_cur_prop(source: PropSource, prop: FightProp) {
    static IGNORED: AtomicU32 = AtomicU32::new(0);
    let count = IGNORED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("{source:?} source names current prop {prop:?}, ignored ({count} so far)");
    }
}

pub(crate) type RecalcQuery = (Entity, Ref<'static, FightProps>);
pub(crate) type RecalcFilter = (
    With<PropSources>,
    Or<(Changed<PropSources>, Added<FightProps>)>,
);

/// React system.
///
/// A first refresh restores the saved state and sends only an avatar's full props.
pub fn recalc_fight_props(world: &mut World, changed: &mut QueryState<RecalcQuery, RecalcFilter>) {
    let entities: Vec<(Entity, bool)> = changed
        .iter(world)
        .map(|(entity, props)| (entity, props.is_added()))
        .collect();
    for (entity, added) in entities {
        let (Some(mut props), Some(sources)) = (
            world.get::<FightProps>(entity).cloned(),
            world.get::<PropSources>(entity),
        ) else {
            continue;
        };

        // Sources can land after `FightProps`, so a first sum is any one from no max HP.
        let first = added || props.max_hp().abs() <= f32::EPSILON;
        let refreshed = refresh(&mut props, sources);
        if let Some(mut stored) = world.get_mut::<FightProps>(entity) {
            stored.set_if_neq(props);
        }

        restore_saved(world, entity);
        if !first {
            send_diff(world, entity, diff(&refreshed.before, &refreshed.after));
        } else if world.get::<Avatar>(entity).is_some() {
            send_full_avatar_props(world, entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ElementType;

    use super::*;
    use crate::props::testing::sources;

    #[test]
    fn refresh_sums_sources_in_source_order() {
        let sources = sources(&[
            (PropSource::Base, &[(FightProp::BaseHp, 1000.0)]),
            (PropSource::Equip, &[(FightProp::HpPercent, 0.5)]),
            (
                PropSource::Talent,
                &[(FightProp::Hp, 100.0), (FightProp::HpPercent, 0.25)],
            ),
        ]);
        let mut props = FightProps::default();

        refresh(&mut props, &sources);

        assert_eq!(props.get(FightProp::HpPercent, Layer::Base), 0.75);
        assert_eq!(props.max_hp(), 1000.0 * 1.75 + 100.0);
    }

    #[test]
    fn refresh_puts_only_the_ability_source_in_the_ability_layer() {
        let sources = sources(&[
            (PropSource::Base, &[(FightProp::BaseAttack, 100.0)]),
            (PropSource::Ability, &[(FightProp::Attack, 20.0)]),
        ]);
        let mut props = FightProps::default();

        refresh(&mut props, &sources);

        assert_eq!(props.get(FightProp::Attack, Layer::Base), 0.0);
        assert_eq!(props.get(FightProp::Attack, Layer::WithAbility), 20.0);
        assert_eq!(props.get(FightProp::CurAttack, Layer::Base), 100.0);
        assert_eq!(props.get(FightProp::CurAttack, Layer::WithAbility), 120.0);
    }

    #[test]
    fn refresh_starts_a_new_creature_at_full_hp() {
        let mut props = FightProps::default();

        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 800.0)])]),
        );

        assert_eq!(props.cur_hp(), 800.0);
    }

    #[test]
    fn refresh_keeps_the_hp_ratio_when_max_hp_rises() {
        let mut props = FightProps::default();
        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 1000.0)])]),
        );
        props.set_cur(FightProp::CurHp, 250.0);

        refresh(
            &mut props,
            &sources(&[
                (PropSource::Base, &[(FightProp::BaseHp, 1000.0)]),
                (PropSource::Equip, &[(FightProp::HpPercent, 1.0)]),
            ]),
        );

        assert_eq!(props.max_hp(), 2000.0);
        assert_eq!(props.cur_hp(), 500.0);
    }

    #[test]
    fn a_rescale_never_leaves_a_living_creature_below_one_hp() {
        let mut props = FightProps::default();
        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 2000.0)])]),
        );
        props.set_cur(FightProp::CurHp, 1.0);

        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 100.0)])]),
        );

        assert_eq!(props.cur_hp(), 1.0);
    }

    #[test]
    fn refresh_leaves_a_dead_creature_at_zero_hp() {
        let mut props = FightProps::default();
        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 1000.0)])]),
        );
        props.set_cur(FightProp::CurHp, 0.0);

        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 3000.0)])]),
        );

        assert_eq!(props.cur_hp(), 0.0);
    }

    #[test]
    fn refresh_clamps_energy_to_the_new_maximum() {
        let mut props = FightProps::default();
        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::MaxWindEnergy, 80.0)])]),
        );
        props.set_cur(FightProp::CurWindEnergy, 70.0);

        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::MaxWindEnergy, 60.0)])]),
        );

        assert_eq!(props.energy(), Some((ElementType::Wind, 60.0, 60.0)));
    }

    #[test]
    fn refresh_clamps_a_special_gauge_to_its_new_size() {
        let mut props = FightProps::default();
        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::MaxSpecialEnergy, 200.0)])]),
        );
        props.set_cur(FightProp::CurSpecialEnergy, 150.0);

        refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::MaxSpecialEnergy, 100.0)])]),
        );

        assert_eq!(props.special_energy(), Some((100.0, 100.0)));
    }

    #[test]
    fn a_cur_prop_in_a_source_is_ignored() {
        let mut props = FightProps::default();

        refresh(
            &mut props,
            &sources(&[(
                PropSource::Equip,
                &[
                    (FightProp::BaseHp, 100.0),
                    (FightProp::CurHp, 5.0),
                    (FightProp::CurHpDebts, 9.0),
                ],
            )]),
        );

        assert_eq!(props.cur_hp(), 100.0);
        assert_eq!(props.get(FightProp::CurHpDebts, Layer::Base), 0.0);
    }

    #[test]
    fn refresh_reports_the_appear_maps_before_and_after() {
        let mut props = FightProps::default();
        let first = refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 100.0)])]),
        );
        assert_eq!(first.before[&FightProp::MaxHp.code()], 0.0);

        let second = refresh(
            &mut props,
            &sources(&[(PropSource::Base, &[(FightProp::BaseHp, 200.0)])]),
        );

        assert_eq!(second.before[&FightProp::MaxHp.code()], 100.0);
        assert_eq!(second.after[&FightProp::MaxHp.code()], 200.0);
        assert_eq!(second.after[&FightProp::CurHp.code()], 200.0);
    }

    #[test]
    fn an_ability_bonus_moves_only_max_hp_in_the_reported_maps() {
        let base: &[(FightProp, f32)] =
            &[(FightProp::BaseAttack, 40.0), (FightProp::BaseHp, 100.0)];
        let mut props = FightProps::default();
        refresh(&mut props, &sources(&[(PropSource::Base, base)]));

        let buffed = refresh(
            &mut props,
            &sources(&[
                (PropSource::Base, base),
                (
                    PropSource::Ability,
                    &[(FightProp::Attack, 228.0), (FightProp::Hp, 50.0)],
                ),
            ]),
        );

        let changed = diff(&buffed.before, &buffed.after);
        let expected = BTreeMap::from([
            (FightProp::MaxHp.code(), 150.0),
            (FightProp::CurHp.code(), 150.0),
        ]);
        assert_eq!(changed.0, expected);
    }

    fn schedule() -> Schedule {
        let mut schedule = Schedule::default();
        schedule.add_systems(recalc_fight_props);

        schedule
    }

    #[test]
    fn an_unchanged_source_write_runs_no_recalc() {
        let mut world = crate::testing::world();
        let base = sources(&[(PropSource::Base, &[(FightProp::BaseHp, 100.0)])]);
        let creature = world.spawn((base, FightProps::default())).id();
        let mut schedule = schedule();
        schedule.run(&mut world);
        assert_eq!(world.get::<FightProps>(creature).unwrap().max_hp(), 100.0);

        let mut props = world.get_mut::<FightProps>(creature).unwrap();
        props.derived.set(FightProp::CurAttack, 7.0);
        world.clear_trackers();
        let mut sources = world.get_mut::<PropSources>(creature).unwrap();
        let same = PropMap(vec![(FightProp::BaseHp, 100.0)]);
        PropSources::set(&mut sources, PropSource::Base, same);
        schedule.run(&mut world);

        let props = world.get::<FightProps>(creature).unwrap();
        assert_eq!(props.get(FightProp::CurAttack, Layer::WithAbility), 7.0);
    }

    #[test]
    fn a_changed_source_recalculates_on_the_next_run() {
        let mut world = crate::testing::world();
        let base = sources(&[(PropSource::Base, &[(FightProp::BaseHp, 100.0)])]);
        let creature = world.spawn((base, FightProps::default())).id();
        let mut schedule = schedule();
        schedule.run(&mut world);

        let mut sources = world.get_mut::<PropSources>(creature).unwrap();
        let more = PropMap(vec![(FightProp::BaseHp, 150.0)]);
        PropSources::set(&mut sources, PropSource::Base, more);
        schedule.run(&mut world);

        let props = world.get::<FightProps>(creature).unwrap();
        assert_eq!((props.max_hp(), props.cur_hp()), (150.0, 150.0));
    }
}
