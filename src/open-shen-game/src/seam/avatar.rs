//! Avatar as creature: the scene entity and scene team's player-side avatar fields.

use open_shen_ecs::prelude::{Entity, PropSources, Registrar, World};
use open_shen_player_core::avatar::props::fight_prop_map;
use open_shen_player_core::avatar::{AvatarCore, avatar_info};
use open_shen_proto::game::{
    FightPropPair, PropPair, PropValue, SceneEntityInfo, SceneTeamAvatar, prop_value,
};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::world::{WorldMode, WorldState};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.entity.push(avatar_entity_props);
        hooks.team_avatar.push(team_avatar_info);
    });
}

/// The `PropType` official `Creature::toClient` puts alone in `SceneEntityInfo.prop_list`.
const PROP_LEVEL: u32 = 4001;

/// Official `Creature::toClient`: the level pair, then the fight props without the ability layer.
fn avatar_entity_props(world: &World, avatar: Entity, info: &mut SceneEntityInfo) {
    let Some(core) = world.get::<AvatarCore>(avatar) else {
        return;
    };
    let level = i64::from(core.level);
    info.prop_list = vec![PropPair {
        r#type: PROP_LEVEL,
        prop_value: Some(PropValue {
            r#type: PROP_LEVEL,
            val: level,
            value: Some(prop_value::Value::Ival(level)),
            ..PropValue::default()
        }),
        ..PropPair::default()
    }];
    info.fight_prop_list = world
        .get::<PropSources>(avatar)
        .map(fight_prop_map)
        .unwrap_or_default()
        .into_iter()
        .map(|(prop_type, prop_value)| FightPropPair {
            prop_type,
            prop_value,
            ..FightPropPair::default()
        })
        .collect();
}

/// Official `SceneTeamAvatar::toClient` fills `avatar_info` only in multiplayer.
fn team_avatar_info(world: &World, avatar: Entity, entry: &mut SceneTeamAvatar) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        entry.avatar_info = avatar_info(world, avatar);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Avatar, ClockState, ObjectGuid, PropMap, PropSource};
    use open_shen_types::{AvatarId, FightProp, Guid, Uid, UnixMillis};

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
    fn a_field_avatar_carries_its_level_and_fight_props() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![(FightProp::BaseHp, 912.0), (FightProp::BaseAttack, 18.0)];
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
        let props: Vec<(u32, f32)> = info
            .fight_prop_list
            .iter()
            .map(|pair| (pair.prop_type, pair.prop_value))
            .collect();
        let expected = [
            (FightProp::BaseHp, 912.0),
            (FightProp::BaseAttack, 18.0),
            (FightProp::CurAttack, 18.0),
            (FightProp::CurDefense, 0.0),
            (FightProp::CurHp, 912.0),
            (FightProp::MaxHp, 912.0),
        ];
        let mut expected: Vec<(u32, f32)> = expected
            .into_iter()
            .map(|(prop, value)| (prop.code(), value))
            .collect();
        expected.sort_by_key(|(code, _)| *code);
        assert_eq!(props, expected);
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
}
