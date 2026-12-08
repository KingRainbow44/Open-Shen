//! Fight property storage: the summed source layers, derived values and current values.

pub mod formula;
pub mod gadget;
pub mod init;
pub mod notify;
pub mod recalc;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{ElementType, FightProp};

/// Keyed by the prop's client code, so iteration runs in ascending prop order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropTable(BTreeMap<u32, f32>);

impl PropTable {
    pub fn get(&self, prop: FightProp) -> f32 {
        self.0.get(&prop.code()).copied().unwrap_or(0.0)
    }

    pub fn add(&mut self, prop: FightProp, delta: f32) {
        *self.0.entry(prop.code()).or_insert(0.0) += delta;
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.0.iter().map(|(code, value)| (*code, *value))
    }

    pub(crate) fn set(&mut self, prop: FightProp, value: f32) {
        self.0.insert(prop.code(), value);
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Base,
    WithAbility,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct FightProps {
    base: PropTable,
    ability: PropTable,
    /// `DERIVED` from the base layer alone, what appear info shows for most of them.
    derived_base: PropTable,
    derived: PropTable,
    cur: PropTable,
}

/// Recomputed from the layers, never stored in a source.
pub const DERIVED: [FightProp; 5] = [
    FightProp::MaxHp,
    FightProp::CurAttack,
    FightProp::CurDefense,
    FightProp::CurSpeed,
    FightProp::ChargeEfficiency,
];

/// Written only through `hp`, `vitals::energy` and the debt rules.
///
/// A source naming one is ignored.
pub const CUR: [FightProp; 11] = [
    FightProp::CurHp,
    FightProp::CurHpDebts,
    FightProp::CurHpPaidDebts,
    FightProp::CurFireEnergy,
    FightProp::CurElecEnergy,
    FightProp::CurWaterEnergy,
    FightProp::CurGrassEnergy,
    FightProp::CurWindEnergy,
    FightProp::CurIceEnergy,
    FightProp::CurRockEnergy,
    FightProp::CurSpecialEnergy,
];

/// Element, max energy prop and current energy prop.
pub const ENERGY: [(ElementType, FightProp, FightProp); 7] = [
    (
        ElementType::Fire,
        FightProp::MaxFireEnergy,
        FightProp::CurFireEnergy,
    ),
    (
        ElementType::Electric,
        FightProp::MaxElecEnergy,
        FightProp::CurElecEnergy,
    ),
    (
        ElementType::Water,
        FightProp::MaxWaterEnergy,
        FightProp::CurWaterEnergy,
    ),
    (
        ElementType::Grass,
        FightProp::MaxGrassEnergy,
        FightProp::CurGrassEnergy,
    ),
    (
        ElementType::Wind,
        FightProp::MaxWindEnergy,
        FightProp::CurWindEnergy,
    ),
    (
        ElementType::Ice,
        FightProp::MaxIceEnergy,
        FightProp::CurIceEnergy,
    ),
    (
        ElementType::Rock,
        FightProp::MaxRockEnergy,
        FightProp::CurRockEnergy,
    ),
];

impl FightProps {
    /// Base or base plus ability.
    ///
    /// Derived and current props are looked up in their own tables.
    pub fn get(&self, prop: FightProp, layer: Layer) -> f32 {
        if DERIVED.contains(&prop) {
            return match layer {
                Layer::Base => self.derived_base.get(prop),
                Layer::WithAbility => self.derived.get(prop),
            };
        }

        if CUR.contains(&prop) {
            return self.cur.get(prop);
        }

        self.layered(prop, layer)
    }

    pub fn max_hp(&self) -> f32 {
        self.derived.get(FightProp::MaxHp)
    }

    pub fn cur_hp(&self) -> f32 {
        self.cur.get(FightProp::CurHp)
    }

    /// Element, current and max energy of the element whose max energy is above zero.
    pub fn energy(&self) -> Option<(ElementType, f32, f32)> {
        let (element, max, cur) = self.energy_props()?;
        Some((
            element,
            self.cur.get(cur),
            self.layered(max, Layer::WithAbility),
        ))
    }

    /// Current and max of a special energy gauge (Mavuika, Skirk), which takes no particles.
    pub fn special_energy(&self) -> Option<(f32, f32)> {
        let max = self.layered(FightProp::MaxSpecialEnergy, Layer::WithAbility);
        (max > 0.0).then_some((self.cur.get(FightProp::CurSpecialEnergy), max))
    }

    /// Max and current prop of the burst's pool: the element's energy, else a special gauge.
    pub(crate) fn burst_pool(&self) -> Option<(FightProp, FightProp)> {
        if let Some((_, max, cur)) = self.energy_props() {
            return Some((max, cur));
        }

        self.special_energy()
            .map(|_| (FightProp::MaxSpecialEnergy, FightProp::CurSpecialEnergy))
    }

    /// Every value with the ability layer, in ascending prop order.
    pub fn client_map(&self) -> BTreeMap<u32, f32> {
        let mut map = BTreeMap::new();
        for (code, value) in self.base.iter().chain(self.ability.iter()) {
            *map.entry(code).or_insert(0.0) += value;
        }

        map.extend(self.derived.iter());
        map.extend(self.cur.iter());

        map
    }

    /// The base layer, derived base values and current props.
    ///
    /// The client adds the ability layer.
    ///
    /// Max HP and the max energy props already carry it.
    pub fn appear_map(&self) -> BTreeMap<u32, f32> {
        let with_ability = |code: u32| {
            code == FightProp::MaxHp.code() || ENERGY.iter().any(|(_, max, _)| max.code() == code)
        };
        let mut map: BTreeMap<u32, f32> = self.base.iter().collect();
        for (code, value) in self.ability.iter().filter(|(code, _)| with_ability(*code)) {
            *map.entry(code).or_insert(0.0) += value;
        }

        map.extend(self.derived_base.iter());
        map.insert(FightProp::MaxHp.code(), self.max_hp());
        map.extend(self.cur.iter());

        map
    }

    pub(crate) fn set_cur(&mut self, prop: FightProp, value: f32) {
        self.cur.set(prop, value);
    }

    pub(crate) fn energy_props(&self) -> Option<(ElementType, FightProp, FightProp)> {
        ENERGY
            .iter()
            .copied()
            .find(|(_, max, _)| self.layered(*max, Layer::WithAbility) > 0.0)
    }

    fn layered(&self, prop: FightProp, layer: Layer) -> f32 {
        match layer {
            Layer::Base => self.base.get(prop),
            Layer::WithAbility => self.base.get(prop) + self.ability.get(prop),
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub(crate) fn sources(list: &[(PropSource, &[(FightProp, f32)])]) -> PropSources {
        let mut world = World::new();
        let entity = world.spawn(PropSources::default()).id();
        let mut entry = world.get_mut::<PropSources>(entity).unwrap();
        for (source, props) in list {
            PropSources::set(&mut entry, *source, PropMap(props.to_vec()));
        }

        std::mem::take(&mut *entry)
    }

    /// A creature with these base props, derived values and full HP, as `refresh` leaves it.
    pub(crate) fn with_base(base: &[(FightProp, f32)]) -> FightProps {
        let mut props = FightProps::default();
        recalc::refresh(&mut props, &sources(&[(PropSource::Base, base)]));

        props
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appear_info_leaves_the_ability_layer_out_except_max_hp_and_max_energy() {
        let mut props = testing::with_base(&[
            (FightProp::BaseHp, 100.0),
            (FightProp::BaseAttack, 10.0),
            (FightProp::MaxWindEnergy, 60.0),
        ]);
        props.ability.add(FightProp::BaseAttack, 5.0);
        props.ability.add(FightProp::MaxWindEnergy, 10.0);
        props.derived.set(FightProp::CurAttack, 15.0);

        let appear = props.appear_map();
        assert_eq!(appear[&FightProp::BaseAttack.code()], 10.0);
        assert_eq!(appear[&FightProp::CurAttack.code()], 10.0);
        assert_eq!(appear[&FightProp::MaxWindEnergy.code()], 70.0);
        let client = props.client_map();
        assert_eq!(client[&FightProp::BaseAttack.code()], 15.0);
        assert_eq!(client[&FightProp::CurAttack.code()], 15.0);
    }

    #[test]
    fn a_special_gauge_is_the_burst_pool_but_no_element_energy() {
        let mut props = testing::with_base(&[
            (FightProp::MaxIceEnergy, 0.0),
            (FightProp::MaxSpecialEnergy, 100.0),
            (FightProp::StartSpecialEnergy, 50.0),
        ]);
        props.set_cur(FightProp::CurSpecialEnergy, 45.0);

        assert_eq!(props.energy(), None);
        assert_eq!(props.special_energy(), Some((45.0, 100.0)));
        assert_eq!(
            props.burst_pool(),
            Some((FightProp::MaxSpecialEnergy, FightProp::CurSpecialEnergy))
        );
        assert_eq!(
            props.client_map()[&FightProp::CurSpecialEnergy.code()],
            45.0
        );
        assert_eq!(
            props.appear_map()[&FightProp::StartSpecialEnergy.code()],
            50.0
        );
    }

    #[test]
    fn an_element_energy_is_the_burst_pool_of_an_avatar_without_a_gauge() {
        let props = testing::with_base(&[(FightProp::MaxWindEnergy, 60.0)]);
        assert_eq!(props.special_energy(), None);
        assert_eq!(
            props.burst_pool(),
            Some((FightProp::MaxWindEnergy, FightProp::CurWindEnergy))
        );
        assert_eq!(FightProps::default().burst_pool(), None);
    }

    #[test]
    fn energy_follows_the_max_energy_prop_above_zero() {
        let props = testing::with_base(&[
            (FightProp::MaxFireEnergy, 0.0),
            (FightProp::MaxIceEnergy, 80.0),
        ]);
        assert_eq!(props.energy(), Some((ElementType::Ice, 0.0, 80.0)));
        assert_eq!(FightProps::default().energy(), None);
    }
}
