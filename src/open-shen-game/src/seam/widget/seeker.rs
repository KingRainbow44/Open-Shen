//! The treasure compass's look at the world: which targets of its area are still to find.

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::offering;
use open_shen_feature_widget::use_plan::WidgetUsePlan;
use open_shen_feature_widget::widgets::seeker::{
    CompassMark, CompassSearch, finish_use, nearest, search_in,
};
use open_shen_resources::{AreaPolygon, ResourcePack, SeekerGadgets};
use open_shen_types::{GadgetId, Retcode, SceneId, Vec3};
use open_shen_world_gadget::gadget::state::gadget_state;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::sought::{SoughtMember, Standing};
use open_shen_world_scene::enter::ScenePresence;

use super::avatar_pos;

pub(super) fn use_compass(
    world: &mut World,
    player: Entity,
    in_own_world: bool,
    plan: &WidgetUsePlan,
) -> Result<(), Retcode> {
    if !in_own_world {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let from = avatar_pos(world, player).ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;
    let scene = world
        .get::<ScenePresence>(player)
        .map(|at| at.scene_id)
        .ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .widget()
        .widget(plan.material)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let area = area_at(&data, scene, from).ok_or(Retcode::WIDGET_NOT_ACTIVE)?;
    let level = |offering_id| offering::level(world, player, offering_id);
    let search = search_in(row, area, level).ok_or(Retcode::WIDGET_NOT_ACTIVE)?;

    let found = targets(world, &data, scene, &search);
    let marks = nearest(from, &search, found, |mark, target| {
        let wanted = data.widget().seeker_gadgets(mark.seeker);
        let standing = target.standing(world, scene);
        let state = match standing {
            Standing::Up(Some(entity)) => gadget_state(world, entity),
            _ => None,
        };

        wanted.is_some_and(|wanted| is_offered(&wanted, standing, state))
    });
    finish_use(world, player, plan, scene, &marks);

    Ok(())
}

fn area_shape(data: &ResourcePack, scene: SceneId, area: u32) -> Option<&AreaPolygon> {
    data.scene()
        .world_area_shapes
        .get(&scene)?
        .level1
        .get(&area)
}

fn area_at(data: &ResourcePack, scene: SceneId, pos: Vec3) -> Option<u32> {
    let shapes = data.scene().world_area_shapes.get(&scene)?;
    let mut areas = shapes.level1.iter();

    areas
        .find(|(_, shape)| shape.contains(pos))
        .map(|(area, _)| *area)
}

/// Every target of the search, found or not.
///
/// Only a whole-area search stops at the area's border.
fn targets(
    world: &World,
    data: &ResourcePack,
    scene: SceneId,
    search: &CompassSearch,
) -> Vec<(CompassMark, SoughtMember)> {
    let Some(groups) = world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene))
    else {
        return Vec::new();
    };
    let border = match search.reach {
        Some(_) => None,
        None => area_shape(data, scene, search.area),
    };
    let in_area = |pos| border.is_none_or(|border| border.contains(pos));

    let mut marks = Vec::new();
    for &seeker in &search.seekers {
        let Some(wanted) = data.widget().seeker_gadgets(seeker) else {
            continue;
        };

        let sought = groups.sought.iter();
        let sought = sought.filter(|target| {
            target.kind == MemberKind::Gadget && wanted.gadgets.contains(&GadgetId(target.id))
        });
        let inside = sought.filter(|target| in_area(target.pos));
        marks.extend(inside.map(|target| {
            let mark = CompassMark {
                seeker,
                group: target.group,
                config: target.config,
                hidden: wanted.hidden,
                pos: target.pos,
            };

            (mark, target.clone())
        }));
    }

    marks
}

/// `state` is known only while the target's group is loaded.
fn is_offered(wanted: &SeekerGadgets, standing: Standing, state: Option<u32>) -> bool {
    match standing {
        Standing::Up(_) => {
            !wanted.hidden && !state.is_some_and(|state| wanted.row.drops_state(state))
        }
        Standing::Hidden => wanted.hidden,
        Standing::Gone => false,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{SeekerRemoveCond, SeekerRemoveType, WidgetSeekerRow};

    use super::*;

    /// 7.3's chest row, which an opened chest drops.
    fn chest_row() -> WidgetSeekerRow {
        let opened = SeekerRemoveCond {
            kind: SeekerRemoveType::StateEqual,
            param_list: vec![102],
        };

        WidgetSeekerRow {
            remove_conds: vec![opened],
            ..WidgetSeekerRow::default()
        }
    }

    #[test]
    fn a_standing_chest_is_offered_until_it_is_opened_or_gone() {
        let row = chest_row();
        let chests = SeekerGadgets { row: &row, gadgets: &[], hidden: false };

        assert!(is_offered(&chests, Standing::Up(None), None));
        assert!(is_offered(&chests, Standing::Up(None), Some(0)));
        assert!(!is_offered(&chests, Standing::Up(None), Some(102)));
        assert!(!is_offered(&chests, Standing::Hidden, None));
        assert!(!is_offered(&chests, Standing::Gone, None));
    }

    #[test]
    fn a_hidden_row_offers_only_what_its_group_has_yet_to_spawn() {
        let row = chest_row();
        let chests = SeekerGadgets { row: &row, gadgets: &[], hidden: true };

        assert!(is_offered(&chests, Standing::Hidden, None));
        assert!(!is_offered(&chests, Standing::Up(None), None));
        assert!(!is_offered(&chests, Standing::Gone, None));
    }
}
