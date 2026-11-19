//! Official `Monster::dropDie` and `dropChangeHp`: each drop rolled once per drop owner.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{ActionReason, flush_item_notifies, grant};
use open_shen_proto::game::{ActionReasonType, GadgetBornType};
use open_shen_resources::drop;
use open_shen_types::{DropId, MonsterId};
use open_shen_world_gadget::trifle::{
    DropConfig, DropOrigin, bag_items, spawn_world_drops, split_drops,
};
use open_shen_world_gadget::{MonsterDied, MonsterHpDropped};
use tracing::warn;

const REASON: ActionReasonType = ActionReasonType::MONSTER_DIE;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_monster_died);
    r.on_event(on_monster_hp_dropped);
}

/// The script drop, then the excel kill drop.
fn on_monster_died(world: &mut World, died: &MonsterDied) {
    for owner in &died.owners {
        let origin = DropOrigin {
            scene: died.scene,
            pos: died.pos,
            rot: died.rot,
            source: died.entity_id,
            born: GadgetBornType::MONSTER_DIE,
            owner: *owner,
            reason: REASON,
        };
        for drop in [died.drop, died.kill_drop].into_iter().flatten() {
            drop_for(world, &origin, died.monster_id, drop);
        }
    }
}

fn on_monster_hp_dropped(world: &mut World, dropped: &MonsterHpDropped) {
    for owner in &dropped.owners {
        let origin = DropOrigin {
            owner: *owner,
            ..dropped.origin
        };
        drop_for(world, &origin, dropped.monster_id, dropped.drop);
    }
}

/// Official `dropItemsForPlayers` for `origin.owner`: bag lines granted, the rest on the ground.
fn drop_for(world: &mut World, origin: &DropOrigin, monster_id: MonsterId, drop: DropId) {
    let Some(player) = world.resource::<PlayerIndex>().get(origin.owner) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut rng = world.resource_mut::<WorldRng>();
    let rolled = drop::roll(&data, drop, 1, level, &mut |bound| rng.below(bound));
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("monster {} drops nothing: {error}", monster_id.0);
            return;
        }
    };

    let max_split_count = world.resource::<DropConfig>().max_split_count;
    let drops = split_drops(&data, &items, max_split_count);
    let bag = bag_items(&drops);
    if !bag.is_empty() {
        grant(world, player, &bag, ActionReason::new(origin.reason));
        flush_item_notifies(world, player);
    }

    spawn_world_drops(world, origin, &drops);
}
