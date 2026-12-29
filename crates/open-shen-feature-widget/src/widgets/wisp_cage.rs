//! The Crystalfly Trap: placed from the bag, run on ore and emptied once it's full.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::Cost;
use open_shen_proto::game::{ItemParam, WispCageData, WispCageState};
use open_shen_resources::WispCageRules;
use open_shen_types::{EntityId, ItemCount, Retcode, SceneId, UnixMillis, Vec3};

use crate::widgets::anchor::seconds;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct WispCage {
    pub placed: Option<PlacedCage>,
    /// Its page offers the same ore again.
    pub last_ores: Vec<ItemCount>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedCage {
    pub scene: SceneId,
    pub pos: Vec3,
    pub rot: Vec3,
    /// `None` before its first ore, a trap nobody saves.
    pub full_at: Option<UnixMillis>,
}

impl PlacedCage {
    pub fn state(&self, now: UnixMillis) -> WispCageState {
        match self.full_at {
            None => WispCageState::CREATED,
            Some(full_at) if now < full_at => WispCageState::MATERIAL_DELIVERED,
            Some(_) => WispCageState::NOT_TAKE_REWARD,
        }
    }
}

pub fn cage_of(world: &World, player: Entity) -> WispCage {
    world.get::<WispCage>(player).cloned().unwrap_or_default()
}

/// The ore the trap needs of `ores` as a cost.
///
/// Refused when any of it is unknown to the trap or it is too little.
pub fn check_ores(rules: &WispCageRules, ores: &[ItemCount]) -> Result<Cost, Retcode> {
    let mut missing = rules.needed_energy;
    let mut taken = Vec::new();
    for ore in ores {
        let energy = rules.energy_by_ore.get(&ore.item);
        let energy = energy.copied().filter(|energy| *energy != 0);
        let energy = energy.ok_or(Retcode::FAIL)?;
        let count = ore.count.min(missing.div_ceil(energy));
        if count != 0 {
            taken.push(ItemCount { count, ..*ore });
        }

        missing = missing.saturating_sub(energy.saturating_mul(count));
    }

    if missing != 0 {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }

    Ok(Cost(taken))
}

/// `gadget` is 0 while the trap stands in another scene.
pub fn to_client(cage: &WispCage, gadget: Option<EntityId>, now: UnixMillis) -> WispCageData {
    let last_used_material_list = cage
        .last_ores
        .iter()
        .map(|ore| ItemParam {
            item_id: ore.item.0,
            count: ore.count,
            ..ItemParam::default()
        })
        .collect();
    let Some(placed) = cage.placed else {
        return WispCageData { last_used_material_list, ..WispCageData::default() };
    };

    WispCageData {
        state: placed.state(now),
        scene_id: placed.scene.0,
        pos: Some(to_vector(placed.pos)),
        rot: Some(to_vector(placed.rot)),
        gadget_entity_id: gadget.map_or(0, |id| id.raw()),
        collect_finish_time: placed.full_at.map_or(0, seconds),
        last_used_material_list,
        ..WispCageData::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use open_shen_types::ItemId;

    use super::*;

    const IRON: ItemId = ItemId(101001);
    const CRYSTAL: ItemId = ItemId(101003);

    fn rules() -> WispCageRules {
        WispCageRules {
            energy_by_ore: HashMap::from([(IRON, 10), (CRYSTAL, 10)]),
            needed_energy: 300,
            collect_time: Duration::from_secs(604_800),
            rewards: Vec::new(),
        }
    }

    fn ores(counts: &[(ItemId, u32)]) -> Vec<ItemCount> {
        let ore = |&(item, count)| ItemCount { item, count };
        counts.iter().map(ore).collect()
    }

    #[test]
    fn thirty_ores_of_any_kind_run_the_trap_and_nothing_else_does() {
        let check = |counts: &[(ItemId, u32)]| check_ores(&rules(), &ores(counts));

        let mixed = ores(&[(IRON, 12), (CRYSTAL, 18)]);
        assert_eq!(check_ores(&rules(), &mixed), Ok(Cost(mixed)));
        let short = Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(check(&[(IRON, 29)]), short);
        assert_eq!(check(&[]), short);
        assert_eq!(check(&[(IRON, 30), (ItemId(202), 1)]), Err(Retcode::FAIL));
    }

    #[test]
    fn ore_past_what_the_trap_needs_is_not_taken() {
        let check = |counts: &[(ItemId, u32)]| check_ores(&rules(), &ores(counts));

        let thirty = Ok(Cost(ores(&[(IRON, 30)])));
        assert_eq!(check(&[(IRON, u32::MAX)]), thirty);
        assert_eq!(check(&[(IRON, 30), (CRYSTAL, 5)]), thirty);
        let mixed = Ok(Cost(ores(&[(CRYSTAL, 20), (IRON, 10)])));
        assert_eq!(check(&[(CRYSTAL, 20), (IRON, 30)]), mixed);
    }

    #[test]
    fn a_trap_waits_for_ore_then_runs_and_is_full_at_its_time() {
        let full_at = UnixMillis(5_000);
        let placed = |full_at| PlacedCage {
            scene: SceneId(3),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            full_at,
        };

        let unfed = placed(None);
        assert_eq!(unfed.state(full_at), WispCageState::CREATED);
        let fed = placed(Some(full_at));
        assert_eq!(
            fed.state(UnixMillis(4_999)),
            WispCageState::MATERIAL_DELIVERED
        );
        assert_eq!(fed.state(full_at), WispCageState::NOT_TAKE_REWARD);
    }
}
