//! `WidgetSlots`: the quick-use and attach-avatar slots and the 7.2 quick slot wheel.

pub mod active;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_proto::game::{
    SetWidgetSlotReq, WidgetSlotChangeNotify, WidgetSlotData, WidgetSlotOp, WidgetSlotTag,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemId, Retcode, Uid};

use crate::config::{SlotTag, WidgetConfig};
use crate::kind::WidgetKind;
use crate::state::WidgetState;
use crate::use_plan::WidgetEffect;
use crate::widgets::{attach_group, light_stone, weather_wizard};
use crate::{ApplyWidgetEffect, LightStoneSlotChanged, WidgetSlotsChanged, send_to};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct WidgetSlots {
    pub quick_use: Option<ItemId>,
    pub attach_avatar: Option<ItemId>,
    pub quick_list: Vec<ItemId>,
    /// The obfuscated second field of the 7.2 quick slot list, kept as sent.
    pub quick_list_extra: u32,
}

impl WidgetSlots {
    pub fn get(&self, tag: SlotTag) -> Option<ItemId> {
        match tag {
            SlotTag::QuickUse => self.quick_use,
            SlotTag::AttachAvatar => self.attach_avatar,
        }
    }

    fn slot_mut(&mut self, tag: SlotTag) -> &mut Option<ItemId> {
        match tag {
            SlotTag::QuickUse => &mut self.quick_use,
            SlotTag::AttachAvatar => &mut self.attach_avatar,
        }
    }
}

/// One `WidgetSlotChangeNotify`, `material` being the widget that took or left the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotChange {
    pub tag: SlotTag,
    pub op: WidgetSlotOp,
    pub material: ItemId,
}

/// Checks a material can be slotted as a widget, returning its config.
pub fn check_usable(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    material: ItemId,
) -> Result<WidgetConfig, Retcode> {
    if material.0 == 0 {
        return Err(Retcode::FAIL);
    }

    if data.item().materials.get(material).is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    if item::count(world, player, material) == 0 {
        return Err(Retcode::ITEM_COUNT_IS_ZERO);
    }

    let config = WidgetConfig::find(data, material).ok_or(Retcode::INVALID_QUICK_USE_WIDGET)?;
    if !active::is_active(world, player, data, material) {
        return Err(Retcode::WIDGET_NOT_ACTIVE);
    }

    Ok(config)
}

/// The config's own tags decide the slots, whatever `tag_list` says.
pub fn set_slot(
    slots: &mut WidgetSlots,
    data: &ResourcePack,
    config: &WidgetConfig,
    op: WidgetSlotOp,
) -> Vec<SlotChange> {
    let mut changes = Vec::new();
    for &tag in &config.slots {
        if op == WidgetSlotOp::DETACH {
            clear(slots, tag, &mut changes);
            continue;
        }

        if let Some(held) = slots.get(tag) {
            let held_tags = WidgetConfig::find(data, held).map_or(vec![tag], |held| held.slots);
            for held_tag in held_tags {
                clear(slots, held_tag, &mut changes);
            }
        }
        *slots.slot_mut(tag) = Some(config.material);
        changes.push(SlotChange {
            tag,
            op: WidgetSlotOp::ATTACH,
            material: config.material,
        });
    }

    changes
}

/// An empty slot clears silently.
fn clear(slots: &mut WidgetSlots, tag: SlotTag, changes: &mut Vec<SlotChange>) {
    if let Some(material) = slots.slot_mut(tag).take() {
        changes.push(SlotChange { tag, op: WidgetSlotOp::DETACH, material });
    }
}

/// `SetWidgetSlotReq`: a detach skips the use checks, an attach also passes on `WIDGET_NOT_ACTIVE`.
pub fn set_slot_req(world: &mut World, player: Entity, req: &SetWidgetSlotReq) -> Retcode {
    let data = world.resource::<GameData>().0.clone();
    let material = ItemId(req.material_id);
    let Some(config) = WidgetConfig::find(&data, material) else {
        return Retcode::FAIL;
    };

    if req.op != WidgetSlotOp::DETACH {
        match check_usable(world, player, &data, material) {
            Ok(_) | Err(Retcode::WIDGET_NOT_ACTIVE) => {}
            Err(retcode) => return retcode,
        }
    }

    let mut entity = world.entity_mut(player);
    let mut slots = entity.entry::<WidgetSlots>().or_default().get().clone();
    let changes = set_slot(&mut slots, &data, &config, req.op);
    // Order per tag: occupy, check, notify; a two-slot widget flips between its notifies.
    for &change in &changes {
        if let Some(mut slots) = world.get_mut::<WidgetSlots>(player) {
            let attached = change.op == WidgetSlotOp::ATTACH;
            *slots.slot_mut(change.tag) = attached.then_some(change.material);
        }

        active::arm(world, player);

        let is_active = active::shown_active(world, player, &data, change.material);
        send_to(world, player, change_notify(change, is_active));
    }

    let after = slot_list(world, player, &data);

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Retcode::SUCC;
    };

    for change in changes {
        let effect =
            ability_effect(&data, change).or_else(|| take_off(world, player, &data, change));
        let slotted = change.tag == SlotTag::AttachAvatar && change.op == WidgetSlotOp::ATTACH;
        let level = slotted.then(|| weather_wizard::refresh(world, player));
        for effect in [effect, level.flatten()].into_iter().flatten() {
            request(world, ApplyWidgetEffect { uid, effect });
        }

        if let Some(changed) = light_stone_change(&data, uid, change) {
            emit(world, changed);
        }
    }

    emit(world, WidgetSlotsChanged { uid, slots: after });

    Retcode::SUCC
}

/// Login of the generator, feather and trigger: world-ability's groups start empty.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let slots = world
        .get::<WidgetSlots>(player)
        .cloned()
        .unwrap_or_default();
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    for tag in [SlotTag::QuickUse, SlotTag::AttachAvatar] {
        let Some(material) = slots.get(tag) else {
            continue;
        };

        let change = SlotChange { tag, op: WidgetSlotOp::ATTACH, material };
        let effect = ability_effect(&data, change).or_else(|| light_stone_on_login(&data, change));
        if let Some(effect) = effect {
            request(world, ApplyWidgetEffect { uid, effect });
        }
    }

    for effect in background_effects(world, player, &data) {
        request(world, ApplyWidgetEffect { uid, effect });
    }
}

/// The groups of the background widgets left on.
fn background_effects(world: &World, player: Entity, data: &ResourcePack) -> Vec<WidgetEffect> {
    let Some(state) = world.get::<WidgetState>(player) else {
        return Vec::new();
    };
    let configs = state
        .backgrounds
        .iter()
        .filter_map(|&material| WidgetConfig::find(data, material));

    configs
        .filter_map(|config| {
            Some(WidgetEffect::AttachAbility {
                group: config.ability_group?,
                scope: config.ability_scope,
            })
        })
        .collect()
}

/// The light stone going on or off the action panel, for the seam to finish.
fn light_stone_change(
    data: &ResourcePack,
    uid: Uid,
    change: SlotChange,
) -> Option<LightStoneSlotChanged> {
    let config = WidgetConfig::find(data, change.material)?;
    if change.tag != SlotTag::QuickUse || config.kind != Some(WidgetKind::LightStone) {
        return None;
    }

    Some(LightStoneSlotChanged {
        uid,
        material: change.material,
        slotted: change.op == WidgetSlotOp::ATTACH,
    })
}

/// The light stone's login adds its group whenever it is slotted, play or not.
fn light_stone_on_login(data: &ResourcePack, change: SlotChange) -> Option<WidgetEffect> {
    let config = WidgetConfig::find(data, change.material)?;
    if change.tag != SlotTag::QuickUse || config.kind != Some(WidgetKind::LightStone) {
        return None;
    }

    light_stone::group_effect(&config, true, true)
}

/// Generator and weather wizard groups ride the avatar slot, feather and trigger quick use.
fn ability_effect(data: &ResourcePack, change: SlotChange) -> Option<WidgetEffect> {
    let config = WidgetConfig::find(data, change.material)?;
    let rides_the_slot = match change.tag {
        SlotTag::AttachAvatar => matches!(
            config.kind,
            Some(WidgetKind::AbilityGroupGenerator | WidgetKind::WeatherWizard)
        ),
        // The quick hit tree and crystal toy extend the attach ability trigger.
        SlotTag::QuickUse => matches!(
            config.kind,
            Some(
                WidgetKind::ThunderBirdFeather
                    | WidgetKind::UseAttachAbilityTrigger
                    | WidgetKind::QuickHitTree
                    | WidgetKind::ToyCrystal
                    | WidgetKind::Sorush
            )
        ),
    };

    if !rides_the_slot {
        return None;
    }

    let (group, scope) = (config.ability_group?, config.ability_scope);
    if change.op == WidgetSlotOp::DETACH {
        return Some(WidgetEffect::DetachAbility { group, scope });
    }

    Some(WidgetEffect::AttachAbility { group, scope })
}

/// An attach ability group widget leaving quick use takes its toggled group with it.
fn take_off(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    change: SlotChange,
) -> Option<WidgetEffect> {
    if change.tag != SlotTag::QuickUse || change.op != WidgetSlotOp::DETACH {
        return None;
    }
    let config = WidgetConfig::find(data, change.material)?;

    attach_group::clear(world, player, &config)
}

/// The slot change notify, `is_active` being the attached widget's.
///
/// A detach sends material 0, active.
pub(crate) fn change_notify(change: SlotChange, is_active: bool) -> WidgetSlotChangeNotify {
    let (material, is_active) = match change.op {
        WidgetSlotOp::DETACH => (ItemId(0), true),
        _ => (change.material, is_active),
    };
    let slot = WidgetSlotData {
        tag: tag_to_client(change.tag),
        material_id: material.0,
        is_active,
        ..WidgetSlotData::default()
    };
    WidgetSlotChangeNotify {
        slot: Some(slot),
        op: change.op,
        ..WidgetSlotChangeNotify::default()
    }
}

pub(crate) fn tag_to_client(tag: SlotTag) -> WidgetSlotTag {
    match tag {
        SlotTag::QuickUse => WidgetSlotTag::QUICK_USE,
        SlotTag::AttachAvatar => WidgetSlotTag::ATTACH_AVATAR,
    }
}

/// Quick use, then attach avatar, an empty one as material 0, inactive.
pub fn slot_list(world: &World, player: Entity, data: &ResourcePack) -> Vec<WidgetSlotData> {
    let slots = world.get::<WidgetSlots>(player);
    let slot = |tag: SlotTag| {
        let material = slots.and_then(|slots| slots.get(tag));
        WidgetSlotData {
            tag: tag_to_client(tag),
            material_id: material.map_or(0, |material| material.0),
            is_active: material
                .is_some_and(|material| active::shown_active(world, player, data, material)),
            ..WidgetSlotData::default()
        }
    };

    vec![slot(SlotTag::QuickUse), slot(SlotTag::AttachAvatar)]
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{GetWidgetSlotReq, GetWidgetSlotRsp};
    use open_shen_types::SceneId;

    use super::*;
    use crate::config::AbilityScope;
    use crate::slot::active::{WidgetPlace, WidgetPlaceRead};
    use crate::testing::*;
    use crate::use_plan::WidgetEffect;

    fn req(material: ItemId, op: WidgetSlotOp) -> SetWidgetSlotReq {
        SetWidgetSlotReq {
            material_id: material.0,
            op,
            tag_list: vec![WidgetSlotTag::ATTACH_AVATAR],
            ..SetWidgetSlotReq::default()
        }
    }

    #[test]
    fn setting_quick_use_needs_an_owned_widget_with_a_config() {
        let mut harness = Harness::new();

        let unowned = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BUILDER, WidgetSlotOp::ATTACH),
        );
        harness.give(BUILDER, 1);
        let owned = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BUILDER, WidgetSlotOp::ATTACH),
        );
        let no_row = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(PLAIN, WidgetSlotOp::ATTACH),
        );

        assert_eq!(unowned, Retcode::ITEM_COUNT_IS_ZERO);
        assert_eq!(owned, Retcode::SUCC);
        assert_eq!(no_row, Retcode::FAIL);
        assert_eq!(harness.slots().quick_use, Some(BUILDER));
        assert_eq!(harness.slots().attach_avatar, None);

        let notify = harness.sent_of::<WidgetSlotChangeNotify>();
        let slot = notify[0].slot.clone().unwrap();

        assert_eq!((notify.len(), notify[0].op), (1, WidgetSlotOp::ATTACH));
        assert_eq!(
            (slot.tag, slot.material_id),
            (WidgetSlotTag::QUICK_USE, BUILDER.0)
        );
    }

    #[test]
    fn an_activity_widget_still_takes_its_slot() {
        let mut harness = Harness::new();
        harness.give(RING, 1);

        let set = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(RING, WidgetSlotOp::ATTACH),
        );

        assert_eq!(set, Retcode::SUCC);
        assert_eq!(harness.slots().quick_use, Some(RING));
    }

    #[test]
    fn an_activity_widget_is_usable_only_where_its_active_row_says() {
        let mut harness = Harness::new();
        harness.give(CRYSTAL, 1);
        let data = harness.world.resource::<GameData>().0.clone();
        let usable = |harness: &Harness| {
            check_usable(&harness.world, harness.player, &data, CRYSTAL).map(|_| ())
        };

        let placeless = usable(&harness);
        harness.world.insert_resource(WidgetPlaceRead(|_, _| {
            Some(WidgetPlace {
                own_scene: true,
                scene: CRYSTAL_SCENE,
                ..WidgetPlace::default()
            })
        }));

        let in_scene = usable(&harness);
        harness.world.insert_resource(WidgetPlaceRead(|_, _| {
            Some(WidgetPlace {
                own_scene: true,
                scene: SceneId(3),
                ..WidgetPlace::default()
            })
        }));

        let elsewhere = usable(&harness);

        assert_eq!(placeless, Err(Retcode::WIDGET_NOT_ACTIVE));
        assert_eq!(in_scene, Ok(()));
        assert_eq!(elsewhere, Err(Retcode::WIDGET_NOT_ACTIVE));
    }

    #[test]
    fn an_inactive_activity_widget_still_takes_its_slot() {
        let mut harness = Harness::new();
        harness.give(CRYSTAL, 1);

        let set = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(CRYSTAL, WidgetSlotOp::ATTACH),
        );

        assert_eq!(set, Retcode::SUCC);
        assert_eq!(harness.slots().quick_use, Some(CRYSTAL));
    }

    #[test]
    fn a_widget_with_no_known_kind_still_takes_its_slot() {
        let mut harness = Harness::new();
        harness.give(UNRESOLVED, 1);

        let set = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(UNRESOLVED, WidgetSlotOp::ATTACH),
        );

        assert_eq!(set, Retcode::SUCC);
        assert_eq!(harness.slots().quick_use, Some(UNRESOLVED));
        assert!(harness.effects().is_empty());
    }

    #[test]
    fn a_second_attach_avatar_widget_replaces_the_first_and_its_other_slot() {
        let mut harness = Harness::new();
        harness.give(BOTH_SLOTS, 1);
        harness.give(SEELIE, 1);
        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BOTH_SLOTS, WidgetSlotOp::ATTACH),
        );
        harness.sent();

        let set = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(SEELIE, WidgetSlotOp::ATTACH),
        );

        assert_eq!(set, Retcode::SUCC);
        assert_eq!(harness.slots().attach_avatar, Some(SEELIE));
        assert_eq!(harness.slots().quick_use, None);
        let ops: Vec<_> = harness
            .sent_of::<WidgetSlotChangeNotify>()
            .into_iter()
            .map(|notify| (notify.op, notify.slot.unwrap().tag))
            .collect();
        assert_eq!(
            ops,
            [
                (WidgetSlotOp::DETACH, WidgetSlotTag::QUICK_USE),
                (WidgetSlotOp::DETACH, WidgetSlotTag::ATTACH_AVATAR),
                (WidgetSlotOp::ATTACH, WidgetSlotTag::ATTACH_AVATAR),
            ]
        );
    }

    #[test]
    fn the_attach_avatar_slot_adds_and_removes_its_ability_group() {
        let mut harness = Harness::new();
        harness.give(SEELIE, 1);
        harness.give(BOTH_SLOTS, 1);
        harness.give(WEATHER_WIZARD, 1);
        let mut set = |material, op| {
            set_slot_req(&mut harness.world, harness.player, &req(material, op));
        };

        set(SEELIE, WidgetSlotOp::ATTACH);
        set(BOTH_SLOTS, WidgetSlotOp::ATTACH);
        set(WEATHER_WIZARD, WidgetSlotOp::ATTACH);
        set(WEATHER_WIZARD, WidgetSlotOp::DETACH);

        let scope = AbilityScope::Team;
        let attach = |group: &str| WidgetEffect::AttachAbility { group: group.to_owned(), scope };
        let detach = |group: &str| WidgetEffect::DetachAbility { group: group.to_owned(), scope };
        assert_eq!(
            harness.effects(),
            [
                attach(SEELIE_ABILITY),
                detach(SEELIE_ABILITY),
                attach(BOTH_SLOTS_ABILITY),
                detach(BOTH_SLOTS_ABILITY),
                attach(WEATHER_WIZARD_ABILITY),
                detach(WEATHER_WIZARD_ABILITY),
            ]
        );

        let detached = harness.sent_of::<WidgetSlotChangeNotify>();
        let last = detached.last().unwrap();
        assert_eq!(
            (last.op, last.slot.clone().unwrap().material_id),
            (WidgetSlotOp::DETACH, 0)
        );
    }

    #[test]
    fn slotting_sorush_gives_the_team_her_group_once() {
        let mut harness = Harness::new();
        harness.give(SORUSH, 1);

        for op in [WidgetSlotOp::ATTACH, WidgetSlotOp::DETACH] {
            set_slot_req(&mut harness.world, harness.player, &req(SORUSH, op));
        }

        let (group, scope) = (SORUSH_ABILITY.to_owned(), AbilityScope::Team);
        assert_eq!(
            harness.effects(),
            [
                WidgetEffect::AttachAbility { group: group.clone(), scope },
                WidgetEffect::DetachAbility { group, scope },
            ]
        );
    }

    #[test]
    fn a_slotted_generator_gets_its_group_back_when_the_player_spawns() {
        let mut harness = Harness::new();
        let slots = WidgetSlots {
            quick_use: Some(BOTH_SLOTS),
            attach_avatar: Some(SEELIE),
            ..WidgetSlots::default()
        };

        harness.world.entity_mut(harness.player).insert(slots);

        harness.spawned();

        let attach = WidgetEffect::AttachAbility {
            group: SEELIE_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };

        assert_eq!(harness.effects(), [attach]);
    }

    #[test]
    fn a_slotted_feather_gets_its_group_back_with_the_seelie_when_the_player_spawns() {
        let mut harness = Harness::new();
        let slots = WidgetSlots {
            quick_use: Some(FEATHER),
            attach_avatar: Some(SEELIE),
            ..WidgetSlots::default()
        };

        harness.world.entity_mut(harness.player).insert(slots);

        harness.spawned();

        let feather = WidgetEffect::AttachAbility {
            group: FEATHER_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };

        let seelie = WidgetEffect::AttachAbility {
            group: SEELIE_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };

        assert_eq!(harness.effects(), [feather, seelie]);
    }

    #[test]
    fn a_background_widget_left_on_gets_its_group_back_when_the_player_spawns() {
        let mut harness = Harness::new();
        let state = WidgetState {
            backgrounds: [BACKGROUND].into(),
            ..WidgetState::default()
        };
        harness.world.entity_mut(harness.player).insert(state);

        harness.spawned();

        let attach = WidgetEffect::AttachAbility {
            group: BACKGROUND_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };
        assert_eq!(harness.effects(), [attach]);
    }

    #[test]
    fn a_slotted_light_stone_gets_its_group_back_when_the_player_spawns() {
        let mut harness = Harness::new();
        harness.slot(LIGHT_STONE);

        harness.spawned();

        let attach = WidgetEffect::AttachAbility {
            group: LIGHT_STONE_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };

        assert_eq!(harness.effects(), [attach]);
    }

    #[test]
    fn the_light_stone_entering_or_leaving_quick_use_tells_the_seam() {
        let mut harness = Harness::new();
        harness.give(LIGHT_STONE, 1);
        harness.give(FEATHER, 1);
        let mut set = |material, op| {
            set_slot_req(&mut harness.world, harness.player, &req(material, op));
        };

        set(LIGHT_STONE, WidgetSlotOp::ATTACH);
        set(FEATHER, WidgetSlotOp::ATTACH);
        set(LIGHT_STONE, WidgetSlotOp::ATTACH);
        set(LIGHT_STONE, WidgetSlotOp::DETACH);

        assert_eq!(
            harness.light_stone_slots(),
            [
                (LIGHT_STONE, true),
                (LIGHT_STONE, false),
                (LIGHT_STONE, true),
                (LIGHT_STONE, false)
            ]
        );
        assert!(!harness.effects().iter().any(|effect| matches!(
            effect,
            WidgetEffect::AttachAbility { group, .. } if group == LIGHT_STONE_ABILITY
        )));
    }

    #[test]
    fn a_feather_or_trigger_carries_its_ability_group_in_quick_use() {
        let mut harness = Harness::new();
        harness.give(FEATHER, 1);
        harness.give(TRIGGER, 1);
        let mut set = |material, op| {
            set_slot_req(&mut harness.world, harness.player, &req(material, op));
        };

        set(FEATHER, WidgetSlotOp::ATTACH);
        set(TRIGGER, WidgetSlotOp::ATTACH);
        set(TRIGGER, WidgetSlotOp::DETACH);

        let effect = |attach, group: &str, scope| match attach {
            true => WidgetEffect::AttachAbility { group: group.to_owned(), scope },
            false => WidgetEffect::DetachAbility { group: group.to_owned(), scope },
        };

        let (team, none) = (AbilityScope::Team, AbilityScope::NoneFilter);
        assert_eq!(
            harness.effects(),
            [
                effect(true, FEATHER_ABILITY, team),
                effect(false, FEATHER_ABILITY, team),
                effect(true, TRIGGER_ABILITY, none),
                effect(false, TRIGGER_ABILITY, none),
            ]
        );
    }

    #[test]
    fn a_quick_hit_tree_carries_its_ability_group_in_quick_use() {
        let mut harness = Harness::new();
        harness.give(HIT_TREE, 1);

        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(HIT_TREE, WidgetSlotOp::ATTACH),
        );

        let attach = WidgetEffect::AttachAbility {
            group: HIT_TREE_ABILITY.to_owned(),
            scope: AbilityScope::NoneFilter,
        };

        assert_eq!(harness.effects(), [attach]);
    }

    #[test]
    fn a_crystal_toy_carries_its_ability_group_in_quick_use() {
        let mut harness = Harness::new();
        harness.give(CRYSTAL, 1);

        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(CRYSTAL, WidgetSlotOp::ATTACH),
        );
        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(CRYSTAL, WidgetSlotOp::DETACH),
        );

        let group = CRYSTAL_ABILITY.to_owned();
        let scope = AbilityScope::Team;
        let attach = WidgetEffect::AttachAbility { group: group.clone(), scope };
        assert_eq!(
            harness.effects(),
            [attach, WidgetEffect::DetachAbility { group, scope }]
        );
    }

    #[test]
    fn detaching_clears_the_slot_and_an_empty_slot_detaches_silently() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 1);
        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BUILDER, WidgetSlotOp::ATTACH),
        );
        harness.sent();

        let first = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BUILDER, WidgetSlotOp::DETACH),
        );
        let second = set_slot_req(
            &mut harness.world,
            harness.player,
            &req(BUILDER, WidgetSlotOp::DETACH),
        );

        assert_eq!((first, second), (Retcode::SUCC, Retcode::SUCC));
        assert_eq!(harness.slots().quick_use, None);
        assert_eq!(harness.sent_of::<WidgetSlotChangeNotify>().len(), 1);
    }

    #[test]
    fn the_slot_list_names_both_slots_in_order() {
        let mut harness = Harness::new();
        harness.give(SEELIE, 1);
        set_slot_req(
            &mut harness.world,
            harness.player,
            &req(SEELIE, WidgetSlotOp::ATTACH),
        );

        let rsp: GetWidgetSlotRsp = harness.request(GetWidgetSlotReq::default());

        let listed: Vec<_> = rsp
            .slot_list
            .iter()
            .map(|slot| (slot.tag, slot.material_id, slot.is_active))
            .collect();
        assert_eq!(
            listed,
            [
                (WidgetSlotTag::QUICK_USE, 0, false),
                (WidgetSlotTag::ATTACH_AVATAR, SEELIE.0, true),
            ]
        );
    }
}
