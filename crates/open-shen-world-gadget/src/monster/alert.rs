//! The alert set: the avatars a monster's AI has noticed, as its authority client reports them.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::MonsterAlertChangeNotify;
use open_shen_types::{EntityCategory, EntityId};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::authority::Authority;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::Peer;
use tracing::debug;

use crate::monster::Monster;

/// Official `alert_player_set_`, keyed by the alerted avatar as the 3.4 notify path passes it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MonsterAlert(pub BTreeSet<Entity>);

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
    let Some(peer) = world.get::<Peer>(ctx.player).map(|peer| Authority(peer.0)) else {
        return;
    };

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
        set_alert(world, monster, avatar, notify.is_alert != 0);
    }
}

/// 042's `StaminaHooks::in_monster_alert`, official `getMonsterAlertCount` not 0.
pub(crate) fn player_in_alert(world: &World, player: Entity) -> bool {
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene) else {
        return false;
    };
    let Some(mut monsters) = world.try_query::<(&MonsterAlert, &InScene)>() else {
        return false;
    };
    let owned = |avatar: &Entity| owner_of(world, *avatar).is_some_and(|(of, _)| of == player);

    monsters
        .iter(world)
        .any(|(alert, at)| at.scene == scene && alert.0.iter().any(owned))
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
    use open_shen_types::{Uid, Vec3};

    use super::*;
    use crate::engaged_players;
    use crate::testing::{GUEST, HILI, Harness, OWNER};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn camp() -> (Harness, Entity, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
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

    fn alert(harness: &mut Harness, from: Uid, avatar: Entity, monster: Entity, is_alert: bool) {
        let notify = MonsterAlertChangeNotify {
            monster_entity_list: vec![harness.entity_id(monster).raw()],
            is_alert: u32::from(is_alert),
            avatar_entity_id: harness.entity_id(avatar).raw(),
            ..MonsterAlertChangeNotify::default()
        };
        harness.notify(from, notify);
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
    fn a_player_is_in_alert_while_a_monster_of_its_scene_is_alert_to_its_avatar() {
        let (mut harness, avatar, monster) = camp();
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));

        alert(&mut harness, OWNER, avatar, monster, true);
        assert!(player_in_alert(&harness.world, owner));
        assert!(!player_in_alert(&harness.world, guest));

        let elsewhere = harness.world.spawn_empty().id();
        harness.world.get_mut::<ScenePresence>(owner).unwrap().scene = elsewhere;
        assert!(!player_in_alert(&harness.world, owner));
        harness.world.get_mut::<ScenePresence>(owner).unwrap().scene = scene;

        alert(&mut harness, OWNER, avatar, monster, false);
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
