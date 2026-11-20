//! Initial fight props of gadgets, official `Gadget::assignProp` and `Gadget::init`.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    GadgetCombatProperty, GadgetCurveRow, GadgetPropRow, GadgetRow, GadgetTables, Table,
};
use open_shen_types::FightProp;
use tracing::warn;

use super::FightProps;
use super::init::CreatureLevel;
use super::recalc::refresh;
use crate::guard::{HpGuards, PileSlot};
use crate::life::Life;

/// Official `Gadget::init` sets `LIFE_ALIVE` only from this much HP.
const MIN_ALIVE_HP: f32 = 0.01;

/// What official `Gadget::assignProp` gives a gadget; an empty `base` gives it no props.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GadgetCombat {
    pub base: Vec<(FightProp, f32)>,
    pub lock_hp: bool,
    pub invincible: bool,
}

/// Curve-scaled prop row bases, else flat config props; `None` where official `assignProp` fails.
pub fn gadget_combat(tables: &GadgetTables, row: &GadgetRow, level: u32) -> Option<GadgetCombat> {
    let property = tables.configs.property(&row.json_name);
    let base = match tables.props.get(row.id) {
        Some(prop) => curve_bases(&tables.curves, prop, level)?,
        None => property
            .filter(|property| !property.use_creator_property)
            .map_or_else(Vec::new, flat_bases),
    };

    Some(GadgetCombat {
        base,
        lock_hp: property.is_some_and(|property| property.is_lock_hp),
        invincible: property.is_some_and(|property| property.is_invincible),
    })
}

fn curve_bases(
    curves: &Table<GadgetCurveRow>,
    prop: &GadgetPropRow,
    level: u32,
) -> Option<Vec<(FightProp, f32)>> {
    let bases = [
        (FightProp::BaseHp, prop.hp, &prop.hp_curve),
        (FightProp::BaseAttack, prop.attack, &prop.attack_curve),
        (FightProp::BaseDefense, prop.defense, &prop.defense_curve),
    ];
    let mut scaled = Vec::new();
    for (fight_prop, base, grow_curve) in bases {
        if base == 0.0 {
            continue;
        }
        let info = curves.get(level).and_then(|row| row.info(grow_curve));
        let value = match info.map(|info| (info.arith.as_str(), info.value)) {
            Some(("ARITH_MULTI", value)) => base * value,
            Some(("ARITH_ADD", value)) => base + value,
            _ => {
                warn_no_curve(prop, grow_curve, level);
                return None;
            }
        };
        scaled.push((fight_prop, value));
    }
    Some(scaled)
}

fn warn_no_curve(prop: &GadgetPropRow, grow_curve: &str, level: u32) {
    static MISSING: AtomicU32 = AtomicU32::new(0);
    let count = MISSING.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "gadget {} gets no props: no usable {grow_curve} at level {level} ({count} so far)",
            prop.id.0
        );
    }
}

/// Official keeps all three even when one is 0, and none when all are.
fn flat_bases(property: &GadgetCombatProperty) -> Vec<(FightProp, f32)> {
    if property.hp == 0.0 && property.attack == 0.0 && property.defense == 0.0 {
        return Vec::new();
    }
    vec![
        (FightProp::BaseHp, property.hp),
        (FightProp::BaseAttack, property.attack),
        (FightProp::BaseDefense, property.defense),
    ]
}

/// Props at full HP, `Life` only from 0.01 HP; a gadget `gadget_combat` gives none is left alone.
pub fn init_gadget_props(world: &mut World, gadget: Entity, row: &GadgetRow, level: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(combat) = gadget_combat(data.gadget(), row, level) else {
        return;
    };
    if combat.base.is_empty() {
        return;
    }

    let mut guards = HpGuards::default();
    guards.lock_hp.set(PileSlot::Base, combat.lock_hp);
    guards.invincible.set(PileSlot::Base, combat.invincible);

    let mut entity = world.entity_mut(gadget);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, PropMap(combat.base));
    let mut fight = FightProps::default();
    refresh(&mut fight, &sources);
    let alive = fight.cur_hp() >= MIN_ALIVE_HP;

    entity.insert((fight, CreatureLevel(level), guards));
    if alive {
        entity.insert(Life::ALIVE);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{GadgetConfigs, GadgetCurveInfo, ResourcePack};
    use open_shen_types::{GadgetId, LifeState};

    use super::*;
    use crate::testing::Scene;

    const LEAVES: GadgetId = GadgetId(70220001);
    const ORE: GadgetId = GadgetId(70520001);
    const PLAIN: GadgetId = GadgetId(70000001);

    fn row(id: GadgetId, json_name: &str) -> GadgetRow {
        GadgetRow {
            id,
            json_name: json_name.to_owned(),
            ..GadgetRow::default()
        }
    }

    fn info(grow_curve: &str, arith: &str, value: f32) -> GadgetCurveInfo {
        GadgetCurveInfo {
            grow_curve: grow_curve.to_owned(),
            arith: arith.to_owned(),
            value,
        }
    }

    /// The leaves' 7.2 prop row (attack 0 here) at level 1, with an added defense curve.
    fn tables(configs: &[(&str, GadgetCombatProperty)]) -> GadgetTables {
        let leaves = GadgetPropRow {
            id: LEAVES,
            hp: 1358.4,
            hp_curve: "GROW_CURVE_HP".into(),
            attack: 0.0,
            attack_curve: "GROW_CURVE_ATTACK".into(),
            defense: 500.0,
            defense_curve: "GROW_CURVE_DEFENSE".into(),
        };
        let level_1 = GadgetCurveRow {
            level: 1,
            curve_infos: vec![
                info("GROW_CURVE_HP", "ARITH_MULTI", 5.367859),
                info("GROW_CURVE_DEFENSE", "ARITH_ADD", 10.0),
            ],
        };
        let configs = configs
            .iter()
            .map(|(name, property)| ((*name).to_owned(), property.clone()))
            .collect::<GadgetConfigs>();
        GadgetTables {
            props: Table::from_rows("props", vec![leaves]).unwrap(),
            curves: Table::from_rows("curves", vec![level_1]).unwrap(),
            configs,
            ..GadgetTables::default()
        }
    }

    fn ore_property() -> GadgetCombatProperty {
        GadgetCombatProperty {
            hp: 99999.0,
            ..GadgetCombatProperty::default()
        }
    }

    #[test]
    fn a_gadget_without_a_combat_block_gets_no_props() {
        let combat = gadget_combat(&tables(&[]), &row(PLAIN, "Plain"), 1);

        assert_eq!(combat, Some(GadgetCombat::default()));
    }

    #[test]
    fn a_prop_row_scales_each_base_by_its_curve() {
        let invincible = GadgetCombatProperty {
            hp: 99999.0,
            attack: 20.0,
            is_invincible: true,
            ..GadgetCombatProperty::default()
        };
        let tables = tables(&[("Leaves", invincible)]);

        let combat = gadget_combat(&tables, &row(LEAVES, "Leaves"), 1).unwrap();

        let expected = vec![
            (FightProp::BaseHp, 1358.4 * 5.367859),
            (FightProp::BaseDefense, 510.0),
        ];
        assert_eq!(combat.base, expected);
        assert!(combat.invincible && !combat.lock_hp);
    }

    #[test]
    fn a_prop_row_without_a_curve_at_the_level_fails_as_official_assign_prop() {
        let combat = gadget_combat(&tables(&[]), &row(LEAVES, "Leaves"), 0);

        assert_eq!(combat, None);
    }

    #[test]
    fn a_config_property_gives_flat_props() {
        let search_point = GadgetCombatProperty {
            is_lock_hp: true,
            ..ore_property()
        };
        let zeros = GadgetCombatProperty {
            is_lock_hp: true,
            ..GadgetCombatProperty::default()
        };
        let tables = tables(&[
            ("Ore", ore_property()),
            ("Point", search_point),
            ("Zeros", zeros),
        ]);

        let ore = gadget_combat(&tables, &row(ORE, "Ore"), 0).unwrap();
        let point = gadget_combat(&tables, &row(PLAIN, "Point"), 30).unwrap();
        let zeros = gadget_combat(&tables, &row(PLAIN, "Zeros"), 1).unwrap();

        let flat = vec![
            (FightProp::BaseHp, 99999.0),
            (FightProp::BaseAttack, 0.0),
            (FightProp::BaseDefense, 0.0),
        ];
        assert_eq!(ore.base, flat);
        assert!(!ore.lock_hp);
        assert_eq!(point.base, flat);
        assert!(point.lock_hp);
        assert!(zeros.base.is_empty() && zeros.lock_hp);
    }

    #[test]
    fn a_creator_property_gadget_gets_no_props() {
        let creator = GadgetCombatProperty {
            use_creator_property: true,
            is_invincible: true,
            ..ore_property()
        };
        let tables = tables(&[("Burst", creator)]);

        let combat = gadget_combat(&tables, &row(PLAIN, "Burst"), 1).unwrap();

        assert!(combat.base.is_empty() && combat.invincible);
    }

    fn scene(configs: &[(&str, GadgetCombatProperty)]) -> Scene {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_gadget(tables(configs));
        let mut scene = Scene::new();
        scene.world.insert_resource(GameData(Arc::new(pack)));
        scene
    }

    #[test]
    fn a_gadget_with_hp_starts_alive_at_full_hp_under_its_config_piles() {
        let lock = GadgetCombatProperty {
            is_lock_hp: true,
            ..ore_property()
        };
        let mut scene = scene(&[("Point", lock)]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Point"), 30);

        let props = scene.world.get::<FightProps>(gadget).unwrap();
        assert_eq!((props.cur_hp(), props.max_hp()), (99999.0, 99999.0));
        assert_eq!(
            scene.world.get::<Life>(gadget).map(|life| life.state),
            Some(LifeState::Alive)
        );
        assert_eq!(
            scene.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(30))
        );
        let guards = scene.world.get::<HpGuards>(gadget).unwrap();
        assert!(guards.lock_hp.is_set() && !guards.invincible.is_set());
    }

    #[test]
    fn a_gadget_at_zero_hp_has_props_but_no_life() {
        let attack_only = GadgetCombatProperty {
            attack: 50.0,
            ..GadgetCombatProperty::default()
        };
        let mut scene = scene(&[("Field", attack_only)]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Field"), 1);

        assert_eq!(scene.world.get::<FightProps>(gadget).unwrap().cur_hp(), 0.0);
        assert!(scene.world.get::<Life>(gadget).is_none());
    }

    #[test]
    fn a_gadget_without_props_is_left_alone() {
        let mut scene = scene(&[]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Plain"), 1);

        assert!(scene.world.get::<FightProps>(gadget).is_none());
        assert!(scene.world.get::<Life>(gadget).is_none());
        assert!(scene.world.get::<HpGuards>(gadget).is_none());
    }
}
