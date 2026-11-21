use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{EntityId, Uid};

use crate::aoi::group_vision::{DEFAULT_TYPE, GroupVisionTypes};
use crate::aoi::sight::{Eye, SceneSight};
use crate::aoi::vision::{ActiveParentQuests, Visibility};

/// On the player; inactive from scene join until `EnterSceneDoneReq`, and then not a viewer.
#[derive(Component, Debug, Default)]
pub struct PlayerView {
    pub scene: Option<Entity>,
    pub state: ViewState,
    pub eye: Option<Eye>,
    /// Entities in view and the id the client knows them by, kept after a despawn until sent.
    pub visible: BTreeMap<Entity, EntityId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewState {
    #[default]
    Inactive,
    Active,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ViewDiff {
    pub appear: Vec<Entity>,
    pub disappear: Vec<(Entity, EntityId)>,
}

/// Entities only in `new` appear in `new` order, those only in `old` disappear in entity order.
pub fn diff_views(old: &BTreeMap<Entity, EntityId>, new: &[(Entity, EntityId)]) -> ViewDiff {
    let kept: BTreeMap<Entity, EntityId> = new.iter().copied().collect();
    ViewDiff {
        appear: new
            .iter()
            .map(|(entity, _)| *entity)
            .filter(|entity| !old.contains_key(entity))
            .collect(),
        disappear: old
            .iter()
            .filter(|(entity, _)| !kept.contains_key(entity))
            .map(|(entity, id)| (*entity, *id))
            .collect(),
    }
}

/// What the per-player filter knows about the viewer.
pub struct Viewer<'a> {
    pub uid: Uid,
    pub eye: Option<Eye>,
    pub quests: &'a ActiveParentQuests,
    /// None for a player never given a set, which holds only type 1.
    pub vision_types: Option<&'a GroupVisionTypes>,
}

impl Viewer<'_> {
    fn holds(&self, vision_type: u32) -> bool {
        match self.vision_types {
            Some(types) => types.contains(vision_type),
            None => vision_type == DEFAULT_TYPE,
        }
    }
}

/// The per-player filter over one entity placed in `sight`; a member's vision type comes first.
pub fn can_see(viewer: &Viewer, sight: &SceneSight, entity: Entity) -> bool {
    let Some(placement) = sight.placement(entity) else {
        return false;
    };
    let vision_type = sight.group_vision_type(entity);
    if vision_type != 0 && !viewer.holds(vision_type) {
        return false;
    }
    let in_range = |level| {
        viewer
            .eye
            .is_some_and(|eye| sight.in_range(&eye, placement.at, level))
    };
    match placement.visibility {
        Visibility::Hidden => false,
        Visibility::Always => true,
        Visibility::Range(level) => in_range(level),
        Visibility::OwnerOnly { uid, level } => uid == viewer.uid && in_range(level),
        Visibility::Quest { quest, level } => viewer.quests.0.contains(&quest) && in_range(level),
        // One level only: a member of a member is never seen.
        Visibility::WithOwner(owner) => {
            let owner_ranged = sight
                .placement(owner)
                .is_some_and(|held| !matches!(held.visibility, Visibility::WithOwner(_)));
            owner_ranged && can_see(viewer, sight, owner)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_types::{EntityCategory, QuestId, Vec2, Vec3};

    use super::*;
    use crate::aoi::sight::SightMode;
    use crate::aoi::vision::VisionLevel;
    use crate::aoi::vision::tests::seed_table;

    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count).map(|_| world.spawn_empty().id()).collect()
    }

    fn id(index: u32) -> EntityId {
        EntityId::new(EntityCategory::Monster, index).unwrap()
    }

    fn at(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    fn sight() -> SceneSight {
        SceneSight::new(SightMode::Grid, Vec2::default(), Some(&seed_table()))
    }

    fn viewer<'a>(
        uid: u32,
        sight: &SceneSight,
        eye_at: Vec3,
        quests: &'a ActiveParentQuests,
    ) -> Viewer<'a> {
        let anyone = entities(1)[0];
        Viewer {
            uid: Uid(uid),
            eye: Some(sight.eye(anyone, eye_at)),
            quests,
            vision_types: None,
        }
    }

    #[test]
    fn diff_views_lists_new_entities_as_appear_in_input_order() {
        let [a, b, c] = entities(3)[..] else {
            unreachable!()
        };
        let old = BTreeMap::from([(a, id(1))]);
        let diff = diff_views(&old, &[(c, id(3)), (a, id(1)), (b, id(2))]);
        assert_eq!(diff.appear, [c, b]);
        assert!(diff.disappear.is_empty());
    }

    #[test]
    fn diff_views_lists_missing_entities_as_disappear_with_their_old_ids() {
        let [a, b, c] = entities(3)[..] else {
            unreachable!()
        };
        let old = BTreeMap::from([(c, id(3)), (a, id(1)), (b, id(2))]);
        let diff = diff_views(&old, &[(b, id(2))]);
        assert!(diff.appear.is_empty());
        let mut sorted = vec![(c, id(3)), (a, id(1))];
        sorted.sort();
        assert_eq!(diff.disappear, sorted);
    }

    #[test]
    fn diff_views_of_equal_sets_is_empty() {
        let [a, b] = entities(2)[..] else {
            unreachable!()
        };
        let old = BTreeMap::from([(a, id(1)), (b, id(2))]);
        assert_eq!(
            diff_views(&old, &[(b, id(2)), (a, id(1))]),
            ViewDiff::default()
        );
    }

    #[test]
    fn hidden_entities_are_never_visible() {
        let mut sight = sight();
        let team = entities(1)[0];
        sight.place(team, id(1), Visibility::Hidden, at(0.0, 0.0));
        let quests = ActiveParentQuests::default();
        assert!(!can_see(
            &viewer(1, &sight, at(0.0, 0.0), &quests),
            &sight,
            team
        ));
    }

    #[test]
    fn owner_only_entities_are_visible_only_to_their_owner() {
        let mut sight = sight();
        let gadget = entities(1)[0];
        let only = Visibility::OwnerOnly {
            uid: Uid(2),
            level: VisionLevel::Normal,
        };
        sight.place(gadget, id(1), only, at(0.0, 0.0));
        let quests = ActiveParentQuests::default();
        assert!(can_see(
            &viewer(2, &sight, at(0.0, 0.0), &quests),
            &sight,
            gadget
        ));
        assert!(!can_see(
            &viewer(1, &sight, at(0.0, 0.0), &quests),
            &sight,
            gadget
        ));
        assert!(!can_see(
            &viewer(2, &sight, at(900.0, 0.0), &quests),
            &sight,
            gadget
        ));
    }

    #[test]
    fn always_visible_entities_ignore_distance() {
        let mut sight = sight();
        let avatar = entities(1)[0];
        sight.place(avatar, id(1), Visibility::Always, at(0.0, 0.0));
        let quests = ActiveParentQuests::default();
        let far = viewer(1, &sight, at(90_000.0, -90_000.0), &quests);
        assert!(can_see(&far, &sight, avatar));
        let blind = Viewer { eye: None, ..far };
        assert!(can_see(&blind, &sight, avatar));
    }

    #[test]
    fn range_visibility_uses_a_square_not_a_circle() {
        let mut sight = sight();
        let monster = entities(1)[0];
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(10.0, 10.0),
        );
        let quests = ActiveParentQuests::default();
        let corner = viewer(1, &sight, at(90.0, 90.0), &quests);
        assert!(at(10.0, 10.0).distance(at(90.0, 90.0)) > 80.0);
        assert!(can_see(&corner, &sight, monster));
        let past = viewer(1, &sight, at(100.0, 10.0), &quests);
        assert!(!can_see(&past, &sight, monster));
    }

    #[test]
    fn a_sight_group_member_is_seen_exactly_with_its_owner() {
        let mut sight = sight();
        let [monster, shield] = entities(2)[..] else {
            unreachable!()
        };
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(0.0, 0.0),
        );
        sight.place(
            shield,
            id(2),
            Visibility::WithOwner(monster),
            at(900.0, 0.0),
        );
        let quests = ActiveParentQuests::default();
        assert!(can_see(
            &viewer(1, &sight, at(0.0, 0.0), &quests),
            &sight,
            shield
        ));
        assert!(!can_see(
            &viewer(1, &sight, at(900.0, 0.0), &quests),
            &sight,
            shield
        ));
        sight.remove(monster);
        assert!(!can_see(
            &viewer(1, &sight, at(0.0, 0.0), &quests),
            &sight,
            shield
        ));
    }

    #[test]
    fn a_vision_type_member_is_seen_only_by_a_player_holding_its_type() {
        let mut sight = sight();
        let [gadget, follower] = entities(2)[..] else {
            unreachable!()
        };
        sight.place(gadget, id(1), Visibility::Always, at(0.0, 0.0));
        sight.place(follower, id(2), Visibility::WithOwner(gadget), at(0.0, 0.0));
        sight.set_group_vision_type(gadget, 9);
        let quests = ActiveParentQuests::default();

        let plain = viewer(1, &sight, at(0.0, 0.0), &quests);
        assert!(!can_see(&plain, &sight, gadget));
        assert!(!can_see(&plain, &sight, follower));

        let mut world = World::new();
        let player = world.spawn_empty().id();
        crate::aoi::add_group_vision_types(&mut world, player, &BTreeSet::from([9]));
        let holder = Viewer {
            vision_types: world.get::<GroupVisionTypes>(player),
            ..viewer(1, &sight, at(0.0, 0.0), &quests)
        };
        assert!(can_see(&holder, &sight, gadget));
        assert!(can_see(&holder, &sight, follower));

        sight.set_group_vision_type(gadget, 1);
        assert!(can_see(&plain, &sight, gadget));
    }

    #[test]
    fn a_quest_visibility_entity_is_seen_only_with_its_quest() {
        let mut sight = sight();
        let npc = entities(1)[0];
        let quest = Visibility::Quest {
            quest: QuestId(3001),
            level: VisionLevel::Normal,
        };
        sight.place(npc, id(1), quest, at(0.0, 0.0));
        let none = ActiveParentQuests::default();
        assert!(!can_see(
            &viewer(1, &sight, at(0.0, 0.0), &none),
            &sight,
            npc
        ));
        let active = ActiveParentQuests(BTreeSet::from([QuestId(3001)]));
        assert!(can_see(
            &viewer(1, &sight, at(0.0, 0.0), &active),
            &sight,
            npc
        ));
    }
}
