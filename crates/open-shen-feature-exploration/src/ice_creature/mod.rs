//! The material a player builds Snezhnaya's ice creatures from. Melting True Ice gives it back.

pub mod build;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_resources::ItemUseOp;

const LIMIT: &str = "CONST_VALUE_SNEZHNAYA_ICE_CREATURE_MATERIAL_LIMIT";

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IceMaterial(pub u32);

/// The game shows it on the player's team entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IceMaterialChanged {
    pub player: Entity,
    pub held: u32,
}

impl Event for IceMaterialChanged {}

pub fn material(world: &World, player: Entity) -> u32 {
    world.get::<IceMaterial>(player).map_or(0, |held| held.0)
}

/// Adds up to the pack's limit, what is past it is lost.
pub fn add_material(world: &mut World, player: Entity, amount: u32) {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let limit = consts.u32(LIMIT).unwrap_or(0);
    let held = material(world, player);
    let raised = held.saturating_add(amount).min(limit).max(held);
    if raised == held {
        return;
    }

    world.entity_mut(player).insert(IceMaterial(raised));
    emit(world, IceMaterialChanged { player, held: raised });
}

/// The balls a True Ice source drops add their first param each.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let uses = row.item_use.iter();
    let per_ball: u32 = uses
        .filter(|item_use| item_use.use_op == ItemUseOp::AddIceCreatureMaterial)
        .filter_map(|item_use| item_use.use_param.first()?.parse::<u32>().ok())
        .sum();
    if per_ball > 0 {
        add_material(world, event.player, per_ball.saturating_mul(count));
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;
    use crate::testing::{Harness, ICE_MATERIAL_ITEM};

    #[test]
    fn material_stops_at_the_limit_and_says_so_once() {
        let mut harness = Harness::new();
        let player = harness.player;

        add_material(&mut harness.world, player, 390);
        add_material(&mut harness.world, player, 50);
        add_material(&mut harness.world, player, 50);
        harness.settle();

        assert_eq!(material(&harness.world, player), 400);
        let held: Vec<u32> = harness
            .events_of::<IceMaterialChanged>()
            .iter()
            .map(|changed| changed.held)
            .collect();
        assert_eq!(held, [390, 400]);
    }

    #[test]
    fn each_material_ball_adds_its_param() {
        let mut harness = Harness::new();

        harness.give(ICE_MATERIAL_ITEM, 2);

        assert_eq!(material(&harness.world, harness.player), 120);
    }

    #[test]
    fn material_is_saved_with_the_player() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        add_material(&mut harness.world, guest, 75);
        let save = harness
            .registry
            .extract_player(&mut harness.world, Uid(2))
            .unwrap();

        let loaded = harness
            .registry
            .restore_player(&mut harness.world, Uid(2), &save, WorldRole::Guest)
            .unwrap();

        assert_eq!(material(&harness.world, loaded), 75);
    }
}
