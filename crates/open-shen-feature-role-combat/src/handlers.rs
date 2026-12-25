use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::{self, TrialGrant};
use open_shen_player_core::avatar::{self, TrialId};
use open_shen_player_core::basic;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::{
    AvatarInfo, RoleCombatCoinChangeNotify, RoleCombatCoinChangeReason, RoleCombatData,
    RoleCombatDataNotify, RoleCombatGetRentCountReq, RoleCombatGetRentCountRsp,
    RoleCombatOpenPageReq, RoleCombatOpenPageRsp, RoleCombatQuitStageReq, RoleCombatQuitStageRsp,
    RoleCombatScheduleDetail, RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq,
    RoleCombatSelectAvatarRsp, RoleCombatSetFightTeamReq, RoleCombatSetFightTeamRsp,
    RoleCombatStartFightReq, RoleCombatStartFightRsp, RoleCombatSurrenderRsp,
    RoleCombatTrialAvatarPreviewReq, RoleCombatTrialAvatarPreviewRsp,
};
use open_shen_resources::RoleCombatScheduleRow;
use open_shen_types::{AvatarId, Retcode};
use tracing::{debug, warn};

use crate::event::chance::reserve_result;
use crate::event::popup::{notify_effects, notify_results};
use crate::fight::check_fight_team;
use crate::record::{close_run, record_of};
use crate::run::cast::{Cast, validate_cast};
use crate::run::guest::lend_guests;
use crate::run::{Fight, RoleCombat, Run};
use crate::schedule::{CurrentSeason, season_at};
use crate::wire::{run_data, schedule_detail, tarot_levels};
use crate::{OPEN_STATE, TrialAvatarId};

/// Sent at login and after every run change.
///
/// An empty run is the client's "no run".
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

/// The login burst's run with its caches' effects, then the current season's detail (163).
pub(crate) fn notify_login(world: &mut World, player: Entity) {
    notify_data(world, player);
    notify_effects(world, player);
    notify_detail(world, player);
}

/// 163 at login, a cast pick, each won act, the lounge's clear and a surrender, gated as 28867.
pub(crate) fn notify_detail(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let Ok(season) = page_season(world, player) else {
        return;
    };

    let notify = RoleCombatScheduleDetailNotify {
        combat_detail: Some(detail(world, player, &season)),
        ..RoleCombatScheduleDetailNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// The coin a cast pick opens its run with.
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
    let current = current_season(world).map(|season| season.schedule);
    let stale = run(world, player).is_some_and(|run| Some(run.schedule) != current);
    if stale {
        world.entity_mut(player).insert(RoleCombat::default());
    }
}

/// 26752: 28867 opens the enter page for a run in state `NONE`, ignoring the request's bool.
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
    let season = page_season(world, player)?;

    Ok((data(world, player), detail(world, player, &season)))
}

fn detail(world: &World, player: Entity, season: &CurrentSeason) -> RoleCombatScheduleDetail {
    let record = record_of(world, player, season.schedule);
    let difficulties = &world.resource::<GameData>().0.role_combat().difficulties;
    let going = run(world, player)
        .filter(|run| !run.is_finished())
        .map(|run| {
            let rounds = difficulties
                .get(run.difficulty.0)
                .map_or(0, |row| row.round_count);

            (run, rounds)
        });

    schedule_detail(season, &record, going)
}

/// The enter page and its buttons need the open state and a current season.
pub(crate) fn page_season(world: &World, player: Entity) -> Result<CurrentSeason, Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    current_season(world).ok_or(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET)
}

fn button_season(world: &World, ctx: &HandlerCtx, button: &str) -> Result<CurrentSeason, Retcode> {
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

/// 29957: Performance Prep's lock holds every enter page button, the close too, until 25789.
pub(crate) fn on_trial_avatar_preview(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTrialAvatarPreviewReq,
) -> RoleCombatTrialAvatarPreviewRsp {
    let guests = button_season(world, ctx, "Performance Prep")
        .and_then(|season| season_guests(world, ctx.player, &season.row));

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

/// 21938: Supporting Cast's lock holds the page like 29957's.
///
/// 3785 opens the support page.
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
            lend_guests(world, ctx.player);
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

/// 24372: the act's team, checked against the cast.
///
/// 1375 releases the client's team page.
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

/// `rolecombat reset`: drops the run and sends 312, false when there's no run.
pub fn reset_run(world: &mut World, player: Entity) -> bool {
    if run(world, player).is_none() {
        return false;
    }

    world.entity_mut(player).insert(RoleCombat::default());
    notify_data(world, player);

    true
}

/// For the game's seam on entering the lounge: drops a finished run, then sends 163.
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

    let current = run(world, player);
    let is_counted = current.is_some_and(Run::is_finished);
    let summary = current.map(run_summary);
    let ended = summary.is_some();
    let rsp = summary.unwrap_or_else(|| RoleCombatSurrenderRsp {
        retcode: Retcode::FAIL.0,
        ..RoleCombatSurrenderRsp::default()
    });

    send(world, Recipient::Player(uid), rsp);

    if ended {
        // The last win closed its run already.
        if !is_counted {
            close_run(world, player);
        }
        reset_run(world, player);
        notify_detail(world, player);
    } else {
        debug!("{uid} has no Theater run to end");
    }

    ended
}

fn run_summary(run: &Run) -> RoleCombatSurrenderRsp {
    RoleCombatSurrenderRsp {
        retcode: Retcode::SUCC.0,
        difficulty_id: run.difficulty.0,
        level_list: tarot_levels(run),
        star_round_list: run.star_rounds.clone(),
        won_round_count: run.won_rounds,
        ..RoleCombatSurrenderRsp::default()
    }
}

/// Moves the run's coin.
///
/// A real change goes out as 7853 and 312, never as prop 10053 (item 206).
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
    let reserve = run.take_reserve();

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

    reserve.map_or(Ok(()), |reserve| pay_reserve(world, player, reserve))
}

fn pay_reserve(world: &mut World, player: Entity, coin: u32) -> Result<(), Retcode> {
    let reason = RoleCombatCoinChangeReason::CHANCE_EFFECT;
    change_coin(world, player, i64::from(coin), reason)?;

    let data = world.resource::<GameData>().0.clone();
    let result = run(world, player).and_then(|run| reserve_result(run, data.role_combat(), coin));
    notify_results(world, player, result.as_slice());

    Ok(())
}

fn fight_team(world: &World, player: Entity, team: &[u32]) -> Result<Vec<AvatarId>, Retcode> {
    let Some(run) = run(world, player) else {
        return Err(Retcode::FAIL);
    };
    // The win spends the vigor of the team kept here.
    if run.fight == Fight::UnderWay {
        return Err(Retcode::FAIL);
    }

    check_fight_team(run, team)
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
    let Some(CurrentSeason { schedule, row, .. }) = current_season(world) else {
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

    let Some(difficulty) = tables.difficulties.get(req.difficulty_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    let mut run = Run::start(schedule, difficulty, Cast::split(cast, config));
    run.roll_next_levels(tables, &mut world.resource_mut::<WorldRng>());
    world
        .entity_mut(player)
        .insert(RoleCombat { run: Some(run) });

    Ok(())
}

pub(crate) fn current_season(world: &World) -> Option<CurrentSeason> {
    let data = &world.resource::<GameData>().0;
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();

    season_at(data.role_combat().schedules.iter(), rules.timezone, now)
}

pub(crate) fn run(world: &World, player: Entity) -> Option<&Run> {
    world.get::<RoleCombat>(player)?.run.as_ref()
}

fn data(world: &World, player: Entity) -> RoleCombatData {
    run(world, player).map_or_else(RoleCombatData::default, |run| run_data(world, player, run))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Command;
    use open_shen_proto::game::RoleCombatState;

    use super::*;
    use crate::DifficultyId;
    use crate::record::SeasonRecord;
    use crate::run::RunState;
    use crate::testing::*;

    fn run_of(harness: &Harness) -> Option<Run> {
        run(&harness.world, harness.player).cloned()
    }

    #[test]
    fn a_cast_pick_starts_a_run_and_sends_its_coin_the_run_then_the_season() {
        let mut harness = Harness::new();

        let rsp = harness.select(cast_pick());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let run = run_of(&harness).unwrap();
        assert_eq!(
            (run.difficulty, run.coin),
            (DifficultyId(DIFFICULTY), OPENING_COIN)
        );
        assert!(!run.next_levels.is_empty());
        let sent = harness.sent();
        let kinds = theater_kinds(&sent);
        let expected = [
            RoleCombatCoinChangeNotify::KIND,
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert!(kinds.ends_with(&expected), "{kinds:?}");
    }

    #[test]
    fn a_refused_cast_pick_is_answered_with_its_refusal_and_starts_nothing() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at(OFF_SEASON));
        let mut running = picked();
        let cases = [
            (&mut closed, Retcode::OPEN_STATE_NOT_OPEN),
            (&mut off_season, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
            (&mut running, Retcode::FAIL),
        ];

        for (harness, retcode) in cases {
            let before = run_of(harness);

            assert_eq!(harness.select(cast_pick()).retcode, retcode.0);
            assert_eq!(run_of(harness), before);
        }
    }

    #[test]
    fn login_sends_the_run_then_the_season_and_no_season_while_closed() {
        let mut open = Harness::new();
        let mut closed = Harness::new();
        closed.close_theater();

        for harness in [&mut open, &mut closed] {
            let player = harness.player;
            let registry = harness.registry.clone();
            registry.run_login_burst(&mut harness.world, player);
        }

        let both = [
            RoleCombatDataNotify::KIND,
            RoleCombatScheduleDetailNotify::KIND,
        ];
        assert_eq!(theater_kinds(&open.sent()), both);
        assert_eq!(theater_kinds(&closed.sent()), both[..1]);
    }

    #[test]
    fn a_run_from_an_ended_season_is_dropped_at_login_and_a_current_one_kept() {
        let mut ended = picked();
        ended.set_now(at("2026-12-15 12:00:00"));
        let mut current = picked();

        ended.login();
        current.login();

        assert!(run_of(&ended).is_none() && run_of(&current).is_some());
    }

    #[test]
    fn ending_a_run_sends_its_summary_keeps_its_rounds_and_drops_it() {
        let mut harness = picked();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        let run = role_combat.run.as_mut().unwrap();
        (run.won_rounds, run.star_rounds) = (1, vec![1]);

        let ended = surrender(&mut harness.world, player);
        let summary = harness.sent_of::<RoleCombatSurrenderRsp>();
        let again = surrender(&mut harness.world, player);

        assert!(ended && !again && run_of(&harness).is_none());
        assert_eq!(
            (summary[0].won_round_count, &summary[0].star_round_list[..]),
            (1, &[1][..])
        );
        let record = harness.world.get::<SeasonRecord>(player).unwrap();
        assert_eq!((record.best_round, record.finished_runs), (1, 1));
    }

    #[test]
    fn ending_a_run_the_last_win_finished_sends_its_summary_and_counts_it_once() {
        let mut harness = picked();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        let run = role_combat.run.as_mut().unwrap();
        (run.won_rounds, run.state) = (1, RunState::WaitAllFinish);
        close_run(&mut harness.world, player);

        let ended = surrender(&mut harness.world, player);

        let summary = harness.sent_of::<RoleCombatSurrenderRsp>();
        assert_eq!(
            (summary[0].retcode, summary[0].won_round_count),
            (Retcode::SUCC.0, 1)
        );
        assert!(ended && run_of(&harness).is_none());
        let record = harness.world.get::<SeasonRecord>(player).unwrap();
        assert_eq!(record.finished_runs, 1);
    }

    #[test]
    fn the_lounge_clears_only_a_finished_run() {
        let mut harness = picked();
        let player = harness.player;

        let going = clear_finished_run(&mut harness.world, player);
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        role_combat.run.as_mut().unwrap().state = RunState::AllFinish;
        let finished = clear_finished_run(&mut harness.world, player);

        assert!(!going && finished);
        let data = harness
            .sent_of::<RoleCombatDataNotify>()
            .pop()
            .unwrap()
            .data
            .unwrap();
        assert_eq!(data.state, RoleCombatState::NONE);
    }

    #[test]
    fn a_fight_team_is_kept_and_a_refused_one_keeps_the_last() {
        let mut harness = picked();
        let mut ask = |team: Vec<u32>| -> i32 {
            let req = RoleCombatSetFightTeamReq {
                avatar_id_list: team,
                ..RoleCombatSetFightTeamReq::default()
            };
            let rsp: RoleCombatSetFightTeamRsp = harness.request(req);

            rsp.retcode
        };

        let kept = ask(vec![GUEST_AVATAR.0, FURINA.0]);
        let refused = ask(vec![ALTERNATE.0]);

        assert_eq!(
            (kept, refused),
            (Retcode::SUCC.0, Retcode::CAN_NOT_FIND_AVATAR.0)
        );
        assert_eq!(run_of(&harness).unwrap().team, [GUEST_AVATAR, FURINA]);
    }

    #[test]
    fn the_team_of_a_fight_under_way_cannot_be_swapped() {
        let mut harness = in_act();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        role_combat.run.as_mut().unwrap().team = vec![FURINA];

        let req = RoleCombatSetFightTeamReq {
            avatar_id_list: vec![GUEST_AVATAR.0],
            ..RoleCombatSetFightTeamReq::default()
        };
        let rsp: RoleCombatSetFightTeamRsp = harness.request(req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(run_of(&harness).unwrap().team, [FURINA]);
    }

    #[test]
    fn a_coin_change_goes_out_before_the_run_and_a_refused_one_not_at_all() {
        let mut harness = picked();
        let player = harness.player;
        let reason = RoleCombatCoinChangeReason::GM;

        change_coin(&mut harness.world, player, 5, reason).unwrap();
        let changed = theater_kinds(&harness.sent());
        let refused = change_coin(&mut harness.world, player, i64::MIN, reason);

        let expected = [RoleCombatCoinChangeNotify::KIND, RoleCombatDataNotify::KIND];
        assert_eq!(changed, expected);
        assert_eq!(refused, Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_enter_page_opens_with_the_run_and_the_season_s_best() {
        let mut harness = Harness::new();
        let record = SeasonRecord {
            schedule: FIRST_RUN,
            best_round: 2,
            taken_rounds: vec![1],
            ..SeasonRecord::default()
        };
        harness.world.entity_mut(harness.player).insert(record);

        let rsp: RoleCombatOpenPageRsp = harness.request(RoleCombatOpenPageReq::default());

        assert_eq!(
            (rsp.retcode, rsp.data),
            (Retcode::SUCC.0, Some(RoleCombatData::default()))
        );
        let detail = rsp.combat_detail.unwrap();
        assert_eq!((detail.schedule_id, detail.best_round), (SCHEDULE, 2));
        assert_eq!(detail.taken_round_list, [1]);
    }

    #[test]
    fn performance_prep_previews_the_season_s_guests_without_lending_them() {
        let mut harness = Harness::new();

        let rsp: RoleCombatTrialAvatarPreviewRsp =
            harness.request(RoleCombatTrialAvatarPreviewReq::default());

        assert_eq!(
            (rsp.retcode, rsp.avatar_info_list.len()),
            (Retcode::SUCC.0, 1)
        );
        assert!(trial::trial_avatars(&harness.world, harness.player).is_empty());
    }
}
