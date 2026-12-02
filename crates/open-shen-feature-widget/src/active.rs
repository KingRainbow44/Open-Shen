//! Official `WidgetBase::checkIsWidgetActive`: where an activity widget may be used.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{WidgetActiveChangeNotify, WidgetSlotData};
use open_shen_resources::{ResourcePack, WidgetActive, WidgetBusinessType};
use open_shen_types::{ConfigId, GroupId, ItemId, SceneId};
use tracing::warn;

use crate::config::WidgetConfig;
use crate::send_to;
use crate::slot::{WidgetSlots, tag_to_client};

/// Official `startS(1)`: how often a slotted activity widget is checked.
pub const CHECK_PERIOD: Duration = Duration::from_secs(1);

/// The player's place as `checkIsWidgetActive` reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WidgetPlace {
    /// The scene's owner is the player.
    pub own_scene: bool,
    pub scene: SceneId,
    /// Official `getCurCityId`: 0 outside any city.
    pub city: u32,
    pub started_galleries: BTreeSet<u32>,
    /// The regions holding the current avatar, as group and config.
    pub regions: BTreeSet<(GroupId, ConfigId)>,
}

/// The seam installs the world's read; until then no player has a place.
#[derive(Resource, Clone, Copy)]
pub struct WidgetPlaceRead(pub fn(&World, Entity) -> Option<WidgetPlace>);

impl Default for WidgetPlaceRead {
    fn default() -> Self {
        Self(|_, _| None)
    }
}

/// A resident widget always is; an activity one needs its active row and a matching place.
pub fn is_active(world: &World, player: Entity, data: &ResourcePack, material: ItemId) -> bool {
    let Some(row) = data.widget().widget(material) else {
        return false;
    };
    if row.business_type == WidgetBusinessType::Resident {
        return true;
    }

    let read = world
        .get_resource::<WidgetPlaceRead>()
        .copied()
        .unwrap_or_default();
    let place = (read.0)(world, player);
    let active = data.widget().active(material);
    active
        .zip(place.as_ref())
        .is_some_and(|(active, place)| place_matches(active, place))
}

/// Runtime only, official `is_check_active_`: the slotted activity widgets last found active.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct ActiveChecks {
    timer: Option<TimerId>,
    active: BTreeSet<ItemId>,
}

/// Official `isActive`: a resident widget always is, an activity one as its last check found.
pub fn shown_active(world: &World, player: Entity, data: &ResourcePack, material: ItemId) -> bool {
    let Some(row) = data.widget().widget(material) else {
        return false;
    };

    row.business_type == WidgetBusinessType::Resident
        || world
            .get::<ActiveChecks>(player)
            .is_some_and(|checks| checks.active.contains(&material))
}

/// Official `setCheckActive`: keeps the check's answer, true when it flipped.
pub fn record(active: &mut BTreeSet<ItemId>, material: ItemId, is_active: bool) -> bool {
    if is_active {
        active.insert(material)
    } else {
        active.remove(&material)
    }
}

/// Official `setOccupied` and `onLogin`: slotted activity widgets are checked now and each second.
pub(crate) fn arm(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let checked = checked_widgets(world, player, &data);

    let mut entity = world.entity_mut(player);
    let mut checks = entity.entry::<ActiveChecks>().or_default().into_mut();
    checks.active.retain(|material| checked.contains(material));
    let old = checks.timer.take();
    if let Some(old) = old {
        cancel(world, old);
    }
    if checked.is_empty() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: CHECK_PERIOD,
        repeat: Repeat::Every(CHECK_PERIOD),
        owner: player,
        callback: check_fired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            if let Some(mut checks) = world.get_mut::<ActiveChecks>(player) {
                checks.timer = Some(id);
            }
        }
        Err(error) => warn!("widget active check timer not scheduled: {error}"),
    }

    check(world, player);
}

fn check_fired(world: &mut World, fired: Fired) {
    check(world, fired.owner);
}

/// Official `onCheckActiveTimer` over every slotted activity widget.
fn check(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    for material in checked_widgets(world, player, &data) {
        let is_active = is_active(world, player, &data, material);
        let flipped = world
            .get_mut::<ActiveChecks>(player)
            .is_some_and(|mut checks| record(&mut checks.active, material, is_active));
        if !flipped {
            continue;
        }

        let Some(config) = WidgetConfig::find(&data, material) else {
            continue;
        };
        let widget_data_list = config
            .slots
            .iter()
            .map(|&tag| WidgetSlotData {
                tag: tag_to_client(tag),
                material_id: material.0,
                is_active,
                ..WidgetSlotData::default()
            })
            .collect();
        let notify = WidgetActiveChangeNotify {
            widget_data_list,
            ..WidgetActiveChangeNotify::default()
        };
        send_to(world, player, notify);
    }
}

/// Official `isAllSlotsOccupied && isActivityType`: the widgets the timer checks.
fn checked_widgets(world: &World, player: Entity, data: &ResourcePack) -> BTreeSet<ItemId> {
    let Some(slots) = world.get::<WidgetSlots>(player) else {
        return BTreeSet::new();
    };
    let slotted = [slots.quick_use, slots.attach_avatar].into_iter().flatten();
    let is_activity = |material| {
        data.widget()
            .widget(material)
            .is_some_and(|row| row.business_type == WidgetBusinessType::Activity)
    };
    let fills_its_slots = |material| {
        WidgetConfig::find(data, material).is_some_and(|config| {
            config
                .slots
                .iter()
                .all(|&tag| slots.get(tag) == Some(material))
        })
    };

    slotted
        .filter(|&material| is_activity(material) && fills_its_slots(material))
        .collect()
}

/// A guest needs the guest flag, then any started gallery, region, scene or city of the row.
fn place_matches(active: &WidgetActive, place: &WidgetPlace) -> bool {
    if !place.own_scene && !active.guest_can_activate {
        return false;
    }

    !active.galleries.is_disjoint(&place.started_galleries)
        || !active.regions.is_disjoint(&place.regions)
        || active.scenes.contains(&place.scene)
        || active.cities.contains(&place.city)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{GetWidgetSlotReq, GetWidgetSlotRsp, WidgetSlotTag};
    use open_shen_proto::game::{SetWidgetSlotReq, WidgetSlotChangeNotify, WidgetSlotOp};

    use super::*;
    use crate::slot::set_slot_req;
    use crate::testing::{BOTH_SLOTS_CRYSTAL, CRYSTAL, CRYSTAL_SCENE, Harness};

    const GALLERY: u32 = 28019;
    const REGION: (GroupId, ConfigId) = (GroupId(133315035), ConfigId(35001));
    const SCENE: SceneId = SceneId(7);
    const CITY: u32 = 4;

    fn active() -> WidgetActive {
        WidgetActive {
            guest_can_activate: false,
            galleries: BTreeSet::from([GALLERY]),
            regions: BTreeSet::from([REGION]),
            scenes: BTreeSet::from([SCENE]),
            cities: BTreeSet::from([CITY]),
        }
    }

    fn elsewhere() -> WidgetPlace {
        WidgetPlace {
            own_scene: true,
            scene: SceneId(3),
            city: 1,
            started_galleries: BTreeSet::from([1]),
            regions: BTreeSet::from([(GroupId(133315035), ConfigId(35002))]),
        }
    }

    #[test]
    fn any_listed_gallery_region_scene_or_city_makes_the_widget_active() {
        let active = active();
        let started = WidgetPlace {
            started_galleries: BTreeSet::from([1, GALLERY]),
            ..elsewhere()
        };
        let in_region = WidgetPlace {
            regions: BTreeSet::from([REGION]),
            ..elsewhere()
        };
        let in_scene = WidgetPlace {
            scene: SCENE,
            ..elsewhere()
        };
        let in_city = WidgetPlace {
            city: CITY,
            ..elsewhere()
        };

        for place in [started, in_region, in_scene, in_city] {
            assert!(place_matches(&active, &place), "{place:?}");
        }
        assert!(!place_matches(&active, &elsewhere()));
    }

    #[test]
    fn a_guest_matches_only_when_the_row_lets_guests_activate() {
        let guest = WidgetPlace {
            own_scene: false,
            scene: SCENE,
            ..elsewhere()
        };
        let open = WidgetActive {
            guest_can_activate: true,
            ..active()
        };

        assert!(!place_matches(&active(), &guest));
        assert!(place_matches(&open, &guest));
    }

    #[test]
    fn an_empty_row_matches_nowhere() {
        let anywhere = WidgetPlace {
            scene: SCENE,
            city: CITY,
            ..elsewhere()
        };

        assert!(!place_matches(&WidgetActive::default(), &anywhere));
    }

    #[test]
    fn a_check_records_only_a_flip() {
        let mut active = BTreeSet::new();

        let still_off = record(&mut active, CRYSTAL, false);
        let on = record(&mut active, CRYSTAL, true);
        let still_on = record(&mut active, CRYSTAL, true);
        let off = record(&mut active, CRYSTAL, false);

        assert_eq!([still_off, on, still_on, off], [false, true, false, true]);
        assert!(active.is_empty());
    }

    #[derive(Resource)]
    struct CurrentScene(SceneId);

    fn at_current_scene(world: &World, _: Entity) -> Option<WidgetPlace> {
        let scene = world.get_resource::<CurrentScene>()?.0;
        Some(WidgetPlace {
            own_scene: true,
            scene,
            ..WidgetPlace::default()
        })
    }

    fn move_to(harness: &mut Harness, scene: SceneId) {
        harness.world.insert_resource(CurrentScene(scene));
    }

    fn set_crystal(harness: &mut Harness, op: WidgetSlotOp) {
        let req = SetWidgetSlotReq {
            material_id: CRYSTAL.0,
            op,
            ..SetWidgetSlotReq::default()
        };
        set_slot_req(&mut harness.world, harness.player, &req);
    }

    /// The crystal widget in quick use, outside its scene.
    fn slotted_crystal() -> (Harness, Vec<Packet>) {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(WidgetPlaceRead(at_current_scene));
        move_to(&mut harness, SceneId(3));
        harness.give(CRYSTAL, 1);

        set_crystal(&mut harness, WidgetSlotOp::ATTACH);
        let sent = harness.sent();

        (harness, sent)
    }

    fn flips(sent: Vec<Packet>) -> Vec<(WidgetSlotTag, u32, bool)> {
        sent.into_iter()
            .filter_map(|packet| WidgetActiveChangeNotify::try_from(packet).ok())
            .flat_map(|notify| notify.widget_data_list)
            .map(|slot| (slot.tag, slot.material_id, slot.is_active))
            .collect()
    }

    #[test]
    fn an_activity_widget_slotted_where_it_is_inactive_shows_inactive_without_a_flip() {
        let (mut harness, sent) = slotted_crystal();

        let attached: Vec<_> = sent
            .iter()
            .cloned()
            .filter_map(|packet| WidgetSlotChangeNotify::try_from(packet).ok())
            .map(|notify| notify.slot.unwrap().is_active)
            .collect();
        let rsp: GetWidgetSlotRsp = harness.request(GetWidgetSlotReq::default());

        assert_eq!(attached, [false]);
        assert!(flips(sent).is_empty());
        assert!(!rsp.slot_list[0].is_active);
    }

    #[test]
    fn a_slotted_activity_widget_notifies_once_per_flip_of_its_place() {
        let (mut harness, _) = slotted_crystal();

        move_to(&mut harness, CRYSTAL_SCENE);
        harness.advance_secs(1);
        let entered = flips(harness.sent());
        harness.advance_secs(1);
        let stayed = flips(harness.sent());
        move_to(&mut harness, SceneId(3));
        harness.advance_secs(1);
        let left = flips(harness.sent());

        let crystal = |is_active| (WidgetSlotTag::QUICK_USE, CRYSTAL.0, is_active);
        assert_eq!(entered, [crystal(true)]);
        assert!(stayed.is_empty());
        assert_eq!(left, [crystal(false)]);
    }

    #[test]
    fn an_activity_widget_slotted_where_it_is_active_flips_at_once_and_shows_active() {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(WidgetPlaceRead(at_current_scene));
        move_to(&mut harness, CRYSTAL_SCENE);
        harness.give(CRYSTAL, 1);

        set_crystal(&mut harness, WidgetSlotOp::ATTACH);
        let sent = harness.sent();

        let attached: Vec<_> = sent
            .iter()
            .cloned()
            .filter_map(|packet| WidgetSlotChangeNotify::try_from(packet).ok())
            .map(|notify| notify.slot.unwrap().is_active)
            .collect();
        assert_eq!(attached, [true]);
        assert_eq!(flips(sent), [(WidgetSlotTag::QUICK_USE, CRYSTAL.0, true)]);
    }

    #[test]
    fn a_widget_leaving_its_slot_is_no_longer_checked() {
        let (mut harness, _) = slotted_crystal();

        set_crystal(&mut harness, WidgetSlotOp::DETACH);
        move_to(&mut harness, CRYSTAL_SCENE);
        harness.advance_secs(1);

        assert!(flips(harness.sent()).is_empty());
    }

    #[test]
    fn a_new_world_checks_the_slotted_widget_again() {
        let (mut harness, _) = slotted_crystal();
        move_to(&mut harness, CRYSTAL_SCENE);
        harness.advance_secs(1);
        harness.sent();
        let old = harness
            .world
            .entity_mut(harness.player)
            .take::<ActiveChecks>()
            .and_then(|checks| checks.timer);
        if let Some(old) = old {
            cancel(&mut harness.world, old);
        }

        harness.spawned();

        let flipped = flips(harness.sent());
        assert_eq!(flipped, [(WidgetSlotTag::QUICK_USE, CRYSTAL.0, true)]);
    }

    fn slot_or_flip(packet: Packet) -> Option<(&'static str, bool)> {
        match WidgetSlotChangeNotify::try_from(packet.clone()) {
            Ok(notify) => Some(("slot", notify.slot?.is_active)),
            Err(_) => WidgetActiveChangeNotify::try_from(packet)
                .ok()
                .map(|_| ("flip", true)),
        }
    }

    #[test]
    fn a_two_slot_activity_widget_flips_between_its_two_slot_notifies() {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(WidgetPlaceRead(at_current_scene));
        move_to(&mut harness, CRYSTAL_SCENE);
        harness.give(BOTH_SLOTS_CRYSTAL, 1);
        let req = SetWidgetSlotReq {
            material_id: BOTH_SLOTS_CRYSTAL.0,
            op: WidgetSlotOp::ATTACH,
            ..SetWidgetSlotReq::default()
        };

        set_slot_req(&mut harness.world, harness.player, &req);
        let sent = harness.sent();

        let order: Vec<_> = sent.into_iter().filter_map(slot_or_flip).collect();
        assert_eq!(order, [("slot", false), ("flip", true), ("slot", true)]);
    }
}
