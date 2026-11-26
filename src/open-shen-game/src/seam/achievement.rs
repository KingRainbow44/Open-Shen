//! The achievement glue: monster deaths, catches and viewed viewpoints reach the players' codex.

use open_shen_ecs::prelude::{Entity, PlayerIndex, Registrar, World};
use open_shen_feature_achievement::codex::index::CodexIndex;
use open_shen_feature_achievement::{CodexInput, record};
use open_shen_types::MonsterId;
use open_shen_world_gadget::interact::EnvAnimalCaught;
use open_shen_world_gadget::{BossKilledByHate, SceneryViewed};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(boss_killed_by_hate);
    r.on_event(scenery_viewed);
    r.on_event(env_animal_caught);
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

/// Official `PlayerCodexComp::onCatchEnvAnimal`; a gadget animal names no monster, so nothing.
fn env_animal_caught(world: &mut World, event: &EnvAnimalCaught) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        record_catch(world, player, MonsterId(event.animal_id));
    }
}

/// Official `recordAnimalCodex` for a caught fish or capture; a world without the codex skips it.
pub(super) fn record_catch(world: &mut World, player: Entity, monster_id: MonsterId) {
    if world.contains_resource::<CodexIndex>() {
        record(world, player, CodexInput::AnimalCaptured { monster_id });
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
