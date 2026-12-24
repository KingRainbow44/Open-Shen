//! Quick equip: a character's saved artifact search plans and the preview of a result.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarInfo, GetReliquaryEquipPlanReq, GetReliquaryEquipPlanRsp, ReliquaryEquipPlan,
    ReliquaryEquipPreviewReq, ReliquaryEquipPreviewRsp, ResetReliquaryEquipPlanReq,
    ResetReliquaryEquipPlanRsp, Retcode, SaveReliquaryEquipPlanReq, SaveReliquaryEquipPlanRsp,
    Uint32Pair,
};
use open_shen_types::{AvatarId, ElementType, Guid};

use crate::avatar::props::fight_props_wearing;
use crate::avatar::{by_guid, by_id};
use crate::equip::EquipSlot;
use crate::item::Reliquary;
use crate::item::pay::owned_equipment;
use crate::proto::EquipPlanBin;

/// The client numbers a character's plans from 0 and shows far fewer than this.
const MAX_PLAN_INDEX: u32 = 9;
/// As many as the main stats of all slots together, the page's longest list.
const MAX_PICKED: usize = 25;
/// Several for every character, and still a third of what a player save may hold.
const MAX_PLANS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlanKey {
    pub avatar_id: u32,
    /// The traveler keeps plans per element.
    pub element: u32,
    pub index: u32,
}

impl PlanKey {
    fn of(plan: &ReliquaryEquipPlan) -> Self {
        Self {
            avatar_id: plan.avatar_id,
            element: plan.avatar_element_type,
            index: plan.index,
        }
    }
}

/// Kept as the client sent them, as only its own search reads them.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct EquipPlans(pub BTreeMap<PlanKey, ReliquaryEquipPlan>);

impl EquipPlans {
    pub(in crate::item) fn to_bins(&self) -> Vec<EquipPlanBin> {
        let bin = |plan: &ReliquaryEquipPlan| EquipPlanBin {
            avatar_id: plan.avatar_id,
            element: plan.avatar_element_type,
            index: plan.index,
            is_all: plan.is_all,
            set_ids: plan.reliquary_set_id_list.clone(),
            main_props: plan
                .main_prop_list
                .iter()
                .flat_map(|pair| [pair.key, pair.value])
                .collect(),
            first_append_props: plan.first_append_prop_type_list.clone(),
            second_append_props: plan.second_append_prop_type_list.clone(),
            ..Default::default()
        };

        self.0.values().map(bin).collect()
    }

    pub(in crate::item) fn from_bins(bins: Vec<EquipPlanBin>) -> Self {
        let plan = |bin: EquipPlanBin| ReliquaryEquipPlan {
            avatar_id: bin.avatar_id,
            avatar_element_type: bin.element,
            index: bin.index,
            is_all: bin.is_all,
            reliquary_set_id_list: bin.set_ids,
            main_prop_list: bin
                .main_props
                .as_chunks()
                .0
                .iter()
                .map(|&[key, value]| Uint32Pair { key, value, ..Default::default() })
                .collect(),
            first_append_prop_type_list: bin.first_append_props,
            second_append_prop_type_list: bin.second_append_props,
            ..Default::default()
        };
        let plans = bins.into_iter().map(plan);

        Self(plans.map(|plan| (PlanKey::of(&plan), plan)).collect())
    }
}

/// An empty list shows the client's own recommendation.
pub(crate) fn on_get_plans(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetReliquaryEquipPlanReq,
) -> GetReliquaryEquipPlanRsp {
    let plans = world.get::<EquipPlans>(ctx.player);
    let plan_list = plans
        .into_iter()
        .flat_map(|plans| &plans.0)
        .filter(|(key, _)| key.avatar_id == req.avatar_id && key.element == req.avatar_element_type)
        .map(|(_, plan)| plan.clone())
        .collect();

    GetReliquaryEquipPlanRsp {
        retcode: Retcode::SUCC.0,
        plan_list,
        ..Default::default()
    }
}

pub(crate) fn on_save_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SaveReliquaryEquipPlanReq,
) -> SaveReliquaryEquipPlanRsp {
    let retcode = match req.plan.filter(|plan| acceptable(world, ctx.player, plan)) {
        Some(plan) => {
            let mut player = world.entity_mut(ctx.player);
            let mut plans = player.entry::<EquipPlans>().or_default().into_mut();
            plans.0.insert(PlanKey::of(&plan), plan);
            Retcode::SUCC
        }
        None => Retcode::FAIL,
    };

    SaveReliquaryEquipPlanRsp { retcode: retcode.0, ..Default::default() }
}

fn acceptable(world: &World, player: Entity, plan: &ReliquaryEquipPlan) -> bool {
    let picked = [
        plan.reliquary_set_id_list.len(),
        plan.main_prop_list.len(),
        plan.first_append_prop_type_list.len(),
        plan.second_append_prop_type_list.len(),
    ];

    let sets = &world.resource::<GameData>().0.item().reliquary_sets;
    let mut set_ids = plan.reliquary_set_id_list.iter();
    let has_room = world
        .get::<EquipPlans>(player)
        .is_none_or(|plans| plans.0.len() < MAX_PLANS || plans.0.contains_key(&PlanKey::of(plan)));

    has_room
        && plan.index <= MAX_PLAN_INDEX
        && ElementType::from_code(plan.avatar_element_type).is_some()
        && picked.iter().all(|count| *count <= MAX_PICKED)
        && set_ids.all(|set_id| sets.contains(*set_id))
        && by_id(world, player, AvatarId(plan.avatar_id)).is_some()
}

/// The client asks for the plans again after this.
pub(crate) fn on_reset_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ResetReliquaryEquipPlanReq,
) -> ResetReliquaryEquipPlanRsp {
    let key = PlanKey {
        avatar_id: req.avatar_id,
        element: req.avatar_element_type,
        index: req.index,
    };
    if let Some(mut plans) = world.get_mut::<EquipPlans>(ctx.player) {
        plans.0.remove(&key);
    }

    ResetReliquaryEquipPlanRsp {
        retcode: Retcode::SUCC.0,
        avatar_id: req.avatar_id,
        avatar_element_type: req.avatar_element_type,
        index: req.index,
        ..Default::default()
    }
}

/// The character's stats as it is, and wearing the listed artifacts.
pub(crate) fn on_preview(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryEquipPreviewReq,
) -> ReliquaryEquipPreviewRsp {
    match preview(world, ctx.player, &req) {
        Ok((old, new)) => ReliquaryEquipPreviewRsp {
            index: req.index,
            old_avatar_info: Some(old),
            avatar_info: Some(new),
            ..Default::default()
        },
        Err(retcode) => ReliquaryEquipPreviewRsp {
            index: req.index,
            retcode: retcode.0,
            ..Default::default()
        },
    }
}

fn preview(
    world: &World,
    player: Entity,
    req: &ReliquaryEquipPreviewReq,
) -> Result<(AvatarInfo, AvatarInfo), Retcode> {
    let avatar = by_guid(world, player, Guid(req.avatar_guid));
    let avatar = avatar.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let identity = world.get::<Avatar>(avatar);
    let identity = identity.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let worn = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let mut tried = worn.relics;
    for &guid in &req.equip_guid_list {
        let item = owned_equipment(world, player, Guid(guid)).ok_or(Retcode::ITEM_NOT_EXIST)?;
        // The client's list starts with the worn weapon.
        if worn.weapon == Some(item) {
            continue;
        }

        let index = relic_index(world, item).ok_or(Retcode::FAIL)?;
        tried[index] = Some(item);
    }

    let info = |relics: [Option<Entity>; 5]| AvatarInfo {
        avatar_id: identity.avatar_id.0,
        guid: req.avatar_guid,
        fight_prop_map: fight_props_wearing(world, avatar, &relics)
            .into_iter()
            .collect(),
        ..Default::default()
    };

    Ok((info(worn.relics), info(tried)))
}

fn relic_index(world: &World, item: Entity) -> Option<usize> {
    let relic = world.get::<Reliquary>(item)?;
    let data = &world.resource::<GameData>().0;
    let row = data.item().reliquaries.get(relic.item_id)?;

    EquipSlot::from_equip_type(row.equip_type)?.relic_index()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{AETHER, Harness, NOW, RELIC, RELIC_SET};
    use crate::item::{EquipInit, grant_equipment};

    fn plan(index: u32) -> ReliquaryEquipPlan {
        ReliquaryEquipPlan {
            avatar_id: AETHER.0,
            avatar_element_type: 4,
            index,
            is_all: true,
            reliquary_set_id_list: vec![RELIC_SET],
            main_prop_list: vec![Uint32Pair { key: 3, value: 23, ..Default::default() }],
            first_append_prop_type_list: vec![20, 22],
            second_append_prop_type_list: vec![6],
            ..Default::default()
        }
    }

    fn with_aether() -> Harness {
        let mut harness = Harness::spawned();
        crate::basic::born::set_born_data(&mut harness.world, harness.player, AETHER, "Test")
            .unwrap();
        harness.settle();

        harness
    }

    fn save(harness: &mut Harness, plan: ReliquaryEquipPlan) -> i32 {
        let req = SaveReliquaryEquipPlanReq { plan: Some(plan), ..Default::default() };
        let ctx = harness.ctx();

        on_save_plan(&mut harness.world, &ctx, req).retcode
    }

    fn plans(harness: &mut Harness, element: u32) -> Vec<ReliquaryEquipPlan> {
        let req = GetReliquaryEquipPlanReq {
            avatar_id: AETHER.0,
            avatar_element_type: element,
            ..Default::default()
        };
        let ctx = harness.ctx();

        on_get_plans(&mut harness.world, &ctx, req).plan_list
    }

    #[test]
    fn a_saved_plan_is_listed_for_its_character_and_element_until_it_is_reset() {
        let mut harness = with_aether();

        assert_eq!(save(&mut harness, plan(1)), Retcode::SUCC.0);
        assert_eq!(plans(&mut harness, 4), [plan(1)]);
        assert!(plans(&mut harness, 7).is_empty());

        let ctx = harness.ctx();
        let reset = ResetReliquaryEquipPlanReq {
            avatar_id: AETHER.0,
            avatar_element_type: 4,
            index: 1,
            ..Default::default()
        };
        on_reset_plan(&mut harness.world, &ctx, reset);
        assert!(plans(&mut harness, 4).is_empty());
    }

    #[test]
    fn a_plan_survives_a_relog() {
        let mut harness = with_aether();
        save(&mut harness, plan(1));

        let mut restored = Harness::restored(&harness.snapshot(), NOW, false);

        assert_eq!(plans(&mut restored, 4), [plan(1)]);
    }

    #[test]
    fn a_plan_with_a_strange_character_element_or_tab_is_refused() {
        let mut harness = with_aether();
        let stranger = ReliquaryEquipPlan { avatar_id: 10_000_999, ..plan(1) };

        let no_element = ReliquaryEquipPlan { avatar_element_type: 9_999, ..plan(1) };

        assert_eq!(save(&mut harness, stranger), Retcode::FAIL.0);
        assert_eq!(save(&mut harness, no_element), Retcode::FAIL.0);
        assert_eq!(
            save(&mut harness, plan(MAX_PLAN_INDEX + 1)),
            Retcode::FAIL.0
        );
    }

    #[test]
    fn a_plan_with_too_many_picks_or_an_unknown_set_is_refused() {
        let mut harness = with_aether();
        let long = ReliquaryEquipPlan {
            first_append_prop_type_list: vec![20; MAX_PICKED + 1],
            ..plan(1)
        };
        let unknown = ReliquaryEquipPlan { reliquary_set_id_list: vec![999_999], ..plan(1) };

        assert_eq!(save(&mut harness, long), Retcode::FAIL.0);
        assert_eq!(save(&mut harness, unknown), Retcode::FAIL.0);
    }

    #[test]
    fn a_player_with_all_the_plans_there_may_be_can_only_replace_one() {
        let mut harness = with_aether();
        let others = (1..MAX_PLANS).map(|avatar| {
            let avatar_id = u32::try_from(avatar).unwrap();
            let held = ReliquaryEquipPlan { avatar_id, ..plan(0) };

            (PlanKey::of(&held), held)
        });
        let plans = EquipPlans(others.collect());
        harness.world.entity_mut(harness.player).insert(plans);

        assert_eq!(save(&mut harness, plan(1)), Retcode::SUCC.0, "the last");
        assert_eq!(save(&mut harness, plan(1)), Retcode::SUCC.0, "the same");
        assert_eq!(save(&mut harness, plan(2)), Retcode::FAIL.0, "one more");
    }

    #[test]
    fn a_preview_adds_the_listed_artifact_and_wears_nothing() {
        let mut harness = with_aether();
        let player = harness.player;
        let avatar = by_id(&harness.world, player, AETHER).unwrap();
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let report = grant_equipment(&mut harness.world, player, RELIC, EquipInit::NEW_RELIQUARY);
        let relic = report.obtained[0].guid.unwrap();
        let weapon = harness.world.get::<Equipment>(avatar).unwrap().weapon;
        let weapon = harness.world.get::<ObjectGuid>(weapon.unwrap()).unwrap().0;
        let ctx = harness.ctx();

        let req = ReliquaryEquipPreviewReq {
            avatar_guid: guid.0,
            equip_guid_list: vec![weapon.0, relic.0],
            index: 2,
            ..Default::default()
        };
        let rsp = on_preview(&mut harness.world, &ctx, req);

        assert_eq!((rsp.retcode, rsp.index), (Retcode::SUCC.0, 2));
        let (old, new) = (rsp.old_avatar_info.unwrap(), rsp.avatar_info.unwrap());
        assert_ne!(old.fight_prop_map, new.fight_prop_map);
        let worn = harness.world.get::<Equipment>(avatar);
        assert!(worn.is_none_or(|worn| worn.relics == [None; 5]));
    }
}
