//! General reward gadgets: who may take a gadget's reward, shown on its appear.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    GadgetGeneralRewardInfo, GadgetGeneralRewardInfoNotify, ResinCostType, Retcode,
};
use open_shen_types::{GadgetId, GroupId, ItemCount, ItemId, ItemLimitType, RewardId, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, Group};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::warn;

use crate::consts::GadgetState;
use crate::gadget::{Gadget, Interactable, leave_dead, now_s, report_death};
use crate::state::{set_state, write_interactable};

const ORIGINAL_RESIN: ItemId = ItemId(106);

/// Rolls a condensed resin claim pays: 7.2's recipe takes 60 resin, three claims; 3.4 rolled two.
pub const CONDENSED_ROLLS: u32 = 3;

/// Claims one 7.2 request pays for at once; the client offers no more than two.
pub const MAX_CLAIM_TIMES: u32 = 2;

/// Official's slab camp, Aster mid and treasure map spot creators all pass 10.
const SCRIPT_DESTROY_CD: u32 = 10;

/// Official `GroupGadgetGeneralRewardParam`; the appear carries it, only a take notifies.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GeneralReward {
    pub reward_id: RewardId,
    /// Official `GeneralRewardBin`'s drop fields, paid instead of a reward id.
    pub drop: Option<RewardDrop>,
    /// Official `qualify_info_map`'s drop per player, taken over `drop`.
    pub player_drops: BTreeMap<Uid, RewardDrop>,
    pub qualified: BTreeSet<Uid>,
    pub remaining: BTreeSet<Uid>,
    /// Original resin each take costs; 0 is free.
    pub resin: u32,
    /// Unix time, 0 until a co-op take sets it `destroy_cd_s` ahead.
    pub dead_time_s: u32,
    pub destroy_cd_s: u32,
    /// Its creator's, official `item_limit_type`; the take and its drops count under it.
    pub item_limit: ItemLimitType,
}

/// `drop_num` rolls of `drop_id`, then each `drop_map` drop id rolled its count of times.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewardDrop {
    pub drop_id: u32,
    pub drop_num: u32,
    pub drop_map: BTreeMap<u32, u32>,
}

impl GeneralReward {
    /// Every qualified player still to take it.
    pub fn for_players(reward_id: RewardId, players: BTreeSet<Uid>) -> Self {
        Self {
            reward_id,
            drop: None,
            player_drops: BTreeMap::new(),
            remaining: players.clone(),
            qualified: players,
            resin: 0,
            dead_time_s: 0,
            destroy_cd_s: SCRIPT_DESTROY_CD,
            item_limit: ItemLimitType::NONE,
        }
    }

    /// The drop form, as treasure map spots pay; no reward id.
    pub fn for_drop(drop: RewardDrop, players: BTreeSet<Uid>) -> Self {
        Self {
            drop: Some(drop),
            ..Self::for_players(RewardId(0), players)
        }
    }
}

/// The seam checks and pays `cost`, grants or drops the reward, then calls `apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneralRewardPlan {
    pub gadget: Entity,
    pub uid: Uid,
    pub cost: Option<ItemCount>,
    pub reward_id: RewardId,
    pub drop: Option<RewardDrop>,
    /// The script's `autopick`: a rolled `drop_id` goes to the bag when it all fits.
    pub auto_pick: bool,
    pub item_limit: ItemLimitType,
}

/// Official `TakeGeneralRewardEvent`, to the taker's activities; `group_id` is 0 outside one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneralRewardTaken {
    pub uid: Uid,
    pub group_id: GroupId,
    pub gadget_id: GadgetId,
}

impl Event for GeneralRewardTaken {}

/// Official `GeneralRewardDestroyEvent`, to the scene owner; `group_id` is 0 outside a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneralRewardDestroyed {
    pub group_id: GroupId,
}

impl Event for GeneralRewardDestroyed {}

pub fn is_general_reward(world: &World, gadget: Entity) -> bool {
    world.get::<GeneralReward>(gadget).is_some()
}

/// Official `interactCheck`; read-only.
pub fn plan(
    world: &World,
    player: Entity,
    gadget: Entity,
    cost_type: ResinCostType,
) -> Result<GeneralRewardPlan, Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let reward = world.get::<GeneralReward>(gadget).ok_or(Retcode::FAIL)?;
    if reward.dead_time_s != 0 && now_s(world) >= reward.dead_time_s {
        return Err(Retcode::GENERAL_REWARD_LIFE_TIME_OVER);
    }
    if !reward.qualified.contains(&uid) {
        return Err(Retcode::GENERAL_REWARD_NO_QUALIFICATION);
    }
    if !reward.remaining.contains(&uid) {
        return Err(Retcode::GENERAL_REWARD_HAS_TAKEN);
    }
    // Official's material cost needs an `item_param`, which no creator gives.
    if cost_type == ResinCostType::MATERIAL {
        return Err(Retcode::FAIL);
    }

    let cost = (reward.resin != 0).then_some(ItemCount {
        item: ORIGINAL_RESIN,
        count: reward.resin,
    });

    Ok(GeneralRewardPlan {
        gadget,
        uid,
        cost,
        reward_id: reward.reward_id,
        drop: reward
            .player_drops
            .get(&uid)
            .or(reward.drop.as_ref())
            .cloned(),
        auto_pick: auto_pick(world, gadget),
        item_limit: reward.item_limit,
    })
}

/// 0 and 1 are one claim; more only with original resin, up to `MAX_CLAIM_TIMES`.
pub fn claim_times(cost_type: ResinCostType, times: u32) -> Result<u32, Retcode> {
    let times = times.max(1);
    let allowed = if cost_type == ResinCostType::NORMAL {
        MAX_CLAIM_TIMES
    } else {
        1
    };

    if times > allowed {
        return Err(Retcode::GADGET_INTERACT_PARAM_ERROR);
    }

    Ok(times)
}

/// What a resin claim spends; the seam prices `Primogems`, the world crates never see the ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimCost {
    Items(ItemCount),
    /// The 7.2 `HCOIN` claim: today's `BuyResinReq` price, counted as that day's purchase.
    Primogems,
}

/// Official's Reunion privilege rolls; its double limit never cuts them, a day's uses stay below.
pub const PRIVILEGE_ROLLS: u32 = 2;

/// What a Reunion privilege claim doubles, by the privilege row's sub type name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivilegeClaim<'a> {
    /// A domain's reward tree, by its dungeon's type.
    Dungeon(&'a str),
    /// A ley line blossom chest, by its chest row's refresh type.
    Blossom(&'a str),
}

/// Official `isReunionPrivilegeValid`; the game installs it when Stellar Reunion is built in.
#[derive(Resource, Clone, Copy)]
pub struct ReunionPrivilegeRead(pub fn(&World, Entity, PrivilegeClaim<'_>) -> bool);

/// False while nothing is installed, as official answers with no reunion running, or unnamed.
pub fn reunion_privilege_valid(world: &World, player: Entity, claim: PrivilegeClaim<'_>) -> bool {
    let (PrivilegeClaim::Dungeon(name) | PrivilegeClaim::Blossom(name)) = claim;
    if name.is_empty() {
        return false;
    }
    world
        .get_resource::<ReunionPrivilegeRead>()
        .is_some_and(|read| (read.0)(world, player, claim))
}

/// `(item, original resin it replaces)` params of the 7.2 stand-ins for one claim's resin.
const CONDENSE_PARAM: &str = "CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT";
const FRAGILE_PARAM: &str = "CONST_VALUE_FRAGILE_RESIN_PARAM";
const TIMING_PARAM: &str = "CONST_VALUE_TIMING_RESIN_PARAM";

/// Slot 3 is the original resin one purchase buys.
const RESIN_PARAM: &str = "CONST_VALUE_RESIN_PARAM";
const RESIN_PARAM_BUY_AMOUNT: usize = 3;

/// The 7.2 stand-ins for `original` resin, each paying `CONDENSED_ROLLS` rolls; `None` for others.
pub fn stand_in_cost(
    world: &World,
    cost_type: ResinCostType,
    original: Option<ItemCount>,
) -> Option<Result<ClaimCost, Retcode>> {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let param = match cost_type {
        ResinCostType::CONDENSE => CONDENSE_PARAM,
        ResinCostType::FRAGILE => FRAGILE_PARAM,
        ResinCostType::TIMING => TIMING_PARAM,
        ResinCostType::HCOIN => {
            // One purchase buys the original resin of exactly `CONDENSED_ROLLS` claims.
            let bought = consts.u32_at(RESIN_PARAM, RESIN_PARAM_BUY_AMOUNT);
            let replaces = bought.filter(|amount| amount % CONDENSED_ROLLS == 0);
            let replaces = replaces.map(|amount| amount / CONDENSED_ROLLS);
            let cost = replaces_original(original, replaces).map(|()| ClaimCost::Primogems);
            return Some(cost);
        }
        _ => return None,
    };

    let item = consts.u32_at(param, 0);
    let replaces = consts.u32_at(param, 1);
    let cost = replaces_original(original, replaces).and_then(|()| {
        let item = item.ok_or(Retcode::INVALID_REPLACE_RESIN_COUNT)?;
        Ok(ClaimCost::Items(ItemCount {
            item: ItemId(item),
            count: 1,
        }))
    });
    Some(cost)
}

/// Official `getCostItemParam`: a stand-in only replaces exactly its count of original resin.
fn replaces_original(original: Option<ItemCount>, replaces: Option<u32>) -> Result<(), Retcode> {
    let resin = original.filter(|cost| cost.item == ORIGINAL_RESIN && cost.count != 0);
    match (resin, replaces) {
        (Some(resin), Some(replaces)) if resin.count == replaces => Ok(()),
        _ => Err(Retcode::INVALID_REPLACE_RESIN_COUNT),
    }
}

/// Official copies the script config's `is_auto_pick` onto the reward at creation.
fn auto_pick(world: &World, gadget: Entity) -> bool {
    let Some(from) = world.get::<FromGroup>(gadget) else {
        return false;
    };
    let Some(group) = world.get::<Group>(from.group) else {
        return false;
    };
    let mut gadgets = group.script.gadgets.iter();

    gadgets.any(|script| script.config_id == from.config_id && script.autopick)
}

/// Official `interact` after the items: the take, state 102, the events, then it goes or waits.
pub fn apply(world: &mut World, plan: &GeneralRewardPlan) {
    let Some(mut reward) = world.get_mut::<GeneralReward>(plan.gadget) else {
        return;
    };
    reward.remaining.remove(&plan.uid);
    let everyone_took = reward.remaining.is_empty();
    let (dead_time, destroy_cd) = (reward.dead_time_s, reward.destroy_cd_s);

    if let Err(error) = set_state(world, plan.gadget, GadgetState::CHEST_OPENED) {
        warn!("general reward {} not set opened: {error}", plan.gadget);
    }
    report_taken(world, plan);

    let coop = world
        .get_resource::<WorldState>()
        .is_some_and(|state| state.mode == WorldMode::Multi);
    if everyone_took || !coop {
        destroy(world, plan.gadget);
        return;
    }
    if dead_time == 0 && destroy_cd != 0 {
        let dead_time = now_s(world).saturating_add(destroy_cd);
        if let Some(mut reward) = world.get_mut::<GeneralReward>(plan.gadget) {
            reward.dead_time_s = dead_time;
        }
        start_life_timer(world, plan.gadget, dead_time);
    }

    notify_info(world, plan.gadget);
}

/// `TakeGeneralRewardEvent` to the taker, then `EVENT_GENERAL_REWARD_TAKEN` on the group.
fn report_taken(world: &mut World, plan: &GeneralRewardPlan) {
    let Some(gadget_id) = world.get::<Gadget>(plan.gadget).map(|held| held.gadget_id) else {
        return;
    };
    let from = world.get::<FromGroup>(plan.gadget).copied();
    let taken = GeneralRewardTaken {
        uid: plan.uid,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        gadget_id,
    };
    emit(world, taken);

    let Some(from) = from else {
        return;
    };
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: gadget_id.0.into(),
        source_eid: world
            .get::<InScene>(plan.gadget)
            .map(|in_scene| in_scene.id),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::GeneralRewardTaken, target, evt),
    );
}

/// Official `start`: a dead time already set, as a restored one is, starts its life timer.
pub(crate) fn start(world: &mut World, gadget: Entity) {
    let dead_time = world
        .get::<GeneralReward>(gadget)
        .map_or(0, |reward| reward.dead_time_s);
    if dead_time != 0 {
        start_life_timer(world, gadget, dead_time);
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
        warn!("general reward {gadget} life timer not started: {error}");
    }
}

fn on_life_over(world: &mut World, fired: Fired) {
    let due = world
        .get::<GeneralReward>(fired.owner)
        .is_some_and(|reward| u64::from(reward.dead_time_s) == fired.payload);
    if due {
        destroy(world, fired.owner);
    }
}

/// Official `destroySelf`: owner's event, interact off, gone, then `EVENT_GENERAL_REWARD_DIE`.
fn destroy(world: &mut World, gadget: Entity) {
    let Some(source_eid) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };
    let from = world.get::<FromGroup>(gadget).copied();
    let group_id = from.map_or(GroupId(0), |from| from.group_id);
    emit(world, GeneralRewardDestroyed { group_id });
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
        GroupEvent::new(EventType::GeneralRewardDie, target, evt),
    );
}

/// Official `notifyGeneralRewardInfo`, to the gadget's viewers.
fn notify_info(world: &mut World, gadget: Entity) {
    let Some(entity_id) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };
    let Some(info) = world.get::<GeneralReward>(gadget).map(info) else {
        return;
    };
    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let notify = GadgetGeneralRewardInfoNotify {
        entity_id: entity_id.raw(),
        general_reward_info: Some(info),
        ..GadgetGeneralRewardInfoNotify::default()
    };
    send(world, Recipient::Players(viewers), notify);
}

/// Official `fillGeneralRewardInfo`; no creator gives an `item_param`.
pub(crate) fn info(reward: &GeneralReward) -> GadgetGeneralRewardInfo {
    let uids = |set: &BTreeSet<Uid>| set.iter().map(|uid| uid.0).collect();
    GadgetGeneralRewardInfo {
        resin: reward.resin,
        dead_time: reward.dead_time_s,
        qualify_uid_list: uids(&reward.qualified),
        remain_uid_list: uids(&reward.remaining),
        ..GadgetGeneralRewardInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        GadgetBornType, SceneEntityInfo, scene_entity_info, scene_gadget_info,
    };
    use open_shen_types::Vec3;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::gadget::{GadgetSpawn, GadgetStateComp, scene_gadget_info, spawn_gadget};
    use crate::testing::{
        CONDENSED_RESIN, FRAGILE_RESIN, GUEST, Harness, OWNER, PLAIN, TRANSIENT_RESIN, WORKTOP,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const REWARD: RewardId = RewardId(3_031_008);

    fn source() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"taken\", \
               event = EventType.EVENT_GENERAL_REWARD_TAKEN, source = \"\", \
               action = \"action_taken\", trigger_count = 0 }}, \
             {{ config_id = 12, name = \"reward_die\", \
               event = EventType.EVENT_GENERAL_REWARD_DIE, source = \"\", \
               action = \"action_reward_die\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"taken\", \"reward_die\" }}, \
               rand_weight = 100 }} }}\n\
             function action_taken(context, evt) \
               Record(context, \"taken \" .. evt.param1 .. \" \" .. evt.param2) end\n\
             function action_reward_die(context, evt) \
               Record(context, \"reward die \" .. evt.param1) end\n"
        )
    }

    /// The owner viewing group 7's gadget 1, which qualifies `uids` for the reward.
    fn rewarded(uids: &[Uid]) -> (Harness, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).unwrap();
        let players = uids.iter().copied().collect();
        let reward = GeneralReward::for_players(REWARD, players);
        harness.world.entity_mut(gadget).insert(reward);
        harness.settle();
        harness.log();
        harness.sent_kinds();
        (harness, gadget)
    }

    fn try_plan(harness: &Harness, uid: Uid, gadget: Entity) -> Result<GeneralRewardPlan, Retcode> {
        let normal = ResinCostType::NORMAL;
        plan(&harness.world, harness.player(uid), gadget, normal)
    }

    fn edit(harness: &mut Harness, gadget: Entity, change: impl FnOnce(&mut GeneralReward)) {
        change(&mut harness.world.get_mut::<GeneralReward>(gadget).unwrap());
    }

    fn now_s(harness: &Harness) -> u32 {
        u32::try_from(harness.world.resource::<WallClock>().now().0 / 1000).unwrap()
    }

    #[test]
    fn a_general_reward_gadget_shows_its_uids_on_its_appear_without_a_notify() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: WORKTOP,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        let gadget = spawn_gadget(&mut harness.world, spawn).unwrap();

        let players = BTreeSet::from([Uid(1), Uid(2)]);
        let reward = GeneralReward {
            resin: 20,
            ..GeneralReward::for_players(RewardId(3_031_008), players)
        };
        harness.world.entity_mut(gadget).insert(reward);
        harness.settle();

        assert!(harness.sent::<GadgetGeneralRewardInfoNotify>().is_empty());
        let expected = GadgetGeneralRewardInfo {
            resin: 20,
            qualify_uid_list: vec![1, 2],
            remain_uid_list: vec![1, 2],
            ..GadgetGeneralRewardInfo::default()
        };
        let mut appear = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut appear);
        let Some(scene_entity_info::Entity::Gadget(shown)) = appear.entity else {
            panic!("no gadget member");
        };
        let content = Some(scene_gadget_info::Content::GeneralReward(expected));
        assert_eq!(shown.content, content);
    }

    #[test]
    fn a_take_checks_life_qualification_and_taken_in_official_order() {
        let (mut harness, gadget) = rewarded(&[GUEST]);
        let refused = |harness: &Harness| try_plan(harness, OWNER, gadget).unwrap_err();

        let past = now_s(&harness) - 1;
        edit(&mut harness, gadget, |reward| reward.dead_time_s = past);
        assert_eq!(refused(&harness), Retcode::GENERAL_REWARD_LIFE_TIME_OVER);
        edit(&mut harness, gadget, |reward| reward.dead_time_s = 0);
        assert_eq!(refused(&harness), Retcode::GENERAL_REWARD_NO_QUALIFICATION);

        edit(&mut harness, gadget, |reward| {
            reward.qualified.insert(OWNER);
        });
        assert_eq!(refused(&harness), Retcode::GENERAL_REWARD_HAS_TAKEN);
        edit(&mut harness, gadget, |reward| {
            reward.remaining.insert(OWNER);
        });
        let planned = try_plan(&harness, OWNER, gadget).unwrap();
        assert_eq!((planned.reward_id, planned.drop), (REWARD, None));
        assert!(!planned.auto_pick);
    }

    #[test]
    fn a_players_own_drop_is_planned_over_the_shared_one() {
        let (mut harness, gadget) = rewarded(&[OWNER]);
        let drop = |drop_id| RewardDrop {
            drop_id,
            drop_num: 1,
            ..RewardDrop::default()
        };

        edit(&mut harness, gadget, |reward| reward.drop = Some(drop(1)));
        assert_eq!(
            try_plan(&harness, OWNER, gadget).unwrap().drop,
            Some(drop(1))
        );
        edit(&mut harness, gadget, |reward| {
            reward.player_drops.insert(OWNER, drop(2));
        });

        assert_eq!(
            try_plan(&harness, OWNER, gadget).unwrap().drop,
            Some(drop(2))
        );
    }

    #[test]
    fn resin_costs_original_resin_and_a_material_cost_type_is_refused() {
        let (mut harness, gadget) = rewarded(&[OWNER]);
        assert_eq!(try_plan(&harness, OWNER, gadget).unwrap().cost, None);

        edit(&mut harness, gadget, |reward| reward.resin = 20);
        let resin = ItemCount {
            item: ItemId(106),
            count: 20,
        };
        assert_eq!(try_plan(&harness, OWNER, gadget).unwrap().cost, Some(resin));
        let player = harness.player(OWNER);
        let material = plan(&harness.world, player, gadget, ResinCostType::MATERIAL);
        assert_eq!(material, Err(Retcode::FAIL));
    }

    #[test]
    fn a_single_player_take_opens_reports_and_destroys_the_gadget() {
        let (mut harness, gadget) = rewarded(&[OWNER]);
        let id = harness.entity_id(gadget);

        let planned = try_plan(&harness, OWNER, gadget).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        let taken = GeneralRewardTaken {
            uid: OWNER,
            group_id: GroupId(7),
            gadget_id: PLAIN,
        };
        assert_eq!(harness.events::<GeneralRewardTaken>(), [taken]);
        let destroyed = GeneralRewardDestroyed {
            group_id: GroupId(7),
        };
        assert_eq!(harness.events::<GeneralRewardDestroyed>(), [destroyed]);
        let log = harness.log();
        assert_eq!(
            log,
            [format!("7 taken 1 {}", PLAIN.0), "7 reward die 1".into()]
        );
        assert!(harness.world.get::<InScene>(gadget).is_none());
        harness.assert_died_then_left(id);
    }

    #[test]
    fn a_coop_take_keeps_the_gadget_for_its_destroy_cd_and_notifies_its_viewers() {
        let (mut harness, gadget) = rewarded(&[OWNER, GUEST]);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness.sent_kinds();

        let planned = try_plan(&harness, OWNER, gadget).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        let held = harness.world.get::<GeneralReward>(gadget).unwrap().clone();
        assert_eq!(held.remaining, BTreeSet::from([GUEST]));
        assert_eq!(held.dead_time_s, now_s(&harness) + 10);
        assert_eq!(
            harness.world.get::<GadgetStateComp>(gadget),
            Some(&GadgetStateComp(GadgetState::CHEST_OPENED))
        );
        let sent = harness.sent::<GadgetGeneralRewardInfoNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        let info = sent[0].1.general_reward_info.clone().unwrap();
        assert_eq!(info.remain_uid_list, [GUEST.0]);
        assert_eq!(info.dead_time, held.dead_time_s);
        let taken = try_plan(&harness, OWNER, gadget);
        assert_eq!(taken, Err(Retcode::GENERAL_REWARD_HAS_TAKEN));
        assert_eq!(harness.log(), [format!("7 taken 1 {}", PLAIN.0)]);

        assert!(harness.events::<GeneralRewardDestroyed>().is_empty());
        harness.advance(Duration::from_secs(10));

        assert_eq!(harness.log(), ["7 reward die 1"]);
        assert_eq!(harness.events::<GeneralRewardDestroyed>().len(), 1);
        assert!(harness.world.get::<InScene>(gadget).is_none());
    }

    #[test]
    fn the_last_coop_taker_destroys_it_at_once() {
        let (mut harness, gadget) = rewarded(&[OWNER]);
        set_mode(&mut harness.world, WorldMode::Multi);

        let planned = try_plan(&harness, OWNER, gadget).unwrap();
        apply(&mut harness.world, &planned);
        harness.settle();

        assert!(harness.world.get::<InScene>(gadget).is_none());
        assert!(harness.sent::<GadgetGeneralRewardInfoNotify>().is_empty());
        assert_eq!(
            harness.log().last().map(String::as_str),
            Some("7 reward die 1")
        );
    }

    #[test]
    fn one_claim_is_the_default_and_original_resin_allows_two() {
        let normal = ResinCostType::NORMAL;

        assert_eq!(claim_times(normal, 0), Ok(1));
        assert_eq!(claim_times(normal, 1), Ok(1));
        assert_eq!(claim_times(normal, 2), Ok(2));
        assert_eq!(claim_times(ResinCostType::CONDENSE, 1), Ok(1));
    }

    #[test]
    fn more_claims_than_two_or_with_another_cost_type_are_refused() {
        let refused = Err(Retcode::GADGET_INTERACT_PARAM_ERROR);

        assert_eq!(claim_times(ResinCostType::NORMAL, 3), refused);
        assert_eq!(claim_times(ResinCostType::CONDENSE, 2), refused);
        assert_eq!(claim_times(ResinCostType::MATERIAL, 2), refused);
    }

    fn resin(count: u32) -> Option<ItemCount> {
        Some(ItemCount {
            item: ItemId(106),
            count,
        })
    }

    #[test]
    fn each_stand_in_resin_pays_one_item_where_it_replaces_twenty_original_resin() {
        let harness = Harness::new(&[]);
        let one = |item| Some(Ok(ClaimCost::Items(ItemCount { item, count: 1 })));

        let cost = |cost_type| stand_in_cost(&harness.world, cost_type, resin(20));

        assert_eq!(cost(ResinCostType::CONDENSE), one(CONDENSED_RESIN));
        assert_eq!(cost(ResinCostType::FRAGILE), one(FRAGILE_RESIN));
        assert_eq!(cost(ResinCostType::TIMING), one(TRANSIENT_RESIN));
        assert_eq!(cost(ResinCostType::HCOIN), Some(Ok(ClaimCost::Primogems)));
    }

    #[test]
    fn a_stand_in_for_any_other_cost_is_an_invalid_replace() {
        let harness = Harness::new(&[]);
        let gem = Some(ItemCount {
            item: ItemId(201),
            count: 20,
        });
        let stand_ins = [
            ResinCostType::CONDENSE,
            ResinCostType::FRAGILE,
            ResinCostType::TIMING,
            ResinCostType::HCOIN,
        ];

        for cost_type in stand_ins {
            for original in [resin(40), resin(0), gem, None] {
                let cost = stand_in_cost(&harness.world, cost_type, original);

                let refused = Some(Err(Retcode::INVALID_REPLACE_RESIN_COUNT));
                assert_eq!(cost, refused, "{cost_type:?} {original:?}");
            }
        }
    }

    #[test]
    fn original_resin_and_unbuilt_cost_types_are_no_stand_ins() {
        let harness = Harness::new(&[]);

        for cost_type in [ResinCostType::NORMAL, ResinCostType::MATERIAL] {
            assert_eq!(stand_in_cost(&harness.world, cost_type, resin(20)), None);
        }
    }

    fn any_privilege(_: &World, _: Entity, _: PrivilegeClaim<'_>) -> bool {
        true
    }

    #[test]
    fn a_privilege_claim_without_a_type_name_is_refused_before_the_row_is_matched() {
        let mut world = World::new();
        world.insert_resource(ReunionPrivilegeRead(any_privilege));
        let player = world.spawn_empty().id();

        let valid = |claim| reunion_privilege_valid(&world, player, claim);

        assert!(!valid(PrivilegeClaim::Dungeon("")));
        assert!(!valid(PrivilegeClaim::Blossom("")));
        assert!(valid(PrivilegeClaim::Dungeon("DUNGEON_DAILY_FIGHT")));
        assert!(valid(PrivilegeClaim::Blossom("BLOSSOM_REFRESH_SCOIN")));
    }
}
