//! The achievement glue: a monster death credits the codex of every player on its hate list.

use open_shen_ecs::prelude::{PlayerIndex, Registrar, World};
use open_shen_feature_achievement::{CodexInput, record};
use open_shen_world_gadget::BossKilledByHate;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(boss_killed_by_hate);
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
