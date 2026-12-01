//! The achievement glue: kills, catches and viewpoints reach the codex, achievement moves the quests.

use open_shen_ecs::prelude::{Entity, PlayerIndex, Registrar, World};
use open_shen_feature_achievement::achievement::state::AchievementId;
use open_shen_feature_achievement::codex::index::CodexIndex;
use open_shen_feature_achievement::{AchievementMoved, CodexInput, record, status_code};
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};
use open_shen_types::MonsterId;
use open_shen_world_gadget::interact::EnvAnimalCaught;
use open_shen_world_gadget::{BossKilledByHate, SceneryViewed};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(boss_killed_by_hate);
    r.on_event(scenery_viewed);
    r.on_event(env_animal_caught);
}

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(achievement_moved);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose achievement read it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.achievement_status = |world, player, id| status_code(world, player, AchievementId(id));
    world.insert_resource(reads);
}

fn achievement_moved(world: &mut World, event: &AchievementMoved) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let moved = QuestTrigger::AchievementStatus {
        achievement_id: event.id.0,
        status: event.status.code(),
    };
    trigger(world, player, moved);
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
        let monster_id = MonsterId(event.animal_id);
        record_catch(world, player, CodexInput::AnimalCaptured { monster_id });
    }
}

/// A catch's codex input; a world without the codex skips it.
pub(super) fn record_catch(world: &mut World, player: Entity, input: CodexInput) {
    if world.contains_resource::<CodexIndex>() {
        record(world, player, input);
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
