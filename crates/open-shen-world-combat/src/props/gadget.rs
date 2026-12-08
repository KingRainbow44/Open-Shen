//! Initial fight props of gadgets.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    GadgetCombatProperty, GadgetCurveRow, GadgetPropRow, GadgetRow, GadgetTables, Table,
};
use open_shen_types::FightProp;
use tracing::warn;

use super::init::CreatureLevel;
use super::recalc::refresh;
use super::{FightProps, PropTable};
use crate::hit::CombatLimits;
use crate::hit::recompute::creature_level;
use crate::hp::guard::{HpGuards, PileSlot};
use crate::life::Life;

/// A gadget gets `Life` only from this much HP.
const MIN_ALIVE_HP: f32 = 0.01;

/// The props a gadget starts with.
///
/// None from an empty, uncopied `base`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GadgetCombat {
    pub base: Vec<(FightProp, f32)>,
    pub lock_hp: bool,
    pub invincible: bool,
    /// No prop row and no config property, or `useCreatorProperty`: `base` is the creator's.
    pub from_creator: bool,
}

/// Curve-scaled prop row bases, else flat config props.
///
/// `None` when a row has no usable curve.
pub fn gadget_combat(tables: &GadgetTables, row: &GadgetRow, level: u32) -> Option<GadgetCombat> {
    let property = tables.configs.property(&row.json_name);
    let own_property = property.filter(|property| !property.use_creator_property);
    let (base, from_creator) = match (tables.props.get(row.id), own_property) {
        (Some(prop), _) => (curve_bases(&tables.curves, prop, level)?, false),
        (None, Some(config)) => (flat_bases(config), false),
        (None, None) => (Vec::new(), true),
    };

    Some(GadgetCombat {
        base,
        lock_hp: property.is_some_and(|property| property.is_lock_hp),
        invincible: property.is_some_and(|property| property.is_invincible),
        from_creator,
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

/// All three even when one is 0, and none when all are.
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

/// Props at full HP, with `Life` only from 0.01 HP.
///
/// `creator` is whose props a creator gadget copies.
pub fn init_gadget_props(
    world: &mut World,
    gadget: Entity,
    row: &GadgetRow,
    level: u32,
    creator: Option<Entity>,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(combat) = gadget_combat(data.gadget(), row, level) else {
        return;
    };

    let guards = base_guards(&combat);
    let creator = creator.filter(|_| combat.from_creator);
    let (base, level) = match creator {
        Some(creator) => creator_bases(world, creator, level),
        None => (combat.base, level),
    };
    if base.is_empty() {
        return;
    }

    let recompute = world
        .get_resource::<CombatLimits>()
        .is_some_and(|limits| limits.recompute_damage);
    let buffs = match creator {
        Some(creator) if recompute => creator_buffs(world, creator),
        _ => Vec::new(),
    };

    insert_gadget_props(world, gadget, base, buffs, level, guards);
}

fn base_guards(combat: &GadgetCombat) -> HpGuards {
    let mut guards = HpGuards::default();
    guards.lock_hp.set(PileSlot::Base, combat.lock_hp);
    guards.invincible.set(PileSlot::Base, combat.invincible);

    guards
}

/// Sums the sources into full-HP props.
///
/// The gadget is alive only above `MIN_ALIVE_HP`.
fn insert_gadget_props(
    world: &mut World,
    gadget: Entity,
    base: Vec<(FightProp, f32)>,
    buffs: Vec<(FightProp, f32)>,
    level: u32,
    guards: HpGuards,
) {
    let mut entity = world.entity_mut(gadget);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, PropMap(base));
    if !buffs.is_empty() {
        PropSources::set(&mut sources, PropSource::Creator, PropMap(buffs));
    }

    let mut fight = FightProps::default();
    refresh(&mut fight, &sources);
    let alive = fight.cur_hp() >= MIN_ALIVE_HP;

    entity.insert((fight, CreatureLevel(level), guards));
    if alive {
        entity.insert(Life::ALIVE);
    }
}

/// The creator's props without its ability layer.
fn creator_bases(world: &World, creator: Entity, level: u32) -> (Vec<(FightProp, f32)>, u32) {
    let level = creature_level(world, creator).unwrap_or(level);
    let Some(props) = world.get::<FightProps>(creator) else {
        return (Vec::new(), level);
    };

    (prop_list(&props.base), level)
}

/// The creator's ability layer, which the 7.2 client counts on the copy and 3.4 drops.
fn creator_buffs(world: &World, creator: Entity) -> Vec<(FightProp, f32)> {
    world
        .get::<FightProps>(creator)
        .map(|props| prop_list(&props.ability))
        .unwrap_or_default()
}

fn prop_list(table: &PropTable) -> Vec<(FightProp, f32)> {
    table
        .iter()
        .filter_map(|(code, value)| Some((FightProp::from_code(code)?, value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{GadgetConfigs, GadgetCurveInfo, ResourcePack};
    use open_shen_types::{GadgetId, LifeState};

    use super::*;
    use crate::hit::recompute::{AttackConfig, DamageConsts, DamageHooks, Inputs, formula};
    use crate::props::Layer;
    use crate::props::testing::{sources, with_base};
    use crate::testing::Scene;

    const LEAVES: GadgetId = GadgetId(70220001);
    const ORE: GadgetId = GadgetId(70520001);
    const PLAIN: GadgetId = GadgetId(70000001);

    /// The 7.2 pack's `CONST_VALUE_DEFENSE_RESIST_RATIO` and `CONST_VALUE_CRITICAL_LIMIT`.
    const PACK_CONSTS: DamageConsts = DamageConsts {
        a1: 5.0,
        b1: 500.0,
        c: 99_999_999.0,
        critical_min: 0.0,
        critical_max: 1.0,
    };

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
        GadgetCombatProperty { hp: 99999.0, ..GadgetCombatProperty::default() }
    }

    #[test]
    fn a_gadget_without_a_combat_block_gets_only_its_creators_props() {
        let combat = gadget_combat(&tables(&[]), &row(PLAIN, "Plain"), 1);
        let expected = GadgetCombat { from_creator: true, ..GadgetCombat::default() };
        assert_eq!(combat, Some(expected));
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
    fn a_prop_row_without_a_curve_at_the_level_gets_no_props() {
        let combat = gadget_combat(&tables(&[]), &row(LEAVES, "Leaves"), 0);
        assert_eq!(combat, None);
    }

    #[test]
    fn a_config_property_gives_flat_props() {
        let search_point = GadgetCombatProperty { is_lock_hp: true, ..ore_property() };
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
    fn a_creator_property_gadget_takes_its_props_from_the_creator() {
        let creator = GadgetCombatProperty {
            use_creator_property: true,
            is_invincible: true,
            ..ore_property()
        };
        let tables = tables(&[("Burst", creator), ("Ore", ore_property())]);

        let burst = gadget_combat(&tables, &row(PLAIN, "Burst"), 1).unwrap();
        let ore = gadget_combat(&tables, &row(ORE, "Ore"), 1).unwrap();
        let leaves = gadget_combat(&tables, &row(LEAVES, "Burst"), 1).unwrap();

        assert!(burst.base.is_empty() && burst.from_creator && burst.invincible);
        assert!(!ore.from_creator && !leaves.from_creator);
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
        let lock = GadgetCombatProperty { is_lock_hp: true, ..ore_property() };
        let mut scene = scene(&[("Point", lock)]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Point"), 30, None);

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
        let attack_only = GadgetCombatProperty { attack: 50.0, ..GadgetCombatProperty::default() };
        let mut scene = scene(&[("Field", attack_only)]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Field"), 1, None);

        assert_eq!(scene.world.get::<FightProps>(gadget).unwrap().cur_hp(), 0.0);
        assert!(scene.world.get::<Life>(gadget).is_none());
    }

    #[test]
    fn a_gadget_without_props_is_left_alone() {
        let mut scene = scene(&[]);
        let gadget = scene.world.spawn_empty().id();

        init_gadget_props(&mut scene.world, gadget, &row(PLAIN, "Plain"), 1, None);

        assert!(scene.world.get::<FightProps>(gadget).is_none());
        assert!(scene.world.get::<Life>(gadget).is_none());
        assert!(scene.world.get::<HpGuards>(gadget).is_none());
    }

    /// A creature with base 5000 HP and 300 attack, 1000 more HP from its abilities, at level 90.
    fn creator(scene: &mut Scene) -> Entity {
        let base: &[(FightProp, f32)] =
            &[(FightProp::BaseHp, 5000.0), (FightProp::BaseAttack, 300.0)];
        let buff: &[(FightProp, f32)] = &[(FightProp::Hp, 1000.0)];
        let sources = sources(&[(PropSource::Base, base), (PropSource::Ability, buff)]);
        let mut props = FightProps::default();
        refresh(&mut props, &sources);

        scene.world.spawn((props, CreatureLevel(90))).id()
    }

    #[test]
    fn a_creator_property_gadget_copies_the_creators_unbuffed_props_and_level() {
        let seal = GadgetCombatProperty {
            use_creator_property: true,
            is_lock_hp: true,
            ..ore_property()
        };
        let mut scene = scene(&[("Seal", seal)]);
        let creator = creator(&mut scene);
        let gadget = scene.world.spawn_empty().id();
        let seal_row = row(PLAIN, "Seal");

        init_gadget_props(&mut scene.world, gadget, &seal_row, 1, Some(creator));

        let props = scene.world.get::<FightProps>(gadget).unwrap();
        assert_eq!((props.cur_hp(), props.max_hp()), (5000.0, 5000.0));
        assert_eq!(props.get(FightProp::BaseAttack, Layer::WithAbility), 300.0);
        assert_eq!(scene.world.get::<Life>(gadget), Some(&Life::ALIVE));
        assert_eq!(
            scene.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(90))
        );
        let guards = scene.world.get::<HpGuards>(gadget).unwrap();
        assert!(guards.lock_hp.is_set());
    }

    #[test]
    fn a_creator_property_gadget_takes_an_avatar_creators_level() {
        let attack = GadgetCombatProperty { use_creator_property: true, ..ore_property() };
        let mut scene = scene(&[("Attack", attack)]);
        let base: &[(FightProp, f32)] =
            &[(FightProp::BaseHp, 900.0), (FightProp::BaseAttack, 19.5)];
        let avatar = scene.avatar(with_base(base));
        scene.world.resource_mut::<DamageHooks>().avatar_level = Some(|_, _| Some(6));
        let gadget = scene.world.spawn_empty().id();
        let attack_row = row(PLAIN, "Attack");

        init_gadget_props(&mut scene.world, gadget, &attack_row, 1, Some(avatar));

        assert_eq!(
            scene.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(6))
        );
    }

    #[test]
    fn a_recomputed_creator_property_gadget_hit_counts_its_creators_resonance() {
        let attack = GadgetCombatProperty {
            use_creator_property: true,
            ..GadgetCombatProperty::default()
        };
        let mut scene = scene(&[("Zhongli_Attack05", attack)]);
        scene.world.resource_mut::<CombatLimits>().recompute_damage = true;
        scene.world.resource_mut::<DamageHooks>().avatar_level = Some(|_, _| Some(6));
        // Lv6 Zhongli (19.551 x 1.417) with a Lv1 polearm (23.245), under the Pyro resonance.
        let base: &[(FightProp, f32)] = &[
            (FightProp::BaseHp, 1300.0),
            (FightProp::BaseAttack, 27.7038 + 23.245),
            (FightProp::Critical, 0.05),
            (FightProp::CriticalHurt, 0.5),
        ];
        let resonance: &[(FightProp, f32)] = &[(FightProp::AttackPercent, 0.25)];
        let sources = sources(&[(PropSource::Base, base), (PropSource::Ability, resonance)]);
        let mut props = FightProps::default();
        refresh(&mut props, &sources);
        let zhongli = scene.avatar(props);
        let gadget = scene.world.spawn_empty().id();
        let attack_row = row(GadgetId(41030001), "Zhongli_Attack05");

        init_gadget_props(&mut scene.world, gadget, &attack_row, 1, Some(zhongli));

        // One 10.75% hit of the gadget on a Lv1 hilichurl (505 defense, 10% resistance).
        let config = AttackConfig {
            damage_percentage: 0.1075,
            ..AttackConfig::default()
        };
        let props = scene.world.get::<FightProps>(gadget).unwrap();
        assert_eq!(props.get(FightProp::AttackPercent, Layer::Base), 0.0);
        let inputs = Inputs {
            attack: props.get(FightProp::CurAttack, Layer::WithAbility),
            critical: props.get(FightProp::Critical, Layer::WithAbility),
            critical_hurt: props.get(FightProp::CriticalHurt, Layer::WithAbility),
            defense: 505.0,
            defense_elem: 0.1,
            attacker_level: scene.world.get::<CreatureLevel>(gadget).unwrap().0,
            level_factor: 1.0,
            attenuation: 1.0,
            critical_rand: 9999,
            ..Inputs::default()
        };
        let damage = formula(&config, &inputs, &PACK_CONSTS).damage;
        assert!((damage - 3.155224).abs() < 1e-4, "{damage} != 3.155224");
    }

    #[test]
    fn a_creator_property_gadget_without_a_creator_gets_no_props() {
        let burst = GadgetCombatProperty { use_creator_property: true, ..ore_property() };
        let mut scene = scene(&[("Burst", burst)]);
        let propless = scene.world.spawn_empty().id();
        let gadget = scene.world.spawn_empty().id();
        let orphan = scene.world.spawn_empty().id();
        let burst_row = row(PLAIN, "Burst");

        init_gadget_props(&mut scene.world, gadget, &burst_row, 1, Some(propless));
        init_gadget_props(&mut scene.world, orphan, &burst_row, 1, None);

        for entity in [gadget, orphan] {
            assert!(scene.world.get::<FightProps>(entity).is_none());
            assert!(scene.world.get::<Life>(entity).is_none());
        }
    }

    #[test]
    fn a_gadget_with_its_own_props_ignores_its_creator() {
        let mut scene = scene(&[("Point", ore_property())]);
        let creator = creator(&mut scene);
        let gadget = scene.world.spawn_empty().id();
        let point = row(PLAIN, "Point");

        init_gadget_props(&mut scene.world, gadget, &point, 30, Some(creator));

        let props = scene.world.get::<FightProps>(gadget).unwrap();
        assert_eq!(props.max_hp(), 99999.0);
        assert_eq!(
            scene.world.get::<CreatureLevel>(gadget),
            Some(&CreatureLevel(30))
        );
    }
}
