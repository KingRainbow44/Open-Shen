pub(crate) mod level;
pub(crate) mod settle;
pub(crate) mod target;
pub(crate) mod wave;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_resources::RoleCombatTables;
use open_shen_types::{AvatarId, DungeonId, Retcode};

use crate::OPEN_STATE;
use crate::event::blessing::ActBlessings;
use crate::fight::level::Act;
use crate::fight::settle::reset_targets;
use crate::fight::wave::act_round_key;
use crate::handlers::{current_season, notify_data, run};
use crate::run::cast::CastSource;
use crate::run::{Fight, RoleCombat, Run};

/// The act team page's slot count.
const TEAM_SLOTS: usize = 4;

/// Checks an act team against the Principal Cast.
///
/// A guest counts as the avatar its trial lends.
pub(crate) fn check_fight_team(run: &Run, team: &[u32]) -> Result<Vec<AvatarId>, Retcode> {
    if team.is_empty() || team.len() > TEAM_SLOTS {
        return Err(Retcode::FAIL);
    }

    let mut checked = Vec::with_capacity(team.len());
    for &id in team {
        let avatar = AvatarId(id);
        let member = run
            .principal
            .iter()
            .find(|member| member.source.avatar() == avatar)
            .ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
        if !member.can_fight() || checked.contains(&avatar) {
            return Err(Retcode::FAIL);
        }

        checked.push(avatar);
    }

    Ok(checked)
}

/// The start fight request's dungeon: the run's next act, while its season runs.
pub fn act_dungeon(world: &World, player: Entity) -> Result<DungeonId, Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let run = world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .ok_or(Retcode::FAIL)?;
    let current = current_season(world).map(|season| season.schedule);
    if current != Some(run.schedule) {
        return Err(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET);
    }

    // The paid event's cards come first, or its coin would be lost.
    if !run.state.is_ready() || run.opened().is_some() {
        return Err(Retcode::FAIL);
    }

    let act = run.next_act().ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let data = &world.resource::<GameData>().0;

    dungeon_of_act(data.role_combat(), run, act).ok_or(Retcode::NOT_FOUND_CONFIG)
}

fn dungeon_of_act(tables: &RoleCombatTables, run: &Run, act: Act) -> Option<DungeonId> {
    let key = act_round_key(run.difficulty.0, act);

    tables.rounds.get(key).map(|round| round.dungeon_id)
}

/// For the game's seam: no season runs, or the player's run belongs to one that no longer does.
pub fn season_over(world: &World, player: Entity) -> bool {
    let Some(current) = current_season(world) else {
        return true;
    };
    world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .is_some_and(|run| run.schedule != current.schedule)
}

/// For the game's seam once the player was sent into `dungeon`: the fight starts on arrival.
pub fn begin_act(world: &mut World, player: Entity, dungeon: DungeonId) {
    let mut joined = false;
    with_fight(world, player, |run| {
        let Some(act) = run.next_act() else {
            return;
        };
        joined = run.settle_avatar_pick();
        run.fight = Fight::Entering(dungeon, act);
    });

    if joined {
        mark_run(world, player);
    }
}

/// For the game's seam on joining a Theater act's scene.
///
/// Each arrival, a rejoin too, recounts.
pub fn arrive_in_act(world: &mut World, player: Entity, dungeon: DungeonId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.role_combat();

    let mut started = false;
    with_fight(world, player, |run| {
        started = run.arrive(dungeon);
        if run.fight == Fight::UnderWay {
            reset_targets(run, tables);
        }
    });

    if started {
        mark_run(world, player);
        notify_data(world, player);
    }
}

/// For the game's seam on leaving a scene: a fight a loss kept for its retry ends.
pub fn leave_act(world: &mut World, player: Entity) {
    let mut finished = false;
    with_fight(world, player, |run| {
        run.leave();
        finished = run.finish_waiting();
    });

    if finished {
        mark_run(world, player);
        notify_data(world, player);
    }
}

fn mark_run(world: &mut World, player: Entity) {
    if let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) {
        role_combat.set_changed();
    }
}

/// The fight is unsaved, so the save part is not marked for it.
///
/// `mark_run` marks a state change.
fn with_fight(world: &mut World, player: Entity, change: impl FnOnce(&mut Run)) {
    let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) else {
        return;
    };
    if let Some(run) = role_combat.bypass_change_detection().run.as_mut() {
        change(run);
    }
}

/// For the game's seam: a run is kept, finished or not.
pub fn has_run(world: &World, player: Entity) -> bool {
    world
        .get::<RoleCombat>(player)
        .is_some_and(|role_combat| role_combat.run.is_some())
}

/// A won settle pays only while the fight 29804 entered is under way.
pub fn act_under_way(world: &World, player: Entity) -> bool {
    world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .is_some_and(|run| run.fight == Fight::UnderWay)
}

/// For the game's seam: what the run's blessings put on the act's team.
pub fn act_blessings(world: &World, player: Entity) -> ActBlessings {
    let tables = world.resource::<GameData>().0.role_combat();

    run(world, player).map_or_else(ActBlessings::default, |run| run.act_blessings(tables))
}

/// The run's act team as cast slots, in team order.
///
/// Empty without a run or a team.
pub fn act_team(world: &World, player: Entity) -> Vec<CastSource> {
    let Some(run) = world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
    else {
        return Vec::new();
    };

    let slot = |avatar: &AvatarId| {
        run.principal
            .iter()
            .map(|member| member.source)
            .find(|source| source.avatar() == *avatar)
    };

    run.team.iter().filter_map(slot).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScheduleId;
    use crate::run::RunState;
    use crate::testing::*;

    #[test]
    fn a_team_of_principal_members_and_the_guest_s_avatar_is_kept_in_slot_order() {
        let run = run_at_start();

        let team = check_fight_team(&run, &[GUEST_AVATAR.0, FURINA.0]);

        assert_eq!(team, Ok(vec![GUEST_AVATAR, FURINA]));
    }

    #[test]
    fn a_team_with_an_alternate_a_repeat_a_spent_member_or_a_fifth_slot_is_refused() {
        let run = run_at_start();
        let mut spent = run.clone();
        spent.principal[0].used = 2;

        let alternate = check_fight_team(&run, &[ALTERNATE.0]);
        let repeat = check_fight_team(&run, &[FURINA.0, FURINA.0]);
        let five = check_fight_team(&run, &[FURINA.0; 5]);

        assert_eq!(alternate, Err(Retcode::CAN_NOT_FIND_AVATAR));
        assert_eq!((repeat, five), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(check_fight_team(&run, &[]), Err(Retcode::FAIL));
        assert_eq!(check_fight_team(&spent, &[FURINA.0]), Err(Retcode::FAIL));
    }

    fn change_run(harness: &mut Harness, change: impl FnOnce(&mut Run)) {
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        change(role_combat.run.as_mut().unwrap());
    }

    fn dungeon(harness: &Harness) -> Result<DungeonId, Retcode> {
        act_dungeon(&harness.world, harness.player)
    }

    #[test]
    fn the_next_act_s_dungeon_is_entered_from_its_round() {
        let mut harness = picked();

        assert_eq!(dungeon(&harness), Ok(ACT_DUNGEON));
        change_run(&mut harness, |run| run.won_rounds = 1);
        assert_eq!(dungeon(&harness), Ok(SECOND_ACT_DUNGEON));
    }

    #[test]
    fn no_act_is_entered_closed_off_season_without_a_run_or_past_its_end() {
        let mut closed = picked();
        closed.close_theater();
        let mut off_season = picked();
        off_season.set_now(at(OFF_SEASON));
        let mut finished = picked();
        change_run(&mut finished, |run| run.state = RunState::AllFinish);

        assert_eq!(dungeon(&closed), Err(Retcode::OPEN_STATE_NOT_OPEN));
        assert_eq!(
            dungeon(&off_season),
            Err(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET)
        );
        assert_eq!(dungeon(&Harness::new()), Err(Retcode::FAIL));
        assert_eq!(dungeon(&finished), Err(Retcode::FAIL));
    }

    #[test]
    fn a_season_is_over_once_no_season_or_another_one_runs() {
        let mut harness = picked();

        assert!(!season_over(&harness.world, harness.player));
        change_run(&mut harness, |run| {
            run.schedule = ScheduleId { id: SCHEDULE, repeat: 1 }
        });
        assert!(season_over(&harness.world, harness.player));

        let mut off_season = picked();
        off_season.set_now(at(OFF_SEASON));
        assert!(season_over(&off_season.world, off_season.player));
    }

    #[test]
    fn going_on_without_a_pick_lets_the_first_offer_join() {
        let mut harness = picked();
        let player = harness.player;
        change_run(&mut harness, |run| {
            run.state = RunState::ReadySelectAvatar;
            run.offers = vec![CastSource::Own(ALTERNATE)];
        });

        begin_act(&mut harness.world, player, ACT_DUNGEON);

        change_run(&mut harness, |run| {
            assert_eq!(
                run.principal.last().unwrap().source,
                CastSource::Own(ALTERNATE)
            );
        });
    }

    #[test]
    fn the_act_team_is_fielded_as_its_cast_slots() {
        let mut harness = picked();
        change_run(&mut harness, |run| run.team = vec![GUEST_AVATAR, FURINA]);

        let team = act_team(&harness.world, harness.player);

        let guest = CastSource::Trial(crate::TrialAvatarId(GUEST), GUEST_AVATAR);
        assert_eq!(team, [guest, CastSource::Own(FURINA)]);
    }
}
