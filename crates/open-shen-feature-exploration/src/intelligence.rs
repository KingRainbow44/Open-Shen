//! Nefer's intelligence shop: the NPCs scanned for intel and the goods bought with it.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::{ActiveTeam, Avatar};
use open_shen_player_core::avatar;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, Cost};
use open_shen_proto::game::{
    ActionReasonType, IntelligenceBuyGoodsReq, IntelligenceBuyGoodsRsp, IntelligenceScanData,
    IntelligenceScanInfo, IntelligenceScanInfoNotify, IntelligenceScanReq, IntelligenceScanRsp,
};
use open_shen_resources::{IntelligenceCondType, IntelligenceGoodsCond};
use open_shen_types::{AvatarId, ItemCount, Retcode, UnixMillis};

use crate::events::IntelligenceChanged;
use crate::{daily, reward, send_to};

/// `ACTION_REASON_NEFER_INTELLIGENCE_SCAN`, missing from the base enum.
const SCAN_REASON: ActionReasonType = ActionReasonType(1217);
/// `ACTION_REASON_NEFER_INTELLIGENCE_SHOP_BUY`, missing from the base enum.
const BUY_REASON: ActionReasonType = ActionReasonType(1218);

/// On the player: whom they scanned, what they bought and how often they scanned this week.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Intelligence {
    /// NPC intelligence id to the avatar that scanned it, kept for good.
    pub scanned: BTreeMap<u32, AvatarId>,
    pub bought: BTreeSet<u32>,
    pub week_scans: u32,
    pub last_refresh: UnixMillis,
}

/// The avatar that scanned the NPC, if one did.
pub fn scanned_by(world: &World, player: Entity, npc: u32) -> Option<AvatarId> {
    world
        .get::<Intelligence>(player)?
        .scanned
        .get(&npc)
        .copied()
}

pub fn has_bought(world: &World, player: Entity, goods: u32) -> bool {
    world
        .get::<Intelligence>(player)
        .is_some_and(|record| record.bought.contains(&goods))
}

/// The record as of this week, whose scans a new week gives back.
fn refreshed(world: &World, player: Entity) -> Intelligence {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let mut record = world
        .get::<Intelligence>(player)
        .cloned()
        .unwrap_or_default();
    if daily::new_week(record.last_refresh, now, rules) {
        record.week_scans = 0;
        record.last_refresh = now;
    }

    record
}

pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let record = refreshed(world, player);
    let rules = *world.resource::<DailyRules>();
    let next = daily::next_week_start(world.resource::<WallClock>().now(), rules);

    let scans = record
        .scanned
        .iter()
        .map(|(&id, avatar)| IntelligenceScanData {
            id,
            avatar_id: avatar.0,
            ..IntelligenceScanData::default()
        });
    let info = IntelligenceScanInfo {
        intelligence_scan_data_list: scans.collect(),
        max_scans: data.exploration().intelligence_rules.scans_per_week,
        bought_goods_id_list: record.bought.into_iter().collect(),
        current_scans: record.week_scans,
        next_refresh_time: u32::try_from(next.0 / 1000).unwrap_or(u32::MAX),
        ..IntelligenceScanInfo::default()
    };
    let notify = IntelligenceScanInfoNotify {
        intelligence_scan_info: Some(info),
        ..IntelligenceScanInfoNotify::default()
    };

    send_to(world, player, notify);
}

/// Gives an online player their scans back as the week turns.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }

    let last = world
        .get::<Intelligence>(event.player)
        .map(|record| record.last_refresh);
    let record = refreshed(world, event.player);
    if last.is_some_and(|last| last != record.last_refresh) {
        world.entity_mut(event.player).insert(record);
        notify_all(world, event.player);
    }
}

pub(crate) fn on_scan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: IntelligenceScanReq,
) -> IntelligenceScanRsp {
    let result = scan(world, ctx.player, req.id, AvatarId(req.avatar_id));
    IntelligenceScanRsp {
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..IntelligenceScanRsp::default()
    }
}

fn scan(world: &mut World, player: Entity, npc: u32, avatar_id: AvatarId) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let rules = &tables.intelligence_rules;
    let row = tables.npc_intelligence.get(npc).ok_or(Retcode::FAIL)?;
    if !rules.avatars.contains(&avatar_id) || !is_on_team(world, player, avatar_id) {
        return Err(Retcode::FAIL);
    }

    let mut record = refreshed(world, player);
    if record.scanned.contains_key(&npc) || record.week_scans >= rules.scans_per_week {
        return Err(Retcode::FAIL);
    }

    let plan = reward::check(world, player, row.reward_id, SCAN_REASON)?;
    record.scanned.insert(npc, avatar_id);
    record.week_scans += 1;
    world.entity_mut(player).insert(record);
    reward::pay(world, player, &plan);
    tell_changed(world, player);

    Ok(())
}

/// Is the avatar on the field team, a trial one included?
fn is_on_team(world: &World, player: Entity, avatar_id: AvatarId) -> bool {
    let team = world.get::<ActiveTeam>(player);
    let mut avatars = team.map_or(&[][..], |team| &team.avatars).iter();

    avatars.any(|avatar| {
        world
            .get::<Avatar>(*avatar)
            .is_some_and(|avatar| avatar.avatar_id == avatar_id)
    })
}

pub(crate) fn on_buy(
    world: &mut World,
    ctx: &HandlerCtx,
    req: IntelligenceBuyGoodsReq,
) -> IntelligenceBuyGoodsRsp {
    let result = buy(world, ctx.player, req.id);
    IntelligenceBuyGoodsRsp {
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..IntelligenceBuyGoodsRsp::default()
    }
}

fn buy(world: &mut World, player: Entity, goods: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let row = tables.intelligence_goods.get(goods).ok_or(Retcode::FAIL)?;
    if has_bought(world, player, goods) || !row.conds.iter().all(|cond| holds(world, player, cond))
    {
        return Err(Retcode::FAIL);
    }

    if row.cost > 0 {
        let price = ItemCount {
            item: tables.intelligence_rules.item,
            count: row.cost,
        };
        let token = item::check_cost(world, player, &Cost(vec![price]), BUY_REASON)
            .map_err(|code| Retcode(code.0))?;
        item::pay(world, token);
    }

    let mut entity = world.entity_mut(player);
    let mut record = entity.entry::<Intelligence>().or_default().into_mut();
    record.bought.insert(goods);
    tell_changed(world, player);

    Ok(())
}

fn holds(world: &World, player: Entity, cond: &IntelligenceGoodsCond) -> bool {
    let mut ids = cond.ids.iter();
    match cond.kind {
        IntelligenceCondType::HasBought => ids.all(|&goods| has_bought(world, player, goods)),
        IntelligenceCondType::HasFormalAvatar => {
            ids.all(|&id| avatar::by_id(world, player, AvatarId(id)).is_some())
        }
        IntelligenceCondType::None | IntelligenceCondType::Unknown => false,
    }
}

fn tell_changed(world: &mut World, player: Entity) {
    notify_all(world, player);

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        emit(world, IntelligenceChanged { uid });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        FISHER, FRUIT, GEM, Harness, INTEL_COST, INTEL_FREE, INTEL_NPCS, INTEL_PAID,
        INTEL_PER_WEEK, NEXT_REFRESH, OFFERING_GEMS,
    };

    const WEEK_MS: u64 = 7 * 86_400_000;

    /// The one avatar who scans, on the field.
    fn spy() -> Harness {
        let mut harness = Harness::new();
        harness.obtain_fisher(&[]);
        let fisher = avatar::by_id(&harness.world, harness.player, FISHER).unwrap();
        let team = ActiveTeam { avatars: vec![fisher], current: fisher };
        harness.world.entity_mut(harness.player).insert(team);

        harness
    }

    fn scan_npc(harness: &mut Harness, npc: u32) -> i32 {
        let req = IntelligenceScanReq {
            id: npc,
            avatar_id: FISHER.0,
            ..IntelligenceScanReq::default()
        };
        let reply = harness.call(on_scan, req);
        harness.settle();

        reply.retcode
    }

    fn buy_goods(harness: &mut Harness, goods: u32) -> i32 {
        let req = IntelligenceBuyGoodsReq { id: goods, ..Default::default() };
        let reply = harness.call(on_buy, req);
        harness.settle();

        reply.retcode
    }

    fn last_info(harness: &mut Harness) -> IntelligenceScanInfo {
        let sent = harness.sent_of::<IntelligenceScanInfoNotify>();
        let last = sent.into_iter().next_back().expect("told of the scans");

        last.intelligence_scan_info.unwrap()
    }

    #[test]
    fn a_scan_pays_its_reward_once_for_good() {
        let mut harness = spy();
        let npc = INTEL_NPCS[0];

        assert_eq!(scan_npc(&mut harness, npc), Retcode::SUCC.0);

        assert_eq!(harness.count(GEM), OFFERING_GEMS);
        assert_eq!(
            scanned_by(&harness.world, harness.player, npc),
            Some(FISHER)
        );
        assert_eq!(harness.events_of::<IntelligenceChanged>().len(), 1);
        let info = last_info(&mut harness);
        let listed = &info.intelligence_scan_data_list[0];
        assert_eq!((listed.id, listed.avatar_id), (npc, FISHER.0));
        assert_eq!((info.current_scans, info.max_scans), (1, INTEL_PER_WEEK));

        harness.advance_to(NEXT_REFRESH.0 + WEEK_MS);
        assert_ne!(scan_npc(&mut harness, npc), Retcode::SUCC.0);
        assert_eq!(harness.count(GEM), OFFERING_GEMS);
    }

    #[test]
    fn a_week_allows_so_many_scans_and_the_next_gives_them_back() {
        let mut harness = spy();
        let [first, second, third] = INTEL_NPCS;

        assert_eq!(scan_npc(&mut harness, first), Retcode::SUCC.0);
        assert_eq!(scan_npc(&mut harness, second), Retcode::SUCC.0);
        assert_ne!(scan_npc(&mut harness, third), Retcode::SUCC.0);

        harness.sent();
        harness.advance_to(NEXT_REFRESH.0 + WEEK_MS);

        assert_eq!(last_info(&mut harness).current_scans, 0);
        assert_eq!(scan_npc(&mut harness, third), Retcode::SUCC.0);
    }

    #[test]
    fn only_a_listed_avatar_on_the_team_scans() {
        let mut harness = spy();
        let npc = INTEL_NPCS[0];
        let other = IntelligenceScanReq { id: npc, avatar_id: 10000005, ..Default::default() };

        assert_ne!(harness.call(on_scan, other).retcode, Retcode::SUCC.0);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<ActiveTeam>();
        assert_ne!(scan_npc(&mut harness, npc), Retcode::SUCC.0);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_purchase_takes_its_cost_and_sells_once() {
        let mut harness = spy();
        assert_ne!(buy_goods(&mut harness, INTEL_PAID), Retcode::SUCC.0);

        harness.give(FRUIT, INTEL_COST * 2);
        assert_eq!(buy_goods(&mut harness, INTEL_PAID), Retcode::SUCC.0);
        assert_ne!(buy_goods(&mut harness, INTEL_PAID), Retcode::SUCC.0);

        assert_eq!(harness.count(FRUIT), INTEL_COST);
        assert!(has_bought(&harness.world, harness.player, INTEL_PAID));
        assert_eq!(harness.events_of::<IntelligenceChanged>().len(), 1);
        assert_eq!(last_info(&mut harness).bought_goods_id_list, [INTEL_PAID]);
    }

    #[test]
    fn free_goods_wait_for_the_others_and_their_avatar() {
        let mut harness = spy();
        harness.give(FRUIT, INTEL_COST);
        assert_ne!(buy_goods(&mut harness, INTEL_FREE), Retcode::SUCC.0);

        buy_goods(&mut harness, INTEL_PAID);
        assert_eq!(buy_goods(&mut harness, INTEL_FREE), Retcode::SUCC.0);

        let mut alone = Harness::new();
        alone.give(FRUIT, INTEL_COST);
        buy_goods(&mut alone, INTEL_PAID);
        assert_ne!(buy_goods(&mut alone, INTEL_FREE), Retcode::SUCC.0);
    }
}
