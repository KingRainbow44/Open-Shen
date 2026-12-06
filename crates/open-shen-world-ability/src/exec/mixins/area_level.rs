use open_shen_ecs::prelude::*;
use open_shen_resources::{AreaLevelOverrideParams, ConfigMixin, MixinParams};
use open_shen_world_scene::ids::InScene;

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, MixinHooks};

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(list_override),
    on_removed: Some(drop_override),
    on_owner_killed: None,
};

/// The 7.2 client's held `AreaLevelOverrideMixin`s, in the order added; read by holder's scene.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AreaLevelOverrides(Vec<AreaLevelOverride>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AreaLevelOverride {
    holder: Entity,
    slot: MixinSlot,
    params: AreaLevelOverrideParams,
}

/// What the overrides held in a scene give the 7.2 client's area level getter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldAreaLevel {
    /// The last listed override's level, which stands in for the layout area's.
    pub level: Option<u32>,
    /// The last world level flagged override's world level, which stands in for the player's.
    pub world_level: Option<u32>,
}

/// The 7.2 client's area manager and world module lists, kept to overrides held in `scene`.
pub fn held_area_level(world: &World, scene: Entity) -> HeldAreaLevel {
    let Some(overrides) = world.get_resource::<AreaLevelOverrides>() else {
        return HeldAreaLevel::default();
    };
    let mut held = overrides.0.iter().rev().filter(|listed| {
        world
            .get::<InScene>(listed.holder)
            .is_some_and(|at| at.scene == scene)
    });

    HeldAreaLevel {
        level: held
            .clone()
            .find(|listed| listed.params.listed)
            .map(|listed| listed.params.level),
        world_level: held
            .find(|listed| listed.params.sets_world_level)
            .map(|listed| listed.params.world_level),
    }
}

fn list_override(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::AreaLevelOverride(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    if !params.listed && !params.sets_world_level {
        return Ok(());
    }

    let listed = AreaLevelOverride {
        holder: ctx.entity,
        slot,
        params: *params,
    };
    let mut overrides = world
        .remove_resource::<AreaLevelOverrides>()
        .unwrap_or_default();
    overrides
        .0
        .retain(|kept| world.get_entity(kept.holder).is_ok());
    overrides.0.push(listed);

    world.insert_resource(overrides);
    Ok(())
}

fn drop_override(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let holder = ctx.entity;
    if let Some(mut overrides) = world.get_resource_mut::<AreaLevelOverrides>() {
        overrides
            .0
            .retain(|listed| listed.holder != holder || listed.slot != slot);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{LocalId, MixinKind, Site};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::mixins::detach_ability;
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn override_site(level: u32, listed: bool) -> (LocalId, Site) {
        let params = AreaLevelOverrideParams {
            level,
            listed,
            ..AreaLevelOverrideParams::default()
        };
        params_site(params)
    }

    /// An unlisted override flagged to set the world level to `world_level`.
    fn world_level_site(world_level: u32) -> (LocalId, Site) {
        let params = AreaLevelOverrideParams {
            world_level,
            level: 20,
            sets_world_level: true,
            ..AreaLevelOverrideParams::default()
        };
        params_site(params)
    }

    fn params_site(params: AreaLevelOverrideParams) -> (LocalId, Site) {
        (
            SITE,
            mixin(
                MixinKind::AreaLevelOverride,
                MixinParams::AreaLevelOverride(params),
            ),
        )
    }

    fn held(stage: &Stage) -> HeldAreaLevel {
        let scene = stage
            .harness
            .world
            .get::<InScene>(stage.avatar)
            .unwrap()
            .scene;
        held_area_level(&stage.harness.world, scene)
    }

    fn scene_level(stage: &Stage) -> Option<u32> {
        held(stage).level
    }

    #[test]
    fn a_held_override_sets_its_scene_s_area_level_until_removed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        assert_eq!(scene_level(&stage), None);

        let id = stage.ability(avatar, vec![override_site(20, true)], &[]);
        assert_eq!(scene_level(&stage), Some(20));

        detach_ability(&mut stage.harness.world, avatar, id);
        assert_eq!(scene_level(&stage), None);
    }

    #[test]
    fn the_last_override_added_wins_and_the_one_before_returns_when_it_goes() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let (avatar, monster) = (stage.avatar, stage.monster);

        stage.ability(avatar, vec![override_site(20, true)], &[]);
        let id = stage.ability(monster, vec![override_site(35, true)], &[]);
        assert_eq!(scene_level(&stage), Some(35));

        detach_ability(&mut stage.harness.world, monster, id);
        assert_eq!(scene_level(&stage), Some(20));
    }

    #[test]
    fn an_unlisted_override_leaves_the_area_level_alone() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;

        stage.ability(avatar, vec![override_site(20, false)], &[]);

        assert_eq!(scene_level(&stage), None);
    }

    #[test]
    fn a_world_level_flagged_override_sets_its_scene_s_world_level_until_removed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;

        let id = stage.ability(avatar, vec![world_level_site(0)], &[]);
        assert_eq!(held(&stage).world_level, Some(0));

        detach_ability(&mut stage.harness.world, avatar, id);
        assert_eq!(held(&stage).world_level, None);
    }

    #[test]
    fn the_last_world_level_flagged_override_wins() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let (avatar, monster) = (stage.avatar, stage.monster);

        stage.ability(avatar, vec![world_level_site(0)], &[]);
        stage.ability(monster, vec![world_level_site(4)], &[]);

        assert_eq!(held(&stage).world_level, Some(4));
    }

    #[test]
    fn the_two_flags_feed_their_own_lists() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let (avatar, monster) = (stage.avatar, stage.monster);

        stage.ability(avatar, vec![override_site(35, true)], &[]);
        assert_eq!(held(&stage).world_level, None);

        stage.ability(monster, vec![world_level_site(0)], &[]);
        let expected = HeldAreaLevel {
            level: Some(35),
            world_level: Some(0),
        };
        assert_eq!(held(&stage), expected);
    }

    #[test]
    fn an_override_whose_holder_left_the_scene_no_longer_counts() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let monster = stage.monster;
        stage.ability(monster, vec![override_site(35, true)], &[]);

        stage.harness.world.entity_mut(monster).remove::<InScene>();

        assert_eq!(scene_level(&stage), None);
    }

    #[test]
    fn a_holder_despawned_without_its_remove_hook_is_dropped_on_the_next_add() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.ability(monster, vec![override_site(35, true)], &[]);

        stage.harness.world.despawn(monster);
        stage.ability(avatar, vec![override_site(20, true)], &[]);

        let overrides = stage.harness.world.resource::<AreaLevelOverrides>();
        assert_eq!(overrides.0.len(), 1);
        assert_eq!(scene_level(&stage), Some(20));
    }

    #[test]
    fn an_override_follows_its_holder_into_another_scene() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        stage.ability(avatar, vec![override_site(20, true)], &[]);

        let world = &mut stage.harness.world;
        let left = *world.get::<InScene>(avatar).unwrap();
        let entered = world.spawn_empty().id();
        world.entity_mut(avatar).insert(InScene {
            scene: entered,
            ..left
        });

        assert_eq!(held_area_level(world, left.scene).level, None);
        assert_eq!(held_area_level(world, entered).level, Some(20));
    }
}
