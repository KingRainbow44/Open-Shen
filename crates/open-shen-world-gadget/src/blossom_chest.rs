//! Official `BlossomChestComp`: a ley line chest every player in the world claims once.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    BlossomChestInfo, BlossomChestInfoNotify, ResinCostType, Retcode, SceneEntityInfo,
    scene_entity_info, scene_gadget_info,
};
use open_shen_resources::{BlossomChestRow, ResourcePack};
use open_shen_types::{ConfigId, DropId, GadgetId, GroupId, ItemCount, ItemId, ItemLimitType, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, Group, MemberKind};
use open_shen_world_group::{member, spawn_by_config};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::{InScene, entity_id_order};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, warn};

use crate::consts::GadgetState;
use crate::error::BlossomChestError;
use crate::gadget::{Gadget, GadgetStateComp, Interactable, leave_dead, now_s, report_death};
use crate::interact::is_guest;
use crate::reward::{
    CONDENSED_ROLLS, ClaimCost, PRIVILEGE_ROLLS, PrivilegeClaim, claim_times,
    reunion_privilege_valid, stand_in_cost,
};
use crate::reward_point::RewardPoints;
use crate::state::{set_state, write_interactable};

const ORIGINAL_RESIN: ItemId = ItemId(106);

/// Official `interact` gives the rest of a co-op world this long once the first claim lands.
const COOP_LIFE: u32 = 10;

/// On a group chest made by `CreateBlossomChestByGroupId`; others of its kind stay refused.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct BlossomChest {
    pub blossom_chest_id: u32,
    pub drop: DropId,
    pub refresh_id: u32,
    pub qualify: BTreeSet<Uid>,
    pub remain: BTreeSet<Uid>,
    /// Unix seconds, 0 until a co-op claim leaves it its last moments.
    pub dead_time: u32,
}

/// Official `OpenBlossomChestEvent`, once per claim; `refresh_type` is the chest row's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlossomChestOpened {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub refresh_type: u32,
}

impl Event for BlossomChestOpened {}

/// Handed from `create` to the gadget builder, so the chest's first appear already carries it.
#[derive(Resource, Debug, Default)]
pub(crate) struct PendingBlossomChests(HashMap<(Entity, ConfigId), BlossomChest>);

/// The seam pays `cost`, rolls `drop` `drop_count` times and checks the bag before `apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlossomChestPlan {
    pub gadget: Entity,
    pub uid: Uid,
    /// `None` for a free chest.
    pub cost: Option<ClaimCost>,
    pub drop: DropId,
    pub drop_count: u32,
    pub refresh_id: u32,
    pub item_limit: ItemLimitType,
}

/// Official `Group::createGadget` with a `BlossomChestParam`; a live gadget there is refused.
pub fn create(
    world: &mut World,
    group: Entity,
    config_id: ConfigId,
    chest: BlossomChest,
) -> Result<Entity, BlossomChestError> {
    if member(world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(BlossomChestError::Alive(config_id));
    }

    let key = (group, config_id);
    let qualify = chest.qualify.clone();
    world
        .resource_mut::<PendingBlossomChests>()
        .0
        .insert(key, chest);
    let spawned = spawn_by_config(world, group, MemberKind::Gadget, config_id);
    world.resource_mut::<PendingBlossomChests>().0.remove(&key);
    let gadget = spawned?;

    if let Some(group_id) = world.get::<Group>(group).map(|held| held.key.group) {
        let now = now_s(world);
        let mut points = world.resource_mut::<RewardPoints>();
        points.create((group_id, config_id), &qualify, now);
    }

    Ok(gadget)
}

/// The reward point a group chest answers to, official `genRewardPointKey`.
fn point_key(world: &World, gadget: Entity) -> Option<(GroupId, ConfigId)> {
    let from = world.get::<FromGroup>(gadget)?;
    let group_id = world.get::<Group>(from.group)?.key.group;
    Some((group_id, from.config_id))
}

/// The gadget builder's half of `create`.
pub(crate) fn take_pending(
    world: &mut World,
    group: Entity,
    config_id: ConfigId,
) -> Option<BlossomChest> {
    let mut pending = world.get_resource_mut::<PendingBlossomChests>()?;
    pending.0.remove(&(group, config_id))
}

/// Official `getModifiedCreateGadgetId`: the row's chest gadget outranks script and gather.
pub(crate) fn chest_gadget(world: &World, chest: &BlossomChest) -> Option<GadgetId> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .exploration()
        .blossom_chests
        .get(chest.blossom_chest_id)?;
    (row.chest_gadget_id != GadgetId(0)).then_some(row.chest_gadget_id)
}

pub fn is_blossom_chest(world: &World, gadget: Entity) -> bool {
    world.get::<BlossomChest>(gadget).is_some()
}

/// Official `interactCheck`'s claim checks in its order; official opens resin once they pass.
pub fn check(world: &World, player: Entity, gadget: Entity) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let chest = world.get::<BlossomChest>(gadget).ok_or(Retcode::FAIL)?;
    let state = world
        .get::<GadgetStateComp>(gadget)
        .map_or(GadgetState::DEFAULT, |state| state.0);
    if state != GadgetState::DEFAULT && state != GadgetState::CHEST_OPENED {
        return Err(Retcode::CHEST_IS_LOCKED);
    }
    if chest.dead_time != 0 && now_s(world) >= chest.dead_time {
        return Err(Retcode::BLOSSOM_CHEST_LIFE_TIME_OVER);
    }
    if !chest.qualify.contains(&uid) {
        return Err(Retcode::BLOSSOM_CHEST_NO_QUALIFICATION);
    }
    if !chest.remain.contains(&uid) {
        return Err(Retcode::BLOSSOM_CHEST_HAS_TAKEN);
    }
    if is_guest(world, uid) && guest_below_host(world, player) {
        return Err(Retcode::BLOSSOM_CHEST_GUEST_WORLD_LEVEL);
    }

    Ok(())
}

/// `check`, then official `interactCheck`'s cost, up to the bag check; read-only.
pub fn plan(
    world: &World,
    player: Entity,
    gadget: Entity,
    cost_type: ResinCostType,
    times: u32,
) -> Result<BlossomChestPlan, Retcode> {
    check(world, player, gadget)?;

    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let chest = world.get::<BlossomChest>(gadget).ok_or(Retcode::FAIL)?;

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .blossom_chests
        .get(chest.blossom_chest_id)
        .ok_or(Retcode::FAIL)?;
    if cost_type == ResinCostType::REUNION_PRIVILEGE {
        let claim = PrivilegeClaim::Blossom(row.refresh_type.name().unwrap_or_default());
        if !reunion_privilege_valid(world, player, claim) {
            return Err(Retcode::FAIL);
        }
    }

    let times = claim_times(cost_type, times)?;
    let original = original_cost(row, times);
    let (cost, drop_count) = match cost_type {
        // The seam's `pick_op_bonus` gives the rolls once the cost checks out.
        ResinCostType::OP_ACTIVITY => (original.map(ClaimCost::Items), 0),
        ResinCostType::REUNION_PRIVILEGE => (original.map(ClaimCost::Items), PRIVILEGE_ROLLS),
        _ => match stand_in_cost(world, cost_type, original) {
            Some(stand_in) => (Some(stand_in?), CONDENSED_ROLLS),
            None => (original.map(ClaimCost::Items), times),
        },
    };

    Ok(BlossomChestPlan {
        gadget,
        uid,
        cost,
        drop: chest.drop,
        drop_count,
        refresh_id: chest.refresh_id,
        item_limit: item_limit(&data, chest.refresh_id),
    })
}

/// Official `createBlossomChestByGroup`: the refresh row's limit, else `BLOSSOM_CHEST_DROP`.
fn item_limit(data: &ResourcePack, refresh_id: u32) -> ItemLimitType {
    let row = data.exploration().blossom_refreshes.get(refresh_id);
    match row.map_or(ItemLimitType::NONE, |row| row.item_limit_type) {
        ItemLimitType::NONE => ItemLimitType::BLOSSOM_CHEST_DROP,
        limit => limit,
    }
}

/// Official compares the guest's own world against the host's.
pub(crate) fn guest_below_host(world: &World, guest: Entity) -> bool {
    let level = |player: Option<Entity>| {
        player
            .and_then(|player| world.get::<WorldLevel>(player))
            .map_or(0, |level| level.0)
    };
    let host = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid);

    level(Some(guest)) < level(host)
}

/// Official `getCostItemParam` for original resin, once per claim; a zero count costs nothing.
fn original_cost(row: &BlossomChestRow, times: u32) -> Option<ItemCount> {
    (row.resin != 0).then_some(ItemCount {
        item: ORIGINAL_RESIN,
        count: row.resin.saturating_mul(times),
    })
}

/// Official `interact` after the items: the claim, state 102, then the chest goes or waits.
pub fn apply(world: &mut World, plan: &BlossomChestPlan) {
    let Some(mut chest) = world.get_mut::<BlossomChest>(plan.gadget) else {
        return;
    };
    chest.remain.remove(&plan.uid);
    let (everyone_claimed, dead_time) = (chest.remain.is_empty(), chest.dead_time);
    if let Some(key) = point_key(world, plan.gadget) {
        world.resource_mut::<RewardPoints>().interact(key, plan.uid);
    }
    if let Err(error) = set_state(world, plan.gadget, GadgetState::CHEST_OPENED) {
        warn!("blossom chest {} not set opened: {error}", plan.gadget);
    }
    report_opened(world, plan);

    let coop = world
        .get_resource::<WorldState>()
        .is_some_and(|state| state.mode == WorldMode::Multi);
    if everyone_claimed || !coop {
        destroy(world, plan.gadget);
        return;
    }
    if dead_time == 0 {
        let dead_time = now_s(world).saturating_add(COOP_LIFE);
        if let Some(mut chest) = world.get_mut::<BlossomChest>(plan.gadget) {
            chest.dead_time = dead_time;
        }
        start_life_timer(world, plan.gadget, dead_time);
        notify_info(world, plan.gadget);
    }
}

/// Official `interact`'s `OpenBlossomChestEvent`; a chest without its row raises nothing.
fn report_opened(world: &mut World, plan: &BlossomChestPlan) {
    let gadget_id = world
        .get::<Gadget>(plan.gadget)
        .map(|gadget| gadget.gadget_id);
    let chest_id = world
        .get::<BlossomChest>(plan.gadget)
        .map(|chest| chest.blossom_chest_id);
    let data = world.resource::<GameData>().0.clone();
    let row = chest_id.and_then(|id| data.exploration().blossom_chests.get(id));
    let (Some(gadget_id), Some(row)) = (gadget_id, row) else {
        return;
    };

    let opened = BlossomChestOpened {
        uid: plan.uid,
        gadget_id,
        refresh_type: row.refresh_type.code().unwrap_or(0),
    };
    emit(world, opened);
}

/// Official `start`: a chest back from its save with a `dead_time` keeps counting down.
pub(crate) fn start(world: &mut World, gadget: Entity) {
    let dead_time = world
        .get::<BlossomChest>(gadget)
        .map_or(0, |chest| chest.dead_time);
    if dead_time != 0 {
        start_life_timer(world, gadget, dead_time);
    }
}

/// A claimed chest keeps the life it had left, resent, so a reload's `start` adds no rewind.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    if back == 0 {
        return;
    }

    let mut chests = world.query::<(Entity, &mut BlossomChest)>();
    let mut timed = Vec::new();
    for (gadget, mut chest) in chests.iter_mut(world) {
        if chest.dead_time != 0 {
            chest.dead_time = chest.dead_time.saturating_sub(back);
            timed.push((gadget, chest.dead_time));
        }
    }
    // Equal deadlines fire in timer id order, which these schedules hand out.
    timed.sort_unstable_by_key(|&(gadget, _)| entity_id_order(world, gadget));

    for (gadget, dead_time) in timed {
        start_life_timer(world, gadget, dead_time);
        notify_info(world, gadget);
    }
}

/// Official `startLifeTimer`; a timer of an older `dead_time` finds another and does nothing.
fn start_life_timer(world: &mut World, gadget: Entity, dead_time: u32) {
    let life = dead_time.saturating_sub(now_s(world)).max(1);
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(life.into()),
        repeat: Repeat::Once,
        owner: gadget,
        callback: on_life_over,
        payload: dead_time.into(),
    };
    if let Err(error) = schedule(world, timer) {
        warn!("blossom chest {gadget} life timer not started: {error}");
    }
}

fn on_life_over(world: &mut World, fired: Fired) {
    let due = world
        .get::<BlossomChest>(fired.owner)
        .is_some_and(|chest| u64::from(chest.dead_time) == fired.payload);
    if due {
        destroy(world, fired.owner);
    }
}

/// Official `destroySelf`: interact off, dead and gone, then `EVENT_BLOSSOM_CHEST_DIE`.
fn destroy(world: &mut World, gadget: Entity) {
    let Some(source_eid) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };
    let from = world.get::<FromGroup>(gadget).copied();
    if let Some(key) = point_key(world, gadget) {
        world.resource_mut::<RewardPoints>().destroy(key);
    }
    write_interactable(world, gadget, Interactable::Disabled);
    if let Some(from) = from {
        report_death(world, gadget, from, Some(source_eid), None);
    }
    leave_dead(world, gadget);

    let Some(from) = from else {
        return;
    };
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        source_eid: Some(source_eid),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::BlossomChestDie, target, evt),
    );
}

/// Official `notifyBlossomChestInfo`, to the chest's viewers.
fn notify_info(world: &mut World, gadget: Entity) {
    let Some(entity_id) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };
    let Some(info) = world
        .get::<BlossomChest>(gadget)
        .and_then(|chest| chest_info(world, chest))
    else {
        return;
    };
    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let notify = BlossomChestInfoNotify {
        entity_id: entity_id.raw(),
        blossom_chest_info: Some(info),
        ..BlossomChestInfoNotify::default()
    };
    send(world, Recipient::Players(viewers), notify);
}

/// Official `fillBlossomChestInfo`; `None` without its chest row, as official fails it.
fn chest_info(world: &World, chest: &BlossomChest) -> Option<BlossomChestInfo> {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data
        .exploration()
        .blossom_chests
        .get(chest.blossom_chest_id)
    else {
        debug!("blossom chest {} has no row", chest.blossom_chest_id);
        return None;
    };
    let uids = |set: &BTreeSet<Uid>| set.iter().map(|uid| uid.0).collect();

    Some(BlossomChestInfo {
        resin: row.resin,
        qualify_uid_list: uids(&chest.qualify),
        remain_uid_list: uids(&chest.remain),
        dead_time: chest.dead_time,
        blossom_refresh_type: row.refresh_type.code().unwrap_or(0),
        refresh_id: chest.refresh_id,
        ..BlossomChestInfo::default()
    })
}

/// 039's `InfoHooks::entity`, after the gadget's own: the chest content.
pub(crate) fn blossom_chest_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(chest) = world.get::<BlossomChest>(entity) else {
        return;
    };
    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };
    let content = chest_info(world, chest).map(scene_gadget_info::Content::BlossomChest);
    gadget.content = content;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::Recipient;
    use open_shen_proto::game::{
        BlossomChestInfoNotify, SceneEntityAppearNotify, scene_entity_info, scene_gadget_info,
    };
    use open_shen_types::{ItemId, Vec3};
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::world::{WorldMode, set_mode};

    use super::*;
    use crate::consts::GadgetState;
    use crate::gadget::Gadget;
    use crate::gadget::GadgetStateComp;
    use crate::reward::ReunionPrivilegeRead;
    use crate::state::set_state;
    use crate::testing::{
        BLOSSOM_CHEST, BLOSSOM_CHEST_GADGET, CHEST, CONDENSED_RESIN, DRAGON_SPINE_REFRESH,
        FREE_BLOSSOM_CHEST, GUEST, Harness, OWNER, TRANSIENT_RESIN,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const DROP: DropId = DropId(207000400);

    fn source() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {CHEST}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, is_blossom_chest = true }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"chest_die\", \
               event = EventType.EVENT_BLOSSOM_CHEST_DIE, source = \"\", \
               action = \"action_chest_die\", trigger_count = 0 }}, \
             {{ config_id = 12, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ triggers = {{ \"chest_die\", \"died\" }}, rand_weight = 100 }} }}\n\
             function action_chest_die(context, evt) \
               Record(context, \"chest die \" .. evt.param1) end\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    fn chest_for(uids: &[Uid], blossom_chest_id: u32) -> BlossomChest {
        let uids: BTreeSet<Uid> = uids.iter().copied().collect();
        BlossomChest {
            blossom_chest_id,
            drop: DROP,
            refresh_id: 1,
            qualify: uids.clone(),
            remain: uids,
            dead_time: 0,
        }
    }

    /// The owner viewing group 7 with no chest yet.
    fn harness() -> (Harness, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        harness.log();
        harness.sent_kinds();
        (harness, group)
    }

    fn created(uids: &[Uid], blossom_chest_id: u32) -> (Harness, Entity) {
        let (mut harness, group) = harness();
        let chest = chest_for(uids, blossom_chest_id);
        let gadget = create(&mut harness.world, group, ConfigId(1), chest).unwrap();
        harness.settle();
        (harness, gadget)
    }

    fn try_plan(
        harness: &Harness,
        uid: Uid,
        gadget: Entity,
        cost: ResinCostType,
    ) -> Result<BlossomChestPlan, Retcode> {
        plan(&harness.world, harness.player(uid), gadget, cost, 1)
    }

    fn edit(harness: &mut Harness, gadget: Entity, change: impl FnOnce(&mut BlossomChest)) {
        change(&mut harness.world.get_mut::<BlossomChest>(gadget).unwrap());
    }

    fn now_s(harness: &Harness) -> u32 {
        u32::try_from(harness.world.resource::<WallClock>().now().0 / 1000).unwrap()
    }

    #[test]
    fn a_created_chest_appears_with_its_blossom_info() {
        let (mut harness, group) = harness();
        let chest = chest_for(&[OWNER], BLOSSOM_CHEST);

        let gadget = create(&mut harness.world, group, ConfigId(1), chest.clone()).unwrap();
        harness.settle();

        assert!(is_blossom_chest(&harness.world, gadget));
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find_map(|info| match &info.entity {
                Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.content.clone(),
                _ => None,
            });
        let expected = BlossomChestInfo {
            resin: 20,
            qualify_uid_list: vec![OWNER.0],
            remain_uid_list: vec![OWNER.0],
            dead_time: 0,
            blossom_refresh_type: 1,
            refresh_id: 1,
            ..BlossomChestInfo::default()
        };
        assert_eq!(
            info,
            Some(scene_gadget_info::Content::BlossomChest(expected))
        );
        let again = create(&mut harness.world, group, ConfigId(1), chest);
        assert!(matches!(again, Err(BlossomChestError::Alive(ConfigId(1)))));
    }

    #[test]
    fn a_created_chest_takes_its_rows_chest_gadget_and_a_row_without_one_the_scripts() {
        let gadget_of = |blossom_chest_id| {
            let (harness, gadget) = created(&[OWNER], blossom_chest_id);
            harness.world.get::<Gadget>(gadget).unwrap().gadget_id
        };

        assert_eq!(gadget_of(BLOSSOM_CHEST), BLOSSOM_CHEST_GADGET);
        assert_eq!(gadget_of(FREE_BLOSSOM_CHEST), CHEST);
    }

    #[test]
    fn a_claim_checks_lock_life_qualification_and_taken_in_official_order() {
        let (mut harness, gadget) = created(&[GUEST], BLOSSOM_CHEST);
        let normal = ResinCostType::NORMAL;
        let refused = |harness: &Harness| try_plan(harness, OWNER, gadget, normal).unwrap_err();

        assert_eq!(refused(&harness), Retcode::BLOSSOM_CHEST_NO_QUALIFICATION);
        let past = now_s(&harness) - 1;
        edit(&mut harness, gadget, |chest| chest.dead_time = past);
        assert_eq!(refused(&harness), Retcode::BLOSSOM_CHEST_LIFE_TIME_OVER);
        set_state(&mut harness.world, gadget, 103).unwrap();
        assert_eq!(refused(&harness), Retcode::CHEST_IS_LOCKED);

        set_state(&mut harness.world, gadget, GadgetState::CHEST_OPENED).unwrap();
        edit(&mut harness, gadget, |chest| {
            chest.dead_time = 0;
            chest.qualify.insert(OWNER);
        });
        assert_eq!(refused(&harness), Retcode::BLOSSOM_CHEST_HAS_TAKEN);
        edit(&mut harness, gadget, |chest| {
            chest.remain.insert(OWNER);
        });
        assert!(try_plan(&harness, OWNER, gadget, normal).is_ok());
    }

    #[test]
    fn a_guest_below_the_hosts_world_level_is_refused() {
        let (mut harness, gadget) = created(&[OWNER, GUEST], BLOSSOM_CHEST);
        harness.add_guest();
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));
        harness.world.entity_mut(owner).insert(WorldLevel(5));
        harness.world.entity_mut(guest).insert(WorldLevel(3));

        let normal = ResinCostType::NORMAL;
        let refused = try_plan(&harness, GUEST, gadget, normal);
        assert_eq!(refused, Err(Retcode::BLOSSOM_CHEST_GUEST_WORLD_LEVEL));

        harness.world.entity_mut(guest).insert(WorldLevel(5));
        assert!(try_plan(&harness, GUEST, gadget, normal).is_ok());
    }

    #[test]
    fn original_resin_pays_the_row_resin_for_one_roll_and_condensed_three() {
        let (harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);

        let normal = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        let condensed = try_plan(&harness, OWNER, gadget, ResinCostType::CONDENSE).unwrap();

        let resin = ItemCount {
            item: ItemId(106),
            count: 20,
        };
        assert_eq!(
            (normal.cost, normal.drop, normal.drop_count),
            (Some(ClaimCost::Items(resin)), DROP, 1)
        );
        let one = ItemCount {
            item: CONDENSED_RESIN,
            count: 1,
        };
        let condensed_cost = Some(ClaimCost::Items(one));
        assert_eq!((condensed.cost, condensed.drop_count), (condensed_cost, 3));
    }

    #[test]
    fn a_claim_counts_under_its_refresh_rows_item_limit_or_else_blossom_chest_drop() {
        let (mut harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);
        let normal = ResinCostType::NORMAL;
        let limit =
            |harness: &Harness| try_plan(harness, OWNER, gadget, normal).unwrap().item_limit;

        assert_eq!(limit(&harness), ItemLimitType::BLOSSOM_CHEST_DROP);
        edit(&mut harness, gadget, |chest| {
            chest.refresh_id = DRAGON_SPINE_REFRESH
        });
        assert_eq!(limit(&harness), ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP);
    }

    #[test]
    fn a_reunion_privilege_claim_is_refused_before_its_times_are_checked() {
        let (harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);
        let player = harness.player(OWNER);

        let reunion = ResinCostType::REUNION_PRIVILEGE;
        let refused = plan(&harness.world, player, gadget, reunion, 2);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    /// Valid only for the Mora blossom, as 7.2's privilege row lists it.
    fn mora_privilege(_: &World, _: Entity, claim: PrivilegeClaim<'_>) -> bool {
        claim == PrivilegeClaim::Blossom("BLOSSOM_REFRESH_SCOIN")
    }

    #[test]
    fn a_reunion_privilege_claim_pays_one_claims_resin_for_two_rolls() {
        let (mut harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);
        harness
            .world
            .insert_resource(ReunionPrivilegeRead(mora_privilege));

        let reunion = ResinCostType::REUNION_PRIVILEGE;
        let planned = try_plan(&harness, OWNER, gadget, reunion).unwrap();
        let twice = plan(&harness.world, harness.player(OWNER), gadget, reunion, 2);

        let resin = ItemCount {
            item: ItemId(106),
            count: 20,
        };
        assert_eq!(
            (planned.cost, planned.drop_count),
            (Some(ClaimCost::Items(resin)), 2)
        );
        assert_eq!(twice, Err(Retcode::GADGET_INTERACT_PARAM_ERROR));
    }

    #[test]
    fn a_reunion_privilege_claim_is_refused_for_a_refresh_type_it_does_not_cover() {
        let (mut harness, gadget) = created(&[OWNER], FREE_BLOSSOM_CHEST);
        harness
            .world
            .insert_resource(ReunionPrivilegeRead(mora_privilege));

        let refused = try_plan(&harness, OWNER, gadget, ResinCostType::REUNION_PRIVILEGE);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn an_op_activity_claim_is_priced_as_original_resin() {
        let (harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);

        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::OP_ACTIVITY).unwrap();

        let resin = ItemCount {
            item: ItemId(106),
            count: 20,
        };
        assert_eq!(planned.cost, Some(ClaimCost::Items(resin)));
        assert_eq!(planned.refresh_id, 1);
    }

    #[test]
    fn a_double_claim_pays_twice_the_row_resin_for_two_rolls() {
        let (harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);
        let player = harness.player(OWNER);

        let double = plan(&harness.world, player, gadget, ResinCostType::NORMAL, 2).unwrap();
        let triple = plan(&harness.world, player, gadget, ResinCostType::NORMAL, 3);

        let resin = ItemCount {
            item: ItemId(106),
            count: 40,
        };
        assert_eq!(
            (double.cost, double.drop_count),
            (Some(ClaimCost::Items(resin)), 2)
        );
        assert_eq!(triple, Err(Retcode::GADGET_INTERACT_PARAM_ERROR));
    }

    #[test]
    fn transient_resin_and_primogems_pay_for_three_rolls_as_condensed_resin_does() {
        let (harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);

        let transient = try_plan(&harness, OWNER, gadget, ResinCostType::TIMING).unwrap();
        let primogems = try_plan(&harness, OWNER, gadget, ResinCostType::HCOIN).unwrap();

        let one = ItemCount {
            item: TRANSIENT_RESIN,
            count: 1,
        };
        let transient_cost = Some(ClaimCost::Items(one));
        assert_eq!((transient.cost, transient.drop_count), (transient_cost, 3));
        let primogem_cost = Some(ClaimCost::Primogems);
        assert_eq!((primogems.cost, primogems.drop_count), (primogem_cost, 3));
    }

    #[test]
    fn a_free_chest_costs_nothing_and_condensed_resin_is_refused_on_it() {
        let (harness, gadget) = created(&[OWNER], FREE_BLOSSOM_CHEST);

        let free = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        let condensed = try_plan(&harness, OWNER, gadget, ResinCostType::CONDENSE);

        assert_eq!((free.cost, free.drop_count), (None, 1));
        assert_eq!(condensed, Err(Retcode::INVALID_REPLACE_RESIN_COUNT));
    }

    #[test]
    fn a_single_player_claim_destroys_the_chest_and_raises_blossom_chest_die() {
        let (mut harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);
        let id = harness.entity_id(gadget);

        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        assert_eq!(harness.log(), ["7 died 1", "7 chest die 1"]);
        assert!(harness.world.get::<InScene>(gadget).is_none());
        harness.assert_died_then_left(id);
    }

    #[test]
    fn a_claim_tells_who_opened_a_chest_of_which_refresh_type() {
        let (mut harness, gadget) = created(&[OWNER], BLOSSOM_CHEST);

        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        let opened = BlossomChestOpened {
            uid: OWNER,
            gadget_id: BLOSSOM_CHEST_GADGET,
            refresh_type: 1,
        };
        assert_eq!(harness.events::<BlossomChestOpened>(), [opened]);
    }

    #[test]
    fn a_reloaded_group_brings_its_blossom_chest_back_with_its_claims() {
        let (mut harness, gadget) = created(&[OWNER, GUEST], BLOSSOM_CHEST);
        let dead_time = now_s(&harness) + 10;
        edit(&mut harness, gadget, |chest| {
            chest.remain.remove(&OWNER);
            chest.dead_time = dead_time;
        });
        let expected = harness.world.get::<BlossomChest>(gadget).unwrap().clone();
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        let group = harness.group(scene, 7).unwrap();

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);

        let back = harness.gadget(group, 1).unwrap();
        let gadget_id = harness.world.get::<Gadget>(back).unwrap().gadget_id;
        assert_eq!(gadget_id, BLOSSOM_CHEST_GADGET);
        assert_eq!(harness.world.get::<BlossomChest>(back), Some(&expected));
        harness.advance(Duration::from_secs(10));
        assert!(harness.world.get::<InScene>(back).is_none());
    }

    #[test]
    fn a_clock_set_back_keeps_a_claimed_chest_its_remaining_life_and_resends_it() {
        let (mut harness, gadget) = created(&[OWNER, GUEST], BLOSSOM_CHEST);
        set_mode(&mut harness.world, WorldMode::Multi);
        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();
        harness.sent_kinds();
        let dead_time = harness.world.get::<BlossomChest>(gadget).unwrap().dead_time;
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        let group = harness.group(scene, 7).unwrap();
        let now = harness.world.resource::<WallClock>().now();

        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();
        let resent = harness.sent::<BlossomChestInfoNotify>();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);

        let moved = dead_time - 3600;
        let info = resent[0].1.blossom_chest_info.clone().unwrap();
        assert_eq!((resent.len(), info.dead_time), (1, moved));
        let back = harness.gadget(group, 1).unwrap();
        let held = harness.world.get::<BlossomChest>(back).unwrap();
        assert_eq!(held.dead_time, moved);
        harness.advance(Duration::from_secs(10));
        assert!(harness.world.get::<InScene>(back).is_none());
    }

    #[test]
    fn a_coop_claim_keeps_the_chest_for_ten_seconds_then_it_goes() {
        let (mut harness, gadget) = created(&[OWNER, GUEST], BLOSSOM_CHEST);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness.sent_kinds();

        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        let held = harness.world.get::<BlossomChest>(gadget).unwrap().clone();
        assert_eq!(held.remain, BTreeSet::from([GUEST]));
        assert_eq!(held.dead_time, now_s(&harness) + 10);
        assert_eq!(
            harness.world.get::<GadgetStateComp>(gadget),
            Some(&GadgetStateComp(GadgetState::CHEST_OPENED))
        );
        let sent = harness.sent::<BlossomChestInfoNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        let info = sent[0].1.blossom_chest_info.clone().unwrap();
        assert_eq!(info.remain_uid_list, [GUEST.0]);
        let taken = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL);
        assert_eq!(taken, Err(Retcode::BLOSSOM_CHEST_HAS_TAKEN));
        assert!(harness.log().is_empty());

        harness.advance(Duration::from_secs(10));

        assert_eq!(harness.log(), ["7 died 1", "7 chest die 1"]);
        assert!(harness.world.get::<InScene>(gadget).is_none());
    }

    #[test]
    fn a_blossom_chest_records_its_reward_point_until_it_goes() {
        let (mut harness, gadget) = created(&[OWNER, GUEST], BLOSSOM_CHEST);
        set_mode(&mut harness.world, WorldMode::Multi);
        let key = (GroupId(7), ConfigId(1));
        let point = |harness: &Harness| {
            let points = harness.world.resource::<RewardPoints>();
            points.get(key.0, key.1).cloned()
        };
        let created = point(&harness).unwrap();
        assert_eq!(created.create_time, now_s(&harness));
        assert_eq!(created.remain, BTreeSet::from([OWNER, GUEST]));

        let planned = try_plan(&harness, OWNER, gadget, ResinCostType::NORMAL).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();
        assert_eq!(point(&harness).unwrap().remain, BTreeSet::from([GUEST]));

        harness.advance(Duration::from_secs(10));
        assert!(point(&harness).is_none());
    }
}
