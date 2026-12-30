//! Abilities a script lends to one avatar of a player.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{AbilityHash, AvatarId, SceneId};
use open_shen_world_scene::enter::{Entering, SameScene};

use crate::grant::Wanted;
use crate::grant::group::{GroupTarget, refresh};
use crate::instance::{DEFAULT_OVERRIDE, Origin};

/// On the player, runtime only: kept over a team change, gone with the scene.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct LentAbilities(BTreeMap<AvatarId, Vec<AbilityHash>>);

/// Lends the ability to that avatar until `take_back_ability` or another scene.
///
/// False when the avatar has it on loan already or the pack lacks it.
pub fn lend_ability(world: &mut World, player: Entity, avatar: AvatarId, name: &str) -> bool {
    let ability = AbilityHash::of(name);
    let data = world.resource::<GameData>().0.clone();
    if data.ability().configs.by_hash(ability).is_none() {
        return false;
    }

    let mut entity = world.entity_mut(player);
    let mut lent = entity.entry::<LentAbilities>().or_default().into_mut();
    let abilities = lent.0.entry(avatar).or_default();
    if abilities.contains(&ability) {
        return false;
    }

    abilities.push(ability);
    refresh(world, player, GroupTarget::Avatars);

    true
}

/// False when the ability wasn't on loan.
pub fn take_back_ability(world: &mut World, player: Entity, avatar: AvatarId, name: &str) -> bool {
    let ability = AbilityHash::of(name);
    let Some(mut lent) = world.get_mut::<LentAbilities>(player) else {
        return false;
    };

    let Some(abilities) = lent.0.get_mut(&avatar) else {
        return false;
    };

    let Some(index) = abilities.iter().position(|held| *held == ability) else {
        return false;
    };

    abilities.remove(index);
    refresh(world, player, GroupTarget::Avatars);

    true
}

/// The loans an avatar's list does not already hold.
pub(crate) fn lent_wanted(
    world: &World,
    player: Entity,
    avatar: AvatarId,
    already: &[Wanted],
) -> Vec<Wanted> {
    let abilities = world
        .get::<LentAbilities>(player)
        .and_then(|lent| lent.0.get(&avatar));

    abilities
        .into_iter()
        .flatten()
        .map(|&name| Wanted {
            name,
            override_name: DEFAULT_OVERRIDE,
            origin: Origin::Granted,
        })
        .filter(|want| !already.iter().any(|other| other.name == want.name))
        .collect()
}

/// Joining hook: a scene change ends every loan before the new scene's avatars build.
pub(crate) fn drop_on_scene_change(world: &mut World, player: Entity, _: SceneId) {
    let changes_scene = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::No);
    if changes_scene && world.entity_mut(player).take::<LentAbilities>().is_some() {
        refresh(world, player, GroupTarget::Avatars);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityChangeNotify;
    use open_shen_types::Vec3;

    use super::*;
    use crate::grant::group::{attach_ability_groups, detach_ability_groups};
    use crate::instance::Abilities;
    use crate::testing::{
        AVATAR, AVATAR_GROUP, AVATAR_GROUP_ABILITY, GUEST, Harness, OWNER, SHIELD,
    };

    const LOAN: &str = "Test_Shield";
    const GROUP_LOAN: &str = "Group_Test_Avatar";
    const OTHER_AVATAR: AvatarId = AvatarId(10000073);

    fn copies(harness: &Harness, avatar: Entity, ability: AbilityHash) -> usize {
        let abilities = harness.world.get::<Abilities>(avatar).unwrap();

        abilities
            .iter()
            .filter(|instance| instance.config.hash == ability)
            .count()
    }

    fn holds(harness: &Harness, avatar: Entity) -> bool {
        copies(harness, avatar, SHIELD) > 0
    }

    #[test]
    fn a_loan_reaches_that_avatar_alone_until_it_is_taken_back() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let guest = harness.enter(GUEST, scene, Vec3::ZERO);
        let player = harness.player(OWNER);
        harness.sent::<AbilityChangeNotify>();

        assert!(lend_ability(&mut harness.world, player, OTHER_AVATAR, LOAN));
        assert!(!holds(&harness, avatar));
        assert!(harness.sent::<AbilityChangeNotify>().is_empty());

        assert!(lend_ability(&mut harness.world, player, AVATAR, LOAN));
        assert!(!lend_ability(&mut harness.world, player, AVATAR, LOAN));
        assert!(holds(&harness, avatar) && !holds(&harness, guest));
        assert_eq!(harness.sent::<AbilityChangeNotify>().len(), 1);

        assert!(take_back_ability(&mut harness.world, player, AVATAR, LOAN));
        assert!(!take_back_ability(&mut harness.world, player, AVATAR, LOAN));
        assert!(!holds(&harness, avatar));
        assert_eq!(harness.sent::<AbilityChangeNotify>().len(), 1);
    }

    #[test]
    fn a_loan_waits_for_an_avatar_that_joins_later() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let player = harness.player(OWNER);

        lend_ability(&mut harness.world, player, AVATAR, LOAN);
        let later = harness.avatar(OWNER);

        assert!(holds(&harness, later));
    }

    #[test]
    fn an_ability_the_pack_lacks_is_not_lent() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        assert!(!lend_ability(&mut harness.world, player, AVATAR, "Nope"));
        assert!(!take_back_ability(
            &mut harness.world,
            player,
            AVATAR,
            "Nope"
        ));
    }

    #[test]
    fn a_scene_change_ends_every_loan() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let player = harness.player(OWNER);
        lend_ability(&mut harness.world, player, AVATAR, LOAN);

        harness.start_joining(player, scene, SameScene::Yes);
        assert!(holds(&harness, avatar), "a jump inside the scene ends it");

        let dungeon = harness.level_dungeon();
        harness.start_joining(player, dungeon, SameScene::No);
        assert!(!holds(&harness, avatar));
    }

    #[test]
    fn an_ability_the_avatar_has_already_is_not_doubled_by_a_loan() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let player = harness.player(OWNER);
        let target = GroupTarget::Avatars;
        attach_ability_groups(&mut harness.world, player, target, [AVATAR_GROUP]);

        lend_ability(&mut harness.world, player, AVATAR, GROUP_LOAN);
        assert_eq!(copies(&harness, avatar, AVATAR_GROUP_ABILITY), 1);

        detach_ability_groups(&mut harness.world, player, target, [AVATAR_GROUP]);
        assert_eq!(copies(&harness, avatar, AVATAR_GROUP_ABILITY), 1);

        take_back_ability(&mut harness.world, player, AVATAR, GROUP_LOAN);
        assert_eq!(copies(&harness, avatar, AVATAR_GROUP_ABILITY), 0);
    }
}
