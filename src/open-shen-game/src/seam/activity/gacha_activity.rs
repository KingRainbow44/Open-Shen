//! With feature-activity and feature-widget, gathers, trifles and boss kills reach gacha targets.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::gacha_activity::update_target;
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_resources::GachaTargetType;
use open_shen_types::Uid;
use open_shen_world_gadget::BossKilledByHate;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::loot::trifle::TriflePicked;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(gathered);
    r.on_event(trifle_picked);
    r.on_event(boss_killed_by_hate);
}

/// Counts the gathered item toward gather targets.
fn gathered(world: &mut World, event: &Gathered) {
    update_for(world, event.uid, GachaTargetType::Gather, event.item.0);
}

/// Counts the picked trifle item toward gather targets.
fn trifle_picked(world: &mut World, event: &TriflePicked) {
    update_for(world, event.uid, GachaTargetType::Gather, event.item.0);
}

/// Counts the boss kill toward monster targets of each uid on the hate list.
fn boss_killed_by_hate(world: &mut World, event: &BossKilledByHate) {
    for &uid in &event.uids {
        update_for(world, uid, GachaTargetType::Monster, event.monster_id.0);
    }
}

fn update_for(world: &mut World, uid: Uid, target_type: GachaTargetType, target_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let slots = world.get::<WidgetSlots>(player);
    let quick_use = slots.and_then(|slots| slots.quick_use);

    update_target(world, player, target_type, target_id, quick_use);
}
