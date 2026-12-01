//! Official `EchoShellActivity`: taken shells, their rewards and the summer time dungeons.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, EchoShellDetailInfo, EchoShellTakeRewardReq, EchoShellTakeRewardRsp,
    EchoShellUpdateNotify, SummerTimeDungeonInfo,
};
use open_shen_resources::{EchoShellDungeonRow, EchoShellType, NewActivityType, reward};
use open_shen_types::{DungeonId, ItemLimitType, Retcode, RewardId};
use tracing::{debug, warn};

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::EchoShellDetailBin;
use crate::record::{read_detail, write_detail};

/// 3.4's `ITEM_LIMIT_ACTIVITY_ECHO_SHELL`.
const ECHO_SHELL_LIMIT: ItemLimitType = ItemLimitType(1602);

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::EchoShell)
};

/// Official `takeReward`: the reward row's shell count reached, once.
pub fn take_reward(world: &mut World, player: Entity, reward_id: u32) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::EchoShell);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().echo_shell.rewards.get(reward_id) else {
        debug!("echo shell reward {reward_id} has no row");
        return Err(Retcode::FAIL);
    };
    let mut detail = read_detail::<EchoShellDetailBin>(world, player, activity).unwrap_or_default();
    let taken_shells = u32::try_from(detail.taken_shells.len()).unwrap_or(u32::MAX);
    if taken_shells < row.shell_count || detail.taken_rewards.contains(&reward_id) {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, RewardId(row.reward_id)).map_err(|error| {
        warn!("echo shell reward {reward_id} refused, its reward does not resolve: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(ActionReasonType::ECHO_SHELL_REWARD, ECHO_SHELL_LIMIT);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    if item::check_and_record_reward(world, player, RewardId(row.reward_id), reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    insert_sorted(&mut detail.taken_rewards, reward_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EchoShellTakeRewardReq,
) -> EchoShellTakeRewardRsp {
    let taken = take_reward(world, ctx.player, req.reward_id);
    let retcode = taken.err().unwrap_or(Retcode::SUCC);

    EchoShellTakeRewardRsp {
        retcode: retcode.0,
        // Official echoes it only once it found an opening echo shell.
        reward_id: if retcode == Retcode::ACTIVITY_CLOSE {
            0
        } else {
            req.reward_id
        },
        ..EchoShellTakeRewardRsp::default()
    }
}

/// What a shell's row makes of an interact, for its gadget's group event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellInteract {
    pub shell_type: EchoShellType,
    /// The row's first reminder, 0 without one.
    pub reminder: u32,
}

/// Official `EchoShellComp::interactCheck`'s activity half.
pub fn check_shell_interact(world: &World, player: Entity) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::EchoShell);
    opening.map(|_| ()).ok_or(Retcode::ACTIVITY_CLOSE)
}

/// Official `EchoShellComp::interact` past its group check: the row, the activity, `addVoice`.
pub fn interact_shell(
    world: &mut World,
    player: Entity,
    shell_id: u32,
    dungeon: Option<DungeonId>,
) -> Result<ShellInteract, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().echo_shell.shells.get(shell_id) else {
        debug!("echo shell {shell_id} has no row");
        return Err(Retcode::FAIL);
    };
    check_shell_interact(world, player)?;
    if row.echo_shell_type != EchoShellType::NormalInteract {
        take_shell(world, player, shell_id, dungeon).map_err(|_| Retcode::FAIL)?;
    }

    Ok(ShellInteract {
        shell_type: row.echo_shell_type,
        reminder: row.reminder_list.first().copied().unwrap_or(0),
    })
}

/// Official `addVoice`, for the shell gadget; `dungeon` is the player's current one.
pub fn take_shell(
    world: &mut World,
    player: Entity,
    shell_id: u32,
    dungeon: Option<DungeonId>,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::EchoShell);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().echo_shell;
    if tables.shells.get(shell_id).is_none() {
        debug!("echo shell {shell_id} has no row");
        return Err(Retcode::FAIL);
    }
    let mut detail = read_detail::<EchoShellDetailBin>(world, player, activity).unwrap_or_default();
    if detail.taken_shells.contains(&shell_id) {
        return Ok(());
    }

    insert_sorted(&mut detail.taken_shells, shell_id);
    if let Some(dungeon) = dungeon.filter(|dungeon| tables.dungeons.get(dungeon.0).is_some()) {
        detail.dungeons.entry(dungeon.0).or_default().taken_shells += 1;
    }
    write_detail(world, player, activity, &detail);
    let notify = EchoShellUpdateNotify {
        shell_id,
        ..EchoShellUpdateNotify::default()
    };
    crate::send_to(world, player, notify);
    send_info(world, player, activity);

    Ok(())
}

/// Official `onChestOpenEvent`: a chest opened in a summer time dungeon.
pub fn on_chest_opened(world: &mut World, player: Entity, dungeon: DungeonId) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::EchoShell) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if data.activity().echo_shell.dungeons.get(dungeon.0).is_none() {
        return;
    }

    let mut detail = read_detail::<EchoShellDetailBin>(world, player, activity).unwrap_or_default();
    detail.dungeons.entry(dungeon.0).or_default().taken_chests += 1;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onFinishDungeonEvent`: a passed dungeon some shell names.
pub fn on_dungeon_finished(world: &mut World, player: Entity, dungeon: DungeonId) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::EchoShell) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().echo_shell.is_related_dungeon(dungeon.0) {
        return;
    }
    let mut detail = read_detail::<EchoShellDetailBin>(world, player, activity).unwrap_or_default();
    if detail.passed_dungeons.contains(&dungeon.0) {
        return;
    }

    insert_sorted(&mut detail.passed_dungeons, dungeon.0);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

fn insert_sorted(ids: &mut Vec<u32>, id: u32) {
    if let Err(at) = ids.binary_search(&id) {
        ids.insert(at, id);
    }
}

/// Official `toClient`: every summer time dungeon row with what was taken in it.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let stored = read_detail::<EchoShellDetailBin>(world, player, activity).unwrap_or_default();
    let data = &world.resource::<GameData>().0;
    let dungeon_info = |row: &EchoShellDungeonRow| {
        let taken = stored.dungeons.get(&row.dungeon_id).cloned();
        let taken = taken.unwrap_or_default();
        SummerTimeDungeonInfo {
            dungeon_id: row.dungeon_id,
            total_chest_count: row.total_chest_count,
            total_shell_count: row.total_shell_count,
            taken_chest_count: taken.taken_chests,
            taken_shell_count: taken.taken_shells,
            ..SummerTimeDungeonInfo::default()
        }
    };
    let dungeons = data.activity().echo_shell.dungeons.iter();

    Some(Detail::EchoShellInfo(EchoShellDetailInfo {
        shell_list: stored.taken_shells.clone(),
        summer_time_dungeon_list: dungeons.map(dungeon_info).collect(),
        taken_reward_list: stored.taken_rewards.clone(),
        pass_dungeon_list: stored.passed_dungeons.clone(),
        ..EchoShellDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        EchoShellDungeonRow, EchoShellRewardRow, EchoShellRow, EchoShellTables, NewActivityRow,
        ResourcePack, Table, TypeName,
    };

    use super::*;
    use crate::testing::*;

    const ECHO_SHELL: u32 = 5033;
    const SHELLS: [u32; 3] = [1, 2, 3];
    const TWO_SHELL_REWARD: u32 = 10;
    const FOUR_SHELL_REWARD: u32 = 11;
    const IMAGE_SHELL: u32 = 40;
    const INTERACT_SHELL: u32 = 53;
    const SHELL_DUNGEON: DungeonId = DungeonId(1144);
    const CHEST_DUNGEON: DungeonId = DungeonId(1146);

    /// Shell 2 names `SHELL_DUNGEON`; the dungeon rows are `SHELL_DUNGEON` and `CHEST_DUNGEON`.
    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ECHO_SHELL,
            activity_type: TypeName::Known(NewActivityType::EchoShell),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let shell = |id, related_dungeon_id| EchoShellRow {
            id,
            related_dungeon_id,
            ..EchoShellRow::default()
        };
        let typed = |id, echo_shell_type, reminder_list| EchoShellRow {
            id,
            echo_shell_type,
            reminder_list,
            ..EchoShellRow::default()
        };
        let shells = vec![
            shell(1, 0),
            shell(2, SHELL_DUNGEON.0),
            shell(3, 0),
            typed(
                IMAGE_SHELL,
                EchoShellType::SpecialImage,
                vec![1111271, 1111272],
            ),
            typed(INTERACT_SHELL, EchoShellType::NormalInteract, vec![]),
        ];
        let reward = |id, shell_count| EchoShellRewardRow {
            id,
            reward_id: FIVE_GEMS.0,
            shell_count,
        };
        let rewards = vec![reward(TWO_SHELL_REWARD, 2), reward(FOUR_SHELL_REWARD, 4)];
        let dungeon =
            |dungeon_id: DungeonId, total_chest_count, total_shell_count| EchoShellDungeonRow {
                dungeon_id: dungeon_id.0,
                total_chest_count,
                total_shell_count,
            };
        let dungeons = vec![dungeon(CHEST_DUNGEON, 9, 0), dungeon(SHELL_DUNGEON, 9, 1)];
        tables.echo_shell = EchoShellTables {
            shells: Table::from_rows("shells", shells).unwrap(),
            rewards: Table::from_rows("shell rewards", rewards).unwrap(),
            dungeons: Table::from_rows("shell dungeons", dungeons).unwrap(),
        };

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn open() -> Harness {
        Harness::open_in(ECHO_SHELL, pack())
    }

    fn take(harness: &mut Harness, reward_id: u32) -> EchoShellTakeRewardRsp {
        let req = EchoShellTakeRewardReq {
            reward_id,
            ..EchoShellTakeRewardReq::default()
        };
        harness.request(req.into())
    }

    fn shell(harness: &mut Harness, shell_id: u32, dungeon: Option<DungeonId>) {
        let player = harness.player;
        take_shell(&mut harness.world, player, shell_id, dungeon).unwrap();
        harness.settle();
    }

    fn stored(harness: &Harness) -> EchoShellDetailBin {
        let activity = ActivityId(ECHO_SHELL);
        let detail = read_detail::<EchoShellDetailBin>(&harness.world, harness.player, activity);
        detail.unwrap_or_default()
    }

    fn last_detail(harness: &mut Harness) -> EchoShellDetailInfo {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let detail = infos.iter().rev().find_map(|notify| {
            match notify.activity_info.as_ref()?.detail.as_ref()? {
                Detail::EchoShellInfo(detail) => Some(detail.clone()),
                _ => None,
            }
        });
        detail.unwrap()
    }

    #[test]
    fn a_reward_pays_once_its_shell_count_is_taken_and_only_once() {
        let mut harness = open();

        shell(&mut harness, SHELLS[0], None);
        let early = take(&mut harness, TWO_SHELL_REWARD);
        shell(&mut harness, SHELLS[1], None);
        let paid = take(&mut harness, TWO_SHELL_REWARD);
        let twice = take(&mut harness, TWO_SHELL_REWARD);

        assert_eq!(early.retcode, Retcode::FAIL.0);
        assert_eq!((paid.retcode, paid.reward_id), (0, TWO_SHELL_REWARD));
        assert_eq!(twice.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GEM), 5);
        assert_eq!(stored(&harness).taken_rewards, [TWO_SHELL_REWARD]);
        assert_eq!(
            last_detail(&mut harness).taken_reward_list,
            [TWO_SHELL_REWARD]
        );
    }

    #[test]
    fn a_reward_without_a_row_or_the_activity_closed_is_refused() {
        let mut harness = open();
        let mut closed = Harness::open_in(BANNER, pack());

        let rowless = take(&mut harness, 404);
        let shut = take(&mut closed, TWO_SHELL_REWARD);

        assert_eq!(rowless.retcode, Retcode::FAIL.0);
        assert_eq!(
            (shut.retcode, shut.reward_id),
            (Retcode::ACTIVITY_CLOSE.0, 0)
        );
    }

    #[test]
    fn a_shell_is_taken_once_notified_and_counted_in_its_summer_time_dungeon() {
        let mut harness = open();

        shell(&mut harness, SHELLS[1], Some(SHELL_DUNGEON));
        shell(&mut harness, SHELLS[1], Some(SHELL_DUNGEON));
        let unknown = take_shell(&mut harness.world, harness.player, 404, None);

        let notified: Vec<u32> = harness
            .sent_of::<EchoShellUpdateNotify>()
            .iter()
            .map(|notify| notify.shell_id)
            .collect();
        assert_eq!(notified, [SHELLS[1]]);
        assert_eq!(unknown, Err(Retcode::FAIL));
        let stored = stored(&harness);
        assert_eq!(stored.taken_shells, [SHELLS[1]]);
        assert_eq!(stored.dungeons[&SHELL_DUNGEON.0].taken_shells, 1);
    }

    #[test]
    fn a_taken_shell_resends_the_info_listing_it() {
        let mut harness = open();
        harness.sent();

        shell(&mut harness, SHELLS[0], None);

        assert_eq!(last_detail(&mut harness).shell_list, [SHELLS[0]]);
    }

    #[test]
    fn chests_count_only_in_summer_time_dungeons_and_only_related_dungeons_pass() {
        let mut harness = open();
        let player = harness.player;

        on_chest_opened(&mut harness.world, player, CHEST_DUNGEON);
        on_chest_opened(&mut harness.world, player, DungeonId(4001));
        on_dungeon_finished(&mut harness.world, player, SHELL_DUNGEON);
        on_dungeon_finished(&mut harness.world, player, CHEST_DUNGEON);
        harness.settle();

        let detail = last_detail(&mut harness);
        assert_eq!(detail.pass_dungeon_list, [SHELL_DUNGEON.0]);
        let dungeons: Vec<(u32, u32, u32, u32, u32)> = detail
            .summer_time_dungeon_list
            .iter()
            .map(|dungeon| {
                (
                    dungeon.dungeon_id,
                    dungeon.total_chest_count,
                    dungeon.taken_chest_count,
                    dungeon.total_shell_count,
                    dungeon.taken_shell_count,
                )
            })
            .collect();
        assert_eq!(
            dungeons,
            [(SHELL_DUNGEON.0, 9, 0, 1, 0), (CHEST_DUNGEON.0, 9, 1, 0, 0)]
        );
    }

    #[test]
    fn an_interact_takes_the_shell_and_names_its_type_and_first_reminder() {
        let mut harness = open();
        let player = harness.player;

        let plain = interact_shell(&mut harness.world, player, SHELLS[1], Some(SHELL_DUNGEON));
        let image = interact_shell(&mut harness.world, player, IMAGE_SHELL, None);
        harness.settle();

        assert_eq!(
            plain,
            Ok(ShellInteract {
                shell_type: EchoShellType::NormalEcho,
                reminder: 0,
            })
        );
        assert_eq!(
            image,
            Ok(ShellInteract {
                shell_type: EchoShellType::SpecialImage,
                reminder: 1111271,
            })
        );
        let stored = stored(&harness);
        assert_eq!(stored.taken_shells, [SHELLS[1], IMAGE_SHELL]);
        assert_eq!(stored.dungeons[&SHELL_DUNGEON.0].taken_shells, 1);
    }

    #[test]
    fn a_normal_interact_shell_is_answered_but_never_taken() {
        let mut harness = open();
        let player = harness.player;

        let interacted = interact_shell(&mut harness.world, player, INTERACT_SHELL, None);
        harness.settle();

        assert_eq!(
            interacted.map(|shell| shell.shell_type),
            Ok(EchoShellType::NormalInteract)
        );
        assert!(stored(&harness).taken_shells.is_empty());
        assert!(harness.sent_of::<EchoShellUpdateNotify>().is_empty());
    }

    #[test]
    fn an_interact_without_a_row_or_an_opening_echo_shell_is_refused() {
        let mut harness = open();
        let mut closed = Harness::open_in(BANNER, pack());
        let (player, closed_player) = (harness.player, closed.player);

        let rowless = interact_shell(&mut harness.world, player, 404, None);
        let shut = interact_shell(&mut closed.world, closed_player, SHELLS[0], None);

        assert_eq!(rowless, Err(Retcode::FAIL));
        assert_eq!(shut, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(check_shell_interact(&harness.world, player), Ok(()));
        assert_eq!(
            check_shell_interact(&closed.world, closed_player),
            Err(Retcode::ACTIVITY_CLOSE)
        );
    }
}
