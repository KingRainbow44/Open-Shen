//! Lock assistance: the general options, a set's plans, and new artifacts locked by them.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BatchLockReliquaryReq, BatchLockReliquaryRsp, DelReliquaryLockPlanReq, GetReliquaryLockPlanReq,
    GetReliquaryLockPlanRsp, GetReliquaryLockSettingReq, GetReliquaryLockSettingRsp,
    ReliquaryAppendPropCond, ReliquaryLockPlan, ReliquaryMainPropCond, ReliquarySetLockPlan,
    Retcode, SaveReliquaryLockPlanReq, SaveReliquaryLockPlanRsp, SetReliquaryAutoLockReq,
    SetReliquaryLockOptionReq, SetReliquaryRecommendPlanReq,
};
use open_shen_resources::{ReliquaryLockOptionRow, ReliquaryLockType, ResourcePack};
use open_shen_types::{EquipType, FightProp, Guid};
use tracing::debug;

use crate::basic::props::{PlayerProp, prop, set_prop_and_notify};
use crate::item::equipment::{EquipLock, Reliquary, set_locks};
use crate::proto::{LockCondBin, LockPlanBin};

/// Only five-star artifacts lock by themselves.
const AUTO_LOCK_RANK: u32 = 5;
/// The plan's counts drop by one for an artifact that starts with this few sub stats.
const FEW_APPEND_PROPS: usize = 3;
/// `ReliquarySetSchemeExcelConfigData` names three plans a set.
const MAX_SCHEME: u32 = 3;
/// One for each slot.
const MAX_CONDS: usize = 5;
/// More than any slot has stats to pick from.
const MAX_PROPS: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PlanKey {
    set_id: u32,
    scheme_id: u32,
}

/// What the player set on the lock assistance pages.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct LockAssistance {
    open_options: BTreeSet<u32>,
    /// Sets whose recommended plan is off.
    closed_sets: BTreeSet<u32>,
    plans: BTreeMap<PlanKey, ReliquaryLockPlan>,
}

/// An artifact's stats as the lock rules read them.
struct Stats {
    slot: EquipType,
    main: u32,
    append: Vec<u32>,
}

impl Stats {
    fn of(pack: &ResourcePack, relic: &Reliquary) -> Option<Self> {
        let items = pack.item();
        let append = relic
            .append_props
            .iter()
            .filter_map(|id| items.reliquary_affixes.get(*id))
            .map(|row| row.prop_type.code())
            .collect();

        Some(Self {
            slot: items.reliquaries.get(relic.item_id)?.equip_type,
            main: items
                .reliquary_main_props
                .get(relic.main_prop)?
                .prop_type
                .code(),
            append,
        })
    }

    fn meets_option(&self, option: &ReliquaryLockOptionRow) -> bool {
        match option.lock_type {
            ReliquaryLockType::MainProp => {
                option.equip_type == self.slot && option.prop_types.contains(&self.main)
            }
            ReliquaryLockType::AllAppendProps => {
                let mut wanted = option.prop_types.iter();

                wanted.len() > 0 && wanted.all(|prop| self.append.contains(prop))
            }
            _ => false,
        }
    }

    /// `spare`: how many sub stats short of the plan still pass.
    fn meets_plan(&self, plan: &ReliquaryLockPlan, spare: usize) -> bool {
        let slot = self.slot.code();
        let main_picked = plan
            .main_prop_cond_list
            .iter()
            .any(|cond| cond.equip_type == slot && cond.prop_list.contains(&self.main));
        let mut append = plan.append_prop_cond_list.iter();
        let append = append.find(|cond| cond.equip_type == slot);

        main_picked && append.is_none_or(|cond| self.meets_append(cond, spare))
    }

    fn meets_append(&self, cond: &ReliquaryAppendPropCond, spare: usize) -> bool {
        let held = |props: &[u32]| {
            let picked = props.iter().filter(|prop| self.append.contains(prop));

            picked.count()
        };
        let required = held(&cond.required_prop_list);
        let needed = usize::try_from(cond.need_count).unwrap_or(usize::MAX);

        required + spare >= cond.required_prop_list.len()
            && required + held(&cond.optional_prop_list) + spare >= needed
    }
}

impl LockAssistance {
    fn locks(&self, pack: &ResourcePack, relic: &Reliquary) -> bool {
        let items = pack.item();
        let Some(row) = items.reliquaries.get(relic.item_id) else {
            return false;
        };
        let Some(stats) = Stats::of(pack, relic) else {
            return false;
        };

        let open = || {
            let options = items.reliquary_lock_options.iter();

            options.filter(|option| self.open_options.contains(&option.id))
        };
        let eased = open().any(|option| option.lock_type == ReliquaryLockType::FewAppendProps);
        let spare = usize::from(eased && relic.append_props.len() <= FEW_APPEND_PROPS);
        let first = PlanKey { set_id: row.set_id, scheme_id: 0 };
        let last = PlanKey { scheme_id: u32::MAX, ..first };

        open().any(|option| stats.meets_option(option))
            || self
                .plans
                .range(first..=last)
                .any(|(_, plan)| stats.meets_plan(plan, spare))
    }

    pub(in crate::item) fn to_bins(&self) -> Vec<LockPlanBin> {
        let bin = |(key, plan): (&PlanKey, &ReliquaryLockPlan)| LockPlanBin {
            set_id: key.set_id,
            scheme_id: key.scheme_id,
            version: plan.version,
            main: plan.main_prop_cond_list.iter().map(main_bin).collect(),
            append: plan.append_prop_cond_list.iter().map(append_bin).collect(),
            ..LockPlanBin::default()
        };

        self.plans.iter().map(bin).collect()
    }

    pub(in crate::item) fn open_options(&self) -> Vec<u32> {
        self.open_options.iter().copied().collect()
    }

    pub(in crate::item) fn closed_sets(&self) -> Vec<u32> {
        self.closed_sets.iter().copied().collect()
    }

    pub(in crate::item) fn restore(
        open_options: Vec<u32>,
        closed_sets: Vec<u32>,
        plans: Vec<LockPlanBin>,
    ) -> Self {
        let plan = |bin: LockPlanBin| {
            let key = PlanKey { set_id: bin.set_id, scheme_id: bin.scheme_id };
            let plan = ReliquaryLockPlan {
                scheme_id: bin.scheme_id,
                version: bin.version,
                main_prop_cond_list: bin.main.into_iter().map(main_cond).collect(),
                append_prop_cond_list: bin.append.into_iter().map(append_cond).collect(),
                ..ReliquaryLockPlan::default()
            };

            (key, plan)
        };

        Self {
            open_options: open_options.into_iter().collect(),
            closed_sets: closed_sets.into_iter().collect(),
            plans: plans.into_iter().map(plan).collect(),
        }
    }
}

fn main_bin(cond: &ReliquaryMainPropCond) -> LockCondBin {
    LockCondBin {
        equip_type: cond.equip_type,
        props: cond.prop_list.clone(),
        ..LockCondBin::default()
    }
}

fn append_bin(cond: &ReliquaryAppendPropCond) -> LockCondBin {
    LockCondBin {
        equip_type: cond.equip_type,
        props: cond.optional_prop_list.clone(),
        required: cond.required_prop_list.clone(),
        need_count: cond.need_count,
        ..LockCondBin::default()
    }
}

fn main_cond(bin: LockCondBin) -> ReliquaryMainPropCond {
    ReliquaryMainPropCond {
        equip_type: bin.equip_type,
        prop_list: bin.props,
        ..ReliquaryMainPropCond::default()
    }
}

fn append_cond(bin: LockCondBin) -> ReliquaryAppendPropCond {
    ReliquaryAppendPropCond {
        equip_type: bin.equip_type,
        optional_prop_list: bin.props,
        required_prop_list: bin.required,
        need_count: bin.need_count,
        ..ReliquaryAppendPropCond::default()
    }
}

/// The lock a new artifact comes with.
pub(in crate::item) fn lock_at_create(
    world: &World,
    player: Entity,
    relic: &Reliquary,
) -> EquipLock {
    let pack = &world.resource::<GameData>().0;
    let rank = pack.item().reliquaries.get(relic.item_id);
    let on = prop(world, player, PlayerProp::IsAutoLockFiveStarReliquary) != 0
        && rank.is_some_and(|row| row.rank_level == AUTO_LOCK_RANK);
    let locks = on
        && world
            .get::<LockAssistance>(player)
            .is_some_and(|held| held.locks(pack, relic));

    if locks {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    }
}

pub(crate) fn on_get_setting(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetReliquaryLockSettingReq,
) -> GetReliquaryLockSettingRsp {
    let held = world.get::<LockAssistance>(ctx.player);

    GetReliquaryLockSettingRsp {
        retcode: Retcode::SUCC.0,
        open_option_id_list: held.map(LockAssistance::open_options).unwrap_or_default(),
        closed_set_id_list: held.map(LockAssistance::closed_sets).unwrap_or_default(),
        ..GetReliquaryLockSettingRsp::default()
    }
}

/// No recommended plans: official makes them from what its players wear.
pub(crate) fn on_get_plans(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetReliquaryLockPlanReq,
) -> GetReliquaryLockPlanRsp {
    let held = world.get::<LockAssistance>(ctx.player);
    let asked: BTreeSet<u32> = req.set_id_list.into_iter().collect();
    let sets = &world.resource::<GameData>().0.item().reliquary_sets;
    let known = asked.into_iter().filter(|set_id| sets.contains(*set_id));
    let set_plan_list = known
        .map(|set_id| {
            let plans = held.into_iter().flat_map(|held| &held.plans);
            let of_set = plans.filter(|(key, _)| key.set_id == set_id);

            ReliquarySetLockPlan {
                set_id,
                custom_plan_list: of_set.map(|(_, plan)| plan.clone()).collect(),
                ..ReliquarySetLockPlan::default()
            }
        })
        .collect();

    GetReliquaryLockPlanRsp {
        retcode: Retcode::SUCC.0,
        set_plan_list,
        ..GetReliquaryLockPlanRsp::default()
    }
}

/// The client only reads errors from the replies to this and the next two, so we send none.
pub(crate) fn on_set_auto_lock(world: &mut World, ctx: &HandlerCtx, req: SetReliquaryAutoLockReq) {
    let on = i64::from(req.is_open);
    set_prop_and_notify(
        world,
        ctx.player,
        PlayerProp::IsAutoLockFiveStarReliquary,
        on,
    );
}

pub(crate) fn on_set_option(world: &mut World, ctx: &HandlerCtx, req: SetReliquaryLockOptionReq) {
    let options = &world.resource::<GameData>().0.item().reliquary_lock_options;
    if !options.contains(req.option_id) {
        debug!(option = req.option_id, "no such lock assistance option");
        return;
    }

    change(world, ctx.player, |held| {
        put(&mut held.open_options, req.option_id, req.is_open)
    });
}

pub(crate) fn on_set_recommend_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetReliquaryRecommendPlanReq,
) {
    if !knows_set(world, req.set_id) {
        debug!(
            set = req.set_id,
            "no such artifact set to switch the lock plan of"
        );
        return;
    }

    change(world, ctx.player, |held| {
        put(&mut held.closed_sets, req.set_id, !req.is_open)
    });
}

fn put(ids: &mut BTreeSet<u32>, id: u32, listed: bool) {
    if listed {
        ids.insert(id);
    } else {
        ids.remove(&id);
    }
}

fn knows_set(world: &World, set_id: u32) -> bool {
    let sets = &world.resource::<GameData>().0.item().reliquary_sets;

    sets.contains(set_id)
}

fn change(world: &mut World, player: Entity, change: impl FnOnce(&mut LockAssistance)) {
    let mut player = world.entity_mut(player);
    change(&mut player.entry::<LockAssistance>().or_default().into_mut());
}

pub(crate) fn on_save_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SaveReliquaryLockPlanReq,
) -> SaveReliquaryLockPlanRsp {
    let plan = req.plan.unwrap_or_default();
    let known = knows_set(world, req.set_id) && acceptable(&plan);
    if known {
        let key = PlanKey { set_id: req.set_id, scheme_id: plan.scheme_id };
        change(world, ctx.player, |held| {
            held.plans.insert(key, plan);
        });
    }

    let retcode = if known { Retcode::SUCC } else { Retcode::FAIL };
    SaveReliquaryLockPlanRsp {
        retcode: retcode.0,
        ..SaveReliquaryLockPlanRsp::default()
    }
}

fn acceptable(plan: &ReliquaryLockPlan) -> bool {
    let main = plan.main_prop_cond_list.iter().map(|cond| &cond.prop_list);
    let append = plan
        .append_prop_cond_list
        .iter()
        .flat_map(|cond| [&cond.required_prop_list, &cond.optional_prop_list]);
    let known = |prop: &u32| FightProp::from_code(*prop).is_some();
    let fits = |picked: &Vec<u32>| picked.len() <= MAX_PROPS && picked.iter().all(known);

    (1..=MAX_SCHEME).contains(&plan.scheme_id)
        && plan.main_prop_cond_list.len() <= MAX_CONDS
        && plan.append_prop_cond_list.len() <= MAX_CONDS
        && main.chain(append).all(fits)
}

pub(crate) fn on_del_plans(world: &mut World, ctx: &HandlerCtx, req: DelReliquaryLockPlanReq) {
    if let Some(mut held) = world.get_mut::<LockAssistance>(ctx.player) {
        for plan in req.plan_list {
            let key = PlanKey { set_id: plan.set_id, scheme_id: plan.scheme_id };
            held.plans.remove(&key);
        }
    }
}

/// Quick Lock and Unlock Artifacts, whose client picks the artifacts.
pub(crate) fn on_batch_lock(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BatchLockReliquaryReq,
) -> BatchLockReliquaryRsp {
    let guids: Vec<Guid> = req.equip_guid_list.into_iter().map(Guid).collect();
    let lock = if req.is_locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    };
    let retcode = set_locks(world, ctx.player, &guids, lock).err();

    BatchLockReliquaryRsp {
        is_locked: req.is_locked,
        retcode: retcode.unwrap_or(Retcode::SUCC).0,
        ..BatchLockReliquaryRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::del_reliquary_lock_plan_req::ReliquaryLockPlanKey;

    use super::*;
    use crate::basic::testing::{Harness, NOW, RELIC, RELIC_SET};
    use crate::item::equipment::EquipInit;
    use crate::item::grant_equipment;

    const GOBLET: EquipType = EquipType::Ring;
    const CRIT_RATE: u32 = FightProp::Critical.code();
    const CRIT_DAMAGE: u32 = FightProp::CriticalHurt.code();
    const ATTACK: u32 = FightProp::Attack.code();
    const HP: u32 = FightProp::Hp.code();

    fn goblet(main: u32, append: &[u32]) -> Stats {
        Stats { slot: GOBLET, main, append: append.to_vec() }
    }

    /// Goblets with attack as main stat, two of three sub stats, crit rate among them.
    fn plan() -> ReliquaryLockPlan {
        ReliquaryLockPlan {
            scheme_id: 1,
            main_prop_cond_list: vec![ReliquaryMainPropCond {
                equip_type: GOBLET.code(),
                prop_list: vec![ATTACK],
                ..ReliquaryMainPropCond::default()
            }],
            append_prop_cond_list: vec![ReliquaryAppendPropCond {
                equip_type: GOBLET.code(),
                required_prop_list: vec![CRIT_RATE],
                optional_prop_list: vec![CRIT_DAMAGE, HP],
                need_count: 2,
                ..ReliquaryAppendPropCond::default()
            }],
            ..ReliquaryLockPlan::default()
        }
    }

    #[test]
    fn a_plan_wants_its_main_stat_the_required_sub_stats_and_enough_of_the_picked_ones() {
        let plan = plan();
        let meets = |main, append: &[u32], spare| goblet(main, append).meets_plan(&plan, spare);

        assert!(meets(ATTACK, &[CRIT_RATE, HP], 0));
        assert!(!meets(HP, &[CRIT_RATE, HP], 0), "another main stat");
        assert!(!meets(ATTACK, &[CRIT_DAMAGE, HP], 0), "no required one");
        assert!(!meets(ATTACK, &[CRIT_RATE], 0), "one of two");
        assert!(meets(ATTACK, &[CRIT_RATE], 1), "one less to have");
        assert!(
            meets(ATTACK, &[CRIT_DAMAGE, HP], 1),
            "a required one less too"
        );
    }

    #[test]
    fn a_plan_says_nothing_for_a_slot_without_a_main_stat_and_all_without_sub_stats() {
        let mut open = plan();
        open.append_prop_cond_list.clear();
        assert!(goblet(ATTACK, &[]).meets_plan(&open, 0));

        let circlet = Stats {
            slot: EquipType::Dress,
            ..goblet(ATTACK, &[CRIT_RATE, HP])
        };
        assert!(!circlet.meets_plan(&plan(), 0));
    }

    #[test]
    fn a_general_option_wants_a_slots_main_stat_or_all_its_sub_stats() {
        let main = ReliquaryLockOptionRow {
            id: 1,
            lock_type: ReliquaryLockType::MainProp,
            equip_type: GOBLET,
            prop_types: vec![ATTACK],
        };
        let both = ReliquaryLockOptionRow {
            id: 5,
            lock_type: ReliquaryLockType::AllAppendProps,
            prop_types: vec![CRIT_RATE, CRIT_DAMAGE],
            ..ReliquaryLockOptionRow::default()
        };

        assert!(goblet(ATTACK, &[]).meets_option(&main));
        assert!(!goblet(HP, &[]).meets_option(&main));
        assert!(goblet(HP, &[CRIT_DAMAGE, HP, CRIT_RATE]).meets_option(&both));
        assert!(!goblet(HP, &[CRIT_RATE]).meets_option(&both));

        let unread = ReliquaryLockOptionRow { prop_types: Vec::new(), ..both };
        assert!(!goblet(HP, &[CRIT_RATE]).meets_option(&unread));
    }

    /// Any flower of the fixture's set, which has one of two main stats.
    fn flower_plan(scheme_id: u32) -> ReliquaryLockPlan {
        ReliquaryLockPlan {
            scheme_id,
            main_prop_cond_list: vec![ReliquaryMainPropCond {
                equip_type: EquipType::Bracer.code(),
                prop_list: vec![FightProp::HpPercent.code(), FightProp::AttackPercent.code()],
                ..ReliquaryMainPropCond::default()
            }],
            ..ReliquaryLockPlan::default()
        }
    }

    fn save(harness: &mut Harness, set_id: u32, plan: ReliquaryLockPlan) -> i32 {
        let ctx = harness.ctx();
        let req = SaveReliquaryLockPlanReq {
            set_id,
            plan: Some(plan),
            ..SaveReliquaryLockPlanReq::default()
        };

        on_save_plan(&mut harness.world, &ctx, req).retcode
    }

    fn turn_on(harness: &mut Harness, is_open: bool) {
        let ctx = harness.ctx();
        let req = SetReliquaryAutoLockReq { is_open, ..SetReliquaryAutoLockReq::default() };
        on_set_auto_lock(&mut harness.world, &ctx, req);
    }

    fn new_flowers_lock(harness: &mut Harness) -> EquipLock {
        let player = harness.player;
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut harness.world, player, RELIC, init);
        let guid = report.obtained[0].guid.unwrap();
        let relic = harness.world.resource::<GuidIndex>().get(guid).unwrap();

        *harness.world.get::<EquipLock>(relic).unwrap()
    }

    fn custom_plans(harness: &mut Harness) -> Vec<ReliquaryLockPlan> {
        let ctx = harness.ctx();
        let req = GetReliquaryLockPlanReq {
            set_id_list: vec![RELIC_SET, 999_999],
            ..GetReliquaryLockPlanReq::default()
        };
        let mut rsp = on_get_plans(&mut harness.world, &ctx, req);

        assert_eq!(rsp.set_plan_list.len(), 1, "only the set the pack has");
        rsp.set_plan_list.remove(0).custom_plan_list
    }

    #[test]
    fn a_new_five_star_artifact_locks_by_a_plan_only_while_auto_lock_is_on() {
        let mut harness = Harness::spawned();
        assert_eq!(
            save(&mut harness, RELIC_SET, flower_plan(1)),
            Retcode::SUCC.0
        );
        assert_eq!(new_flowers_lock(&mut harness), EquipLock::Unlocked);

        turn_on(&mut harness, true);
        assert_eq!(new_flowers_lock(&mut harness), EquipLock::Locked);

        turn_on(&mut harness, false);
        assert_eq!(new_flowers_lock(&mut harness), EquipLock::Unlocked);
    }

    #[test]
    fn plans_and_switches_survive_a_relog_and_a_deleted_plan_is_gone() {
        let mut harness = Harness::spawned();
        save(&mut harness, RELIC_SET, plan());
        save(&mut harness, RELIC_SET, flower_plan(2));
        let ctx = harness.ctx();
        let closed = SetReliquaryRecommendPlanReq {
            set_id: RELIC_SET,
            is_open: false,
            ..SetReliquaryRecommendPlanReq::default()
        };
        on_set_recommend_plan(&mut harness.world, &ctx, closed);

        let mut restored = Harness::restored(&harness.snapshot(), NOW, false);

        assert_eq!(custom_plans(&mut restored), [plan(), flower_plan(2)]);
        let ctx = restored.ctx();
        let setting = on_get_setting(
            &mut restored.world,
            &ctx,
            GetReliquaryLockSettingReq::default(),
        );
        assert_eq!(setting.closed_set_id_list, [RELIC_SET]);

        let held = restored
            .world
            .get::<LockAssistance>(restored.player)
            .unwrap();
        let key = *held.plans.keys().next().unwrap();
        let gone = ReliquaryLockPlanKey {
            set_id: key.set_id,
            scheme_id: key.scheme_id,
            ..Default::default()
        };
        let req = DelReliquaryLockPlanReq { plan_list: vec![gone], ..Default::default() };
        on_del_plans(&mut restored.world, &ctx, req);
        assert_eq!(custom_plans(&mut restored), [flower_plan(2)]);
    }

    #[test]
    fn a_plan_or_switch_the_pack_does_not_know_is_refused() {
        let mut harness = Harness::spawned();
        let mut wide = flower_plan(1);
        wide.main_prop_cond_list[0].prop_list = vec![HP; MAX_PROPS + 1];
        let mut strange = flower_plan(1);
        strange.main_prop_cond_list[0].prop_list = vec![u32::MAX];

        let refused = [
            save(&mut harness, 999_999, flower_plan(1)),
            save(&mut harness, RELIC_SET, flower_plan(MAX_SCHEME + 1)),
            save(&mut harness, RELIC_SET, flower_plan(0)),
            save(&mut harness, RELIC_SET, wide),
            save(&mut harness, RELIC_SET, strange),
        ];

        assert_eq!(refused, [Retcode::FAIL.0; 5]);
        let ctx = harness.ctx();
        let option = SetReliquaryLockOptionReq {
            option_id: 99,
            is_open: true,
            ..SetReliquaryLockOptionReq::default()
        };
        on_set_option(&mut harness.world, &ctx, option);
        assert!(
            harness
                .world
                .get::<LockAssistance>(harness.player)
                .is_none()
        );
    }
}
