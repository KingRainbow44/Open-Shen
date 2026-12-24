//! The run on its arena's scene, and the context the client's exit and round pages wait for.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::ley_line::LeyLineFight;
use open_shen_feature_activity::activities::ley_line::rounds::RoundRecord;
use open_shen_feature_activity::activities::ley_line::run::{
    popular_avatars, rounds, team_records,
};
use open_shen_player_core::basic::profile::Profile;
use open_shen_proto::game::{
    LeyLineChallengeContextNotify, LeyLineChallengePlayerBrief, LeyLineChallengeStage,
};
use open_shen_types::{AvatarId, Uid, UnixMillis};
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_play::gallery::scene_info;

use super::arena::running_gallery;

const LEY_LINE_DUNGEON: &str = "DUNGEON_LEY_LINE_CHALLENGE";
/// The exit dialog needs a difficulty of the season, and every season has Normal.
const NORMAL: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Between battles: the key gadget opens the round page.
    Prepare,
    /// The arena reloads for the battle.
    Heading,
    /// The countdown runs, with the player still caged.
    Caged,
    Fighting {
        /// On the scene clock.
        started_ms: u64,
    },
}

impl Stage {
    /// The client knows only its `BATTLE` for all of it.
    pub(super) const fn in_battle(self) -> bool {
        !matches!(self, Self::Prepare)
    }
}

/// On the arena's scene from the confirm until the scene goes.
#[derive(Component, Clone, Debug)]
pub(super) struct Run {
    pub(super) owner: Uid,
    pub(super) stage: Stage,
    stage_begin: UnixMillis,
    /// The battlefield last fought, 0 before the first.
    pub(super) round: u32,
    /// Fielded at every arrival.
    ///
    /// Empty keeps the player's own team.
    pub(super) team: Vec<AvatarId>,
    /// The win the settle page asked about, until the next battle.
    pub(super) asked: Option<RoundRecord>,
    transaction: String,
}

impl Run {
    pub(super) fn new(world: &World, owner: Uid) -> Self {
        static RUNS: AtomicU32 = AtomicU32::new(0);
        let now = world.resource::<WallClock>().now();
        let count = RUNS.fetch_add(1, Ordering::Relaxed);

        Self {
            owner,
            stage: Stage::Prepare,
            stage_begin: now,
            round: 0,
            team: Vec::new(),
            asked: None,
            transaction: format!("{owner}-{}-{count}", now.0),
        }
    }
}

pub(super) fn set_stage(world: &mut World, scene: Entity, stage: Stage) {
    let now = world.resource::<WallClock>().now();
    if let Some(mut run) = world.get_mut::<Run>(scene) {
        let entered = run.stage.in_battle() != stage.in_battle();
        run.stage = stage;
        if entered {
            run.stage_begin = now;
        }
    }
}

pub(super) fn fight_of(world: &World, scene: Entity) -> Option<LeyLineFight> {
    match world.get::<ActivityDungeon>(scene)? {
        ActivityDungeon::LeyLine(fight) => Some(fight.clone()),
        _ => None,
    }
}

/// The run's owner, while in the world.
pub(super) fn owner_of(world: &World, scene: Entity) -> Option<Entity> {
    let owner = world.get::<Run>(scene)?.owner;
    world.resource::<PlayerIndex>().get(owner)
}

/// Without a context the client's exit button and Esc do nothing.
pub(super) fn send_context(world: &mut World, scene: Entity, uid: Uid) {
    if let Some(context) = context(world, scene) {
        send(world, Recipient::Player(uid), context);
    }
}

/// A guest needs only the context of their arrival, whose exit leaves the dungeon in any stage.
pub(super) fn tell_owner(world: &mut World, scene: Entity) {
    if let Some(owner) = world.get::<Run>(scene).map(|run| run.owner) {
        send_context(world, scene, owner);
    }
}

fn context(world: &World, scene: Entity) -> Option<LeyLineChallengeContextNotify> {
    let run = world.get::<Run>(scene)?;
    let fight = fight_of(world, scene)?;
    let records = owner_of(world, scene).map(|owner| {
        let rounds = rounds(world, owner, &fight);
        team_records(world, owner, &rounds)
    });

    let stage = match run.stage.in_battle() {
        true => LeyLineChallengeStage::BATTLE,
        false => LeyLineChallengeStage::PREPARE,
    };

    let gallery = running_gallery(world, scene);

    Some(LeyLineChallengeContextNotify {
        transaction: run.transaction.clone(),
        stage,
        stage_begin_time: run.stage_begin.0,
        difficulty: fight.difficulty,
        owner_uid: run.owner.0,
        cur_round: run.round,
        popular_avatar_list: popular_avatars(world),
        gallery_info: gallery.and_then(|gallery| scene_info(world, gallery)),
        team_record_list: records.unwrap_or_default(),
        player_list: vec![brief(world, run.owner)],
        ..LeyLineChallengeContextNotify::default()
    })
}

/// The owner alone: two players make the client wait for the co-op round pages.
fn brief(world: &World, uid: Uid) -> LeyLineChallengePlayerBrief {
    let player = world.resource::<PlayerIndex>().get(uid);
    let profile = player.and_then(|player| world.get::<Profile>(player));

    LeyLineChallengePlayerBrief {
        uid: uid.0,
        nickname: profile.map_or_else(String::new, |profile| profile.nickname.clone()),
        ..LeyLineChallengePlayerBrief::default()
    }
}

/// An arena entered with no run, by a GM's `dungeon` or after a restart, still opens its exit.
pub(super) fn send_bare_context(world: &mut World, scene: Entity, uid: Uid) {
    if !is_arena(world, scene) {
        return;
    }

    let context = LeyLineChallengeContextNotify {
        stage: LeyLineChallengeStage::PREPARE,
        difficulty: NORMAL,
        owner_uid: uid.0,
        player_list: vec![brief(world, uid)],
        ..LeyLineChallengeContextNotify::default()
    };
    send(world, Recipient::Player(uid), context);
}

fn is_arena(world: &World, scene: Entity) -> bool {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return false;
    };
    let dungeons = &world.resource::<GameData>().0.dungeon().dungeons;
    let row = dungeons.get(instance.def.id);

    row.is_some_and(|row| row.dungeon_type == LEY_LINE_DUNGEON)
}

/// The arena of the run `player` owns and stands in.
pub(super) fn run_of(world: &World, player: Entity) -> Option<Entity> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let scene = dungeon_of(world, player)?;

    (world.get::<Run>(scene)?.owner == uid).then_some(scene)
}
