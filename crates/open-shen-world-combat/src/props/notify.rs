//! Fight prop notifies and the appear info pairs.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarFightPropNotify, AvatarFightPropUpdateNotify, EntityFightPropUpdateNotify, FightPropPair,
};
use open_shen_types::Uid;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;

use super::FightProps;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropDiff(pub BTreeMap<u32, f32>);

/// Props whose value moved by more than `f32::EPSILON`, new props, and vanished ones at 0.
pub fn diff(before: &BTreeMap<u32, f32>, after: &BTreeMap<u32, f32>) -> PropDiff {
    let mut changed = BTreeMap::new();
    for (code, value) in after {
        let moved = before
            .get(code)
            .is_none_or(|old| (old - value).abs() > f32::EPSILON);
        if moved {
            changed.insert(*code, *value);
        }
    }

    for code in before.keys().filter(|code| !after.contains_key(code)) {
        changed.insert(*code, 0.0);
    }

    PropDiff(changed)
}

/// For an avatar the avatar notify to its owner, then the entity notify to its viewers.
pub fn send_diff(world: &mut World, entity: Entity, diff: PropDiff) {
    if diff.0.is_empty() {
        return;
    }

    if let Some((guid, uid)) = avatar_owner(world, entity) {
        let notify = AvatarFightPropUpdateNotify {
            fight_prop_map: diff.0.clone(),
            avatar_guid: guid,
            ..AvatarFightPropUpdateNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    if let Some(in_scene) = world.get::<InScene>(entity).copied() {
        let viewers = viewers_of(world, entity);
        if !viewers.is_empty() {
            let notify = EntityFightPropUpdateNotify {
                fight_prop_map: diff.0,
                entity_id: in_scene.id.raw(),
                ..EntityFightPropUpdateNotify::default()
            };
            send(world, Recipient::Players(viewers), notify);
        }
    }
}

/// `SceneEntityInfo.fight_prop_list`, in ascending prop order.
pub fn fight_prop_pairs(props: &FightProps) -> Vec<FightPropPair> {
    props
        .appear_map()
        .into_iter()
        .map(|(prop_type, prop_value)| FightPropPair {
            prop_type,
            prop_value,
            ..FightPropPair::default()
        })
        .collect()
}

/// `AvatarFightPropNotify` to the owner, as appear info.
///
/// Nothing goes before the first recalc.
pub fn send_full_avatar_props(world: &mut World, avatar: Entity) {
    let Some(map) = world.get::<FightProps>(avatar).map(FightProps::appear_map) else {
        return;
    };

    let Some((guid, uid)) = avatar_owner(world, avatar) else {
        return;
    };

    let notify = AvatarFightPropNotify {
        fight_prop_map: map,
        avatar_guid: guid,
        ..AvatarFightPropNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Login burst: a held player's summed avatars replace player-core's full-HP snapshot.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(children) = world.get::<Children>(player) else {
        return;
    };

    let avatars: Vec<Entity> = children
        .iter()
        .copied()
        .filter(|child| world.get::<Avatar>(*child).is_some())
        .collect();

    for avatar in avatars {
        send_full_avatar_props(world, avatar);
    }
}

/// The avatar's guid and its player's uid.
///
/// `None` for anything but a player's avatar.
pub(crate) fn avatar_owner(world: &World, entity: Entity) -> Option<(u64, Uid)> {
    world.get::<Avatar>(entity)?;
    let guid = world.get::<ObjectGuid>(entity)?.0.0;
    let (_, uid) = owner_of(world, entity)?;

    Some((guid, uid))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_types::{FightProp, Guid};

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, Scene};

    fn map(pairs: &[(FightProp, f32)]) -> BTreeMap<u32, f32> {
        pairs
            .iter()
            .map(|(prop, value)| (prop.code(), *value))
            .collect()
    }

    #[test]
    fn diff_contains_only_changed_props() {
        let before = map(&[(FightProp::MaxHp, 100.0), (FightProp::CurHp, 100.0)]);
        let after = map(&[
            (FightProp::MaxHp, 100.0),
            (FightProp::CurHp, 80.0),
            (FightProp::CurAttack, 5.0),
        ]);

        let diff = diff(&before, &after);

        assert_eq!(
            diff.0,
            map(&[(FightProp::CurHp, 80.0), (FightProp::CurAttack, 5.0)])
        );
    }

    #[test]
    fn diff_reports_a_removed_prop() {
        let before = map(&[(FightProp::Critical, 0.05)]);

        assert_eq!(
            diff(&before, &BTreeMap::new()).0,
            map(&[(FightProp::Critical, 0.0)])
        );
    }

    #[test]
    fn an_empty_diff_sends_nothing() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 10.0)]));
        scene.show(avatar);

        send_diff(&mut scene.world, avatar, PropDiff::default());

        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn a_field_avatar_gets_the_avatar_notify_then_the_entity_notify() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 10.0)]));
        scene.show(avatar);
        let changed = PropDiff(map(&[(FightProp::CurHp, 4.0)]));

        send_diff(&mut scene.world, avatar, changed.clone());

        assert_eq!(
            scene.kinds(),
            [
                MessageKind::AvatarFightPropUpdateNotify,
                MessageKind::EntityFightPropUpdateNotify
            ]
        );
        let entity_id = scene.entity_id(avatar);
        let [(to, entity)] = scene
            .sent::<EntityFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        assert_eq!(to, Recipient::Players(vec![OWNER]));
        assert_eq!(
            (entity.fight_prop_map, entity.entity_id),
            (changed.0, entity_id)
        );
        let [(to, own)] = scene
            .sent::<AvatarFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        assert_eq!((to, own.avatar_guid), (Recipient::Player(OWNER), GUID.0));
    }

    #[test]
    fn an_avatar_off_the_field_gets_only_the_avatar_notify() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 10.0)]));
        scene.show(avatar);
        scene.world.entity_mut(avatar).remove::<InScene>();

        send_diff(
            &mut scene.world,
            avatar,
            PropDiff(map(&[(FightProp::CurHp, 4.0)])),
        );

        assert_eq!(scene.kinds(), [MessageKind::AvatarFightPropUpdateNotify]);
    }

    #[test]
    fn fight_prop_pairs_are_in_ascending_prop_order() {
        let props = with_base(&[
            (FightProp::Critical, 0.05),
            (FightProp::BaseHp, 10.0),
            (FightProp::BaseAttack, 3.0),
        ]);

        let codes: Vec<u32> = fight_prop_pairs(&props)
            .iter()
            .map(|pair| pair.prop_type)
            .collect();

        let mut sorted = codes.clone();
        sorted.sort_unstable();
        assert_eq!(codes, sorted);
        assert!(codes.contains(&FightProp::CurHp.code()));
        assert!(codes.contains(&FightProp::MaxHp.code()));
    }

    #[test]
    fn the_full_avatar_notify_leaves_the_ability_layer_out_but_max_hp() {
        let mut scene = Scene::new();
        let mut props = with_base(&[(FightProp::BaseHp, 10.0), (FightProp::BaseAttack, 40.0)]);
        props.ability.add(FightProp::Attack, 228.0);
        let expected = props.appear_map();
        assert!(!expected.contains_key(&FightProp::Attack.code()));
        let avatar = scene.avatar(props);

        send_full_avatar_props(&mut scene.world, avatar);

        let [(to, full)] = scene.sent::<AvatarFightPropNotify>().try_into().unwrap();
        assert_eq!(to, Recipient::Player(OWNER));
        assert_eq!((full.fight_prop_map, full.avatar_guid), (expected, GUID.0));
    }

    #[test]
    fn the_login_burst_sends_full_props_only_for_summed_avatars() {
        let mut scene = Scene::new();
        let mut props = with_base(&[(FightProp::BaseHp, 10.0)]);
        props.set_cur(FightProp::CurHp, 4.0);
        props.ability.add(FightProp::Attack, 228.0);
        let expected = props.appear_map();
        scene.avatar(props);
        let unsummed = scene.avatar_with(Guid::new(OWNER, 8), FightProps::default());
        scene.world.entity_mut(unsummed).remove::<FightProps>();
        let player = scene.player;

        notify_all(&mut scene.world, player);

        let [(to, full)] = scene.sent::<AvatarFightPropNotify>().try_into().unwrap();
        assert_eq!(to, Recipient::Player(OWNER));
        assert_eq!((full.fight_prop_map, full.avatar_guid), (expected, GUID.0));
        assert!(scene.kinds().is_empty());
    }
}
