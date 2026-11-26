use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{EntityTagChangeNotify, SceneEntityInfo};
use open_shen_resources::{ActionParams, ConfigAction};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError};
use crate::values::scene_and_id;

/// Official `Creature::tag_set_`, the tags `ChangeTag` set; a dying entity sends no removal.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityTags(pub BTreeSet<String>);

/// Official `changeTagHandler` into `Creature::changeTag`, on the target.
pub(super) fn change_tag(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Tag(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let entity = ctx.target;
    let mut holder = world.entity_mut(entity);
    let tags = &mut holder.entry::<EntityTags>().or_default().into_mut().0;
    if params.is_add {
        tags.insert(params.tag.clone());
    } else {
        tags.remove(&params.tag);
    }

    let Some((scene, entity_id)) = scene_and_id(world, entity) else {
        debug!("{entity}: tag {} changed off any scene", params.tag);
        return Ok(());
    };
    let notify = EntityTagChangeNotify {
        tag: params.tag.clone(),
        entity_id,
        is_add: params.is_add,
        ..EntityTagChangeNotify::default()
    };
    let everyone = Recipient::Scene {
        scene,
        except: None,
    };
    send(world, everyone, notify);
    Ok(())
}

/// Official `toClient`'s `tag_list`.
pub(crate) fn entity_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    if let Some(tags) = world.get::<EntityTags>(entity) {
        info.tag_list = tags.0.iter().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, ChangeTagParams, Site};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::info::build_entity_info;

    use super::*;
    use crate::exec::mixins::hook_ctx;
    use crate::exec::testing::{Stage, action, on_added};

    fn change(tag: &str, is_add: bool) -> Site {
        let params = ChangeTagParams {
            tag: tag.to_owned(),
            is_add,
        };
        action(ActionKind::ChangeTag, ActionParams::Tag(params))
    }

    fn tags(stage: &Stage, entity: Entity) -> Vec<String> {
        let tags = stage.harness.world.get::<EntityTags>(entity);
        tags.into_iter().flat_map(|tags| tags.0.clone()).collect()
    }

    #[test]
    fn change_tag_adds_and_removes_entity_tags() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let sites = vec![
            (on_added(1), change("Moon", true)),
            (on_added(2), change("Field", true)),
            (on_added(3), change("Moon", false)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        stage.invoke(
            avatar,
            id,
            on_added(2),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(tags(&stage, monster), ["Field", "Moon"]);
        assert_eq!(tags(&stage, avatar), Vec::<String>::new());

        stage.invoke(
            avatar,
            id,
            on_added(3),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(tags(&stage, monster), ["Field"]);
    }

    #[test]
    fn change_tag_notifies_every_player_in_the_scene() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let id = stage.ability(avatar, vec![(on_added(1), change("Moon", false))], &[]);
        stage.harness.clear_sent();

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        let scene = stage.harness.world.get::<InScene>(monster).unwrap().scene;
        let notify = EntityTagChangeNotify {
            tag: "Moon".to_owned(),
            entity_id: stage.harness.entity_id(monster),
            is_add: false,
            ..EntityTagChangeNotify::default()
        };
        let everyone = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(stage.harness.sent(), [(everyone, notify)]);
    }

    #[test]
    fn change_tag_off_any_scene_keeps_the_tag_and_sends_nothing() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);
        let loose = stage.harness.world.spawn_empty().id();
        let ctx = ExecCtx {
            target: loose,
            ..hook_ctx(avatar, avatar, id, None)
        };
        let Site::Action(action) = change("Moon", true) else {
            unreachable!()
        };
        stage.harness.clear_sent();

        change_tag(&mut stage.harness.world, &ctx, &action).unwrap();

        assert_eq!(tags(&stage, loose), ["Moon"]);
        assert_eq!(stage.harness.sent::<EntityTagChangeNotify>(), []);
    }

    #[test]
    fn entity_info_carries_the_entity_tags() {
        let mut stage = Stage::new(&[]);
        let monster = stage.monster;
        let tags = ["Moon", "Field"].map(str::to_owned);
        let world = &mut stage.harness.world;
        world.entity_mut(monster).insert(EntityTags(tags.into()));

        let info = build_entity_info(world, monster);

        assert_eq!(info.tag_list, ["Field", "Moon"]);
    }
}
