//! Avatar as creature: player fields for the scene entity and team, world fields for `AvatarInfo`.

use open_shen_ecs::prelude::{Entity, Registrar, World};
use open_shen_player_core::avatar::{AvatarCore, WorldAvatarView, avatar_info, level_prop_pair};
use open_shen_proto::game::{AvatarInfo, SceneEntityInfo, SceneTeamAvatar};
use open_shen_types::EntityId;
use open_shen_world_combat::{DamageHooks, FightProps, Life, saved_view};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::world::{WorldMode, WorldState};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.entity.push(avatar_entity_props);
        hooks.team_avatar.push(team_avatar_info);
        world.insert_resource(WorldAvatarView {
            entity_id: Some(scene_entity_id),
            fill_info: Some(world_avatar_fields),
            scene: Some(avatar_scene),
        });
        world.get_resource_or_init::<DamageHooks>().avatar_level = Some(avatar_level);
    });
}

fn avatar_level(world: &World, avatar: Entity) -> Option<u32> {
    world.get::<AvatarCore>(avatar).map(|core| core.level)
}

fn scene_entity_id(world: &World, avatar: Entity) -> Option<EntityId> {
    world.get::<InScene>(avatar).map(|in_scene| in_scene.id)
}

fn avatar_scene(world: &World, avatar: Entity) -> Option<Entity> {
    world.get::<InScene>(avatar).map(|in_scene| in_scene.scene)
}

/// Official `Avatar::toClient`: saved state until world-combat sums props, then live, unbuffed.
fn world_avatar_fields(world: &World, avatar: Entity, info: &mut AvatarInfo) {
    if let Some((props, life)) = saved_view(world, avatar) {
        info.fight_prop_map = props.appear_map();
        info.life_state = life.code();
        return;
    }

    let summed = world
        .get::<FightProps>(avatar)
        .filter(|props| props.max_hp() > 0.0);
    if let Some(props) = summed {
        info.fight_prop_map = props.appear_map();
    }
    if let Some(life) = world.get::<Life>(avatar) {
        info.life_state = life.state.code();
    }
}

/// Official `Creature::toClient`'s level pair; world-combat's hook fills the fight props.
fn avatar_entity_props(world: &World, avatar: Entity, info: &mut SceneEntityInfo) {
    let Some(core) = world.get::<AvatarCore>(avatar) else {
        return;
    };
    info.prop_list = vec![level_prop_pair(core)];
}

/// Official `SceneTeamAvatar::toClient` fills `avatar_info` only in multiplayer.
fn team_avatar_info(world: &World, avatar: Entity, entry: &mut SceneTeamAvatar) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        entry.avatar_info = avatar_info(world, avatar);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_ecs::prelude::{
        Avatar, ClockState, ObjectGuid, PropMap, PropSource, PropSources,
    };
    use open_shen_proto::game::{PropPair, PropValue, prop_value};
    use open_shen_types::{AvatarId, FightProp, Guid, LifeState, PlayerDieType, Uid, UnixMillis};
    use open_shen_world_combat::props::init::SavedCombat;
    use open_shen_world_combat::refresh;

    use super::*;

    fn world_with_avatar(mode: WorldMode) -> (World, Entity) {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: Uid(10001),
            mode,
            main_scene: None,
            root,
            owner_pause: ClockState::Running,
        });
        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: UnixMillis(0),
        };
        let avatar = Avatar {
            avatar_id: AvatarId(10000007),
        };
        let entity = world.spawn((avatar, core, ObjectGuid(Guid(7)))).id();
        (world, entity)
    }

    #[test]
    fn a_field_avatar_carries_only_its_level() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![(FightProp::BaseHp, 912.0)];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let mut info = SceneEntityInfo::default();

        avatar_entity_props(&world, avatar, &mut info);

        let level = PropValue {
            r#type: 4001,
            val: 1,
            value: Some(prop_value::Value::Ival(1)),
            ..PropValue::default()
        };
        let level = PropPair {
            r#type: 4001,
            prop_value: Some(level),
            ..PropPair::default()
        };
        assert_eq!(info.prop_list, [level]);
        assert!(info.fight_prop_list.is_empty());
    }

    #[test]
    fn a_non_avatar_entity_gets_no_props() {
        let mut world = World::new();
        let monster = world.spawn(PropSources::default()).id();
        let mut info = SceneEntityInfo::default();

        avatar_entity_props(&world, monster, &mut info);

        assert!(info.prop_list.is_empty());
        assert!(info.fight_prop_list.is_empty());
    }

    #[test]
    fn the_team_avatar_carries_avatar_info_only_in_multiplayer() {
        let (world, avatar) = world_with_avatar(WorldMode::Single);
        let mut entry = SceneTeamAvatar::default();
        team_avatar_info(&world, avatar, &mut entry);
        assert_eq!(entry.avatar_info, None);

        let (world, avatar) = world_with_avatar(WorldMode::Multi);
        team_avatar_info(&world, avatar, &mut entry);
        let info = entry
            .avatar_info
            .expect("multiplayer sends the avatar info");
        assert_eq!((info.avatar_id, info.guid), (10000007, 7));
    }

    fn snapshot() -> AvatarInfo {
        AvatarInfo {
            fight_prop_map: BTreeMap::from([(FightProp::CurHp.code(), 912.0)]),
            life_state: LifeState::Alive.code(),
            ..AvatarInfo::default()
        }
    }

    #[test]
    fn a_summed_avatar_info_carries_the_live_props_and_life_state() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 500.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        let expected = props.appear_map();
        let dead = Life {
            state: LifeState::Dead,
            die_type: PlayerDieType::Fall,
        };
        world.entity_mut(avatar).insert((props, dead));
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map, expected);
        assert_eq!(info.life_state, LifeState::Dead.code());
    }

    #[test]
    fn avatar_info_leaves_ability_buffs_out_of_the_attack() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![(FightProp::BaseHp, 500.0), (FightProp::BaseAttack, 100.0)];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let buff = vec![(FightProp::AttackPercent, 0.5)];
        PropSources::set(&mut sources, PropSource::Ability, PropMap(buff));
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        world.entity_mut(avatar).insert(props);
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurAttack.code()], 100.0);
    }

    #[test]
    fn an_avatar_not_yet_summed_carries_its_saved_hp_and_life_state() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 500.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let saved = SavedCombat {
            cur_hp: 321.0,
            energy: 0.0,
            life: LifeState::Alive,
        };
        world.entity_mut(avatar).insert(saved);
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], 321.0);
        assert_eq!(info.fight_prop_map[&FightProp::MaxHp.code()], 500.0);
        assert_eq!(info.life_state, LifeState::Alive.code());

        let dead = SavedCombat {
            life: LifeState::Dead,
            ..saved
        };
        world.entity_mut(avatar).insert(dead);
        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], 321.0);
        assert_eq!(info.life_state, LifeState::Dead.code());
    }

    #[test]
    fn an_avatar_never_summed_keeps_the_player_side_snapshot() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(FightProps::default());
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info, snapshot());
    }
}
