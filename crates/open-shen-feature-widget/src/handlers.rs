//! The side-local requests and the login burst's `AllWidgetDataNotify`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_proto::game::{
    AllWidgetBackgroundActiveStateNotify, AllWidgetDataNotify,
    ChangeWidgetBackgroundActiveStateReq, ChangeWidgetBackgroundActiveStateRsp,
    GetWidgetQuickSlotListReq, GetWidgetQuickSlotListRsp, GetWidgetSlotReq, GetWidgetSlotRsp,
    LunchBoxData, LunchBoxSlotType, SetUpLunchBoxWidgetReq, SetUpLunchBoxWidgetRsp,
    SetWidgetQuickSlotListReq, SetWidgetQuickSlotListRsp, SetWidgetSettingReq, SetWidgetSettingRsp,
    SetWidgetSlotReq, SetWidgetSlotRsp, WeatherWizardData, WidgetReportReq, WidgetReportRsp,
};
use open_shen_resources::WidgetTables;
use open_shen_types::{ItemId, Retcode};

use crate::config::WidgetConfig;
use crate::cooldown::{self, Cooldowns};
use crate::kind::WidgetKind;
use crate::slot::{self, WidgetSlots};
use crate::state::WidgetState;
use crate::use_plan::WidgetEffect;
use crate::widgets::anchor;
use crate::{ApplyWidgetEffect, report, send_to};

pub(crate) fn on_get_slot(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetWidgetSlotReq,
) -> GetWidgetSlotRsp {
    let data = world.resource::<GameData>().0.clone();
    GetWidgetSlotRsp {
        slot_list: slot::slot_list(world, ctx.player, &data),
        ..GetWidgetSlotRsp::default()
    }
}

pub(crate) fn on_set_slot(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetWidgetSlotReq,
) -> SetWidgetSlotRsp {
    let retcode = slot::set_slot_req(world, ctx.player, &req);
    SetWidgetSlotRsp {
        material_id: req.material_id,
        op: req.op,
        retcode: retcode.0,
        ..SetWidgetSlotRsp::default()
    }
}

/// The 7.2 client floods this after a bulk open state change until it gets an answer.
pub(crate) fn on_get_quick_slot_list(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetWidgetQuickSlotListReq,
) -> GetWidgetQuickSlotListRsp {
    let slots = world
        .get::<WidgetSlots>(ctx.player)
        .cloned()
        .unwrap_or_default();
    GetWidgetQuickSlotListRsp {
        material_id_list: slots.quick_list.iter().map(|material| material.0).collect(),
        ehhhnebojil: slots.quick_list_extra,
        ..GetWidgetQuickSlotListRsp::default()
    }
}

pub(crate) fn on_set_quick_slot_list(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetWidgetQuickSlotListReq,
) -> SetWidgetQuickSlotListRsp {
    let mut entity = world.entity_mut(ctx.player);
    let mut slots = entity.entry::<WidgetSlots>().or_default().into_mut();
    slots.quick_list = req.material_id_list.iter().copied().map(ItemId).collect();
    slots.quick_list_extra = req.ehhhnebojil;

    SetWidgetQuickSlotListRsp {
        material_id_list: req.material_id_list,
        ehhhnebojil: req.ehhhnebojil,
        ..SetWidgetQuickSlotListRsp::default()
    }
}

/// Slot 1 takes revive food, slot 2 heal food, no other slot.
pub fn check_lunch_box(tables: &WidgetTables, slots: &BTreeMap<u32, u32>) -> Result<(), Retcode> {
    let revive = tables.lunch_box_revive();
    let heal = tables.lunch_box_heal();
    for (&slot, &material) in slots {
        let allowed = match LunchBoxSlotType(slot as i32) {
            LunchBoxSlotType::LUNCH_BOX_SLOT_REVIVE => &revive,
            LunchBoxSlotType::LUNCH_BOX_SLOT_HEAL => &heal,
            _ => return Err(Retcode::LUNCH_BOX_DATA_ERROR),
        };
        if !allowed.contains(&ItemId(material)) {
            return Err(Retcode::LUNCH_BOX_DATA_ERROR);
        }
    }

    Ok(())
}

pub(crate) fn on_set_up_lunch_box(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetUpLunchBoxWidgetReq,
) -> SetUpLunchBoxWidgetRsp {
    let data = world.resource::<GameData>().0.clone();
    let slots = req.lunch_box_data.unwrap_or_default().slot_material_map;
    if let Err(retcode) = check_lunch_box(data.widget(), &slots) {
        return SetUpLunchBoxWidgetRsp {
            retcode: retcode.0,
            ..SetUpLunchBoxWidgetRsp::default()
        };
    }

    let mut entity = world.entity_mut(ctx.player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    state.lunch_box = slots
        .iter()
        .map(|(&slot, &material)| (slot, ItemId(material)))
        .collect();

    SetUpLunchBoxWidgetRsp {
        lunch_box_data: Some(lunch_box_to_client(&state)),
        ..SetUpLunchBoxWidgetRsp::default()
    }
}

fn lunch_box_to_client(state: &WidgetState) -> LunchBoxData {
    let slots = state.lunch_box.iter();
    LunchBoxData {
        slot_material_map: slots.map(|(&slot, material)| (slot, material.0)).collect(),
        ..LunchBoxData::default()
    }
}

pub(crate) fn on_report(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WidgetReportReq,
) -> WidgetReportRsp {
    let retcode = report::report(world, ctx.player, &req)
        .err()
        .unwrap_or(Retcode::SUCC);
    WidgetReportRsp {
        material_id: req.material_id,
        retcode: retcode.0,
        ..WidgetReportRsp::default()
    }
}

/// Toggles a background widget.
///
/// Its ability group follows through `ApplyWidgetEffect`.
pub fn change_background(
    world: &mut World,
    player: Entity,
    material: ItemId,
    active: bool,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, material).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if config.kind != Some(WidgetKind::Background) || item::count(world, player, material) == 0 {
        return Err(Retcode::FAIL);
    }

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    let changed = match active {
        true => state.backgrounds.insert(material),
        false => state.backgrounds.remove(&material),
    };

    let listed = state
        .backgrounds
        .iter()
        .map(|material| material.0)
        .collect();
    let scope = config.ability_scope;
    let ability = config.ability_group.filter(|_| changed);
    if let (Some(group), Some(uid)) = (ability, uid) {
        let effect = match active {
            true => WidgetEffect::AttachAbility { group, scope },
            false => WidgetEffect::DetachAbility { group, scope },
        };
        request(world, ApplyWidgetEffect { uid, effect });
    }

    let notify = AllWidgetBackgroundActiveStateNotify {
        background_active_widget_list: listed,
        ..AllWidgetBackgroundActiveStateNotify::default()
    };

    send_to(world, player, notify);

    Ok(())
}

pub(crate) fn on_change_background(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChangeWidgetBackgroundActiveStateReq,
) -> ChangeWidgetBackgroundActiveStateRsp {
    let material = ItemId(req.material_id);
    let changed = change_background(world, ctx.player, material, req.is_active);
    ChangeWidgetBackgroundActiveStateRsp {
        material_id: req.material_id,
        retcode: changed.err().unwrap_or(Retcode::SUCC).0,
        ..ChangeWidgetBackgroundActiveStateRsp::default()
    }
}

/// Not built: nothing keeps the settings, and base's `AllWidgetDataNotify` can't send them back.
pub(crate) fn on_set_widget_setting(
    _: &mut World,
    _: &HandlerCtx,
    _: SetWidgetSettingReq,
) -> SetWidgetSettingRsp {
    SetWidgetSettingRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        ..SetWidgetSettingRsp::default()
    }
}

/// Sends all data at rank `RANK_WIDGET`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.widget();
    let slots = world
        .get::<WidgetSlots>(player)
        .cloned()
        .unwrap_or_default();
    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();
    let cooldowns = world.get::<Cooldowns>(player).cloned().unwrap_or_default();
    let collectors = state.collectors.keys().filter_map(|&material| {
        let config = WidgetConfig::find(&data, material)?;
        Some(report::collector_to_client(&state, &config))
    });

    let anchor_config = anchor::anchor_config(&data);
    let next_anchor_point_usable_time = anchor_config.as_ref().map_or(0, |config| {
        anchor::seconds(anchor::next_usable(&state, config))
    });

    let anchor_cooldowns = anchor_config
        .map(|config| anchor::usable_time_list(&state, &config))
        .unwrap_or_default();
    let notify = AllWidgetDataNotify {
        oneoff_gather_point_detector_data_list: report::detectors_to_client(
            world,
            &state.detectors,
        ),
        lunch_box_data: Some(lunch_box_to_client(&state)),
        material_id_list: slots.quick_list.iter().map(|material| material.0).collect(),
        ehhhnebojil: slots.quick_list_extra,
        slot_list: slot::slot_list(world, player, &data),
        cool_down_group_data_list: cooldown::all_to_client(&cooldowns, tables),
        client_collector_data_list: collectors.collect(),
        background_active_widget_list: state
            .backgrounds
            .iter()
            .map(|material| material.0)
            .collect(),
        weather_wizard_data: Some(WeatherWizardData {
            shield_value: state.shield,
            ..WeatherWizardData::default()
        }),
        anchor_point_list: state.anchors.iter().map(anchor::to_client).collect(),
        sky_crystal_detector_data: Some(report::sky_crystal_to_client(&state)),
        next_anchor_point_usable_time,
        anchor_point_material_next_usable_time_list: anchor_cooldowns,
        ..AllWidgetDataNotify::default()
    };

    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{FireworksLaunchDataNotify, FireworksReformDataNotify};

    use super::*;
    use crate::config::{AbilityScope, CdGroupId};
    use crate::cooldown::UseOutcome;
    use crate::testing::*;

    #[test]
    fn the_quick_slot_list_is_answered_and_kept_as_sent() {
        let mut harness = Harness::new();
        let set = SetWidgetQuickSlotListReq {
            material_id_list: vec![BUILDER.0, DETECTOR.0],
            ehhhnebojil: 7,
            ..SetWidgetQuickSlotListReq::default()
        };

        let empty: GetWidgetQuickSlotListRsp =
            harness.request(GetWidgetQuickSlotListReq::default());
        let stored: SetWidgetQuickSlotListRsp = harness.request(set);
        let listed: GetWidgetQuickSlotListRsp =
            harness.request(GetWidgetQuickSlotListReq::default());

        assert_eq!((empty.retcode, empty.material_id_list.len()), (0, 0));
        assert_eq!(stored.retcode, 0);
        assert_eq!(listed.material_id_list, [BUILDER.0, DETECTOR.0]);
        assert_eq!(listed.ehhhnebojil, 7);
    }

    #[test]
    fn a_lunch_box_slot_takes_only_its_own_food() {
        let tables = test_pack().widget().clone();
        let slots = |pairs: &[(u32, ItemId)]| -> BTreeMap<u32, u32> {
            pairs
                .iter()
                .map(|&(slot, material)| (slot, material.0))
                .collect()
        };

        let good = check_lunch_box(&tables, &slots(&[(1, REVIVE_FOOD), (2, HEAL_FOOD)]));
        let swapped = check_lunch_box(&tables, &slots(&[(1, HEAL_FOOD)]));
        let unknown_slot = check_lunch_box(&tables, &slots(&[(3, HEAL_FOOD)]));

        assert_eq!(good, Ok(()));
        assert_eq!(swapped, Err(Retcode::LUNCH_BOX_DATA_ERROR));
        assert_eq!(unknown_slot, Err(Retcode::LUNCH_BOX_DATA_ERROR));
    }

    #[test]
    fn setting_up_the_lunch_box_answers_with_the_stored_box() {
        let mut harness = Harness::new();
        let req = SetUpLunchBoxWidgetReq {
            lunch_box_data: Some(LunchBoxData {
                slot_material_map: [(1, REVIVE_FOOD.0)].into(),
                ..LunchBoxData::default()
            }),
            ..SetUpLunchBoxWidgetReq::default()
        };

        let rsp: SetUpLunchBoxWidgetRsp = harness.request(req);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            rsp.lunch_box_data.unwrap().slot_material_map[&1],
            REVIVE_FOOD.0
        );
        assert_eq!(harness.state().lunch_box[&1], REVIVE_FOOD);
    }

    #[test]
    fn toggling_a_background_widget_lists_it_and_asks_for_its_ability() {
        let mut harness = Harness::new();
        harness.give(BACKGROUND, 1);

        let (world, player) = (&mut harness.world, harness.player);
        let on = change_background(world, player, BACKGROUND, true);
        let not_background = change_background(world, player, BUILDER, true);

        assert_eq!(on, Ok(()));
        assert_eq!(not_background, Err(Retcode::FAIL));

        let notify = harness.sent_of::<AllWidgetBackgroundActiveStateNotify>();
        assert_eq!(notify[0].background_active_widget_list, [BACKGROUND.0]);

        let effects = harness.effects();
        assert_eq!(
            effects,
            [WidgetEffect::AttachAbility {
                group: BACKGROUND_ABILITY.to_owned(),
                scope: AbilityScope::NoneFilter,
            }]
        );
        change_background(&mut harness.world, harness.player, BACKGROUND, false).unwrap();
        assert!(harness.state().backgrounds.is_empty());
    }

    #[test]
    fn the_login_burst_sends_all_widget_data_and_fireworks_at_their_own_ranks() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 1);
        harness.slot(BUILDER);

        let (world, player) = (&mut harness.world, harness.player);
        cooldown::start_and_notify(world, player, CdGroupId(BUILDER_GROUP), UseOutcome::Success);
        harness.sent();

        notify_all(&mut harness.world, harness.player);
        let alone = harness.sent();
        let registry = harness.registry.clone();
        registry.run_login_burst(&mut harness.world, harness.player);

        assert_eq!(alone.len(), 1);

        let all = AllWidgetDataNotify::try_from(alone[0].clone()).unwrap();
        assert_eq!(all.slot_list[0].material_id, BUILDER.0);
        assert_eq!(all.cool_down_group_data_list[0].id, BUILDER_GROUP);

        let sent = harness.sent();
        let at = |found: fn(&Packet) -> bool| sent.iter().position(found).unwrap();
        let widget = at(|packet| AllWidgetDataNotify::try_from(packet.clone()).is_ok());
        let reform = at(|packet| FireworksReformDataNotify::try_from(packet.clone()).is_ok());
        let launch = at(|packet| FireworksLaunchDataNotify::try_from(packet.clone()).is_ok());
        assert!(widget < reform && reform + 1 == launch, "{sent:?}");
    }
}
