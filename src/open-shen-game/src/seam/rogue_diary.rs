//! The rogue diary's dungeon side: its load and leave, room group events and card buffs.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::rogue_diary_run::{
    ChangeRogueDiaryBuffs, PoolMonster, PoolMonsters, RaiseRogueDiaryEvent, RogueDiaryEvent,
    on_dungeon_left, on_dungeon_loaded,
};
use open_shen_feature_activity::{AbilityGroupChange, ActivityDungeon};
use open_shen_lua::ScriptEvent;
use open_shen_types::GroupId;
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_group::api::find_group;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::pool_tide::MonsterPools;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let pools = pool_monsters(world.get_resource::<MonsterPools>());
        world.insert_resource(pools);
    });
    r.on_event(on_entered_dungeon);
    r.on_event(on_left_scene);
    // A logout despawns the player before its `LeftScene` drains.
    r.on_player(PlayerPhase::Leaving, on_dungeon_left);
    r.on_intent(raise_room_event);
    r.on_intent(change_buffs);
}

/// Official `fillRogueDiaryRoomInfo` reads pool monsters in config id order.
fn pool_monsters(pools: Option<&MonsterPools>) -> PoolMonsters {
    let Some(pools) = pools else {
        return PoolMonsters::default();
    };

    let by_id = pools.0.iter().map(|(&pool_id, pool)| {
        let mut monsters = pool.monsters.clone();
        monsters.sort_by_key(|monster| monster.config_id);
        let monsters = monsters
            .iter()
            .map(|monster| PoolMonster {
                monster_id: monster.monster_id,
                level: monster.level,
            })
            .collect();
        (pool_id, monsters)
    });
    PoolMonsters(Arc::new(by_id.collect::<BTreeMap<_, _>>()))
}

/// Official `onPostEnterScene` of a rogue diary dungeon.
fn on_entered_dungeon(world: &mut World, event: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    if !matches!(
        world.get::<ActivityDungeon>(scene),
        Some(ActivityDungeon::RogueDiary { .. })
    ) {
        return;
    }
    let Some(dungeon_id) = world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.def.id)
    else {
        return;
    };

    if let Err(retcode) = on_dungeon_loaded(world, player, dungeon_id) {
        debug!(
            "rogue diary dungeon {} not loaded: {retcode:?}",
            dungeon_id.0
        );
    }
}

/// Official `onLeaveScene`; only a loaded run has anything to drop.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        on_dungeon_left(world, player);
    }
}

fn raise_room_event(world: &mut World, intent: RaiseRogueDiaryEvent) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };
    let Some(group) = find_group(world, scene, GroupId(intent.group_id)) else {
        debug!("rogue diary room group {} is not loaded", intent.group_id);
        return;
    };

    let kind = match intent.event {
        RogueDiaryEvent::StartFight => EventType::RogueStartFight,
        RogueDiaryEvent::CreateFightGadget => EventType::RogueCreageFightGadget,
        RogueDiaryEvent::CreateRepairGadget => EventType::RogueCreageRepairGadget,
        RogueDiaryEvent::OpenAccess => EventType::RogueOpenAccess,
    };
    let evt = ScriptEvent {
        param1: intent.param1,
        param2: intent.param2,
        param3: intent.param3,
        uid: Some(intent.uid),
        ..ScriptEvent::default()
    };
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

fn change_buffs(world: &mut World, intent: ChangeRogueDiaryBuffs) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let team = intent.team.iter().map(String::as_str);
    let avatars = intent.avatars.iter().map(String::as_str);
    match intent.change {
        AbilityGroupChange::Attach => {
            attach_ability_groups(world, player, AbilityTarget::Team, team);
            attach_ability_groups(world, player, AbilityTarget::Avatars, avatars);
        }
        AbilityGroupChange::Detach => {
            detach_ability_groups(world, player, AbilityTarget::Team, team);
            detach_ability_groups(world, player, AbilityTarget::Avatars, avatars);
        }
    }
}
