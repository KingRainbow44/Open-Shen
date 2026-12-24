//! One echo stage being played, for the game's dungeon seam.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore, AvatarFetter, TrialId};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, CharMasterSettleInfo, CharMasterStageFinishNotify, CharMasterStageNotify,
};
use open_shen_resources::{CharMasterLevelRow, CharMasterWave, ResourcePack, reward};
use open_shen_types::{AvatarId, DungeonId, ItemCount, ItemId, Retcode, RewardId};
use tracing::warn;

use crate::echo::handlers::{notify_data, open_rules};
use crate::echo::{EchoLevel, EchoLevelId, Echoes, next_phase};

/// Player entity, unsaved: no instance outlives a session.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EchoRun {
    level: EchoLevelId,
    phase: u32,
    place: Place,
}

/// Leaving the lounge on the way in must not end the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    OnTheWay,
    Inside,
}

/// A stage a player may enter now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoEntry {
    pub dungeon_id: DungeonId,
    level: EchoLevelId,
    phase: u32,
}

/// The character a stage is about, then the companions it lends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EchoTeam {
    pub avatar: AvatarId,
    pub companions: Vec<TrialId>,
}

/// `resume` is the page's Current Progress, plain Restart otherwise.
pub fn check_echo(
    world: &World,
    player: Entity,
    level: EchoLevelId,
    resume: bool,
) -> Result<EchoEntry, Retcode> {
    let rules = open_rules(world, player)?;
    let tables = &world.resource::<GameData>().0.role_combat().echoes;
    let row = tables
        .levels
        .get(level.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let progress = world
        .get::<Echoes>(player)
        .and_then(|echoes| echoes.levels.get(&level))
        .ok_or(Retcode::FAIL)?;

    let avatar = avatar::by_id(world, player, row.avatar_id).ok_or(Retcode::FAIL)?;
    let level_of = world.get::<AvatarCore>(avatar).map_or(0, |core| core.level);
    let friendship = world
        .get::<AvatarFetter>(avatar)
        .map_or(0, |fetter| fetter.level);
    if level_of < rules.min_avatar_level || friendship < rules.min_friendship {
        return Err(Retcode::FAIL);
    }

    let phase = next_phase(tables, row, progress.phases_behind(resume));

    Ok(EchoEntry {
        dungeon_id: row.dungeon_id,
        level,
        phase: phase.ok_or(Retcode::NOT_FOUND_CONFIG)?,
    })
}

/// For the game's seam once the stage's dungeon took the player.
pub fn begin_echo(world: &mut World, player: Entity, entry: EchoEntry) {
    let run = EchoRun {
        level: entry.level,
        phase: entry.phase,
        place: Place::OnTheWay,
    };
    world.entity_mut(player).insert(run);
}

pub fn echo_team(world: &World, player: Entity) -> Option<EchoTeam> {
    let run = world.get::<EchoRun>(player)?;
    let row = level_row(world, run.level)?;

    Some(EchoTeam {
        avatar: row.avatar_id,
        companions: row
            .trial_avatar_id_list
            .iter()
            .copied()
            .map(TrialId)
            .collect(),
    })
}

/// The current phase's monster waves, `None` when the pack lists none for it.
pub fn echo_waves(world: &World, player: Entity) -> Option<Vec<CharMasterWave>> {
    let run = world.get::<EchoRun>(player)?;
    let phases = &world.resource::<GameData>().0.role_combat().echoes.phases;
    let row = phases.get((run.level.0, run.phase));
    if row.is_none() {
        warn!("echo {} has no waves for phase {}", run.level.0, run.phase);
    }

    row.map(|row| row.waves.clone())
}

/// The in-level page reads the phase to show its target.
fn tell_phase(world: &mut World, player: Entity) {
    let Some(run) = world.get::<EchoRun>(player).copied() else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = CharMasterStageNotify {
        level_id: run.level.0,
        stage: run.phase,
        ..CharMasterStageNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// A phase fell with another to come: its banner opens, and Current Progress resumes past it.
///
/// False after the last phase, which the dungeon's settle ends.
pub fn clear_echo_phase(world: &mut World, player: Entity) -> bool {
    let Some(run) = world.get::<EchoRun>(player).copied() else {
        return false;
    };

    if phase_after(world, run).is_none() {
        return false;
    }

    if let Some(mut echoes) = world.get_mut::<Echoes>(player)
        && let Some(level) = echoes.levels.get_mut(&run.level)
        && !level.finished
    {
        level.cleared_phases = run.phase;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = CharMasterStageFinishNotify::default();
        send(world, Recipient::Player(uid), notify);
    }

    notify_data(world, player);

    true
}

/// The phase banner closed.
///
/// False when no phase is waiting.
pub fn next_echo_phase(world: &mut World, player: Entity) -> bool {
    let Some(run) = world.get::<EchoRun>(player).copied() else {
        return false;
    };

    let Some(phase) = phase_after(world, run) else {
        return false;
    };

    world.entity_mut(player).insert(EchoRun { phase, ..run });
    tell_phase(world, player);

    true
}

/// The end page's Again.
///
/// False outside a stage.
pub fn restart_echo(world: &mut World, player: Entity, resume: bool) -> bool {
    let Some(run) = world.get::<EchoRun>(player).copied() else {
        return false;
    };
    let progress: EchoLevel = world
        .get::<Echoes>(player)
        .and_then(|echoes| echoes.levels.get(&run.level).copied())
        .unwrap_or_default();

    let behind = EchoRun { phase: progress.phases_behind(resume), ..run };
    let Some(phase) = phase_after(world, behind) else {
        return false;
    };

    let again = EchoRun { phase, place: Place::OnTheWay, ..run };
    world.entity_mut(player).insert(again);

    true
}

/// For the game's seam on joining a stage's scene: the in-level page gets its phase.
pub fn arrive_in_echo(world: &mut World, player: Entity) {
    if let Some(mut run) = world.get_mut::<EchoRun>(player) {
        run.place = Place::Inside;
    }

    tell_phase(world, player);
}

/// For the game's seam on leaving a scene, true when the stage was the one left.
pub fn leave_echo(world: &mut World, player: Entity) -> bool {
    let inside = world
        .get::<EchoRun>(player)
        .is_some_and(|run| run.place == Place::Inside);
    if inside {
        world.entity_mut(player).remove::<EchoRun>();
    }

    inside
}

/// A won stage's end page, its first clear paying the echo.
pub fn on_echo_won(world: &mut World, player: Entity) -> Option<CharMasterSettleInfo> {
    let run = world.get::<EchoRun>(player).copied()?;
    let row = level_row(world, run.level)?;
    let mut echoes = world.get_mut::<Echoes>(player)?;
    let first_clear = echoes.levels.get_mut(&run.level)?.finish();
    let reward = first_clear.then(|| pay_echo(world, player, &row)).flatten();
    notify_data(world, player);

    Some(CharMasterSettleInfo {
        reward_id: reward.map_or(0, |reward| reward.0),
        ..CharMasterSettleInfo::default()
    })
}

fn pay_echo(world: &mut World, player: Entity, row: &CharMasterLevelRow) -> Option<RewardId> {
    let data = world.resource::<GameData>().0.clone();
    let Some(reward_id) = echo_reward(&data, row.echo_item) else {
        warn!(
            "echo {} pays nothing: no reward holds {}",
            row.level_id, row.echo_item
        );
        return None;
    };

    let items = reward::items(&data, reward_id).ok()?;
    let reason = ActionReason::new(ActionReasonType::CHAR_MASTER_LEVEL_REWARD);
    item::grant(world, player, &items, reason);

    Some(reward_id)
}

/// The level row names the item, the end page wants the reward row that gives just that.
fn echo_reward(data: &ResourcePack, echo_item: ItemId) -> Option<RewardId> {
    let gives_only_the_echo = |items: &[ItemCount]| match items {
        [only] => only.item == echo_item && only.count == 1,
        _ => false,
    };

    data.drops()
        .rewards
        .iter()
        .find(|row| gives_only_the_echo(&row.reward_item_list))
        .map(|row| row.reward_id)
}

/// The next phase once `run`'s own is cleared.
fn phase_after(world: &World, run: EchoRun) -> Option<u32> {
    let tables = &world.resource::<GameData>().0.role_combat().echoes;
    let row = tables.levels.get(run.level.0)?;

    next_phase(tables, row, run.phase)
}

fn level_row(world: &World, level: EchoLevelId) -> Option<CharMasterLevelRow> {
    let levels = &world.resource::<GameData>().0.role_combat().echoes.levels;
    levels.get(level.0).cloned()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::CharMasterDataNotify;

    use super::*;
    use crate::testing::*;

    const LEVEL: EchoLevelId = EchoLevelId(ECHO);

    fn unlocked() -> Harness {
        let mut harness = Harness::new();
        let rules = open_rules(&harness.world, harness.player).unwrap();
        let mut echoes = Echoes { keys: rules.unlock_cost, ..Echoes::default() };
        echoes.unlock(LEVEL, &rules).unwrap();
        harness.world.entity_mut(harness.player).insert(echoes);

        harness
    }

    /// Furina's stage entered and arrived in, from its first phase.
    fn inside() -> Harness {
        let mut harness = unlocked();
        let (world, player) = (&mut harness.world, harness.player);
        let entry = check_echo(world, player, LEVEL, false).unwrap();
        begin_echo(world, player, entry);
        arrive_in_echo(world, player);

        harness
    }

    fn told_phases(harness: &mut Harness) -> Vec<u32> {
        let sent = harness.sent_of::<CharMasterStageNotify>();
        sent.into_iter().map(|notify| notify.stage).collect()
    }

    #[test]
    fn a_locked_stage_cannot_be_entered() {
        let harness = Harness::new();

        let entry = check_echo(&harness.world, harness.player, LEVEL, false);

        assert_eq!(entry, Err(Retcode::FAIL));
    }

    #[test]
    fn a_character_below_the_level_or_friendship_needed_cannot_enter() {
        let mut harness = unlocked();
        let furina = avatar::by_id(&harness.world, harness.player, FURINA).unwrap();
        let enter = |harness: &Harness| check_echo(&harness.world, harness.player, LEVEL, false);
        let ready = enter(&harness).is_ok();

        harness.world.get_mut::<AvatarFetter>(furina).unwrap().level = 0;
        let unfriendly = enter(&harness);
        harness.world.get_mut::<AvatarFetter>(furina).unwrap().level = 1;
        harness.world.get_mut::<AvatarCore>(furina).unwrap().level = 0;
        let weak = enter(&harness);

        assert!(ready);
        assert_eq!((unfriendly, weak), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
    }

    #[test]
    fn a_stage_fields_its_character_and_the_companions_it_lends() {
        let harness = inside();

        let team = echo_team(&harness.world, harness.player).unwrap();

        assert_eq!(
            (team.avatar, team.companions),
            (FURINA, vec![TrialId(GUEST)])
        );
    }

    #[test]
    fn a_cleared_first_phase_shows_its_banner_and_the_next_phase_starts_behind_it() {
        let mut harness = inside();
        let first = told_phases(&mut harness);

        let more = clear_echo_phase(&mut harness.world, harness.player);
        let banners = harness.sent_of::<CharMasterStageFinishNotify>().len();
        let went_on = next_echo_phase(&mut harness.world, harness.player);

        assert_eq!((first, more, banners), (vec![1], true, 1));
        assert!(went_on);
        assert_eq!(told_phases(&mut harness), [2]);
        assert!(!clear_echo_phase(&mut harness.world, harness.player));
        assert!(!next_echo_phase(&mut harness.world, harness.player));
    }

    #[test]
    fn a_stage_left_between_its_phases_offers_current_progress() {
        let mut harness = inside();
        clear_echo_phase(&mut harness.world, harness.player);

        let left = leave_echo(&mut harness.world, harness.player);

        let data = harness.sent_of::<CharMasterDataNotify>().pop().unwrap();
        assert!(left && data.level_info_list[0].can_continue);
        let phase = |resume| {
            let entry = check_echo(&harness.world, harness.player, LEVEL, resume);
            entry.unwrap().phase
        };
        assert_eq!((phase(true), phase(false)), (2, 1));
    }

    #[test]
    fn leaving_the_lounge_on_the_way_in_keeps_the_stage() {
        let mut harness = unlocked();
        let (world, player) = (&mut harness.world, harness.player);
        let entry = check_echo(world, player, LEVEL, false).unwrap();
        begin_echo(world, player, entry);

        let left_early = leave_echo(world, player);

        assert!(!left_early);
        assert!(echo_team(world, player).is_some());
    }

    #[test]
    fn the_first_clear_pays_the_reward_that_gives_only_the_echo() {
        let mut harness = inside();

        let first = on_echo_won(&mut harness.world, harness.player).unwrap();
        let again = on_echo_won(&mut harness.world, harness.player).unwrap();

        assert_eq!((first.reward_id, again.reward_id), (ECHO_REWARD, 0));
        let data = harness.sent_of::<CharMasterDataNotify>().pop().unwrap();
        let level = &data.level_info_list[0];
        assert!(level.is_finished && level.is_reward_taken && !level.can_continue);
    }

    #[test]
    fn nothing_is_won_outside_a_stage() {
        let mut harness = unlocked();

        assert_eq!(on_echo_won(&mut harness.world, harness.player), None);
        assert!(!restart_echo(&mut harness.world, harness.player, false));
    }
}
