//! The trial avatar activity's reward; with world-dungeon too, its lent team and settle.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::trial_avatar::{first_pass, lent_trials, receive_reward};
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    ReceivedTrialAvatarActivityRewardReq, ReceivedTrialAvatarActivityRewardRsp,
};
use open_shen_types::{Guid, SceneId};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

const GRANT: TrialGrant = TrialGrant::TrialAvatarActivity;

/// The reward needs no dungeon, and its stub is gone.
pub(super) fn register_reward(r: &mut Registrar) {
    r.on_request(received_trial_avatar_activity_reward);
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_event(on_left_scene);
}

/// The reply echoes the index and the activity only on success, as official's does.
fn received_trial_avatar_activity_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReceivedTrialAvatarActivityRewardReq,
) -> ReceivedTrialAvatarActivityRewardRsp {
    let owner = world.resource::<WorldState>().owner;
    let index = req.trial_avatar_index_id;
    match receive_reward(world, ctx.player, owner, index) {
        Ok(activity) => ReceivedTrialAvatarActivityRewardRsp {
            trial_avatar_index_id: index,
            activity_id: activity.0,
            ..ReceivedTrialAvatarActivityRewardRsp::default()
        },
        Err(retcode) => {
            debug!("{} cannot take trial reward {index}: {retcode:?}", ctx.uid);
            ReceivedTrialAvatarActivityRewardRsp {
                retcode: retcode.0,
                ..ReceivedTrialAvatarActivityRewardRsp::default()
            }
        }
    }
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    let Some(ActivityDungeon::TrialAvatar { index }) = context.cloned() else {
        return;
    };

    let held = lent_guids(world, player);
    if !held.is_empty() {
        set_entry_team(world, player, &held);
        return;
    }
    lend(world, player, index);
}

/// Official `initEnterSceneAvatar`: one trial that cannot be lent takes the others back.
fn lend(world: &mut World, player: Entity, index: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(trials) = lent_trials(&data, index) else {
        warn!("trial avatar index {index} has no readable team; the player keeps its own");
        return;
    };

    let mut guids = Vec::with_capacity(trials.len());
    for trial_id in trials {
        let Some(guid) = lend_one(world, player, trial_id) else {
            warn!(
                "the trial dungeon keeps the player's team: trial {} was not lent",
                trial_id.0
            );
            recall(world, player);
            return;
        };
        guids.push(guid);
    }

    set_entry_team(world, player, &guids);
}

fn lend_one(world: &mut World, player: Entity, trial_id: TrialId) -> Option<Guid> {
    trial::grant(world, player, trial_id, GRANT, GrantMode::Force).ok()?
}

/// Official `onLeaveScene`'s `recallTrialAvatars`: the player's own team comes back.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        recall(world, player);
    }
}

fn recall(world: &mut World, player: Entity) {
    if trial::remove_by_grant(world, player, GRANT, DelNotify::Send) > 0 {
        set_scene_team(world, player, &[]);
    }
}

fn lent_guids(world: &World, player: Entity) -> Vec<Guid> {
    let lent = |(guid, avatar): (Guid, Entity)| {
        let held = world.get::<TrialAvatar>(avatar)?;
        (held.grant == GRANT).then_some(guid)
    };

    trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(lent)
        .collect()
}

/// Official's settle callback: a won trial dungeon's first pass, for its creator.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let context = world.get::<ActivityDungeon>(settled.scene);
    if !matches!(context, Some(ActivityDungeon::TrialAvatar { .. })) {
        return None;
    }
    if settled.result.outcome != DungeonOutcome::Success {
        return None;
    }
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let notify = first_pass(world, player, settled.dungeon_id)?;
    Some(Detail::TrialAvatarFirstPassDungeonNotify(notify))
}
