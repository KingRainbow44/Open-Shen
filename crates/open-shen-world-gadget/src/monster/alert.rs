//! The alert set: who a monster's AI has noticed, as the clients report it.

use std::collections::BTreeSet;

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::MonsterAlertChangeNotify;
use open_shen_types::{EntityCategory, EntityId, Uid};
use open_shen_world_combat::AiSyncAlerts;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::authority::Authority;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::{LeftScene, SceneInitFinished};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::Peer;
use tracing::debug;

use crate::monster::Monster;

/// Official `alert_player_set_`: avatars from the alert notify, the player from the AI sync.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
#[component(on_discard = clear_alert_avatar)]
pub struct MonsterAlert(pub BTreeSet<Entity>);

/// Official `alert_monster_set_`, on the player: the monsters alert to any of its avatars.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AlertMonsters(pub(crate) BTreeSet<Entity>);

/// Official `onMonsterAlertChangeNotify`; only the monster's authority may change its set.
pub(crate) fn on_alert_change(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: MonsterAlertChangeNotify,
) {
    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let avatar_id = EntityId::from_raw(notify.avatar_entity_id);
    let avatar = entity_by_id(world, scene, avatar_id)
        .filter(|_| avatar_id.category() == Some(EntityCategory::Avatar));
    let Some(avatar) = avatar else {
        debug!(
            "alert change from {} names no avatar {avatar_id:?}",
            ctx.uid.0
        );
        return;
    };
    let Some((owner, _)) = owner_of(world, avatar) else {
        return;
    };
    let Some(peer) = world.get::<Peer>(ctx.player).map(|peer| Authority(peer.0)) else {
        return;
    };
    let is_alert = notify.is_alert != 0;

    for raw in notify.monster_entity_list {
        let monster = entity_by_id(world, scene, EntityId::from_raw(raw))
            .filter(|monster| world.get::<Monster>(*monster).is_some());
        let Some(monster) = monster else {
            continue;
        };
        if world.get::<Authority>(monster) != Some(&peer) {
            debug!(
                "alert change from {} for monster {raw} it has no authority over",
                ctx.uid.0
            );
            continue;
        }
        if alerts_ignored(world, monster) {
            continue;
        }
        set_alert(world, monster, avatar, is_alert);
        set_player_alert(world, owner, monster, is_alert);
    }
}

/// Official `onEntityAiSyncNotify`: no authority check, keyed by the player as official's uid.
pub(crate) fn on_ai_sync_alerts(world: &mut World, sync: &AiSyncAlerts) {
    let at = world.get::<ScenePresence>(sync.player).map(|at| at.scene);
    if at != Some(sync.scene) {
        return;
    }

    let mut listed = BTreeSet::new();
    for id in &sync.monsters {
        let monster = entity_by_id(world, sync.scene, *id)
            .filter(|monster| world.get::<Monster>(*monster).is_some());
        let Some(monster) = monster else {
            debug!("ai sync names no monster {id:?}");
            continue;
        };
        if alerts_ignored(world, monster) {
            continue;
        }
        set_alert(world, monster, sync.player, true);
        set_player_alert(world, sync.player, monster, true);
        listed.insert(monster);
    }

    let held = world
        .get::<AlertMonsters>(sync.player)
        .map(|alert| alert.0.clone())
        .unwrap_or_default();
    for monster in held.difference(&listed) {
        set_player_alert(world, sync.player, *monster, false);
        let alerted = world
            .get::<MonsterAlert>(*monster)
            .is_some_and(|alert| alert.0.contains(&sync.player));
        if alerted {
            set_alert(world, *monster, sync.player, false);
        }
    }
}

/// Official `Monster::isLogIgnored`: a monster without an AI config, or a friendly one.
fn alerts_ignored(world: &World, monster: Entity) -> bool {
    let Some(monster_id) = world.get::<Monster>(monster).map(|state| state.monster_id) else {
        return true;
    };
    let data = &world.resource::<GameData>().0;
    let config = data
        .monster()
        .monsters
        .get(monster_id)
        .and_then(|row| data.path_hashes().path(row.combat_config_hash))
        .and_then(|path| data.ability().entities.get(path));

    config.is_none_or(|config| config.ai.friendliness > 0)
}

/// 042's `StaminaHooks::in_monster_alert`, official `getMonsterAlertCount` not 0.
pub(crate) fn player_in_alert(world: &World, player: Entity) -> bool {
    world
        .get::<AlertMonsters>(player)
        .is_some_and(|alert| !alert.0.is_empty())
}

/// Official `PlayerAvatarComp::onLeaveScene` clears the player's alert set.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    clear_player_alert(world, left.uid);
}

/// Official `disappearInCurScene` clears it on a same-scene entry, which emits no `LeftScene`.
pub(crate) fn on_scene_init_finished(world: &mut World, finished: &SceneInitFinished) {
    clear_player_alert(world, finished.uid);
}

fn clear_player_alert(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    world.entity_mut(player).remove::<AlertMonsters>();
}

/// Official `Monster::clearAlertAvatar`, run on the monster's death and leave alike.
fn clear_alert_avatar(mut world: DeferredWorld, context: HookContext) {
    let alerted = world
        .get::<MonsterAlert>(context.entity)
        .expect("on_discard runs before the component is gone")
        .0
        .clone();
    for avatar in alerted {
        let Some((player, _)) = owner_of(&world, avatar) else {
            continue;
        };
        if let Some(mut alert) = world.get_mut::<AlertMonsters>(player) {
            alert.0.remove(&context.entity);
        }
    }
}

/// Official `Monster::onMonsterAlertChange`: the add to an empty set raises `MONSTER_BATTLE`.
fn set_alert(world: &mut World, monster: Entity, avatar: Entity, is_alert: bool) {
    let mut entry = world.entity_mut(monster);
    let mut alert = entry.entry::<MonsterAlert>().or_default().into_mut();
    if !is_alert {
        alert.0.remove(&avatar);
        return;
    }
    let was_calm = alert.0.is_empty();
    if alert.0.insert(avatar) && was_calm {
        raise_battle(world, monster);
    }
}

/// Official `PlayerAvatarComp::onMonsterAlertChange`: any avatar's end drops the monster.
fn set_player_alert(world: &mut World, player: Entity, monster: Entity, is_alert: bool) {
    let mut entry = world.entity_mut(player);
    let mut alert = entry.entry::<AlertMonsters>().or_default().into_mut();
    if is_alert {
        alert.0.insert(monster);
    } else {
        alert.0.remove(&monster);
    }
}

fn raise_battle(world: &mut World, monster: Entity) {
    let (Some(from), Some(state)) = (
        world.get::<FromGroup>(monster).copied(),
        world.get::<Monster>(monster),
    ) else {
        return;
    };
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param4: state.kind.code().into(),
        source_eid: world.get::<InScene>(monster).map(|in_scene| in_scene.id),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::MonsterBattle, target, evt),
    );
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::VisionType;
    use open_shen_types::{Guid, MonsterId, Vec3};
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{
        SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
    };

    use super::*;
    use crate::engaged_players;
    use crate::testing::{FRIENDLY, GUEST, HILI, Harness, OWNER, SLIME};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn camp() -> (Harness, Entity, Entity) {
        camp_of(HILI)
    }

    fn camp_of(monster_id: MonsterId) -> (Harness, Entity, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {monster_id}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"battle\", \
               event = EventType.EVENT_MONSTER_BATTLE, source = \"\", \
               action = \"action_battle\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"battle\" }}, \
               rand_weight = 100 }} }}\n\
             function action_battle(context, evt) \
               Record(context, \"battle \" .. evt.param1 .. \" \" .. evt.param4) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.log();
        (harness, avatar, monster)
    }

    /// The owner's second avatar beside the first, off field.
    fn second_avatar(harness: &mut Harness, scene: Entity) -> Entity {
        let player = harness.player(OWNER);
        let object = spawn_object(&mut harness.world, player, Guid::new(OWNER, 2)).unwrap();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform {
                pos: AT,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: VisionType::MEET,
            param: 0,
        };
        spawn_entities(&mut harness.world, vec![(Some(object), spec)], meet).unwrap()[0]
    }

    fn alert(harness: &mut Harness, from: Uid, avatar: Entity, monster: Entity, is_alert: bool) {
        let notify = MonsterAlertChangeNotify {
            monster_entity_list: vec![harness.entity_id(monster).raw()],
            is_alert: u32::from(is_alert),
            avatar_entity_id: harness.entity_id(avatar).raw(),
            ..MonsterAlertChangeNotify::default()
        };
        harness.notify(from, notify);
    }

    fn ai_sync(harness: &mut Harness, from: Uid, monsters: &[Entity]) {
        let player = harness.player(from);
        let scene = harness.big_world();
        let monsters = monsters
            .iter()
            .map(|monster| harness.entity_id(*monster))
            .collect();
        let sync = AiSyncAlerts {
            player,
            scene,
            monsters,
        };
        emit(&mut harness.world, sync);
        harness.settle();
    }

    fn assert_both_paths_ignore(monster_id: MonsterId) {
        let (mut harness, avatar, monster) = camp_of(monster_id);
        let owner = harness.player(OWNER);

        alert(&mut harness, OWNER, avatar, monster, true);
        ai_sync(&mut harness, OWNER, &[monster]);

        assert!(harness.log().is_empty());
        assert!(!player_in_alert(&harness.world, owner));
        assert!(harness.world.get::<MonsterAlert>(monster).is_none());
        assert!(engaged_players(&harness.world, monster).is_empty());
    }

    #[test]
    fn both_alert_paths_ignore_a_monster_without_an_ai_config() {
        assert_both_paths_ignore(SLIME);
    }

    #[test]
    fn both_alert_paths_ignore_a_friendly_monster() {
        assert_both_paths_ignore(FRIENDLY);
    }

    #[test]
    fn an_ai_sync_alert_adds_the_monster_to_both_sets_and_raises_monster_battle_once() {
        let (mut harness, _, monster) = camp();
        let owner = harness.player(OWNER);

        ai_sync(&mut harness, OWNER, &[monster]);
        ai_sync(&mut harness, OWNER, &[monster]);

        assert_eq!(harness.log(), ["7 battle 1 1"]);
        assert!(player_in_alert(&harness.world, owner));
        let alerted = &harness.world.get::<MonsterAlert>(monster).unwrap().0;
        assert_eq!(alerted, &BTreeSet::from([owner]));
    }

    #[test]
    fn a_monster_missing_from_the_next_ai_sync_leaves_both_sets() {
        let (mut harness, _, monster) = camp();
        let owner = harness.player(OWNER);
        ai_sync(&mut harness, OWNER, &[monster]);

        ai_sync(&mut harness, OWNER, &[]);

        assert!(!player_in_alert(&harness.world, owner));
        assert!(
            harness
                .world
                .get::<MonsterAlert>(monster)
                .unwrap()
                .0
                .is_empty()
        );
        ai_sync(&mut harness, OWNER, &[monster]);
        assert_eq!(harness.log(), ["7 battle 1 1", "7 battle 1 1"]);
    }

    #[test]
    fn an_ai_sync_needs_no_authority_over_the_monster() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let guest = harness.player(GUEST);

        ai_sync(&mut harness, GUEST, &[monster]);

        assert!(player_in_alert(&harness.world, guest));
        assert_eq!(harness.log(), ["7 battle 1 1"]);
    }

    #[test]
    fn an_ai_sync_drops_a_monster_the_notify_path_added() {
        let (mut harness, avatar, monster) = camp();
        let owner = harness.player(OWNER);
        alert(&mut harness, OWNER, avatar, monster, true);

        ai_sync(&mut harness, OWNER, &[]);

        assert!(!player_in_alert(&harness.world, owner));
        let alerted = &harness.world.get::<MonsterAlert>(monster).unwrap().0;
        assert_eq!(alerted, &BTreeSet::from([avatar]));
    }

    #[test]
    fn engaged_players_include_a_player_alerted_through_ai_sync() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);

        ai_sync(&mut harness, GUEST, &[monster]);

        assert_eq!(engaged_players(&harness.world, monster), [GUEST]);
    }

    #[test]
    fn the_first_alert_raises_monster_battle_once() {
        let (mut harness, avatar, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        let guest_avatar = harness.enter(GUEST, scene, AT);

        alert(&mut harness, OWNER, avatar, monster, true);
        alert(&mut harness, OWNER, avatar, monster, true);
        alert(&mut harness, OWNER, guest_avatar, monster, true);
        assert_eq!(harness.log(), ["7 battle 1 1"]);
        let alerted = &harness.world.get::<MonsterAlert>(monster).unwrap().0;
        assert_eq!(alerted, &BTreeSet::from([avatar, guest_avatar]));

        alert(&mut harness, OWNER, avatar, monster, false);
        alert(&mut harness, OWNER, guest_avatar, monster, false);
        assert!(harness.log().is_empty());
        alert(&mut harness, OWNER, avatar, monster, true);
        assert_eq!(harness.log(), ["7 battle 1 1"]);
    }

    #[test]
    fn an_alert_from_a_client_without_authority_is_ignored() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        let guest_avatar = harness.enter(GUEST, scene, AT);

        alert(&mut harness, GUEST, guest_avatar, monster, true);

        assert!(harness.log().is_empty());
        assert!(harness.world.get::<MonsterAlert>(monster).is_none());
    }

    #[test]
    fn a_player_is_in_alert_while_a_monster_is_alert_to_one_of_its_avatars() {
        let (mut harness, avatar, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));

        alert(&mut harness, OWNER, avatar, monster, true);
        assert!(player_in_alert(&harness.world, owner));
        assert!(!player_in_alert(&harness.world, guest));

        alert(&mut harness, OWNER, avatar, monster, false);
        assert!(!player_in_alert(&harness.world, owner));
    }

    #[test]
    fn an_alert_end_for_any_avatar_of_the_player_ends_its_alert() {
        let (mut harness, avatar, monster) = camp();
        let scene = harness.big_world();
        let other = second_avatar(&mut harness, scene);
        let owner = harness.player(OWNER);

        alert(&mut harness, OWNER, avatar, monster, true);
        alert(&mut harness, OWNER, other, monster, false);

        assert!(!player_in_alert(&harness.world, owner));
        let alerted = &harness.world.get::<MonsterAlert>(monster).unwrap().0;
        assert_eq!(alerted, &BTreeSet::from([avatar]));
    }

    #[test]
    fn leaving_the_scene_ends_the_players_alert() {
        let (mut harness, avatar, monster) = camp();
        let owner = harness.player(OWNER);
        let scene_id = harness.world.get::<ScenePresence>(owner).unwrap().scene_id;
        alert(&mut harness, OWNER, avatar, monster, true);

        emit(
            &mut harness.world,
            LeftScene {
                uid: OWNER,
                scene_id,
            },
        );
        harness.settle();

        assert!(!player_in_alert(&harness.world, owner));
    }

    #[test]
    fn entering_the_same_scene_again_ends_the_players_alert() {
        let (mut harness, avatar, monster) = camp();
        let owner = harness.player(OWNER);
        let scene_id = harness.world.get::<ScenePresence>(owner).unwrap().scene_id;
        alert(&mut harness, OWNER, avatar, monster, true);

        emit(
            &mut harness.world,
            SceneInitFinished {
                uid: OWNER,
                scene_id,
            },
        );
        harness.settle();

        assert!(!player_in_alert(&harness.world, owner));
    }

    #[test]
    fn a_despawned_monster_ends_the_players_alert() {
        let (mut harness, avatar, monster) = camp();
        let owner = harness.player(OWNER);
        alert(&mut harness, OWNER, avatar, monster, true);

        harness.world.despawn(monster);

        assert!(!player_in_alert(&harness.world, owner));
    }

    #[test]
    fn engaged_players_include_the_owners_of_alerted_avatars() {
        let (mut harness, _, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        let guest_avatar = harness.enter(GUEST, scene, AT);

        alert(&mut harness, OWNER, guest_avatar, monster, true);

        assert_eq!(engaged_players(&harness.world, monster), [GUEST]);
    }
}
