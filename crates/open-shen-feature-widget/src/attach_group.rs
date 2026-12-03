//! Attach ability group widgets: the toggled second group and the shared cooldown.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item;
use open_shen_proto::game::{
    WidgetCoolDownData, WidgetExtraCdType, WidgetSlotOp, WidgetUpdateExtraCDReq,
    WidgetUpdateExtraCDRsp, WidgetUseAttachAbilityGroupChangeNotify,
};
use open_shen_resources::WidgetTables;
use open_shen_types::{ItemId, Retcode};

use crate::config::{AbilityScope, CdGroupId, ConsumeMode, SlotTag, WidgetConfig};
use crate::cooldown::{self, Cooldowns, UseOutcome};
use crate::kind::WidgetKind;
use crate::slot::{SlotChange, WidgetSlots, change_notify, check_usable};
use crate::state::WidgetState;
use crate::use_plan::WidgetEffect;
use crate::{ApplyWidgetEffect, send_to};

/// Official `useAttachAbilityGroupWidget`, which adds with the none filter whatever `isTeam` says.
pub(crate) fn toggle_effect(config: &WidgetConfig, attached: bool) -> WidgetEffect {
    let Some(group) = config.ability_group_second.clone() else {
        return WidgetEffect::None;
    };
    let scope = AbilityScope::NoneFilter;
    match attached {
        true => WidgetEffect::DetachAbility { group, scope },
        false => WidgetEffect::AttachAbility { group, scope },
    }
}

pub(crate) fn is_attached(world: &World, player: Entity, material: ItemId) -> bool {
    let state = world.get::<WidgetState>(player);
    state.is_some_and(|state| state.attached_groups.contains(&material))
}

/// Flips what `toggle_effect` read and tells the client.
pub(crate) fn toggle(world: &mut World, player: Entity, material: ItemId) {
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    let is_attach = state.attached_groups.insert(material);
    if !is_attach {
        state.attached_groups.remove(&material);
    }

    notify(world, player, material, is_attach);
}

fn notify(world: &mut World, player: Entity, material: ItemId, is_attach: bool) {
    let notify = WidgetUseAttachAbilityGroupChangeNotify {
        material_id: material.0,
        is_attach,
        ..WidgetUseAttachAbilityGroupChangeNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `onClearActionPanel`: an attached group comes off with no notify.
pub(crate) fn clear(
    world: &mut World,
    player: Entity,
    config: &WidgetConfig,
) -> Option<WidgetEffect> {
    let mut state = world.get_mut::<WidgetState>(player)?;
    if !state.attached_groups.remove(&config.material) {
        return None;
    }
    let group = config.ability_group_second.clone()?;
    Some(WidgetEffect::DetachAbility {
        group,
        scope: AbilityScope::NoneFilter,
    })
}

/// The quick-use widget's config when it toggles a second group.
fn slotted_toggle(world: &World, player: Entity) -> Option<WidgetConfig> {
    let data = world.resource::<GameData>().0.clone();
    let material = world.get::<WidgetSlots>(player)?.quick_use?;
    let config = WidgetConfig::find(&data, material)?;
    config
        .kind
        .is_some_and(WidgetKind::toggles_ability_group)
        .then_some(config)
}

/// Official `takeoffUseAttachAbilityGroupWidget`, on a vehicle and a scene entry; it always tells.
pub fn take_off(world: &mut World, player: Entity) -> Option<WidgetEffect> {
    let config = slotted_toggle(world, player)?;
    let effect = clear(world, player, &config);
    notify(world, player, config.material, false);
    effect
}

/// Official `onChangeAvatarEvent`: the quick-use widget's group comes off unless its row keeps it.
pub fn on_avatar_changed(world: &mut World, player: Entity) -> Option<WidgetEffect> {
    let config = slotted_toggle(world, player)?;
    if config.keep_on_avatar_change || config.cd_after_trigger {
        return None;
    }
    take_off(world, player)
}

/// Official `onLoseItemEvent` of the quick-use widget, for a loss of its own material only.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsLost { items, .. } = &event.kind else {
        return;
    };
    let player = event.player;
    let Some(config) = slotted_toggle(world, player) else {
        return;
    };
    if !items.iter().any(|line| line.item == config.material) {
        return;
    }

    let mut effects = Vec::new();
    if config.cd_after_trigger {
        cooldown::start_and_notify(world, player, config.group, UseOutcome::Success);
        effects.extend(take_off(world, player));
    }
    let used_up = item::count(world, player, config.material) == 0;
    if config.consume == ConsumeMode::ConsumeOne && used_up {
        effects.extend(detach_avatar(world, player, &config));
    }
    for effect in effects {
        let uid = event.uid;
        request(world, ApplyWidgetEffect { uid, effect });
    }
}

/// Official `WidgetAttachAbilityGroup::onDetachAvatar`, which adds the first group, and its notify.
fn detach_avatar(world: &mut World, player: Entity, config: &WidgetConfig) -> Option<WidgetEffect> {
    let change = SlotChange {
        tag: SlotTag::AttachAvatar,
        op: WidgetSlotOp::DETACH,
        material: config.material,
    };
    send_to(world, player, change_notify(change, true));
    let group = config.ability_group.clone()?;
    Some(WidgetEffect::AttachAbility {
        group,
        scope: AbilityScope::NoneFilter,
    })
}

/// Official `doUpdateExtraCDGroup` up to the shared group the request must name.
fn check_extra_cd(
    world: &World,
    player: Entity,
    req: &WidgetUpdateExtraCDReq,
) -> Result<WidgetConfig, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let material = ItemId(req.material_id);
    let slots = world.get::<WidgetSlots>(player);
    let slotted = slots
        .and_then(|slots| slots.quick_use)
        .ok_or(Retcode::WIDGET_NOT_SET_QUICK_USE)?;
    if slotted != material {
        return Err(Retcode::FAIL);
    }

    if data.widget().widget(material).is_none() {
        return Err(Retcode::FAIL);
    }
    let config = check_usable(world, player, &data, material)?;
    let toggles = config.kind.is_some_and(WidgetKind::toggles_ability_group);
    let skill_shared = req.extra_cd_type == WidgetExtraCdType::E_SKILL_SHARED;
    if !toggles || !skill_shared || config.shared_group != Some(CdGroupId(req.cd_group)) {
        return Err(Retcode::FAIL);
    }

    Ok(config)
}

/// Official `doUpdateExtraCDGroup`: the shared group starts and arms a capture widget's skill.
pub(crate) fn on_update_extra_cd(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WidgetUpdateExtraCDReq,
) -> WidgetUpdateExtraCDRsp {
    let (player, req) = (ctx.player, &req);
    let mut rsp = WidgetUpdateExtraCDRsp {
        material_id: req.material_id,
        extra_cd_type: req.extra_cd_type,
        cd_group: req.cd_group,
        ..WidgetUpdateExtraCDRsp::default()
    };
    let config = match check_extra_cd(world, player, req) {
        Ok(config) => config,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    let data = world.resource::<GameData>().0.clone();
    let shared = CdGroupId(req.cd_group);
    let now = cooldown::now_of(world, player, data.widget(), shared);
    let cd = world.get::<Cooldowns>(player).cloned().unwrap_or_default();
    if let Err(retcode) = cooldown::check(&cd, data.widget(), shared, now) {
        rsp.cool_data = cool_data(world, player, data.widget(), shared);
        rsp.retcode = retcode.0;
        return rsp;
    }

    cooldown::start_and_notify(world, player, shared, UseOutcome::Success);
    // Official starts the group, then refuses a widget that is no capture widget.
    if config.kind != Some(WidgetKind::CaptureAnimal) {
        rsp.retcode = Retcode::FAIL.0;
        return rsp;
    }

    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    state.capture_skill.insert(config.material);
    rsp.cool_data = cool_data(world, player, data.widget(), shared);

    rsp
}

/// The group as the client sees it; nothing for a group without a config row, as official.
fn cool_data(
    world: &World,
    player: Entity,
    tables: &WidgetTables,
    group: CdGroupId,
) -> Option<WidgetCoolDownData> {
    tables.cd_group(group.0)?;
    let cd = world.get::<Cooldowns>(player)?;
    cooldown::to_client(cd, tables, group)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::Cost;
    use open_shen_proto::game::{
        ActionReasonType, QuickUseWidgetReq, SetWidgetSlotReq, SetWidgetSlotRsp,
        WidgetCoolDownNotify, WidgetSlotChangeNotify, WidgetSlotTag,
    };
    use open_shen_types::{ItemCount, PermissionSet, SceneId, UnixMillis, Vec3};

    use super::*;
    use crate::testing::*;
    use crate::use_plan::{UseContext, apply_use, check_quick_use};

    fn quick_use(harness: &mut Harness) -> WidgetEffect {
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            avatar_pos: Vec3::default(),
            avatar_rot: Vec3::default(),
            in_own_world: true,
            permissions: &permissions,
        };
        let req = QuickUseWidgetReq::default();
        let plan = check_quick_use(&harness.world, harness.player, &req, &cx).unwrap();
        apply_use(&mut harness.world, harness.player, plan)
    }

    fn changes(harness: &mut Harness) -> Vec<bool> {
        let notifies = harness.sent_of::<WidgetUseAttachAbilityGroupChangeNotify>();
        notifies.iter().map(|notify| notify.is_attach).collect()
    }

    fn extra_cd(material: ItemId, cd_group: u32) -> WidgetUpdateExtraCDReq {
        WidgetUpdateExtraCDReq {
            material_id: material.0,
            cd_group,
            extra_cd_type: WidgetExtraCdType::E_SKILL_SHARED,
            ..WidgetUpdateExtraCDReq::default()
        }
    }

    #[test]
    fn a_quick_use_toggles_the_second_group_on_and_off() {
        let mut harness = Harness::new();
        harness.give(TOGGLE, 1);
        harness.slot(TOGGLE);
        let group = TOGGLE_ABILITY.to_owned();
        let scope = AbilityScope::NoneFilter;

        let on = quick_use(&mut harness);
        let first = changes(&mut harness);
        harness.set_now(UnixMillis(NOW.0 + 2_000));
        let off = quick_use(&mut harness);
        let second = changes(&mut harness);

        let attach = WidgetEffect::AttachAbility {
            group: group.clone(),
            scope,
        };
        assert_eq!(on, attach);
        assert_eq!(off, WidgetEffect::DetachAbility { group, scope });
        assert_eq!((first, second), (vec![true], vec![false]));
        assert!(harness.state().attached_groups.is_empty());
    }

    #[test]
    fn a_quick_use_of_a_capture_net_keeps_the_net_on_and_off() {
        let mut harness = Harness::new();
        harness.give(CAPTURE_NET, 1);
        harness.slot(CAPTURE_NET);

        quick_use(&mut harness);
        harness.set_now(UnixMillis(NOW.0 + 10_000));
        quick_use(&mut harness);

        assert_eq!(harness.count(CAPTURE_NET), 1);
        assert!(harness.sent_of::<WidgetSlotChangeNotify>().is_empty());
    }

    #[test]
    fn a_widget_that_waits_for_its_trigger_starts_no_group() {
        let mut harness = Harness::new();
        harness.give(BOMB, 1);
        harness.slot(BOMB);

        quick_use(&mut harness);

        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
        assert!(harness.state().attached_groups.contains(&BOMB));
    }

    #[test]
    fn clearing_the_quick_use_slot_takes_an_attached_group_off_silently() {
        let mut harness = Harness::new();
        harness.give(TOGGLE, 1);
        let slot = |op| SetWidgetSlotReq {
            material_id: TOGGLE.0,
            op,
            ..SetWidgetSlotReq::default()
        };
        let _: SetWidgetSlotRsp = harness.request(slot(WidgetSlotOp::ATTACH));
        quick_use(&mut harness);
        harness.sent();

        let rsp: SetWidgetSlotRsp = harness.request(slot(WidgetSlotOp::DETACH));

        assert_eq!(rsp.retcode, 0);
        let detach = WidgetEffect::DetachAbility {
            group: TOGGLE_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!(harness.effects(), [detach]);
        assert!(changes(&mut harness).is_empty());
        assert!(harness.state().attached_groups.is_empty());
    }

    #[test]
    fn an_avatar_change_takes_the_group_off_unless_the_trigger_owns_it() {
        let mut harness = Harness::new();
        harness.give(TOGGLE, 1);
        harness.give(BOMB, 1);
        harness.slot(TOGGLE);
        quick_use(&mut harness);
        harness.sent();

        let toggle = on_avatar_changed(&mut harness.world, harness.player);
        let told = changes(&mut harness);
        harness.slot(BOMB);
        quick_use(&mut harness);
        let bomb = on_avatar_changed(&mut harness.world, harness.player);

        let detach = WidgetEffect::DetachAbility {
            group: TOGGLE_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!((toggle, told), (Some(detach), vec![false]));
        assert_eq!(bomb, None);
        assert!(harness.state().attached_groups.contains(&BOMB));
    }

    fn lose(harness: &mut Harness, material: ItemId) {
        let line = ItemCount {
            item: material,
            count: 1,
        };
        let cost = Cost(vec![line]);
        let reason = ActionReasonType::PLAYER_USE_ITEM;
        let token = item::check_cost(&harness.world, harness.player, &cost, reason).unwrap();
        item::pay(&mut harness.world, token);
        harness.settle();
    }

    #[test]
    fn taking_off_drops_an_attached_group_and_tells_the_client_either_way() {
        let mut harness = Harness::new();
        harness.give(TOGGLE, 1);
        harness.slot(TOGGLE);
        quick_use(&mut harness);
        harness.sent();

        let on = take_off(&mut harness.world, harness.player);
        let first = changes(&mut harness);
        let off = take_off(&mut harness.world, harness.player);
        let second = changes(&mut harness);

        let detach = WidgetEffect::DetachAbility {
            group: TOGGLE_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!((on, off), (Some(detach), None));
        assert_eq!((first, second), (vec![false], vec![false]));
    }

    #[test]
    fn losing_a_widget_that_waits_for_its_trigger_starts_its_group_and_takes_it_off() {
        let mut harness = Harness::new();
        harness.give(BOMB, 2);
        harness.slot(BOMB);
        quick_use(&mut harness);
        harness.sent();

        lose(&mut harness, BOMB);

        let started = harness.sent_of::<WidgetCoolDownNotify>();
        assert_eq!(started[0].group_cool_down_data_list[0].id, 18);
        let detach = WidgetEffect::DetachAbility {
            group: "Bomb_Test".to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!(harness.effects(), [detach]);
        assert!(harness.state().attached_groups.is_empty());
    }

    #[test]
    fn losing_the_last_consumed_widget_adds_its_first_group_and_detaches_the_avatar_slot() {
        let mut harness = Harness::new();
        harness.give(CAPTURE_NET, 1);
        harness.give(TOGGLE, 1);
        harness.slot(CAPTURE_NET);

        lose(&mut harness, TOGGLE);
        let other = harness.effects();
        lose(&mut harness, CAPTURE_NET);

        assert!(other.is_empty());
        let attach = WidgetEffect::AttachAbility {
            group: CAPTURE_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!(harness.effects(), [attach]);
        let notify = harness.sent_of::<WidgetSlotChangeNotify>();
        let slot = notify[0].slot.clone().unwrap();
        assert_eq!(notify[0].op, WidgetSlotOp::DETACH);
        assert_eq!(
            (slot.tag, slot.material_id),
            (WidgetSlotTag::ATTACH_AVATAR, 0)
        );
        assert_eq!(harness.slots().quick_use, Some(CAPTURE_NET));
    }

    #[test]
    fn a_shared_cooldown_arms_the_capture_skill_and_answers_the_group() {
        const PLAYER_TIME_MS: u64 = 771_000_000;
        let mut harness = Harness::new();
        harness.give(CAPTURE_NET, 1);
        harness.slot(CAPTURE_NET);
        let clock = PausableClock::new(PLAYER_TIME_MS, NOW);
        harness.world.entity_mut(harness.player).insert(clock);
        let req = extra_cd(CAPTURE_NET, CAPTURE_SHARED_GROUP);

        let armed: WidgetUpdateExtraCDRsp = harness.request(req.clone());
        let again: WidgetUpdateExtraCDRsp = harness.request(req);

        assert_eq!(armed.retcode, 0);
        let data = armed.cool_data.unwrap();
        assert_eq!(
            (data.id, data.cool_down_time, data.is_success),
            (CAPTURE_SHARED_GROUP, PLAYER_TIME_MS + 3_000, true)
        );
        assert!(harness.state().capture_skill.contains(&CAPTURE_NET));
        assert_eq!(again.retcode, Retcode::ITEM_IN_COOLDOWN.0);
        assert_eq!(again.cool_data, Some(data));
        assert_eq!(again.cd_group, CAPTURE_SHARED_GROUP);
    }

    #[test]
    fn an_extra_cooldown_needs_the_slotted_widget_its_shared_group_and_the_skill_type() {
        let mut harness = Harness::new();
        harness.give(CAPTURE_NET, 1);
        let unslotted: WidgetUpdateExtraCDRsp =
            harness.request(extra_cd(CAPTURE_NET, CAPTURE_SHARED_GROUP));
        harness.slot(CAPTURE_NET);
        let other_widget = extra_cd(TOGGLE, CAPTURE_SHARED_GROUP);
        let own_group = extra_cd(CAPTURE_NET, 22);
        let untyped = WidgetUpdateExtraCDReq {
            extra_cd_type: WidgetExtraCdType::NONE,
            ..extra_cd(CAPTURE_NET, CAPTURE_SHARED_GROUP)
        };

        let refused = [other_widget, own_group, untyped].map(|req| {
            let rsp: WidgetUpdateExtraCDRsp = harness.request(req);
            (rsp.retcode, rsp.cool_data)
        });

        assert_eq!(unslotted.retcode, Retcode::WIDGET_NOT_SET_QUICK_USE.0);
        let failed = (Retcode::FAIL.0, None);
        assert!(
            refused.iter().all(|answer| *answer == failed),
            "{refused:?}"
        );
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
        assert!(harness.state().capture_skill.is_empty());
    }

    #[test]
    fn a_shared_group_on_a_widget_that_is_no_capture_widget_starts_but_fails() {
        let mut harness = Harness::new();
        harness.give(TOGGLE, 1);
        harness.slot(TOGGLE);

        let rsp: WidgetUpdateExtraCDRsp = harness.request(extra_cd(TOGGLE, TOGGLE_SHARED_GROUP));

        assert_eq!((rsp.retcode, rsp.cool_data), (Retcode::FAIL.0, None));
        let started = harness.sent_of::<WidgetCoolDownNotify>();
        assert_eq!(
            started[0].group_cool_down_data_list[0].id,
            TOGGLE_SHARED_GROUP
        );
        assert!(harness.state().capture_skill.is_empty());
    }
}
