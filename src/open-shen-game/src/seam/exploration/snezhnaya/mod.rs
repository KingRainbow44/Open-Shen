//! Snezhnaya's ice creature material on the owner's team entity, and the Kresnik energy balls.

mod blueprint;
mod build;
mod journal;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::ice_creature::{IceMaterialChanged, add_material, material};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::count;
use open_shen_resources::ItemUseOp;
use open_shen_types::ItemId;
use open_shen_world_ability::add_snezhnaya_energy;
use open_shen_world_ability::grant::group::teams_of;
use open_shen_world_ability::values::{seed_server_global_values, set_server_global_value};
use open_shen_world_gadget::{TrueIceRefunded, TrueIceSkill};
use open_shen_world_scene::info::{InfoHooks, ServerEntity};
use open_shen_world_scene::team::entities::TeamEntity;

/// Slot 0 names the team entity's key the client's build cost reads.
const TEAM_KEY: &str = "CONST_VALUE_SNEZHNAYA_BUILD_MATERIAL_GV";
/// The item whose sight melts True Ice, which main 7011 gives.
const GLASSES: &str = "CONST_VALUE_SNEZHNAYA_GLASSES_ITEM_ID";

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().spawned.push(seed_team);
        world.insert_resource(TrueIceSkill(holds_glasses));
    });
    r.on_event(material_changed);
    r.on_event(item_used);
    r.on_event(ice_refunded);
    build::register(r);
    blueprint::register(r);
    journal::register(r);
}

fn holds_glasses(world: &World, player: Entity) -> bool {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let Some(glasses) = consts.u32(GLASSES) else {
        return false;
    };

    count(world, player, ItemId(glasses)) > 0
}

fn ice_refunded(world: &mut World, event: &TrueIceRefunded) {
    add_material(world, event.player, event.material);
}

fn material_changed(world: &mut World, event: &IceMaterialChanged) {
    let Some(key) = team_key(world) else {
        return;
    };

    for team in teams_of(world, event.player) {
        set_server_global_value(world, team, &key, event.held as f32);
    }
}

/// Seeded, not notified: the team entity's appear carries its server global values.
fn seed_team(world: &mut World, team: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Team {
        return;
    }
    let Some(owner) = world.get::<TeamEntity>(team).map(|team| team.owner) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let Some(key) = team_key(world) else {
        return;
    };

    let held = material(world, player) as f32;
    seed_server_global_values(world, team, &BTreeMap::from([(key, held)]));
}

/// Each ball a Kresnik crystal or an ice creature drops adds its first param.
fn item_used(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let uses = row.item_use.iter();
    let per_ball: f32 = uses
        .filter(|item_use| item_use.use_op == ItemUseOp::AddSnezhnayaEnergy)
        .filter_map(|item_use| item_use.use_param.first()?.parse::<f32>().ok())
        .sum();
    if per_ball > 0.0 {
        add_snezhnaya_energy(world, event.player, per_ball * count as f32);
    }
}

fn team_key(world: &World) -> Option<String> {
    let data = &world.resource::<GameData>().0;
    data.item().const_values.get(TEAM_KEY)?.first().cloned()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{ConstValueRow, ConstValues, ItemTables, key_hash};
    use open_shen_types::{Uid, UnixMillis};
    use open_shen_world_ability::ServerGlobalValues;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    const KEY: &str = "SGV_SnezhnayaBuildResource";

    #[test]
    fn melted_ice_shows_its_material_on_the_owners_team_entity() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_gadget::PLUGIN);
        registrar.add(open_shen_feature_exploration::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let row = |name: &str, value: &str| ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        };
        let consts = vec![
            row(TEAM_KEY, KEY),
            row("CONST_VALUE_SNEZHNAYA_ICE_CREATURE_MATERIAL_LIMIT", "400"),
        ];
        let mut pack = fixture_pack();
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", consts).unwrap(),
            ..ItemTables::default()
        });
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: UnixMillis(1_000_000),
        };
        let preset = scene_three_preset("");
        let parts = registry.new_world(&init, &|world| preset.insert(world));
        let (mut world, mut react) = (parts.world, parts.react);
        let save = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &save, WorldRole::Owner)
            .unwrap();
        let team = world.spawn(TeamEntity { owner: OWNER }).id();

        emit(&mut world, TrueIceRefunded { player, material: 50 });
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        let shown = world.get::<ServerGlobalValues>(team).unwrap();
        assert_eq!(shown.get(key_hash(KEY)), Some(50.0));
    }
}
