use open_shen_ecs::prelude::*;
use open_shen_resources::{ConfigMixin, MixinParams};
use open_shen_world_scene::ids::InScene;

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, MixinHooks};

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(list_override),
    on_removed: Some(drop_override),
    on_owner_killed: None,
};

/// Scene entity: the 7.2 client's level manager override list, in the order they were added.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AreaLevelOverrides(Vec<AreaLevelOverride>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AreaLevelOverride {
    holder: Entity,
    slot: MixinSlot,
    level: u32,
}

/// The 7.2 client's area level: the last override still held in `scene`, else None.
pub fn area_level_override(world: &World, scene: Entity) -> Option<u32> {
    let overrides = world.get::<AreaLevelOverrides>(scene)?;
    let held = |listed: &&AreaLevelOverride| {
        world
            .get::<InScene>(listed.holder)
            .is_some_and(|at| at.scene == scene)
    };

    overrides
        .0
        .iter()
        .rev()
        .find(held)
        .map(|listed| listed.level)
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
    if !params.listed {
        return Ok(());
    }
    let Some(scene) = world.get::<InScene>(ctx.entity).map(|at| at.scene) else {
        return Ok(());
    };

    let listed = AreaLevelOverride {
        holder: ctx.entity,
        slot,
        level: params.level,
    };
    let mut scene = world.entity_mut(scene);
    scene
        .entry::<AreaLevelOverrides>()
        .or_default()
        .into_mut()
        .0
        .push(listed);
    Ok(())
}

fn drop_override(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let holder = ctx.entity;
    let mut lists = world.query::<&mut AreaLevelOverrides>();
    for mut overrides in lists.iter_mut(world) {
        overrides
            .0
            .retain(|listed| listed.holder != holder || listed.slot != slot);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AreaLevelOverrideParams, LocalId, MixinKind, Site};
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
        let params = AreaLevelOverrideParams { level, listed };
        (
            SITE,
            mixin(
                MixinKind::AreaLevelOverride,
                MixinParams::AreaLevelOverride(params),
            ),
        )
    }

    fn scene_level(stage: &Stage) -> Option<u32> {
        let scene = stage
            .harness
            .world
            .get::<InScene>(stage.avatar)
            .unwrap()
            .scene;
        area_level_override(&stage.harness.world, scene)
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
    fn an_override_whose_holder_left_the_scene_no_longer_counts() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let monster = stage.monster;
        stage.ability(monster, vec![override_site(35, true)], &[]);

        stage.harness.world.entity_mut(monster).remove::<InScene>();

        assert_eq!(scene_level(&stage), None);
    }
}
