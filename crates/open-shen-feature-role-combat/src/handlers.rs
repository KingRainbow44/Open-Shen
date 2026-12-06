use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::{self, TrialGrant};
use open_shen_player_core::avatar::{self, AvatarCore, TrialId};
use open_shen_player_core::basic;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::{
    AvatarInfo, RoleCombatAvatar, RoleCombatAvatarType, RoleCombatCoinChangeNotify,
    RoleCombatCoinChangeReason, RoleCombatData, RoleCombatDataNotify, RoleCombatGetRentCountReq,
    RoleCombatGetRentCountRsp, RoleCombatOpenPageReq, RoleCombatOpenPageRsp,
    RoleCombatQuitStageReq, RoleCombatQuitStageRsp, RoleCombatScheduleDetail,
    RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq, RoleCombatSelectAvatarRsp,
    RoleCombatSetFightTeamReq, RoleCombatSetFightTeamRsp, RoleCombatStartFightReq,
    RoleCombatStartFightRsp, RoleCombatSurrenderRsp, RoleCombatTrialAvatarPreviewReq,
    RoleCombatTrialAvatarPreviewRsp,
};
use open_shen_resources::RoleCombatScheduleRow;
use open_shen_types::{AvatarId, Retcode, TimeZone};
use tracing::{debug, warn};

use crate::cast::{CastSource, validate_cast};
use crate::fight::{
    check_fight_team, cur_level, cur_round, level_list, roll_levels, team_avatar_list, won_rounds,
};
use crate::run::{RoleCombat, Run};
use crate::schedule::current_schedule;
use crate::{DifficultyId, OPEN_STATE, ScheduleId, TrialAvatarId};

/// Sent at login and after every run change; an empty run is the client's "no run".
pub(crate) fn notify_data(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = RoleCombatDataNotify {
        data: Some(data(world, player)),
        ..RoleCombatDataNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// The login burst's run, then the current season's detail (163).
pub(crate) fn notify_login(world: &mut World, player: Entity) {
    notify_data(world, player);
    notify_detail(world, player);
}

/// 163 at login, a cast pick, each won act, the lounge's clear and a surrender; gated as 28867.
pub(crate) fn notify_detail(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let Ok(row) = page_season(world, player) else {
        return;
    };

    let zone = world.resource::<DailyRules>().timezone;
    let notify = RoleCombatScheduleDetailNotify {
        combat_detail: Some(schedule_detail(&row, zone)),
        ..RoleCombatScheduleDetailNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official opens a run with an `INIT` coin whose amount is server data; a run starts at 0.
fn notify_init_coin(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = RoleCombatCoinChangeNotify {
        reason: RoleCombatCoinChangeReason::INIT,
        coin: run(world, player).map_or(0, |run| run.coin),
        ..RoleCombatCoinChangeNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// A run left from an ended season is dropped.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let current = current_row(world).map(|row| ScheduleId(row.schedule_id));
    let stale = run(world, player).is_some_and(|run| Some(run.schedule) != current);
    if stale {
        world.entity_mut(player).insert(RoleCombat::default());
    }
}

/// 26752: 28867 opens the enter page for a run in state `NONE`; the request's bool is unread.
pub(crate) fn on_open_page(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatOpenPageReq,
) -> RoleCombatOpenPageRsp {
    match open_page(world, ctx.player) {
        Ok((data, detail)) => RoleCombatOpenPageRsp {
            retcode: Retcode::SUCC.0,
            data: Some(data),
            combat_detail: Some(detail),
            ..RoleCombatOpenPageRsp::default()
        },
        Err(retcode) => {
            debug!("{} cannot open the Theater's page: {retcode:?}", ctx.uid);
            RoleCombatOpenPageRsp {
                retcode: retcode.0,
                ..RoleCombatOpenPageRsp::default()
            }
        }
    }
}

fn open_page(
    world: &World,
    player: Entity,
) -> Result<(RoleCombatData, RoleCombatScheduleDetail), Retcode> {
    let row = page_season(world, player)?;
    let zone = world.resource::<DailyRules>().timezone;
    Ok((data(world, player), schedule_detail(&row, zone)))
}

/// The enter page and its buttons need the open state and a current season.
pub(crate) fn page_season(world: &World, player: Entity) -> Result<RoleCombatScheduleRow, Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    current_row(world).ok_or(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET)
}

fn button_season(
    world: &World,
    ctx: &HandlerCtx,
    button: &str,
) -> Result<RoleCombatScheduleRow, Retcode> {
    page_season(world, ctx.player).inspect_err(|retcode| {
        debug!("{} cannot use the Theater's {button}: {retcode:?}", ctx.uid);
    })
}

/// The season's guests in config order, each as an act would lend it now, none of them lent.
fn season_guests(
    world: &mut World,
    player: Entity,
    row: &RoleCombatScheduleRow,
) -> Result<Vec<AvatarInfo>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let Some(config) = data.role_combat().avatar_configs.get(row.avatar_config_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    let mut guests = Vec::with_capacity(config.trial_ids.len());
    for trial_id in &config.trial_ids {
        match trial::preview(world, player, TrialId(*trial_id), TrialGrant::RoleCombat) {
            Some(info) => guests.push(info),
            None => warn!("the Theater's guest trial {trial_id} cannot be previewed"),
        }
    }

    Ok(guests)
}

/// The enter page counts down to `end_time` and reads 0 as "This event has finished".
fn schedule_detail(row: &RoleCombatScheduleRow, zone: TimeZone) -> RoleCombatScheduleDetail {
    let end = row.end_time.in_zone(zone).as_secs();
    RoleCombatScheduleDetail {
        schedule_id: row.schedule_id,
        end_time: u32::try_from(end).unwrap_or(u32::MAX),
        ..RoleCombatScheduleDetail::default()
    }
}

/// 29957: Performance Prep's lock holds every enter page button, the close too, until 25789.
pub(crate) fn on_trial_avatar_preview(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTrialAvatarPreviewReq,
) -> RoleCombatTrialAvatarPreviewRsp {
    let guests = button_season(world, ctx, "Performance Prep")
        .and_then(|row| season_guests(world, ctx.player, &row));

    match guests {
        Ok(avatar_info_list) => RoleCombatTrialAvatarPreviewRsp {
            retcode: Retcode::SUCC.0,
            avatar_info_list,
            ..RoleCombatTrialAvatarPreviewRsp::default()
        },
        Err(retcode) => RoleCombatTrialAvatarPreviewRsp {
            retcode: retcode.0,
            ..RoleCombatTrialAvatarPreviewRsp::default()
        },
    }
}

/// 21938: Supporting Cast's lock holds the page like 29957's; 3785 opens the support page.
pub(crate) fn on_get_rent_count(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatGetRentCountReq,
) -> RoleCombatGetRentCountRsp {
    let retcode = match button_season(world, ctx, "Supporting Cast") {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    RoleCombatGetRentCountRsp {
        retcode: retcode.0,
        ..RoleCombatGetRentCountRsp::default()
    }
}

/// 5537: 5533 releases the client's team confirm page, after the `INIT` coin, the run and 163.
pub(crate) fn on_select_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectAvatarReq,
) -> RoleCombatSelectAvatarRsp {
    let started = start_run(world, ctx.player, &req);
    match started {
        Ok(()) => {
            notify_init_coin(world, ctx.player);
            notify_data(world, ctx.player);
            notify_detail(world, ctx.player);
        }
        Err(retcode) => debug!(
            "cast pick for difficulty {} refused: {retcode:?}",
            req.difficulty_id
        ),
    }

    RoleCombatSelectAvatarRsp {
        retcode: started.map_or_else(|retcode| retcode.0, |()| Retcode::SUCC.0),
        ..RoleCombatSelectAvatarRsp::default()
    }
}

/// 24372: the act's team, checked against the cast; 1375 releases the client's team page.
pub(crate) fn on_set_fight_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSetFightTeamReq,
) -> RoleCombatSetFightTeamRsp {
    let checked = fight_team(world, ctx.player, &req.avatar_id_list);
    match &checked {
        Ok(team) => keep_team(world, ctx.player, team.clone()),
        Err(retcode) => debug!("act team {:?} refused: {retcode:?}", req.avatar_id_list),
    }

    RoleCombatSetFightTeamRsp {
        retcode: checked.map_or_else(|retcode| retcode.0, |_| Retcode::SUCC.0),
        ..RoleCombatSetFightTeamRsp::default()
    }
}

/// 29804 without the game's dungeon seam, which answers it whenever world-dungeon runs.
pub(crate) fn on_start_fight(
    _world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatStartFightReq,
) -> RoleCombatStartFightRsp {
    debug!(
        "{} cannot start an act: no dungeon seam is registered",
        ctx.uid
    );

    RoleCombatStartFightRsp {
        retcode: Retcode::FAIL.0,
        ..RoleCombatStartFightRsp::default()
    }
}

/// 23111 without the game's dungeon seam, which also takes the player out of the act.
pub(crate) fn on_quit_stage(
    _world: &mut World,
    _ctx: &HandlerCtx,
    _req: RoleCombatQuitStageReq,
) -> RoleCombatQuitStageRsp {
    RoleCombatQuitStageRsp {
        retcode: Retcode::SUCC.0,
        ..RoleCombatQuitStageRsp::default()
    }
}

/// The console's `rolecombat reset`: drops the run and sends 312; false without one.
pub fn reset_run(world: &mut World, player: Entity) -> bool {
    if run(world, player).is_none() {
        return false;
    }

    world.entity_mut(player).insert(RoleCombat::default());
    notify_data(world, player);

    true
}

/// For the game's seam on entering the lounge, where official drops a finished run, then sends 163.
pub fn clear_finished_run(world: &mut World, player: Entity) -> bool {
    if !run(world, player).is_some_and(Run::is_finished) {
        return false;
    }

    reset_run(world, player);
    notify_detail(world, player);
    true
}

/// 8423 and 20463 for the game's seam: 20120 with the run-end summary, the run dropped, then 163.
pub fn surrender(world: &mut World, player: Entity) -> bool {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return false;
    };

    let summary = run(world, player)
        .filter(|run| !run.is_finished())
        .map(|run| run_summary(world, run));
    let ended = summary.is_some();
    let rsp = summary.unwrap_or_else(|| RoleCombatSurrenderRsp {
        retcode: Retcode::FAIL.0,
        ..RoleCombatSurrenderRsp::default()
    });
    send(world, Recipient::Player(uid), rsp);

    if ended {
        reset_run(world, player);
        notify_detail(world, player);
    } else {
        debug!("{uid} has no Theater run to end");
    }

    ended
}

fn run_summary(world: &World, run: &Run) -> RoleCombatSurrenderRsp {
    let acts = &world.resource::<GameData>().0.role_combat().acts;
    RoleCombatSurrenderRsp {
        retcode: Retcode::SUCC.0,
        difficulty_id: run.difficulty.0,
        level_list: level_list(acts, run),
        ..RoleCombatSurrenderRsp::default()
    }
}

/// Moves the run's coin; a real change goes out as 7853 and 312, never as prop 10053 (item 206).
pub(crate) fn change_coin(
    world: &mut World,
    player: Entity,
    delta: i64,
    reason: RoleCombatCoinChangeReason,
) -> Result<(), Retcode> {
    let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) else {
        return Err(Retcode::FAIL);
    };
    // Marked only once the coin moves, so a no-op skips the save part.
    let Some(run) = role_combat.bypass_change_detection().run.as_mut() else {
        return Err(Retcode::FAIL);
    };
    let Some(coin) = run.change_coin(delta)? else {
        return Ok(());
    };
    role_combat.set_changed();

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = RoleCombatCoinChangeNotify {
            reason,
            coin,
            ..RoleCombatCoinChangeNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    notify_data(world, player);

    Ok(())
}

fn fight_team(world: &World, player: Entity, team: &[u32]) -> Result<Vec<AvatarId>, Retcode> {
    let Some(run) = run(world, player) else {
        return Err(Retcode::FAIL);
    };

    check_fight_team(run, team, &|trial| lent_avatar(world, trial))
}

fn keep_team(world: &mut World, player: Entity, team: Vec<AvatarId>) {
    if let Some(mut role_combat) = world.get_mut::<RoleCombat>(player)
        && let Some(run) = role_combat.run.as_mut()
    {
        run.team = team;
    }
}

pub(crate) fn lent_avatar(world: &World, trial: TrialAvatarId) -> Option<AvatarId> {
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().trials.get(trial.0)?;
    Some(row.avatar_id())
}

fn start_run(
    world: &mut World,
    player: Entity,
    req: &RoleCombatSelectAvatarReq,
) -> Result<(), Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    if run(world, player).is_some_and(|run| !run.is_finished()) {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.role_combat();
    let Some(row) = current_row(world) else {
        return Err(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET);
    };
    if !row.difficulty_ids.contains(&req.difficulty_id) {
        return Err(Retcode::FAIL);
    }
    let Some(config) = tables.avatar_configs.get(row.avatar_config_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    let owned = |avatar_id| avatar::by_id(world, player, avatar_id).is_some();
    let trial_avatar = |trial| lent_avatar(world, trial);
    let cast = validate_cast(&req.pick_list, config, &owned, &trial_avatar)?;

    let schedule = ScheduleId(row.schedule_id);
    let mut run = Run::start(schedule, DifficultyId(req.difficulty_id), cast);
    let mut rng = world.resource_mut::<WorldRng>();
    run.levels = roll_levels(&tables.acts, &tables.act_rolls, &run, &mut rng);
    world
        .entity_mut(player)
        .insert(RoleCombat { run: Some(run) });
    Ok(())
}

pub(crate) fn current_row(world: &World) -> Option<RoleCombatScheduleRow> {
    let data = &world.resource::<GameData>().0;
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    current_schedule(data.role_combat().schedules.iter(), rules.timezone, now).cloned()
}

pub(crate) fn run(world: &World, player: Entity) -> Option<&Run> {
    world.get::<RoleCombat>(player)?.run.as_ref()
}

fn data(world: &World, player: Entity) -> RoleCombatData {
    let Some(run) = run(world, player) else {
        return RoleCombatData::default();
    };

    let avatar_list = run
        .cast
        .iter()
        .map(|source| cast_avatar(world, player, *source))
        .collect();
    let guid_of = |avatar_id| {
        avatar::by_id(world, player, avatar_id)
            .and_then(|avatar| world.get::<ObjectGuid>(avatar))
            .map(|guid| guid.0)
    };
    let acts = &world.resource::<GameData>().0.role_combat().acts;
    let cur_level = cur_level(acts, run);
    RoleCombatData {
        level_id: cur_level.as_ref().map_or(0, |cur| cur.level_id),
        coin: run.coin,
        avatar_list,
        state: run.state.wire(),
        level_list: level_list(acts, run),
        cur_level,
        cur_round: cur_round(run),
        won_round_count: won_rounds(run),
        team_avatar_list: team_avatar_list(run, &guid_of),
        ..RoleCombatData::default()
    }
}

fn cast_avatar(world: &World, player: Entity, source: CastSource) -> RoleCombatAvatar {
    match source {
        CastSource::Own(avatar_id) => {
            let level = avatar::by_id(world, player, avatar_id)
                .and_then(|avatar| world.get::<AvatarCore>(avatar))
                .map_or(0, |core| core.level);
            RoleCombatAvatar {
                avatar_type: RoleCombatAvatarType::FORMAL_MIRROR,
                avatar_level: level,
                avatar_id: avatar_id.0,
                ..RoleCombatAvatar::default()
            }
        }
        CastSource::Trial(trial) => {
            let data = &world.resource::<GameData>().0;
            let row = data.avatar().trials.get(trial.0);
            RoleCombatAvatar {
                avatar_type: RoleCombatAvatarType::TRIAL_MIRROR,
                avatar_level: row.map_or(0, |row| row.level()),
                avatar_id: row.map_or(0, |row| row.avatar_id().0),
                ..RoleCombatAvatar::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::props::{PlayerProp, prop};
    use open_shen_player_core::item;
    use open_shen_proto::game::role_combat_avatar_pick::Detail;
    use open_shen_proto::game::{
        ActionReasonType, PlayerPropNotify, RoleCombatAvatar, RoleCombatAvatarPick,
        RoleCombatAvatarType, RoleCombatState,
    };
    use open_shen_proto::{Command, Packet};
    use open_shen_resources::LocalTime;
    use open_shen_types::{ItemCount, ItemId, Retcode};

    use super::*;
    use crate::cast::CastSource;
    use crate::fight::{act_dungeon, act_team};
    use crate::run::{Run, RunState};
    use crate::testing::*;
    use crate::{DifficultyId, ScheduleId, TrialAvatarId};

    fn pick(detail: Detail) -> RoleCombatAvatarPick {
        RoleCombatAvatarPick {
            detail: Some(detail),
            ..RoleCombatAvatarPick::default()
        }
    }

    fn cast_pick(
        difficulty_id: u32,
        picks: Vec<RoleCombatAvatarPick>,
    ) -> RoleCombatSelectAvatarReq {
        RoleCombatSelectAvatarReq {
            pick_list: picks,
            difficulty_id,
            ..RoleCombatSelectAvatarReq::default()
        }
    }

    fn furina_and_the_guest() -> Vec<RoleCombatAvatarPick> {
        vec![
            pick(Detail::AvatarId(FURINA.0)),
            pick(Detail::TrialConfigId(GUEST)),
        ]
    }

    fn run(harness: &Harness) -> Option<Run> {
        harness
            .world
            .get::<RoleCombat>(harness.player)
            .and_then(|role_combat| role_combat.run.clone())
    }

    #[test]
    fn login_sends_an_empty_run_while_none_is_going() {
        let mut harness = Harness::new();
        let player = harness.player;

        harness.registry.run_login_burst(&mut harness.world, player);

        let sent = harness.sent_of::<RoleCombatDataNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].data, Some(RoleCombatData::default()));
    }

    #[test]
    fn a_valid_cast_pick_starts_a_run_and_sends_it() {
        let mut harness = Harness::new();

        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));

        let started = run(&harness).unwrap();
        assert_eq!(started.schedule, ScheduleId(SCHEDULE));
        assert_eq!(started.difficulty, DifficultyId(DIFFICULTY));
        assert_eq!(started.state, RunState::ReadySelectCard);
        assert_eq!(
            started.cast,
            [
                CastSource::Own(FURINA),
                CastSource::Trial(TrialAvatarId(GUEST))
            ]
        );
        let sent = harness.sent_of::<RoleCombatDataNotify>();
        assert_eq!(sent.len(), 1);
        let data = sent[0].data.clone().unwrap();
        assert_eq!(data.state, RoleCombatState::READY_ENTER_FIGHT);
        assert_eq!((data.cur_round, data.won_round_count), (1, 0));
        let guest = RoleCombatAvatar {
            avatar_type: RoleCombatAvatarType::TRIAL_MIRROR,
            avatar_level: GUEST_LEVEL,
            avatar_id: GUEST_AVATAR.0,
            ..RoleCombatAvatar::default()
        };
        assert_eq!(data.avatar_list[1], guest);
        assert_eq!(data.avatar_list[0].avatar_id, FURINA.0);
        assert_eq!(
            data.avatar_list[0].avatar_type,
            RoleCombatAvatarType::FORMAL_MIRROR
        );
        assert_eq!(data.coin, 0);
    }

    #[test]
    fn a_valid_cast_pick_sends_the_init_coin_then_the_run_then_the_season_detail() {
        let mut harness = Harness::new();

        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(Packet::kind).collect();
        let expected = [
            RoleCombatCoinChangeNotify::KIND,
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(kinds, expected);
        let init = RoleCombatCoinChangeNotify::try_from(sent[0].clone()).ok();
        let init = init.map(|notify| (notify.reason, notify.coin));
        assert_eq!(init, Some((RoleCombatCoinChangeReason::INIT, 0)));
        let detail = RoleCombatScheduleDetailNotify::try_from(sent[2].clone()).ok();
        assert_eq!(
            detail.and_then(|notify| notify.combat_detail),
            Some(season_detail())
        );
    }

    fn season_detail() -> RoleCombatScheduleDetail {
        let end = at("2026-12-01 03:59:59").as_secs();
        RoleCombatScheduleDetail {
            schedule_id: SCHEDULE,
            end_time: u32::try_from(end).unwrap(),
            ..RoleCombatScheduleDetail::default()
        }
    }

    #[test]
    fn login_sends_the_run_then_the_current_season_s_detail_and_no_detail_off_season() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));

        harness.registry.run_login_burst(&mut harness.world, player);
        let player = off_season.player;
        off_season
            .registry
            .run_login_burst(&mut off_season.world, player);

        let expected = [
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(theater_kinds(&harness.sent()), expected);
        assert_eq!(
            theater_kinds(&off_season.sent()),
            [RoleCombatDataNotify::KIND]
        );
    }

    #[test]
    fn login_with_the_theater_closed_sends_the_run_and_no_season_detail() {
        let mut harness = Harness::new();
        harness.close_theater();
        let player = harness.player;

        harness.registry.run_login_burst(&mut harness.world, player);

        let sent = theater_kinds(&harness.sent());
        assert_eq!(sent, [RoleCombatDataNotify::KIND]);
    }

    #[test]
    fn a_cast_pick_rolls_each_act_s_level_and_the_run_enters_and_lists_it() {
        let mut harness = Harness::new();
        harness.roll_first_act();

        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));

        assert_eq!(run(&harness).unwrap().levels, [ROLLED_LEVEL, 0]);
        let sent = harness.sent_of::<RoleCombatDataNotify>();
        let data = sent[0].data.clone().unwrap();
        let listed: Vec<_> = data.level_list.iter().map(|level| level.level_id).collect();
        assert_eq!(listed, [ROLLED_LEVEL, 902]);
        assert_eq!(
            data.cur_level.map(|level| level.level_id),
            Some(ROLLED_LEVEL)
        );
        assert_eq!(data.level_id, ROLLED_LEVEL);
        let entered = act_dungeon(&harness.world, harness.player);
        assert_eq!(entered, Ok(ROLLED_ACT_DUNGEON));
    }

    #[test]
    fn a_refused_cast_pick_starts_nothing_and_sends_nothing() {
        let unowned = vec![pick(Detail::AvatarId(10_000_002))];
        let refused = [
            cast_pick(DIFFICULTY, unowned),
            cast_pick(DIFFICULTY + 1, furina_and_the_guest()),
        ];

        for req in refused {
            let mut harness = Harness::new();

            harness.select(req);

            assert_eq!(run(&harness), None);
            assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
        }
    }

    fn request_page(harness: &mut Harness) -> RoleCombatOpenPageRsp {
        let req = RoleCombatOpenPageReq {
            flag: true,
            ..RoleCombatOpenPageReq::default()
        };
        harness.request(req)
    }

    #[test]
    fn opening_the_page_without_a_run_answers_succ_with_the_empty_run_and_no_312() {
        let mut harness = Harness::new();

        let rsp = request_page(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.data, Some(RoleCombatData::default()));
        assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
    }

    #[test]
    fn opening_the_page_during_a_run_carries_the_run_as_312_does() {
        let mut harness = Harness::new();
        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));
        let notified = harness.sent_of::<RoleCombatDataNotify>().remove(0).data;

        let rsp = request_page(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let state = rsp.data.as_ref().map(|data| data.state);
        assert_eq!(state, Some(RoleCombatState::READY_ENTER_FIGHT));
        assert_eq!(rsp.data, notified);
        assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
    }

    #[test]
    fn opening_the_page_is_refused_while_closed_or_off_season() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));
        let cases = [
            (closed, Retcode::OPEN_STATE_NOT_OPEN),
            (off_season, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
        ];

        for (mut harness, retcode) in cases {
            let rsp = request_page(&mut harness);

            assert_eq!(rsp.retcode, retcode.0);
            assert_eq!(rsp.data, None);
            assert_eq!(rsp.combat_detail, None);
        }
    }

    #[test]
    fn opening_the_page_names_the_current_season_and_its_end() {
        let mut harness = Harness::new();
        let zone: TimeZone = "Etc/GMT+5".parse().unwrap();
        harness.world.resource_mut::<DailyRules>().timezone = zone;
        let end = LocalTime::parse("2026-12-01 03:59:59")
            .unwrap()
            .in_zone(zone);

        let rsp = request_page(&mut harness);

        let detail = RoleCombatScheduleDetail {
            schedule_id: SCHEDULE,
            end_time: u32::try_from(end.as_secs()).unwrap(),
            ..RoleCombatScheduleDetail::default()
        };
        assert_eq!(rsp.combat_detail, Some(detail));
    }

    fn request_trial_preview(harness: &mut Harness) -> RoleCombatTrialAvatarPreviewRsp {
        let req = RoleCombatTrialAvatarPreviewReq {
            flag: true,
            ..RoleCombatTrialAvatarPreviewReq::default()
        };
        harness.request(req)
    }

    fn request_rent_count(harness: &mut Harness) -> RoleCombatGetRentCountRsp {
        harness.request(RoleCombatGetRentCountReq::default())
    }

    #[test]
    fn performance_prep_lists_the_season_s_guests_without_lending_them_or_a_312() {
        let mut harness = Harness::new();

        let rsp = request_trial_preview(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let guests: Vec<(u32, Option<u32>)> = rsp
            .avatar_info_list
            .iter()
            .map(|info| {
                let trial = info.trial_avatar_info.as_ref();
                (info.avatar_id, trial.map(|trial| trial.trial_avatar_id))
            })
            .collect();
        assert_eq!(guests, [(GUEST_AVATAR.0, Some(GUEST))]);
        assert!(trial::trial_avatars(&harness.world, harness.player).is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn supporting_cast_is_answered_succ_with_no_rentals_and_no_312() {
        let mut harness = Harness::new();

        let rsp = request_rent_count(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.rent_count, 0);
        assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
    }

    #[test]
    fn the_enter_page_buttons_are_answered_with_the_page_s_refusal() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));
        let cases = [
            (closed, Retcode::OPEN_STATE_NOT_OPEN),
            (off_season, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
        ];

        for (mut harness, retcode) in cases {
            let preview = request_trial_preview(&mut harness);
            let rent = request_rent_count(&mut harness);

            assert_eq!(preview.retcode, retcode.0);
            assert_eq!(rent.retcode, retcode.0);
        }
    }

    #[test]
    fn a_valid_cast_pick_is_answered_with_succ() {
        let mut harness = Harness::new();

        let rsp = harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn a_refused_cast_pick_is_answered_with_its_refusal() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));

        let valid = cast_pick(DIFFICULTY, furina_and_the_guest());
        let unowned = cast_pick(DIFFICULTY, vec![pick(Detail::AvatarId(10_000_002))]);
        let wrong_difficulty = cast_pick(DIFFICULTY + 1, furina_and_the_guest());
        let cases = [
            (closed, valid.clone(), Retcode::OPEN_STATE_NOT_OPEN),
            (off_season, valid, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
            (Harness::new(), unowned, Retcode::CAN_NOT_FIND_AVATAR),
            (Harness::new(), wrong_difficulty, Retcode::FAIL),
        ];

        for (mut harness, req, retcode) in cases {
            let rsp = harness.select(req);

            assert_eq!(rsp.retcode, retcode.0);
            assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
        }
    }

    #[test]
    fn a_cast_pick_waits_on_the_open_state_and_a_current_season() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));

        for mut harness in [closed, off_season] {
            harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));

            assert_eq!(run(&harness), None);
        }
    }

    #[test]
    fn a_second_cast_pick_fails_and_leaves_the_running_one_alone() {
        let mut harness = Harness::new();
        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));
        harness.sent();

        let rsp = harness.select(cast_pick(
            DIFFICULTY,
            vec![pick(Detail::AvatarId(BENNETT.0))],
        ));

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(run(&harness).unwrap().cast[0], CastSource::Own(FURINA));
        assert!(harness.sent_of::<RoleCombatDataNotify>().is_empty());
    }

    fn started() -> Harness {
        let mut harness = Harness::new();
        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));
        harness.sent();
        harness
    }

    fn finish(harness: &mut Harness) {
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().state = RunState::AllFinish;
    }

    #[test]
    fn a_cast_pick_after_a_finished_run_starts_a_new_one_on_act_one() {
        let mut harness = started();
        finish(&mut harness);
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().act = 3;

        harness.select(cast_pick(
            DIFFICULTY,
            vec![pick(Detail::AvatarId(BENNETT.0))],
        ));

        let fresh = run(&harness).unwrap();
        assert_eq!(fresh.cast, [CastSource::Own(BENNETT)]);
        assert_eq!((fresh.act, fresh.state), (1, RunState::ReadySelectCard));
        assert_eq!(harness.sent_of::<RoleCombatDataNotify>().len(), 1);
    }

    #[test]
    fn a_finished_run_survives_login_in_its_season() {
        let mut harness = started();
        finish(&mut harness);

        harness.login();

        assert_eq!(
            run(&harness).map(|run| run.state),
            Some(RunState::AllFinish)
        );
    }

    #[test]
    fn a_reset_drops_the_run_and_tells_the_client_once() {
        let mut harness = started();
        let player = harness.player;
        change_coin(
            &mut harness.world,
            player,
            30,
            RoleCombatCoinChangeReason::LEVEL_REWARD,
        )
        .unwrap();
        harness.sent();

        let reset = reset_run(&mut harness.world, player);
        let again = reset_run(&mut harness.world, player);
        harness.settle();

        assert_eq!((reset, again), (true, false));
        assert_eq!(run(&harness), None);
        let sent = harness.sent_of::<RoleCombatDataNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].data, Some(RoleCombatData::default()));
    }

    #[test]
    fn the_run_coin_never_moves_the_pose_shop_coin_on_its_prop() {
        let mut harness = Harness::new();
        let player = harness.player;
        let three_poses = [ItemCount {
            item: ItemId(206),
            count: 3,
        }];
        item::grant(
            &mut harness.world,
            player,
            &three_poses,
            ActionReasonType::GM.into(),
        );
        harness.settle();
        harness.sent();

        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));
        let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;
        change_coin(&mut harness.world, player, 30, reason).unwrap();
        reset_run(&mut harness.world, player);
        harness.login();

        assert!(harness.sent_of::<PlayerPropNotify>().is_empty());
        let coin = prop(&harness.world, player, PlayerProp::RoleCombatCoin);
        assert_eq!(coin, 3);
    }

    fn finished() -> Harness {
        let mut harness = started();
        let player = harness.player;
        for dungeon in [ACT_DUNGEON, SECOND_ACT_DUNGEON] {
            harness.fight_in(dungeon);
            crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);
        }
        harness.settle();
        harness.sent();
        harness
    }

    #[test]
    fn the_lounge_clears_a_finished_run_with_an_empty_312() {
        let mut harness = finished();
        let player = harness.player;

        let cleared = clear_finished_run(&mut harness.world, player);
        harness.settle();

        assert!(cleared);
        assert_eq!(run(&harness), None);
        let sent = harness.sent();
        let expected = [
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(theater_kinds(&sent), expected);
        let cleared = sent
            .into_iter()
            .find_map(|packet| RoleCombatDataNotify::try_from(packet).ok());
        assert_eq!(
            cleared.and_then(|notify| notify.data),
            Some(RoleCombatData::default())
        );
    }

    #[test]
    fn the_lounge_keeps_a_run_still_going_and_sends_nothing() {
        let mut harness = started();
        let player = harness.player;
        harness.fight_in(ACT_DUNGEON);
        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);
        harness.settle();
        harness.sent();

        let cleared = clear_finished_run(&mut harness.world, player);
        harness.settle();

        assert!(!cleared);
        assert_eq!(run(&harness).map(|run| run.act), Some(2));
        assert!(harness.sent().is_empty());
    }

    fn set_team(harness: &mut Harness, team: Vec<u32>) -> i32 {
        let req = RoleCombatSetFightTeamReq {
            avatar_id_list: team,
            ..RoleCombatSetFightTeamReq::default()
        };
        let rsp: RoleCombatSetFightTeamRsp = harness.request(req);
        rsp.retcode
    }

    #[test]
    fn a_fight_team_from_the_cast_is_accepted_during_a_run() {
        let mut harness = started();

        let retcode = set_team(&mut harness, vec![FURINA.0, GUEST_AVATAR.0]);

        assert_eq!(retcode, Retcode::SUCC.0);
    }

    #[test]
    fn an_accepted_fight_team_is_kept_as_the_act_team_in_team_order() {
        let mut harness = started();

        set_team(&mut harness, vec![GUEST_AVATAR.0, FURINA.0]);

        let team = act_team(&harness.world, harness.player);
        assert_eq!(
            team,
            [
                CastSource::Trial(TrialAvatarId(GUEST)),
                CastSource::Own(FURINA)
            ]
        );
    }

    #[test]
    fn a_refused_fight_team_keeps_the_last_accepted_one() {
        let mut harness = started();
        set_team(&mut harness, vec![FURINA.0]);

        let refused = set_team(&mut harness, vec![FURINA.0, BENNETT.0]);

        assert_eq!(refused, Retcode::CAN_NOT_FIND_AVATAR.0);
        let team = act_team(&harness.world, harness.player);
        assert_eq!(team, [CastSource::Own(FURINA)]);
    }

    #[test]
    fn there_is_no_act_team_before_one_is_accepted_or_without_a_run() {
        let idle = Harness::new();
        let started = started();

        assert!(act_team(&idle.world, idle.player).is_empty());
        assert!(act_team(&started.world, started.player).is_empty());
    }

    #[test]
    fn a_fight_team_is_refused_outside_the_cast_or_without_a_run() {
        let mut idle = Harness::new();
        let mut started = started();

        let without_run = set_team(&mut idle, vec![FURINA.0]);
        let outside_cast = set_team(&mut started, vec![BENNETT.0]);

        assert_eq!(without_run, Retcode::FAIL.0);
        assert_eq!(outside_cast, Retcode::CAN_NOT_FIND_AVATAR.0);
    }

    #[test]
    fn starting_a_fight_without_the_dungeon_seam_is_refused() {
        let mut harness = started();

        let rsp: RoleCombatStartFightRsp = harness.request(RoleCombatStartFightReq::default());

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(run(&harness).is_some());
    }

    #[test]
    fn quitting_the_stage_keeps_the_run_and_succeeds_with_or_without_one() {
        let mut idle = Harness::new();
        let mut started = started();

        let idle_rsp: RoleCombatQuitStageRsp = idle.request(RoleCombatQuitStageReq::default());
        let rsp: RoleCombatQuitStageRsp = started.request(RoleCombatQuitStageReq::default());

        assert_eq!(idle_rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(run(&started).is_some());
    }

    #[test]
    fn a_coin_change_sends_the_new_coin_with_its_reason_and_in_the_run() {
        let mut harness = started();
        let player = harness.player;
        let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;

        change_coin(&mut harness.world, player, 30, reason).unwrap();
        harness.settle();

        let sent = harness.sent();
        let coin_changes: Vec<_> = sent
            .iter()
            .filter_map(|packet| RoleCombatCoinChangeNotify::try_from(packet.clone()).ok())
            .collect();
        assert_eq!(coin_changes.len(), 1);
        assert_eq!((coin_changes[0].reason, coin_changes[0].coin), (reason, 30));
        let run_coins: Vec<_> = sent
            .into_iter()
            .filter_map(|packet| RoleCombatDataNotify::try_from(packet).ok())
            .map(|notify| notify.data.unwrap_or_default().coin)
            .collect();
        assert_eq!(run_coins, [30]);
    }

    #[test]
    fn a_coin_change_sends_its_notify_then_the_run() {
        let mut harness = started();
        let player = harness.player;
        let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;

        change_coin(&mut harness.world, player, 30, reason).unwrap();
        harness.settle();

        let kinds: Vec<_> = harness.sent().iter().map(Packet::kind).collect();
        let expected = [RoleCombatCoinChangeNotify::KIND, RoleCombatDataNotify::KIND];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn a_coin_change_that_moves_nothing_or_is_refused_sends_and_marks_nothing() {
        let mut harness = started();
        let player = harness.player;
        let reason = RoleCombatCoinChangeReason::CARD_COST;
        harness.world.clear_trackers();

        change_coin(&mut harness.world, player, 0, reason).unwrap();
        let refused = change_coin(&mut harness.world, player, -1, reason);
        let role_combat = harness.world.entity(player).get_ref::<RoleCombat>();
        let marked = role_combat.unwrap().is_changed();
        harness.settle();

        assert_eq!(refused, Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH));
        assert!(!marked);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn surrendering_a_run_sends_its_summary_then_drops_it_with_a_312_and_the_season_detail() {
        let mut harness = started();
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().act = 2;

        let ended = surrender(&mut harness.world, harness.player);

        assert!(ended);
        assert_eq!(run(&harness), None);
        let kinds: Vec<_> = harness
            .sent()
            .iter()
            .map(Packet::kind)
            .filter(|kind| *kind != PlayerPropNotify::KIND)
            .collect();
        let expected = [
            RoleCombatSurrenderRsp::KIND,
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn the_surrender_summary_carries_the_difficulty_and_each_act_finished_before_the_current() {
        let mut harness = started();
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().act = 2;

        surrender(&mut harness.world, harness.player);

        let sent = harness.sent_of::<RoleCombatSurrenderRsp>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].retcode, Retcode::SUCC.0);
        assert_eq!(sent[0].difficulty_id, DIFFICULTY);
        let acts: Vec<_> = sent[0]
            .level_list
            .iter()
            .map(|level| (level.level_id, level.is_finish))
            .collect();
        assert_eq!(acts, [(901, true), (902, false)]);
    }

    #[test]
    fn surrendering_without_a_run_going_is_refused_and_keeps_a_finished_run() {
        let mut idle = Harness::new();
        let mut finished = started();
        finish(&mut finished);

        for harness in [&mut idle, &mut finished] {
            let ended = surrender(&mut harness.world, harness.player);

            assert!(!ended);
            let sent = harness.sent();
            assert_eq!(sent.len(), 1);
            let rsp = RoleCombatSurrenderRsp::try_from(sent[0].clone()).ok();
            assert_eq!(rsp.map(|rsp| rsp.retcode), Some(Retcode::FAIL.0));
        }
        assert_eq!(
            run(&finished).map(|run| run.state),
            Some(RunState::AllFinish)
        );
    }

    #[test]
    fn a_run_from_the_current_season_survives_login() {
        let mut harness = started();

        harness.login();

        assert!(run(&harness).is_some());
    }

    #[test]
    fn a_run_from_an_ended_season_is_dropped_at_login() {
        let mut harness = Harness::new();
        harness.select(cast_pick(DIFFICULTY, furina_and_the_guest()));
        harness.set_now(at("2026-12-05 12:00:00"));

        harness.login();

        assert_eq!(run(&harness), None);
    }
}
