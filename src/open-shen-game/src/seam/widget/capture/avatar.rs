//! 7.2 Linnea's own catch, world-ability's `AvatarCaptureRequested`, settled as a net's capture.

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::state::WidgetState;
use open_shen_feature_widget::widgets::capture::avatar_net::{
    self, CAPTURE_PARAM, Catch, NetParam, Shot,
};
use open_shen_feature_widget::widgets::capture::{self, CaptureLoot};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::QuestTrigger;
use open_shen_proto::game::{ActionReasonType, VisionType};
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemLimitType, MonsterId};
use open_shen_world_ability::AvatarCaptureRequested;
use open_shen_world_gadget::monster::Monster;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use super::{lay_trifles, raise, roll};

pub(in crate::seam::widget) fn avatar_capture_requested(
    world: &mut World,
    event: &AvatarCaptureRequested,
) {
    if let Err(reason) = settle(world, event) {
        debug!("{}: the avatar net catches nothing: {reason}", event.uid);
    }
}

/// The net acts as the capture net does, outside the codex and every watcher.
pub(crate) fn settle(
    world: &mut World,
    event: &AvatarCaptureRequested,
) -> Result<MonsterId, String> {
    let uid = event.uid;
    let player = world.resource::<PlayerIndex>().get(uid);
    let player = player.ok_or_else(|| format!("{uid} is not online"))?;
    let data = world.resource::<GameData>().0.clone();

    let catch = check_net(world, event, player, &data)?;
    let monster = catch.monster;
    let loot = capture::can_capture_with(&data, &event.capture_tags, monster)
        .then(|| capture::loot_with(&data, &event.capture_tags, monster).ok())
        .flatten()
        .ok_or_else(|| format!("the net cannot hold monster {monster}"))?;

    grant_loot(world, player, event, monster, &loot, catch.costs_net)?;
    report_capture(world, player, event, monster);

    Ok(monster)
}

/// Checks the shot against the net's rules.
///
/// A refusal sends its notify to the player.
fn check_net(
    world: &mut World,
    event: &AvatarCaptureRequested,
    player: Entity,
    data: &ResourcePack,
) -> Result<Catch, String> {
    let param = NetParam::from_consts(&data.item().const_values);
    let param = param.ok_or_else(|| format!("the pack has no readable {CAPTURE_PARAM}"))?;
    let nets = world
        .get::<WidgetState>(player)
        .map(|state| state.avatar_nets);
    let nets = nets.ok_or("the player has no widget state")?;

    let shot = Shot {
        avatar: event.avatar,
        monster: world.get::<Monster>(event.target).map(|it| it.monster_id),
        in_view: world
            .get::<PlayerView>(player)
            .is_some_and(|view| view.visible.contains_key(&event.target)),
    };
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();

    nets.check(&param, shot, now, rules).map_err(|refusal| {
        if let Some(notify) = refusal.notify() {
            send(world, Recipient::Player(event.uid), notify);
        }
        refusal.to_string()
    })
}

fn grant_loot(
    world: &mut World,
    player: Entity,
    event: &AvatarCaptureRequested,
    monster: MonsterId,
    loot: &CaptureLoot,
    costs_net: bool,
) -> Result<(), String> {
    // One reason covers the batch, so it lands under the last drop's limit type.
    let last = loot.drops.last().map(|drop| drop.item_limit);
    let reason = ActionReason::limited(
        ActionReasonType::CAPTURE_ANIMAL_SUCC,
        last.unwrap_or(ItemLimitType::CAPTURE_REWARD),
    );
    let items = roll(world, player, &loot.drops);
    item::check_loose(world, player, &items, reason)
        .map_err(|_| format!("no bag room for monster {monster}'s loot"))?;

    if costs_net {
        avatar_net::spend(world, player);
    }
    item::grant(world, player, &items, reason);
    lay_trifles(world, event.uid, event.target, loot);

    Ok(())
}

/// Raises the quest trigger and the group events, then removes the caught monster.
fn report_capture(
    world: &mut World,
    player: Entity,
    event: &AvatarCaptureRequested,
    monster: MonsterId,
) {
    let trigger =
        QuestTrigger::AvatarCaptureAnimal { avatar_id: event.avatar, monster_id: monster };
    crate::seam::quest::raise(world, player, trigger);

    let from = world.get::<FromGroup>(event.target).copied();
    let monster_type = world
        .get::<Monster>(event.target)
        .map_or(0, |it| it.kind.code());
    // No material: param1 stays 0, where the net puts its own.
    let script_event = ScriptEvent {
        param2: monster.0.into(),
        param4: monster_type.into(),
        source_eid: world.get::<InScene>(event.target).map(|at| at.id),
        ..ScriptEvent::default()
    };
    raise(
        world,
        from,
        EventType::AnyMonsterCapture,
        script_event.clone(),
    );

    let vision = VisionContext {
        kind: VisionType::CAPTURE_DISAPPEAR,
        param: event.uid.0,
    };
    despawn_entities(world, &[event.target], vision);
    raise(
        world,
        from,
        EventType::AnyMonsterCaptureAndDisappear,
        script_event,
    );
}
