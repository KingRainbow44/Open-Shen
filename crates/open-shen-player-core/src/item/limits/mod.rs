pub(super) mod drop_count;
pub(super) mod obtain_total;
pub(super) mod output;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ConstValues, ResourcePack};

use super::equipment::{Reliquary, Weapon};
use super::stacks::ItemStacks;
use super::{ItemClass, classify};

/// Soft limits gate the bag checks and the bag screen.
///
/// Past the hard limit a grant loses items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub soft: u32,
    pub hard: u32,
}

/// Material and furniture limits count kinds, while weapon and artifact limits count pieces.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BagLimits {
    pub weapons: Limit,
    pub relics: Limit,
    pub material_kinds: Limit,
    pub furniture_kinds: Limit,
    /// Sent for the bag screen only.
    pub weight: u32,
}

/// The 7.2 values of the constants `from_consts` reads.
impl Default for BagLimits {
    fn default() -> Self {
        let limit = |soft, hard| Limit { soft, hard };
        Self {
            weapons: limit(2000, 2400),
            relics: limit(2700, 2900),
            material_kinds: limit(2600, 3000),
            furniture_kinds: limit(2600, 3000),
            weight: 30_000,
        }
    }
}

/// `[game.player.bag]`, where a store set here replaces the pack's limit for it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BagOverrides {
    pub weapons: Option<Limit>,
    pub relics: Option<Limit>,
    pub material_kinds: Option<Limit>,
    pub furniture_kinds: Option<Limit>,
}

/// The 7.2 client has no such constant, so it is a setting.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegendaryKeyLimit(pub u32);

impl Default for LegendaryKeyLimit {
    fn default() -> Self {
        Self(3)
    }
}

const MATERIAL_LIMIT: &str = "CONST_VALUE_MATERIAL_ITEM_LIMIT";
const WEAPON_LIMIT: &str = "CONST_VALUE_WEAPON_ITEM_LIMIT";
const RELIQUARY_LIMIT: &str = "CONST_VALUE_RELIQUARY_ITEM_LIMIT";
const FURNITURE_LIMIT: &str = "CONST_VALUE_FURNITURE_ITEM_LIMIT";
const PACK_MAX_WEIGHT: &str = "CONST_VALUE_PACK_MAX_WEIGHT";

impl BagLimits {
    /// Value 0 of each limit constant is the soft limit and value 1 the hard one.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let limit = |name| {
            Some(Limit {
                soft: consts.u32_at(name, 0)?,
                hard: consts.u32_at(name, 1)?,
            })
        };
        Some(Self {
            weapons: limit(WEAPON_LIMIT)?,
            relics: limit(RELIQUARY_LIMIT)?,
            material_kinds: limit(MATERIAL_LIMIT)?,
            furniture_kinds: limit(FURNITURE_LIMIT)?,
            weight: consts.u32(PACK_MAX_WEIGHT)?,
        })
    }

    pub fn overridden(self, overrides: &BagOverrides) -> Self {
        Self {
            weapons: overrides.weapons.unwrap_or(self.weapons),
            relics: overrides.relics.unwrap_or(self.relics),
            material_kinds: overrides.material_kinds.unwrap_or(self.material_kinds),
            furniture_kinds: overrides.furniture_kinds.unwrap_or(self.furniture_kinds),
            weight: self.weight,
        }
    }

    /// The kind limit of a stack class.
    ///
    /// `None` for currencies, applied items and equipment.
    pub(super) fn kinds(&self, class: ItemClass) -> Option<Limit> {
        match class {
            ItemClass::Material => Some(self.material_kinds),
            ItemClass::Furniture => Some(self.furniture_kinds),
            _ => None,
        }
    }
}

pub(super) fn weapon_count(world: &World, player: Entity) -> u32 {
    child_count::<Weapon>(world, player)
}

pub(super) fn relic_count(world: &World, player: Entity) -> u32 {
    child_count::<Reliquary>(world, player)
}

fn child_count<C: Component>(world: &World, player: Entity) -> u32 {
    let children = world
        .get::<Children>(player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter(|child| world.get::<C>(**child).is_some())
        .count();
    u32::try_from(children).unwrap_or(u32::MAX)
}

/// Material and furniture totals: never the currencies kept beside them.
pub(super) fn stack_kinds(
    world: &World,
    player: Entity,
    pack: &ResourcePack,
    class: ItemClass,
) -> u32 {
    let Some(stacks) = world.get::<ItemStacks>(player) else {
        return 0;
    };
    let kinds = stacks
        .iter()
        .filter(|(id, _)| classify(pack, *id) == Some(class))
        .count();

    u32::try_from(kinds).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::Harness;

    #[test]
    fn the_soft_and_hard_limits_default_to_the_7_2_constants() {
        let limit = |soft, hard| Limit { soft, hard };
        let expected = BagLimits {
            weapons: limit(2000, 2400),
            relics: limit(2700, 2900),
            material_kinds: limit(2600, 3000),
            furniture_kinds: limit(2600, 3000),
            weight: 30_000,
        };

        assert_eq!(BagLimits::default(), expected);

        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let consts = &data.item().const_values;
        assert_eq!(BagLimits::from_consts(consts), Some(expected));
        assert_eq!(*harness.world.resource::<BagLimits>(), expected);
        assert_eq!(BagLimits::from_consts(&ConstValues::default()), None);
    }

    #[test]
    fn an_override_replaces_only_its_own_store_and_never_the_weight() {
        let small = Limit { soft: 1, hard: 2 };
        let overrides = BagOverrides {
            relics: Some(small),
            furniture_kinds: Some(small),
            ..BagOverrides::default()
        };

        let expected = BagLimits {
            relics: small,
            furniture_kinds: small,
            ..BagLimits::default()
        };

        assert_eq!(BagLimits::default().overridden(&overrides), expected);
        let none = BagOverrides::default();
        assert_eq!(BagLimits::default().overridden(&none), BagLimits::default());
    }
}
