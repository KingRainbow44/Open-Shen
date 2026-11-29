//! Official `PlayerSceneComp::widgetQuickHitTree`: the quick hit tree's wood, straight to the bag.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::hit_tree::{check_armed, disarm, pick_trees};
use open_shen_player_core::item::{ActionReason, check_loose, flush_item_notifies, grant};
use open_shen_player_core::scene_progress::{self, HitTrees, QuickHitLimits};
use open_shen_proto::game::{ActionReasonType, WidgetQuickHitTreeReq, WidgetQuickHitTreeRsp};
use open_shen_resources::{ResourcePack, drop};
use open_shen_types::{DropId, ItemCount, ItemLimitType, Retcode, Uid, Vec3};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use tracing::{debug, warn};

use super::super::monster_drop::player_level;
use super::super::tree;
use super::{avatar_pos, retcode};

const REASON: ActionReason = ActionReason::limited(
    ActionReasonType::HIT_TREE_DROP,
    ItemLimitType::HIT_TREE_DROP,
);

pub(super) fn on_quick_hit_tree(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WidgetQuickHitTreeReq,
) -> WidgetQuickHitTreeRsp {
    WidgetQuickHitTreeRsp {
        retcode: retcode(quick_hit_tree(world, ctx, &req)),
        ..WidgetQuickHitTreeRsp::default()
    }
}

/// Every refusal before the trees is `FAIL`; the flag clears once the avatar is found.
fn quick_hit_tree(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &WidgetQuickHitTreeReq,
) -> Result<(), Retcode> {
    let reach = check_armed(world, ctx.player)?;
    let presence = world.get::<ScenePresence>(ctx.player);
    if presence.is_none_or(|presence| presence.kind != SceneKind::BigWorld) {
        return Err(Retcode::FAIL);
    }
    if req.hit_tree_info_list.len() > reach.limit as usize {
        return Err(Retcode::FAIL);
    }
    let avatar = avatar_pos(world, ctx.player).ok_or(Retcode::FAIL)?;
    disarm(world, ctx.player);

    let by_type = pick_trees(&reach, avatar, &req.hit_tree_info_list);
    if by_type.is_empty() {
        return Err(Retcode::QUICK_HIT_TREE_EMPTY_TREES);
    }

    grant_wood(world, ctx.player, ctx.uid, by_type)
}

/// Official `getWidgetQuickHitTreeOutput`: a type whose wood the bag can't take keeps its trees.
fn grant_wood(
    world: &mut World,
    player: Entity,
    uid: Uid,
    by_type: BTreeMap<u32, Vec<Vec3>>,
) -> Result<(), Retcode> {
    let limits = QuickHitLimits::of(world).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();

    let mut result = Ok(());
    let mut granted = false;
    for (tree_type, spots) in by_type {
        let Some(row) = data.gadget().tree_drops.get(tree_type) else {
            debug!("tree type {tree_type} has no drop row");
            continue;
        };
        let mut trees = world.get::<HitTrees>(player).cloned().unwrap_or_default();
        let owed = scene_progress::quick_hit(&mut trees, &limits, tree_type, &spots, now);
        if owed == 0 {
            continue;
        }
        let room = check_drop_room(world, player, &data, row.drop_id);
        if room == Err(Retcode::ITEM_EXCEED_LIMIT) {
            result = room;
        }
        if room.is_err() {
            continue;
        }

        trees.last_drop = now;
        world.entity_mut(player).insert(trees);

        let items = roll(world, uid, &data, row.drop_id, owed);
        grant(world, player, &items, REASON);
        flush_item_notifies(world, player);
        tree::mark_obtained(world, player, tree_type);
        #[cfg(feature = "feature-home")]
        open_shen_feature_home::watchers::wood_obtained(
            world,
            player,
            tree::wood_count(&data, &items),
        );
        granted = true;
    }

    if result.is_ok() && !granted {
        return Err(Retcode::QUICK_HIT_TREE_EMPTY_TREES);
    }

    result
}

/// Official `checkFrontLooseGrantDropItems`: every item the drop could give, before the roll.
fn check_drop_room(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    drop_id: DropId,
) -> Result<(), Retcode> {
    if !data.drops().drops.contains(drop_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    let reachable: Vec<ItemCount> = drop::reachable_items(data, drop_id)
        .into_iter()
        .map(|item| ItemCount { item, count: 1 })
        .collect();

    check_loose(world, player, &reachable, REASON).map_err(|retcode| Retcode(retcode.0))
}

/// Official `grantDropItems` with the owed drops as its times; a failed roll gives nothing.
fn roll(
    world: &mut World,
    uid: Uid,
    data: &ResourcePack,
    drop_id: DropId,
    times: u32,
) -> Vec<ItemCount> {
    let level = player_level(world, uid);
    let mut rng = world.resource_mut::<WorldRng>();
    let rolled = drop::roll(data, drop_id, times, level, &mut |bound| rng.below(bound));
    rolled.unwrap_or_else(|error| {
        warn!("the quick hit tree drops nothing: {error}");
        Vec::new()
    })
}
