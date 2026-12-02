//! 7.2 Linnea's own catch, world-ability's `AvatarCaptureRequested`, settled as a net's capture.

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::{avatar_net, capture};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::QuestTrigger;
use open_shen_proto::game::{ActionReasonType, VisionType};
use open_shen_types::{ItemLimitType, MonsterId};
use open_shen_world_ability::AvatarCaptureRequested;
use open_shen_world_gadget::monster::Monster;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use tracing::debug;

use super::capture::{lay_trifles, roll};

/// Fandom wiki: the net acts as the capture net does, five times a week, outside the codex.
pub(super) fn avatar_capture_requested(world: &mut World, event: &AvatarCaptureRequested) {
    let uid = event.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let Some(monster) = world.get::<Monster>(event.target).map(|it| it.monster_id) else {
        debug!("{uid}: avatar net on {}, no monster", event.target);
        return;
    };
    let Some(loot) = loot(world, &event.capture_tags, monster) else {
        debug!("{uid}: avatar net cannot hold monster {monster}");
        return;
    };

    // Official reuses one reason, so the batch lands under the last drop's limit type.
    let last = loot.drops.last().map(|drop| drop.item_limit);
    let reason = ActionReason::limited(
        ActionReasonType::CAPTURE_ANIMAL_SUCC,
        last.unwrap_or(ItemLimitType::CAPTURE_REWARD),
    );
    let items = roll(world, player, &loot.drops);
    if item::check_loose(world, player, &items, reason).is_err() {
        debug!("{uid}: no bag room for the avatar net's catch of {monster}");
        return;
    }
    if !avatar_net::take(world, player) {
        debug!("{uid}: the avatar net is spent for the week");
        return;
    }

    item::grant(world, player, &items, reason);
    lay_trifles(world, uid, event.target, &loot);
    let vision = VisionContext {
        kind: VisionType::CAPTURE_DISAPPEAR,
        param: uid.0,
    };
    despawn_entities(world, &[event.target], vision);

    let trigger = QuestTrigger::AvatarCaptureAnimal {
        avatar_id: event.avatar,
        monster_id: monster,
    };
    super::super::quest::raise(world, player, trigger);
}

fn loot(world: &World, tags: &[u32], monster: MonsterId) -> Option<capture::CaptureLoot> {
    let data = &world.resource::<GameData>().0;
    if !capture::can_capture_with(data, tags, monster) {
        return None;
    }
    capture::loot_with(data, tags, monster).ok()
}
