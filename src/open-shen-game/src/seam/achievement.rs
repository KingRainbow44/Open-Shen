//! The achievement glue: monster deaths and viewed viewpoints reach the players' codex.

use open_shen_ecs::prelude::{PlayerIndex, Registrar, World};
use open_shen_feature_achievement::{CodexInput, record};
use open_shen_world_gadget::{BossKilledByHate, SceneryViewed};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(boss_killed_by_hate);
    r.on_event(scenery_viewed);
}

/// Official `PlayerCodexComp::onMonsterBeKilledByHateList`, once per uid on the list.
fn boss_killed_by_hate(world: &mut World, event: &BossKilledByHate) {
    let input = CodexInput::MonsterKilled {
        monster_id: event.monster_id,
    };
    for &uid in &event.uids {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            record(world, player, input);
        }
    }
}

/// Official `PlayerCodexComp::onViewScenery`.
fn scenery_viewed(world: &mut World, event: &SceneryViewed) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let input = CodexInput::ViewpointUnlocked {
        scene_id: event.scene_id,
        group_id: event.group_id,
        config_id: event.config_id,
    };
    record(world, player, input);
}
