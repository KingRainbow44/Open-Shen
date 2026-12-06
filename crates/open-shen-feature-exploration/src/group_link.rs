//! Group link bundles, the bundle half of official `PlayerGroupLinkComp`: map-marked group sets.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, GroupLinkAllNotify, GroupLinkBundle, GroupLinkChangeNotify,
    GroupLinkDeleteNotify, GroupLinkMarkUpdateNotify, Vector,
};
use open_shen_resources::{
    ExplorationTables, GroupLinkRewardType, GroupLinksBundleRow, NewActivityType, ResourcePack,
    TypeName,
};
use open_shen_types::{GroupId, ItemLimitType, SceneId, Uid, Vec3};
use tracing::{debug, warn};

use crate::events::{DropBundleReward, GroupBundleFinished};
use crate::groups::GroupRequest;
use crate::send_to;

/// The owner's bundles; a guest's stay dormant in the host's world.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupLinks {
    pub bundles: BTreeMap<u32, LinkedBundle>,
    /// Activity id to its schedule and the bundles finished under it.
    pub finished: BTreeMap<u32, FinishedBundles>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkedBundle {
    pub activity_id: u32,
    pub schedule_id: u32,
    pub activated: bool,
    pub show_mark: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinishedBundles {
    pub schedule_id: u32,
    pub bundles: BTreeSet<u32>,
}

/// The world's answers; until the seam installs them no activity is open and no group has a place.
#[derive(Resource, Clone, Copy)]
pub struct GroupLinkReads {
    /// Official `isActivityOpen` and `BaseActivity::getScheduleId` on the owner.
    pub open_schedule: fn(&World, Entity, u32) -> Option<u32>,
    /// Official `getSceneIdByGroupId` and the group's `pos` in that scene's script.
    pub group_place: fn(&World, GroupId) -> Option<(SceneId, Vec3)>,
    /// Official `Player::isRelogin`: a held player taken back, its groups still registered.
    pub is_relogin: fn(&World, Entity) -> bool,
}

impl Default for GroupLinkReads {
    fn default() -> Self {
        Self {
            open_schedule: |_, _, _| None,
            group_place: |_, _| None,
            is_relogin: |_, _| false,
        }
    }
}

/// Official `getBundleIdByGroupId`; of two bundles on one group the lower id wins.
pub fn bundle_of_group(tables: &ExplorationTables, group: GroupId) -> Option<u32> {
    let rows = tables.group_link_bundles.iter();
    rows.filter(|row| row.group_list.contains(&group))
        .map(|row| row.id)
        .min()
}

pub fn is_registered(world: &World, owner: Entity, bundle_id: u32) -> bool {
    world
        .get::<GroupLinks>(owner)
        .is_some_and(|links| links.bundles.contains_key(&bundle_id))
}

/// Official `isGroupBundleFinish`: in the activity's finished set, whatever the schedule.
pub fn is_finished(world: &World, owner: Entity, activity_id: u32, bundle_id: u32) -> bool {
    let links = world.get::<GroupLinks>(owner);
    let finished = links.and_then(|links| links.finished.get(&activity_id));
    finished.is_some_and(|finished| finished.bundles.contains(&bundle_id))
}

/// `is_registered`, false for a bundle of a schedule its activity's open one replaced.
pub fn is_registered_current(world: &World, owner: Entity, bundle_id: u32) -> bool {
    let bundle = held(world, owner, bundle_id);
    bundle.is_some_and(|bundle| !replaced(world, owner, bundle.activity_id, bundle.schedule_id))
}

/// `is_finished`, false for a set kept from a schedule its activity's open one replaced.
pub fn is_finished_current(world: &World, owner: Entity, activity_id: u32, bundle_id: u32) -> bool {
    let links = world.get::<GroupLinks>(owner);
    let finished = links.and_then(|links| links.finished.get(&activity_id));
    finished.is_some_and(|finished| {
        finished.bundles.contains(&bundle_id)
            && !replaced(world, owner, activity_id, finished.schedule_id)
    })
}

/// The replaced schedule's settle, which drops these, runs after the new schedule's start.
fn replaced(world: &World, owner: Entity, activity_id: u32, schedule_id: u32) -> bool {
    let open = (reads(world).open_schedule)(world, owner, activity_id);
    open.is_some_and(|open| open != schedule_id)
}

/// Official `registerGroupBundle`; false for no row, a closed activity or a bundle already held.
pub fn register(world: &mut World, owner: Entity, bundle_id: u32, activity_id: u32) -> bool {
    let data = data(world);
    let Some(row) = data.exploration().group_link_bundles.get(bundle_id) else {
        debug!("group link bundle {bundle_id} has no row, not registered");
        return false;
    };
    let Some(schedule_id) = (reads(world).open_schedule)(world, owner, activity_id) else {
        debug!("group link bundle {bundle_id}: activity {activity_id} is not open");
        return false;
    };
    if is_registered(world, owner, bundle_id) {
        debug!("group link bundle {bundle_id} is already registered");
        return false;
    }

    let bundle = LinkedBundle {
        activity_id,
        schedule_id,
        activated: row.is_default_activate,
        show_mark: row.is_default_show_mark,
    };
    update(world, owner, |links| {
        links.bundles.insert(bundle_id, bundle);
    });
    let change = GroupLinkChangeNotify {
        bundle: Some(bundle_info(world, bundle_id, &bundle)),
        ..GroupLinkChangeNotify::default()
    };
    broadcast(world, change);
    ask_groups(world, owner, row);
    true
}

/// Official `unregisterGroupBundle`; `force` unloads the groups at once.
pub fn unregister(world: &mut World, owner: Entity, bundle_id: u32, force: bool) -> bool {
    if !is_registered(world, owner, bundle_id) {
        debug!("group link bundle {bundle_id} is not registered");
        return false;
    }
    update(world, owner, |links| {
        links.bundles.remove(&bundle_id);
    });
    let data = data(world);
    let Some(row) = data.exploration().group_link_bundles.get(bundle_id) else {
        debug!("group link bundle {bundle_id} has no row, dropped");
        return false;
    };

    if let Some(uid) = uid_of(world, owner) {
        let groups = row.group_list.clone();
        request(world, GroupRequest::Unregister { uid, groups, force });
    }
    let delete = GroupLinkDeleteNotify {
        bundle_id,
        ..GroupLinkDeleteNotify::default()
    };
    broadcast(world, delete);
    true
}

/// Official `activateGroupBundle`.
pub fn activate(world: &mut World, owner: Entity, bundle_id: u32) -> bool {
    set_activated(world, owner, bundle_id, true)
}

/// Official `deactivateGroupBundle`.
pub fn deactivate(world: &mut World, owner: Entity, bundle_id: u32) -> bool {
    set_activated(world, owner, bundle_id, false)
}

fn set_activated(world: &mut World, owner: Entity, bundle_id: u32, activated: bool) -> bool {
    let Some(mut bundle) = held(world, owner, bundle_id) else {
        debug!("group link bundle {bundle_id} is not registered");
        return false;
    };
    if bundle.activated == activated {
        debug!("group link bundle {bundle_id} is already in that state ({activated})");
        return false;
    }

    bundle.activated = activated;
    update(world, owner, |links| {
        links.bundles.insert(bundle_id, bundle);
    });
    let change = GroupLinkChangeNotify {
        bundle: Some(bundle_info(world, bundle_id, &bundle)),
        ..GroupLinkChangeNotify::default()
    };
    broadcast(world, change);
    true
}

/// Official `finishGroupBundle`: unregistered, recorded under its activity, paid, announced.
pub fn finish(world: &mut World, owner: Entity, bundle_id: u32) -> bool {
    let data = data(world);
    let Some(row) = data.exploration().group_link_bundles.get(bundle_id) else {
        if is_registered(world, owner, bundle_id) {
            update(world, owner, |links| {
                links.bundles.remove(&bundle_id);
            });
        }
        debug!("group link bundle {bundle_id} has no row, not finished");
        return false;
    };
    let Some(bundle) = held(world, owner, bundle_id) else {
        debug!("group link bundle {bundle_id} is not registered, not finished");
        return false;
    };
    if !unregister(world, owner, bundle_id, false) {
        return false;
    }

    update(world, owner, |links| {
        let finished = links.finished.entry(bundle.activity_id).or_default();
        if finished.schedule_id != 0 && finished.schedule_id != bundle.schedule_id {
            debug!(
                "group link bundle {bundle_id}: schedule {} replaces {}",
                bundle.schedule_id, finished.schedule_id
            );
        }
        finished.schedule_id = bundle.schedule_id;
        finished.bundles.insert(bundle_id);
    });
    pay_reward(world, owner, &data, row, bundle.activity_id);
    if let Some(uid) = uid_of(world, owner) {
        emit(world, GroupBundleFinished { uid, bundle_id });
    }

    true
}

/// Official `onGroupBundleReward`; a reward the bag refuses goes to the ground instead.
fn pay_reward(
    world: &mut World,
    owner: Entity,
    data: &ResourcePack,
    row: &GroupLinksBundleRow,
    activity_id: u32,
) {
    if row.reward_type != GroupLinkRewardType::Finish || row.reward_id == 0 {
        return;
    }
    let Some(reward) = data.exploration().group_link_rewards.get(row.reward_id) else {
        warn!(
            "group link bundle {}: no reward row {}",
            row.id, row.reward_id
        );
        return;
    };
    if reward.drop_id.0 == 0 {
        return;
    }

    let level = basic::level(world, owner);
    let reason = bundle_reason(world, owner, data, activity_id);
    let rolled = item::roll_drop(world, owner, reward.drop_id, 1, level, reason.item_limit);
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("group link bundle {} reward not rolled: {error}", row.id);
            return;
        }
    };
    if let Err(code) = item::check_grant(world, owner, &items, reason) {
        warn!(
            "group link bundle {} reward refused by the bag ({code:?})",
            row.id
        );
        if let Some(uid) = uid_of(world, owner) {
            let hint_group = row.hint_group;
            request(
                world,
                DropBundleReward {
                    uid,
                    items,
                    hint_group,
                    reason,
                },
            );
        }
        return;
    }
    item::grant(world, owner, &items, reason);
}

/// Official `getActivityBundleReason` of the open activity: Lantern Rite's own, else the default.
fn bundle_reason(
    world: &World,
    owner: Entity,
    data: &ResourcePack,
    activity_id: u32,
) -> ActionReason {
    let open = (reads(world).open_schedule)(world, owner, activity_id).is_some();
    let lantern_rite = TypeName::Known(NewActivityType::SeaLamp24);
    let row = data.activity().activities.get(activity_id);
    let reason_type = if open && row.is_some_and(|row| row.activity_type == lantern_rite) {
        ActionReasonType::LANTERN_RITE_GROUP_REWARD
    } else {
        ActionReasonType::GROUP_LINK_BUNDLE_FINISH
    };

    ActionReason::limited(reason_type, drop_item_limit(data, activity_id))
}

/// Official `getDropItemLimitTypeByActivityId`.
fn drop_item_limit(data: &ResourcePack, activity_id: u32) -> ItemLimitType {
    let tables = data.activity();
    let row = tables.activities.get(activity_id);
    row.map_or(ItemLimitType::NONE, |row| {
        tables.item_limits.drop_limit(&row.activity_type)
    })
}

/// Official `updateBundleMarkShowState`, which answers 0 even for a bundle it does not hold.
pub fn set_mark_shown(world: &mut World, owner: Entity, bundle_id: u32, shown: bool) {
    let Some(mut bundle) = held(world, owner, bundle_id) else {
        debug!("group link bundle {bundle_id} is not registered, mark left");
        return;
    };
    if bundle.show_mark == shown {
        return;
    }

    bundle.show_mark = shown;
    update(world, owner, |links| {
        links.bundles.insert(bundle_id, bundle);
    });
    let mark = GroupLinkMarkUpdateNotify {
        bundle: Some(bundle_info(world, bundle_id, &bundle)),
        ..GroupLinkMarkUpdateNotify::default()
    };
    broadcast(world, mark);
}

/// Official `unregisterGroupBundleByActivity`: the bundles registered under that schedule.
pub fn unregister_by_activity(
    world: &mut World,
    owner: Entity,
    activity_id: u32,
    schedule_id: u32,
    force: bool,
) {
    let links = records(world, owner);
    let held = links.bundles.iter().filter(|(_, bundle)| {
        bundle.activity_id == activity_id && bundle.schedule_id == schedule_id
    });
    let ids: Vec<u32> = held.map(|(&bundle_id, _)| bundle_id).collect();
    for bundle_id in ids {
        unregister(world, owner, bundle_id, force);
    }
}

/// Official `onActivitySettle`.
pub fn on_activity_settled(world: &mut World, owner: Entity, activity_id: u32, schedule_id: u32) {
    let links = records(world, owner);
    let settled = links.bundles.iter().filter(|(_, bundle)| {
        bundle.activity_id == activity_id && bundle.schedule_id == schedule_id
    });
    let ids: Vec<u32> = settled.map(|(&bundle_id, _)| bundle_id).collect();
    for bundle_id in ids {
        unregister(world, owner, bundle_id, false);
    }

    let finished = links.finished.get(&activity_id);
    if finished.is_some_and(|finished| finished.schedule_id == schedule_id) {
        update(world, owner, |links| {
            links.finished.remove(&activity_id);
        });
    }
}

/// Official `onGMClearAll`.
pub fn clear(world: &mut World, owner: Entity) {
    let ids: Vec<u32> = records(world, owner).bundles.into_keys().collect();
    for bundle_id in ids {
        unregister(world, owner, bundle_id, true);
    }
    update(world, owner, |links| *links = GroupLinks::default());
}

/// Official `initAllGroupBundle`, in the owner's own world only and skipped on a relogin.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    if uid_of(world, player) != Some(world.resource::<WorldOwner>().uid) {
        return;
    }
    if (reads(world).is_relogin)(world, player) {
        return;
    }
    let held = records(world, player);
    let data = data(world);
    let tables = data.exploration();
    let open_schedule = reads(world).open_schedule;
    let open =
        |activity_id, schedule_id| open_schedule(world, player, activity_id) == Some(schedule_id);

    let mut kept = held.clone();
    let mut rows = Vec::new();
    for (bundle_id, bundle) in &held.bundles {
        match tables.group_link_bundles.get(*bundle_id) {
            Some(row) if open(bundle.activity_id, bundle.schedule_id) => rows.push(row),
            _ => {
                debug!("group link bundle {bundle_id}: row or activity gone, dropped at login");
                kept.bundles.remove(bundle_id);
            }
        }
    }
    kept.finished
        .retain(|&activity_id, finished| open(activity_id, finished.schedule_id));

    if kept != held {
        world.entity_mut(player).insert(kept);
    }
    for row in rows {
        ask_groups(world, player, row);
    }
}

/// Official `notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let notify = world_notify(world, player);
    send_to(world, player, notify);
}

/// Official `sendGroupLinkBundleNotify`, for the seam to send whoever enters `owner`'s world.
pub fn world_notify(world: &World, owner: Entity) -> GroupLinkAllNotify {
    let links = records(world, owner);
    let bundles = links.bundles.iter();

    GroupLinkAllNotify {
        bundle_list: bundles
            .map(|(&bundle_id, bundle)| bundle_info(world, bundle_id, bundle))
            .collect(),
        ..GroupLinkAllNotify::default()
    }
}

/// Official `fillGroupLinkBundle`; a hint group without a place leaves the bundle empty.
fn bundle_info(world: &World, bundle_id: u32, bundle: &LinkedBundle) -> GroupLinkBundle {
    let data = data(world);
    let Some(row) = data.exploration().group_link_bundles.get(bundle_id) else {
        return GroupLinkBundle::default();
    };
    let Some((scene_id, pos)) = (reads(world).group_place)(world, row.hint_group) else {
        return GroupLinkBundle::default();
    };

    GroupLinkBundle {
        bundle_id,
        radius: row.hint_radius,
        center: Some(Vector {
            x: pos.x,
            y: pos.y,
            z: pos.z,
            ..Vector::default()
        }),
        is_activated: bundle.activated,
        is_show_mark: bundle.show_mark,
        scene_id: scene_id.0,
        ..GroupLinkBundle::default()
    }
}

/// Official `registerGroups` of the bundle's groups at its revise level.
fn ask_groups(world: &mut World, owner: Entity, row: &GroupLinksBundleRow) {
    let Some(uid) = uid_of(world, owner) else {
        return;
    };
    let register = GroupRequest::Register {
        uid,
        groups: row.group_list.clone(),
        revise_level: row.revise_level,
    };
    request(world, register);
}

/// Official `notifyPlayerWorldAndSelf`; the record only lives in the owner's own world.
fn broadcast<M: Command>(world: &mut World, message: M) {
    send(world, Recipient::World { except: None }, message);
}

fn data(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

fn reads(world: &World) -> GroupLinkReads {
    world
        .get_resource::<GroupLinkReads>()
        .copied()
        .unwrap_or_default()
}

fn uid_of(world: &World, player: Entity) -> Option<Uid> {
    world.get::<PlayerUid>(player).map(|uid| uid.0)
}

fn records(world: &World, owner: Entity) -> GroupLinks {
    world.get::<GroupLinks>(owner).cloned().unwrap_or_default()
}

fn held(world: &World, owner: Entity, bundle_id: u32) -> Option<LinkedBundle> {
    world
        .get::<GroupLinks>(owner)?
        .bundles
        .get(&bundle_id)
        .copied()
}

fn update(world: &mut World, owner: Entity, change: impl FnOnce(&mut GroupLinks)) {
    let mut entity = world.entity_mut(owner);
    change(&mut entity.entry::<GroupLinks>().or_default().into_mut());
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        GroupLinkAllNotify, GroupLinkChangeNotify, GroupLinkDeleteNotify, GroupLinkMarkUpdateNotify,
    };
    use open_shen_types::{GroupId, ItemCount};

    use super::*;
    use crate::groups::GroupRequest;
    use crate::testing::{
        GEM, GROUP_LINK_ACTIVITY, GROUP_LINK_DROP_LIMIT, GROUP_LINK_SCHEDULE, Harness,
        LANTERN_RITE_ACTIVITY, LANTERN_RITE_SCHEDULE, LINK_BUNDLE, LINK_BUNDLE_GEMS, LINK_GROUP,
        LINK_GROUP_PLACE, LINK_OTHER_GROUP, UID, UNPAID_BUNDLE, UNPAID_GROUP,
    };

    fn held(harness: &Harness) -> GroupLinks {
        harness
            .world
            .get::<GroupLinks>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    fn register_open(harness: &mut Harness, bundle_id: u32) -> bool {
        harness.open_activity(GROUP_LINK_ACTIVITY, GROUP_LINK_SCHEDULE);
        let player = harness.player;
        let registered = register(&mut harness.world, player, bundle_id, GROUP_LINK_ACTIVITY);
        harness.settle();
        registered
    }

    #[test]
    fn register_needs_the_row_an_open_activity_and_no_bundle_held() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert!(!register(
            &mut harness.world,
            player,
            LINK_BUNDLE,
            GROUP_LINK_ACTIVITY
        ));
        assert!(!register_open(&mut harness, 404));
        assert!(register_open(&mut harness, LINK_BUNDLE));
        assert!(!register_open(&mut harness, LINK_BUNDLE));
        assert!(is_registered(&harness.world, player, LINK_BUNDLE));
        assert!(!is_registered(&harness.world, player, UNPAID_BUNDLE));
    }

    #[test]
    fn a_replaced_schedules_bundles_read_as_neither_current_nor_finished() {
        let mut harness = Harness::new();
        let player = harness.player;
        assert!(register_open(&mut harness, LINK_BUNDLE));
        let finished = FinishedBundles {
            schedule_id: GROUP_LINK_SCHEDULE,
            bundles: [UNPAID_BUNDLE].into(),
        };
        update(&mut harness.world, player, |links| {
            links.finished.insert(GROUP_LINK_ACTIVITY, finished);
        });
        let current = |harness: &Harness| {
            let world = &harness.world;
            (
                is_registered_current(world, player, LINK_BUNDLE),
                is_finished_current(world, player, GROUP_LINK_ACTIVITY, UNPAID_BUNDLE),
            )
        };

        let own_schedule = current(&harness);
        harness.open_activity(GROUP_LINK_ACTIVITY, GROUP_LINK_SCHEDULE + 1);

        assert_eq!(own_schedule, (true, true));
        assert_eq!(current(&harness), (false, false));
        assert!(is_registered(&harness.world, player, LINK_BUNDLE));
    }

    #[test]
    fn a_registered_bundle_takes_the_row_defaults_and_asks_for_its_groups() {
        let mut harness = Harness::new();

        assert!(register_open(&mut harness, LINK_BUNDLE));

        let bundle = LinkedBundle {
            activity_id: GROUP_LINK_ACTIVITY,
            schedule_id: GROUP_LINK_SCHEDULE,
            activated: false,
            show_mark: true,
        };
        assert_eq!(held(&harness).bundles[&LINK_BUNDLE], bundle);
        let register = GroupRequest::Register {
            uid: UID,
            groups: vec![LINK_GROUP, LINK_OTHER_GROUP],
            revise_level: 27,
        };
        assert_eq!(harness.intents_of::<GroupRequest>().last(), Some(&register));
        let [change] = harness
            .sent_of::<GroupLinkChangeNotify>()
            .try_into()
            .unwrap();
        let sent = change.bundle.unwrap();
        assert_eq!(
            (sent.bundle_id, sent.scene_id, sent.radius),
            (LINK_BUNDLE, 3, 50)
        );
        assert!(sent.is_show_mark && !sent.is_activated);
        let center = sent.center.unwrap();
        assert_eq!((center.x, center.y, center.z), LINK_GROUP_PLACE);
    }

    #[test]
    fn a_default_activated_bundle_registers_active_with_no_activate_call() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut reads = harness.world.resource_mut::<GroupLinkReads>();
        reads.group_place = |_, _| Some((SceneId(3), Vec3::new(0.0, 0.0, 0.0)));

        assert!(register_open(&mut harness, UNPAID_BUNDLE));

        assert!(held(&harness).bundles[&UNPAID_BUNDLE].activated);
        let [change] = harness
            .sent_of::<GroupLinkChangeNotify>()
            .try_into()
            .unwrap();
        let sent = change.bundle.unwrap();
        assert_eq!(sent.bundle_id, UNPAID_BUNDLE);
        assert!(sent.is_activated);
        assert!(!activate(&mut harness.world, player, UNPAID_BUNDLE));
    }

    #[test]
    fn activate_and_deactivate_need_a_held_bundle_in_the_other_state() {
        let mut harness = Harness::new();
        let player = harness.player;
        assert!(!activate(&mut harness.world, player, LINK_BUNDLE));
        register_open(&mut harness, LINK_BUNDLE);
        harness.sent();

        assert!(!deactivate(&mut harness.world, player, LINK_BUNDLE));
        assert!(activate(&mut harness.world, player, LINK_BUNDLE));
        assert!(!activate(&mut harness.world, player, LINK_BUNDLE));
        assert!(held(&harness).bundles[&LINK_BUNDLE].activated);
        assert!(deactivate(&mut harness.world, player, LINK_BUNDLE));

        assert!(!held(&harness).bundles[&LINK_BUNDLE].activated);
        let changes = harness.sent_of::<GroupLinkChangeNotify>();
        let states: Vec<bool> = changes
            .iter()
            .map(|change| change.bundle.as_ref().unwrap().is_activated)
            .collect();
        assert_eq!(states, [true, false]);
    }

    #[test]
    fn finish_unregisters_records_and_pays_the_finish_reward() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        harness.sent();
        let before = harness.count(GEM);
        let player = harness.player;

        assert!(finish(&mut harness.world, player, LINK_BUNDLE));
        harness.settle();

        let links = held(&harness);
        assert!(links.bundles.is_empty());
        let finished = FinishedBundles {
            schedule_id: GROUP_LINK_SCHEDULE,
            bundles: BTreeSet::from([LINK_BUNDLE]),
        };
        assert_eq!(links.finished[&GROUP_LINK_ACTIVITY], finished);
        let unregister = GroupRequest::Unregister {
            uid: UID,
            groups: vec![LINK_GROUP, LINK_OTHER_GROUP],
            force: false,
        };
        assert_eq!(
            harness.intents_of::<GroupRequest>().last(),
            Some(&unregister)
        );
        let deleted = harness.sent_of::<GroupLinkDeleteNotify>();
        assert_eq!(deleted[0].bundle_id, LINK_BUNDLE);
        assert_eq!(harness.count(GEM), before + LINK_BUNDLE_GEMS);
    }

    #[test]
    fn a_finished_bundle_reads_as_finished_and_is_announced() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        let player = harness.player;
        let finished = |harness: &Harness, activity| {
            is_finished(&harness.world, harness.player, activity, LINK_BUNDLE)
        };
        assert!(!finished(&harness, GROUP_LINK_ACTIVITY));

        assert!(finish(&mut harness.world, player, LINK_BUNDLE));
        harness.settle();

        assert!(finished(&harness, GROUP_LINK_ACTIVITY));
        assert!(!finished(&harness, GROUP_LINK_ACTIVITY + 1));
        let announced = GroupBundleFinished {
            uid: UID,
            bundle_id: LINK_BUNDLE,
        };
        assert_eq!(harness.events_of::<GroupBundleFinished>(), [announced]);
    }

    #[test]
    fn a_reward_the_bag_refuses_drops_at_the_owner_instead() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        harness.give(GEM, 99_990);
        let player = harness.player;

        assert!(finish(&mut harness.world, player, LINK_BUNDLE));
        harness.settle();

        assert_eq!(harness.count(GEM), 99_990);
        let dropped = DropBundleReward {
            uid: UID,
            items: vec![ItemCount {
                item: GEM,
                count: LINK_BUNDLE_GEMS,
            }],
            hint_group: LINK_GROUP,
            reason: ActionReason::limited(
                ActionReasonType::GROUP_LINK_BUNDLE_FINISH,
                GROUP_LINK_DROP_LIMIT,
            ),
        };
        assert_eq!(harness.intents_of::<DropBundleReward>(), [dropped]);
        assert_eq!(harness.events_of::<GroupBundleFinished>().len(), 1);
    }

    #[test]
    fn a_reward_rolls_under_its_activity_types_drop_limit_type() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        let player = harness.player;
        let counted = [ItemCount {
            item: GEM,
            count: 1,
        }];
        item::count_output(&mut harness.world, player, &counted, GROUP_LINK_DROP_LIMIT);
        let before = harness.count(GEM);

        assert!(finish(&mut harness.world, player, LINK_BUNDLE));
        harness.settle();

        assert_eq!(harness.count(GEM), before);
        assert!(harness.intents_of::<DropBundleReward>().is_empty());
    }

    #[test]
    fn an_open_lantern_rite_pays_under_its_own_reason_and_any_other_activity_the_default() {
        let mut harness = Harness::new();
        let player = harness.player;
        let data = data(&harness.world);
        let reason_type = |harness: &Harness, activity_id| {
            bundle_reason(&harness.world, player, &data, activity_id).reason_type
        };

        let closed = reason_type(&harness, LANTERN_RITE_ACTIVITY);
        harness.open_activity(LANTERN_RITE_ACTIVITY, LANTERN_RITE_SCHEDULE);
        harness.open_activity(GROUP_LINK_ACTIVITY, GROUP_LINK_SCHEDULE);
        let open = reason_type(&harness, LANTERN_RITE_ACTIVITY);
        let other = reason_type(&harness, GROUP_LINK_ACTIVITY);

        assert_eq!(closed, ActionReasonType::GROUP_LINK_BUNDLE_FINISH);
        assert_eq!(open, ActionReasonType::LANTERN_RITE_GROUP_REWARD);
        assert_eq!(other, ActionReasonType::GROUP_LINK_BUNDLE_FINISH);
    }

    #[test]
    fn finish_and_unregister_refuse_a_bundle_not_held() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert!(!finish(&mut harness.world, player, LINK_BUNDLE));
        assert!(!unregister(&mut harness.world, player, LINK_BUNDLE, true));
        assert!(held(&harness).finished.is_empty());
        assert!(harness.sent_of::<GroupLinkDeleteNotify>().is_empty());
    }

    #[test]
    fn a_mark_change_notifies_once_and_a_bundle_not_held_is_ignored() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_mark_shown(&mut harness.world, player, LINK_BUNDLE, false);
        register_open(&mut harness, LINK_BUNDLE);
        harness.sent();

        set_mark_shown(&mut harness.world, player, LINK_BUNDLE, true);
        set_mark_shown(&mut harness.world, player, LINK_BUNDLE, false);
        set_mark_shown(&mut harness.world, player, LINK_BUNDLE, false);

        assert!(!held(&harness).bundles[&LINK_BUNDLE].show_mark);
        let [update] = harness
            .sent_of::<GroupLinkMarkUpdateNotify>()
            .try_into()
            .unwrap();
        assert!(!update.bundle.unwrap().is_show_mark);
    }

    #[test]
    fn an_activity_settle_drops_its_bundles_and_its_finished_set() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        register_open(&mut harness, UNPAID_BUNDLE);
        let player = harness.player;
        finish(&mut harness.world, player, UNPAID_BUNDLE);
        harness.sent();

        on_activity_settled(&mut harness.world, player, GROUP_LINK_ACTIVITY, 1);
        assert!(is_registered(&harness.world, player, LINK_BUNDLE));
        on_activity_settled(
            &mut harness.world,
            player,
            GROUP_LINK_ACTIVITY,
            GROUP_LINK_SCHEDULE,
        );
        harness.settle();

        assert_eq!(held(&harness), GroupLinks::default());
        let deleted = harness.sent_of::<GroupLinkDeleteNotify>();
        assert_eq!(deleted.len(), 1);
    }

    #[test]
    fn unregister_by_activity_drops_only_that_schedules_bundles() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        let player = harness.player;
        harness.sent();

        unregister_by_activity(&mut harness.world, player, GROUP_LINK_ACTIVITY, 1, true);
        let kept = is_registered(&harness.world, player, LINK_BUNDLE);
        unregister_by_activity(
            &mut harness.world,
            player,
            GROUP_LINK_ACTIVITY,
            GROUP_LINK_SCHEDULE,
            true,
        );
        harness.settle();

        assert!(kept);
        assert!(!is_registered(&harness.world, player, LINK_BUNDLE));
        let unregister = GroupRequest::Unregister {
            uid: UID,
            groups: vec![LINK_GROUP, LINK_OTHER_GROUP],
            force: true,
        };
        assert_eq!(
            harness.intents_of::<GroupRequest>().last(),
            Some(&unregister)
        );
    }

    #[test]
    fn clear_unregisters_every_bundle_at_once_and_forgets_the_finished_sets() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        register_open(&mut harness, UNPAID_BUNDLE);
        let player = harness.player;
        finish(&mut harness.world, player, UNPAID_BUNDLE);
        harness.settle();

        clear(&mut harness.world, player);
        harness.settle();

        assert_eq!(held(&harness), GroupLinks::default());
        let unregister = GroupRequest::Unregister {
            uid: UID,
            groups: vec![LINK_GROUP, LINK_OTHER_GROUP],
            force: true,
        };
        assert_eq!(
            harness.intents_of::<GroupRequest>().last(),
            Some(&unregister)
        );
    }

    #[test]
    fn login_drops_bundles_of_closed_activities_and_asks_for_the_rest_again() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        let player = harness.player;
        let mut links = held(&harness);
        let closed = LinkedBundle {
            activity_id: 7,
            ..links.bundles[&LINK_BUNDLE]
        };
        links.bundles.insert(UNPAID_BUNDLE, closed);
        let finished = FinishedBundles {
            schedule_id: 1,
            bundles: BTreeSet::from([1]),
        };
        links.finished.insert(7, finished);
        harness.world.entity_mut(player).insert(links);
        let asked = harness.intents_of::<GroupRequest>().len();

        harness.relogin();

        let links = held(&harness);
        assert_eq!(
            links.bundles.keys().copied().collect::<Vec<_>>(),
            [LINK_BUNDLE]
        );
        assert!(links.finished.is_empty());
        let requests = harness.intents_of::<GroupRequest>();
        let register = GroupRequest::Register {
            uid: UID,
            groups: vec![LINK_GROUP, LINK_OTHER_GROUP],
            revise_level: 27,
        };
        let unpaid = |request: &&GroupRequest| match request {
            GroupRequest::Register { groups, .. } => groups.contains(&UNPAID_GROUP),
            _ => false,
        };
        assert!(requests[asked..].contains(&register));
        assert_eq!(requests[asked..].iter().filter(unpaid).count(), 0);
        notify_all(&mut harness.world, player);
        let [all] = harness.sent_of::<GroupLinkAllNotify>().try_into().unwrap();
        assert_eq!(all.bundle_list.len(), 1);
    }

    #[test]
    fn a_relogin_keeps_every_bundle_and_asks_for_no_group() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        let player = harness.player;
        let mut links = held(&harness);
        let closed = LinkedBundle {
            activity_id: 7,
            ..links.bundles[&LINK_BUNDLE]
        };
        links.bundles.insert(UNPAID_BUNDLE, closed);
        harness.world.entity_mut(player).insert(links.clone());
        harness.world.resource_mut::<GroupLinkReads>().is_relogin = |_, _| true;
        let linked = |harness: &Harness| {
            let requests = harness.intents_of::<GroupRequest>();
            let bundle = |request: &&GroupRequest| match request {
                GroupRequest::Register { groups, .. } | GroupRequest::Unregister { groups, .. } => {
                    groups.contains(&LINK_GROUP) || groups.contains(&UNPAID_GROUP)
                }
                GroupRequest::Refresh { .. } => false,
            };
            requests.iter().filter(bundle).count()
        };
        let asked = linked(&harness);

        harness.relogin();

        assert_eq!(held(&harness), links);
        assert_eq!(linked(&harness), asked);
    }

    #[test]
    fn the_world_notify_lists_the_owners_bundles_and_nothing_for_a_player_without_any() {
        let mut harness = Harness::new();
        register_open(&mut harness, LINK_BUNDLE);
        register_open(&mut harness, UNPAID_BUNDLE);

        let notify = world_notify(&harness.world, harness.player);
        let bundles = notify.bundle_list.iter();
        let ids: Vec<u32> = bundles.map(|bundle| bundle.bundle_id).collect();
        assert_eq!(ids, [LINK_BUNDLE, 0]);
        let stranger = harness.world.spawn_empty().id();
        let empty = world_notify(&harness.world, stranger);
        assert!(empty.bundle_list.is_empty());
    }

    #[test]
    fn bundle_of_group_reads_the_group_lists() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let tables = data.exploration();

        assert_eq!(bundle_of_group(tables, LINK_OTHER_GROUP), Some(LINK_BUNDLE));
        assert_eq!(bundle_of_group(tables, GroupId(1)), None);
    }
}
