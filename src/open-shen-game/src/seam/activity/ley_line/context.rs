//! The context the client's exit button and Esc wait for in the arena.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_player_core::basic::profile::Profile;
use open_shen_proto::game::{
    LeyLineChallengeContextNotify, LeyLineChallengePlayerBrief, LeyLineChallengeStage,
};
use open_shen_types::Uid;
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_scene::events::TransferFinished;

const LEY_LINE_DUNGEON: &str = "DUNGEON_LEY_LINE_CHALLENGE";
/// The exit dialog needs a difficulty of the season, and every season has Normal.
const NORMAL: u32 = 1;

/// Every arrival, a relog's and a GM's too, so the exit always opens.
pub(super) fn on_arrived(world: &mut World, event: &TransferFinished) {
    let player = world.resource::<PlayerIndex>().get(event.uid);
    let scene = player.and_then(|player| dungeon_of(world, player));
    let Some(scene) = scene.filter(|scene| is_arena(world, *scene)) else {
        return;
    };

    let context = LeyLineChallengeContextNotify {
        stage: LeyLineChallengeStage::PREPARE,
        difficulty: difficulty(world, scene),
        owner_uid: event.uid.0,
        player_list: vec![brief(world, event.uid)],
        ..LeyLineChallengeContextNotify::default()
    };
    send(world, Recipient::Player(event.uid), context);
}

fn is_arena(world: &World, scene: Entity) -> bool {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return false;
    };
    let dungeons = &world.resource::<GameData>().0.dungeon().dungeons;
    let row = dungeons.get(instance.def.id);

    row.is_some_and(|row| row.dungeon_type == LEY_LINE_DUNGEON)
}

fn difficulty(world: &World, scene: Entity) -> u32 {
    match world.get::<ActivityDungeon>(scene) {
        Some(ActivityDungeon::LeyLine(fight)) => fight.difficulty,
        _ => NORMAL,
    }
}

/// The reader alone: two players make the client wait for the co-op round pages.
fn brief(world: &World, uid: Uid) -> LeyLineChallengePlayerBrief {
    let player = world.resource::<PlayerIndex>().get(uid);
    let profile = player.and_then(|player| world.get::<Profile>(player));

    LeyLineChallengePlayerBrief {
        uid: uid.0,
        nickname: profile.map_or_else(String::new, |profile| profile.nickname.clone()),
        ..LeyLineChallengePlayerBrief::default()
    }
}
