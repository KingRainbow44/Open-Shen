//! Valiant Chronicles: the Local Legends a player met and the rewards their stars pay.
//!
//! A star is a finished world watcher of the legend.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::{
    ActionReasonType, LocalLegendInfo, LocalLegendInfoNotify, SeeLocalLegendReq, SeeLocalLegendRsp,
    TakeLocalLegendRewardReq, TakeLocalLegendRewardRsp, ViewLocalLegendReq, ViewLocalLegendRsp,
};
use open_shen_protobuf::Message;
use open_shen_types::Retcode;
use tracing::debug;

use crate::api::{pay_rewards, progress};
use crate::proto::LegendsBin;
use crate::state::{WatcherId, WatcherKind, WatcherStatus};

pub const LEGENDS: PersistEntry = PersistEntry {
    tag: "player-watcher/legends",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Legends>(cx),
    save,
    load,
};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct Legends {
    seen: BTreeSet<u32>,
    taken_rewards: BTreeSet<u32>,
    /// What the page showed once, so it draws no new mark again.
    viewed: BTreeSet<u32>,
    viewed_rewards: BTreeSet<u32>,
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let legends = cx.root().get::<Legends>().cloned().unwrap_or_default();
    let bin = LegendsBin {
        seen: legends.seen.into_iter().collect(),
        taken_rewards: legends.taken_rewards.into_iter().collect(),
        viewed: legends.viewed.into_iter().collect(),
        viewed_rewards: legends.viewed_rewards.into_iter().collect(),
        ..Default::default()
    };
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = LegendsBin::decode(bytes)?;
    let legends = Legends {
        seen: bin.seen.into_iter().collect(),
        taken_rewards: bin.taken_rewards.into_iter().collect(),
        viewed: bin.viewed.into_iter().collect(),
        viewed_rewards: bin.viewed_rewards.into_iter().collect(),
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(legends);

    Ok(())
}

pub(crate) fn notify(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let legends = world.get::<Legends>(player).cloned().unwrap_or_default();
    let info = LocalLegendInfo {
        seen_legend_id_list: legends.seen.into_iter().collect(),
        taken_reward_id_list: legends.taken_rewards.into_iter().collect(),
        viewed_legend_id_list: legends.viewed.into_iter().collect(),
        viewed_reward_id_list: legends.viewed_rewards.into_iter().collect(),
        ..Default::default()
    };
    let notify = LocalLegendInfoNotify {
        local_legend_info: Some(info),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn change(world: &mut World, player: Entity, change: impl FnOnce(&mut Legends)) {
    let mut entity = world.entity_mut(player);
    change(&mut entity.entry::<Legends>().or_default().into_mut());

    notify(world, player);
}

/// The client asks the first time it meets a legend's monster, then shows its banner.
pub(crate) fn on_see(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SeeLocalLegendReq,
) -> SeeLocalLegendRsp {
    let id = req.local_legend_id;
    let data = world.resource::<GameData>().0.clone();
    let retcode = if data.watcher().local_legends.contains(id) {
        change(world, ctx.player, |legends| {
            legends.seen.insert(id);
        });
        Retcode::SUCC
    } else {
        debug!("{}: no local legend {id}", ctx.uid);
        Retcode::NOT_FOUND_CONFIG
    };

    SeeLocalLegendRsp {
        local_legend_id: id,
        retcode: retcode.0,
        ..Default::default()
    }
}

pub(crate) fn on_view(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ViewLocalLegendReq,
) -> ViewLocalLegendRsp {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.watcher();
    let legend = |id: &u32| tables.local_legends.contains(*id);
    let reward = |id: &u32| tables.local_legend_rewards.contains(*id);
    change(world, ctx.player, |legends| {
        legends
            .viewed
            .extend(req.local_legend_id_list.into_iter().filter(legend));
        legends
            .viewed_rewards
            .extend(req.reward_id_list.into_iter().filter(reward));
    });

    ViewLocalLegendRsp { retcode: Retcode::SUCC.0, ..Default::default() }
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeLocalLegendRewardReq,
) -> TakeLocalLegendRewardRsp {
    let taken = take(world, ctx.player, req.reward_id);
    match taken {
        Ok(()) => notify(world, ctx.player),
        Err(retcode) => debug!(
            "{}: local legend reward {} refused: {retcode:?}",
            ctx.uid, req.reward_id
        ),
    }

    TakeLocalLegendRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn take(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .watcher()
        .local_legend_rewards
        .get(id)
        .filter(|row| row.is_open)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let taken = world
        .get::<Legends>(player)
        .is_some_and(|legends| legends.taken_rewards.contains(&id));
    if taken {
        return Err(Retcode::LOCAL_LEGEND_GROUP_REWARD_TAKEN);
    }
    if stars(world, player, row.group) < row.stars {
        return Err(Retcode::LOCAL_LEGEND_GROUP_STAR_NOT_ENOUGH);
    }

    let reason = ActionReason::new(ActionReasonType::LOCAL_LEGEND_GROUP_REWARD);
    pay_rewards(world, player, vec![row.reward_id], reason, |world| {
        let mut entity = world.entity_mut(player);
        let mut legends = entity.entry::<Legends>().or_default().into_mut();
        legends.taken_rewards.insert(id);
    })
    .map_err(|code| Retcode(code.0))
}

fn stars(world: &World, player: Entity, group: u32) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let legends = data.watcher().local_legends.iter();
    let watchers = legends
        .filter(|legend| legend.group == group)
        .flat_map(|legend| &legend.watcher_id_list);
    let finished = watchers.filter(|&&id| {
        progress(world, player, WatcherId::new(WatcherKind::World, id))
            .is_some_and(|progress| progress.status == WatcherStatus::Finished)
    });

    finished.count() as u32
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item;
    use open_shen_resources::{
        LocalLegendRewardRow, LocalLegendRow, TriggerConfig, TypeName, WatcherTriggerType,
        WorldWatcherRow,
    };
    use open_shen_types::QuestId;

    use super::*;
    use crate::input::WatcherEvent;
    use crate::testing::{Harness, OTHER_ITEM, REWARD, of};

    const LEGEND: u32 = 101;
    const PAYS_AT_TWO: u32 = 101;
    const NOT_OPEN: u32 = 107;
    const STARS: [(u32, u32); 2] = [(100_101_011, 11), (100_101_012, 12)];

    /// One legend with a star for finishing quest 11 and one for 12.
    fn harness() -> Harness {
        let watcher = |(id, quest): (u32, u32)| WorldWatcherRow {
            id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::FinishQuestAnd),
                params: [quest.to_string().as_str(), "", "", "", ""].map(Box::from),
            },
            progress: 1,
            ..WorldWatcherRow::default()
        };
        let legend = LocalLegendRow {
            id: LEGEND,
            group: 1,
            watcher_id_list: STARS.map(|(id, _)| id).to_vec(),
            ..LocalLegendRow::default()
        };
        let reward = |id, is_open| LocalLegendRewardRow {
            id,
            group: 1,
            stars: 2,
            is_open,
            reward_id: REWARD,
        };

        Harness::with_legends(
            STARS.map(watcher).to_vec(),
            vec![legend],
            vec![reward(PAYS_AT_TWO, true), reward(NOT_OPEN, false)],
        )
    }

    fn earn(harness: &mut Harness, quest: u32) {
        harness.finish_quest(QuestId(quest));
        harness.feed(WatcherEvent::QuestFinished { quest_id: QuestId(quest) });
    }

    fn take_reward(harness: &mut Harness, reward_id: u32) -> i32 {
        let ctx = harness.ctx();
        let req = TakeLocalLegendRewardReq { reward_id, ..Default::default() };

        on_take_reward(&mut harness.world, &ctx, req).retcode
    }

    fn last_info(harness: &mut Harness) -> LocalLegendInfo {
        let mut sent: Vec<LocalLegendInfoNotify> = of(&harness.sent());
        sent.pop().unwrap().local_legend_info.unwrap()
    }

    #[test]
    fn a_met_legend_is_listed_and_an_unknown_one_is_refused() {
        let mut harness = harness();
        let ctx = harness.ctx();
        let mut see = |local_legend_id| {
            let req = SeeLocalLegendReq { local_legend_id, ..Default::default() };
            on_see(&mut harness.world, &ctx, req).retcode
        };

        assert_eq!(see(LEGEND), Retcode::SUCC.0);
        assert_eq!(see(999), Retcode::NOT_FOUND_CONFIG.0);
        assert_eq!(last_info(&mut harness).seen_legend_id_list, [LEGEND]);
    }

    #[test]
    fn a_group_reward_pays_once_when_its_stars_are_earned() {
        let mut harness = harness();
        harness.login();
        earn(&mut harness, 11);
        let early = take_reward(&mut harness, PAYS_AT_TWO);
        earn(&mut harness, 12);

        let paid = take_reward(&mut harness, PAYS_AT_TWO);
        let again = take_reward(&mut harness, PAYS_AT_TWO);

        assert_eq!(early, Retcode::LOCAL_LEGEND_GROUP_STAR_NOT_ENOUGH.0);
        assert_eq!(paid, Retcode::SUCC.0);
        assert_eq!(again, Retcode::LOCAL_LEGEND_GROUP_REWARD_TAKEN.0);
        let held = item::count(&harness.world, harness.player, OTHER_ITEM);
        assert_eq!(held, 1);
        assert_eq!(last_info(&mut harness).taken_reward_id_list, [PAYS_AT_TWO]);
    }

    #[test]
    fn a_reward_a_later_version_opens_is_refused() {
        let mut harness = harness();
        assert_eq!(
            take_reward(&mut harness, NOT_OPEN),
            Retcode::NOT_FOUND_CONFIG.0
        );
    }

    #[test]
    fn a_viewed_page_keeps_only_rows_the_pack_has() {
        let mut harness = harness();
        let ctx = harness.ctx();
        let req = ViewLocalLegendReq {
            local_legend_id_list: vec![LEGEND, 999],
            reward_id_list: vec![PAYS_AT_TWO, 999],
            ..Default::default()
        };

        on_view(&mut harness.world, &ctx, req);

        let info = last_info(&mut harness);
        assert_eq!(info.viewed_legend_id_list, [LEGEND]);
        assert_eq!(info.viewed_reward_id_list, [PAYS_AT_TWO]);
    }
}
