use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarDataNotify, AvatarTeam, Retcode};
use open_shen_types::{Guid, SceneId};
use tracing::warn;

use super::facts::{FieldAvatars, WorldFacts};
use super::presets::{
    check_can_take_field, check_change_current, check_new_current, current_avatar, refresh_active,
};
use super::{TeamId, TeamPreset, TeamRules, Teams, lock, specified};
use crate::avatar::{self, ShooterAvatar};
use crate::event::{PlayerEventKind, emit_player};

/// Which list `ActiveTeam` shows, ranked by `mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamMode {
    Preset(TeamId),
    Dungeon,
    Mp,
    QuestLock,
    Specified,
}

/// No co-op team is kept, only the scene team share `ChangeMpTeamAvatarReq` writes.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct MpTeam {
    pub(crate) avatars: Vec<Guid>,
    pub(crate) lead: Guid,
}

/// The team put together at a dungeon's checkpoint, gone once the player leaves its scene.
///
/// The selected preset stays as it was, official writes only the scene team here.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DungeonTeam {
    avatars: Vec<Guid>,
    lead: Guid,
    scene_id: SceneId,
}

/// A held share is taken before the quest lock.
pub fn mode(world: &World, player: Entity) -> TeamMode {
    if specified::is_specified(world, player) {
        return TeamMode::Specified;
    }

    let in_mp = WorldFacts::of(world, player).in_mp();
    if in_mp && world.get::<MpTeam>(player).is_some() {
        return TeamMode::Mp;
    }

    if lock::is_locked(world, player) {
        return TeamMode::QuestLock;
    }

    if in_mp {
        return TeamMode::Mp;
    }

    if world.get::<DungeonTeam>(player).is_some() {
        return TeamMode::Dungeon;
    }

    let current = world
        .get::<Teams>(player)
        .map_or(TeamId::FIRST, |teams| teams.current);

    TeamMode::Preset(current)
}

/// Sets the co-op team past its scene checks, `allowed` is the player's share.
pub fn set_mp_team(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
    current: Guid,
    allowed: usize,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    check_mp_team(world, player, guids, current, allowed, &alive)?;
    check_change_current(world, player, current, &alive)?;
    put_mp_team(world, player, guids, current);

    Ok(())
}

/// Sets a dungeon's own team, whether its dungeon has a checkpoint is the caller's to check.
pub fn set_dungeon_team(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
    lead: Guid,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    let facts = WorldFacts::of(world, player);
    let team_size = world.resource::<TeamRules>().team_size;
    if !facts.in_dungeon || facts.in_mp() || guids.len() > team_size {
        return Err(Retcode::FAIL);
    }

    if !guids.contains(&lead) {
        return Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM);
    }

    check_can_take_field(world, player, guids, &alive)?;
    check_change_current(world, player, lead, &alive)?;

    let team = DungeonTeam {
        avatars: guids.to_vec(),
        lead,
        scene_id: facts.scene_id,
    };
    world.entity_mut(player).insert(team);
    refresh_active(world, player);

    Ok(())
}

/// `set_mp_team` for a revive: skips the switch cooldown.
pub fn set_mp_team_after_revive(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
    current: Guid,
    allowed: usize,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    check_mp_team(world, player, guids, current, allowed, &alive)?;
    check_new_current(world, player, current, &alive)?;
    put_mp_team(world, player, guids, current);

    Ok(())
}

fn check_mp_team(
    world: &World,
    player: Entity,
    guids: &[Guid],
    current: Guid,
    allowed: usize,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    if !WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }

    let team_size = world.resource::<TeamRules>().team_size;
    if guids.len() > allowed.min(team_size) {
        return Err(Retcode::FAIL);
    }

    if !guids.contains(&current) {
        return Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM);
    }

    check_can_take_field(world, player, guids, alive)
}

/// Starts the switch cooldown when the lead moves.
fn put_mp_team(world: &mut World, player: Entity, guids: &[Guid], current: Guid) {
    let team = MpTeam { avatars: guids.to_vec(), lead: current };
    world.entity_mut(player).insert(team);
    refresh_active(world, player);
}

/// A full one restarts with it.
pub fn revived_share(
    share: &[Guid],
    revived: Guid,
    current: Option<Guid>,
    allowed: usize,
) -> (Vec<Guid>, Guid) {
    if share.len() < allowed {
        let mut guids = share.to_vec();
        guids.push(revived);

        return (guids, revived);
    }

    let mut guids = vec![revived];
    for guid in current.into_iter().chain(share.iter().copied()) {
        if guids.len() < allowed && !guids.contains(&guid) {
            guids.push(guid);
        }
    }

    let lead = current
        .filter(|guid| guids.contains(guid))
        .unwrap_or(revived);

    (guids, lead)
}

/// Puts back a co-op team kept earlier, unchecked.
///
/// Nothing once the player left co-op.
pub fn restore_mp_team(world: &mut World, player: Entity, team: Option<MpTeam>) {
    if !WorldFacts::of(world, player).in_mp() {
        return;
    }

    let mut entity = world.entity_mut(player);
    match team {
        Some(team) => entity.insert(team),
        None => entity.remove::<MpTeam>(),
    };

    write_active(world, player);
}

/// Own field avatars, the selected preset's too solo.
pub fn team_product_avatars(world: &World, player: Entity) -> Vec<Entity> {
    let mut avatars: Vec<Entity> = world
        .get_resource::<FieldAvatars>()
        .map(|field| field.0.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|avatar| world.get::<ChildOf>(*avatar).map(ChildOf::parent) == Some(player))
        .collect();
    if WorldFacts::of(world, player).in_mp() {
        return avatars;
    }

    for avatar in selected_avatars(world, player) {
        if !avatars.contains(&avatar) {
            avatars.push(avatar);
        }
    }

    avatars
}

/// The selected preset's own avatars: a co-op share is topped up from these, trials skipped.
pub fn selected_avatars(world: &World, player: Entity) -> Vec<Entity> {
    let Some(preset) = current_preset(world, player) else {
        return Vec::new();
    };
    preset
        .avatars
        .iter()
        .filter_map(|guid| avatar::by_guid(world, player, *guid))
        .collect()
}

/// After a co-op leave the grown field is the share now.
pub fn share_grown_field(world: &mut World, player: Entity, field: &[Entity]) {
    if !WorldFacts::of(world, player).in_mp() {
        return;
    }

    let guid = |avatar: &Entity| world.get::<ObjectGuid>(*avatar).map(|guid| guid.0);
    let avatars: Vec<Guid> = field.iter().filter_map(guid).collect();
    let current = world
        .get::<ActiveTeam>(player)
        .and_then(|team| guid(&team.current));
    let Some(lead) = current
        .filter(|lead| avatars.contains(lead))
        .or_else(|| avatars.first().copied())
    else {
        return;
    };

    world.entity_mut(player).insert(MpTeam { avatars, lead });
    write_active(world, player);
}

/// React schedule, `Phase::Player`: co-op starts on the selected team and leaving drops it.
pub(crate) fn follow_world_facts(
    world: &mut World,
    players: &mut QueryState<Entity, Changed<WorldFacts>>,
) {
    let changed: Vec<Entity> = players.iter(world).collect();
    for player in changed {
        let facts = WorldFacts::of(world, player);
        let left_dungeon = world
            .get::<DungeonTeam>(player)
            .is_some_and(|team| !facts.in_dungeon || team.scene_id != facts.scene_id);
        if left_dungeon {
            world.entity_mut(player).remove::<DungeonTeam>();
        }

        let in_mp = facts.in_mp();
        if !in_mp {
            world.entity_mut(player).remove::<MpTeam>();
        } else if world.get::<MpTeam>(player).is_none()
            && let Some(team) = share_seed(world, player)
        {
            world.entity_mut(player).insert(team);
        }

        write_active(world, player);
    }
}

/// The scene team already holds a quest lock's avatars when co-op starts.
fn share_seed(world: &World, player: Entity) -> Option<MpTeam> {
    match world.get::<lock::QuestTeamLock>(player) {
        Some(lock) => Some(MpTeam { avatars: lock.guids.clone(), lead: lock.lead }),
        None => preset_snapshot(world, player),
    }
}

/// The sync is skipped in mp mode only when setting up a team or choosing the current team.
fn preset_snapshot(world: &World, player: Entity) -> Option<MpTeam> {
    let preset = current_preset(world, player)?;
    let avatars: Vec<Guid> = with_trials(world, player, &preset)
        .into_iter()
        .filter_map(|avatar| world.get::<ObjectGuid>(avatar).map(|guid| guid.0))
        .collect();
    let lead = preset
        .last_current
        .filter(|guid| avatars.contains(guid))
        .or_else(|| avatars.first().copied())?;

    Some(MpTeam { avatars, lead })
}

pub(super) fn current_preset(world: &World, player: Entity) -> Option<TeamPreset> {
    let teams = world.get::<Teams>(player)?;
    Some(
        teams
            .presets
            .get(&teams.current)
            .cloned()
            .unwrap_or_default(),
    )
}

/// The field team, empty before the born avatar exists.
pub fn active_avatars(world: &World, player: Entity) -> Vec<Entity> {
    world
        .get::<ActiveTeam>(player)
        .map(|team| team.avatars.clone())
        .unwrap_or_default()
}

/// The team fields of `AvatarDataNotify`.
///
/// `AvatarTeamAllDataNotify` is not sent at login.
pub fn fill_avatar_data(world: &World, player: Entity, out: &mut AvatarDataNotify) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };

    out.avatar_team_map = team_map(world, player, teams);
    out.cur_avatar_team_id = teams.current.0;
    out.backup_avatar_team_order_list = teams.backup_order.iter().map(|id| id.0).collect();
    out.choose_avatar_guid = avatar::choose_avatar(world, player).map_or(0, |guid| guid.0);
    out.temp_avatar_guid_list = avatar::trial::temp_guid_list(world, player);
}

/// Every preset with the guids this player's pack shows.
pub(super) fn team_map(world: &World, player: Entity, teams: &Teams) -> BTreeMap<u32, AvatarTeam> {
    teams
        .presets
        .iter()
        .map(|(id, preset)| (id.0, avatar_team(world, player, preset)))
        .collect()
}

pub(super) fn avatar_team(world: &World, player: Entity, preset: &TeamPreset) -> AvatarTeam {
    AvatarTeam {
        avatar_guid_list: shown_guids(world, player, &preset.avatars),
        team_name: preset.name.clone(),
        ..Default::default()
    }
}

fn shown_guids(world: &World, player: Entity, guids: &[Guid]) -> Vec<u64> {
    guids
        .iter()
        .filter(|guid| avatar::by_guid(world, player, **guid).is_some())
        .map(|guid| guid.0)
        .collect()
}

/// `place_active`, raising `CurrentAvatarChanged` when an existing current avatar is replaced.
pub(crate) fn write_active(world: &mut World, player: Entity) {
    let old = current_avatar(world, player).map(|(_, guid)| guid);
    place_active(world, player);

    let new = current_avatar(world, player).map(|(_, guid)| guid);
    if let (Some(old), Some(new)) = (old, new)
        && old != new
    {
        let changed = PlayerEventKind::CurrentAvatarChanged { old, new };
        emit_player(world, player, changed);
    }
}

/// The mode's list led by its lead, else the preset's `last_current`, else its first avatar.
pub(super) fn place_active(world: &mut World, player: Entity) {
    let Some(preset) = current_preset(world, player) else {
        return;
    };

    let (listed, lead) = match mode(world, player) {
        TeamMode::Specified => {
            let team = world.get::<specified::SpecifiedTeam>(player);
            let guids = team.map_or(&[][..], |team| &team.guids);

            (resolve(world, player, guids), team.map(|team| team.lead))
        }
        TeamMode::QuestLock => {
            let lock = world.get::<lock::QuestTeamLock>(player);
            let guids = lock.map_or(&[][..], |lock| &lock.guids);

            (resolve(world, player, guids), lock.map(|lock| lock.lead))
        }
        TeamMode::Mp => {
            let shared = world.get::<MpTeam>(player);
            let guids = shared.map_or(&[][..], |team| &team.avatars);

            (resolve(world, player, guids), shared.map(|team| team.lead))
        }
        TeamMode::Dungeon => {
            let team = world.get::<DungeonTeam>(player);
            let guids = team.map_or(&[][..], |team| &team.avatars);

            (resolve(world, player, guids), team.map(|team| team.lead))
        }
        TeamMode::Preset(_) => (with_trials(world, player, &preset), preset.last_current),
    };

    // Falls back to the preset once the lock team's trials are gone.
    let avatars = if listed.is_empty() {
        with_trials(world, player, &preset)
    } else {
        listed
    };

    let current = [lead, preset.last_current]
        .into_iter()
        .flatten()
        .filter_map(|guid| avatar::by_guid_with_trials(world, player, guid))
        .find(|avatar| avatars.contains(avatar))
        .or_else(|| avatars.first().copied());
    let active = current.map(|current| ActiveTeam { avatars, current });

    let mut entity = world.entity_mut(player);

    match active {
        Some(active) if entity.get::<ActiveTeam>() != Some(&active) => {
            entity.insert(active);
        }
        None if entity.contains::<ActiveTeam>() => {
            entity.remove::<ActiveTeam>();
        }
        _ => {}
    }
}

fn resolve(world: &World, player: Entity, guids: &[Guid]) -> Vec<Entity> {
    guids
        .iter()
        .filter_map(|guid| avatar::by_guid_with_trials(world, player, *guid))
        .collect()
}

/// The preset less stood-in avatars, then the trials.
pub(super) fn with_trials(world: &World, player: Entity, preset: &TeamPreset) -> Vec<Entity> {
    let trials = avatar::trial::trial_avatars(world, player);
    let avatar_id = |avatar: Entity| world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
    let stood_in: Vec<_> = trials
        .iter()
        .filter_map(|(_, trial)| avatar_id(*trial))
        .collect();

    preset
        .avatars
        .iter()
        .filter_map(|guid| avatar::by_guid(world, player, *guid))
        .filter(|avatar| avatar_id(*avatar).is_none_or(|id| !stood_in.contains(&id)))
        .chain(trials.iter().map(|(_, trial)| *trial))
        .collect()
}

/// A lead in `gone` hands `last_current` to the new lead.
pub(crate) fn write_active_without(world: &mut World, player: Entity, gone: &[Guid]) {
    write_active(world, player);

    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };

    let current = teams.current;
    let led = teams
        .presets
        .get(&current)
        .and_then(|preset| preset.last_current)
        .is_some_and(|guid| gone.contains(&guid));
    if !led {
        return;
    }

    let lead = world
        .get::<ActiveTeam>(player)
        .and_then(|team| world.get::<ObjectGuid>(team.current))
        .map(|guid| guid.0);
    if let Some(mut teams) = world.get_mut::<Teams>(player)
        && let Some(preset) = teams.presets.get_mut(&current)
    {
        preset.last_current = lead;
    }
}

/// The mode's own lead, and the preset's when it lists `guid`.
pub(super) fn set_lead(world: &mut World, player: Entity, guid: Guid) {
    match mode(world, player) {
        TeamMode::Specified => {
            if let Some(mut team) = world.get_mut::<specified::SpecifiedTeam>(player) {
                team.lead = guid;
            }
        }
        TeamMode::QuestLock => {
            if let Some(mut lock) = world.get_mut::<lock::QuestTeamLock>(player) {
                lock.lead = guid;
            }
        }
        TeamMode::Mp => {
            if let Some(mut team) = world.get_mut::<MpTeam>(player) {
                team.lead = guid;
            }

            // Re-enters on the current avatar, so a held lock follows the switch.
            if let Some(mut lock) = world.get_mut::<lock::QuestTeamLock>(player)
                && lock.guids.contains(&guid)
            {
                lock.lead = guid;
            }

            return;
        }
        TeamMode::Dungeon => {
            if let Some(mut team) = world.get_mut::<DungeonTeam>(player) {
                team.lead = guid;
            }

            return;
        }
        TeamMode::Preset(_) => {}
    }

    // The temp set holds quest trials only, so a dungeon's lent trial never leads a preset.
    let quest_trial = avatar::trial::by_guid(world, player, guid)
        .and_then(|trial| world.get::<avatar::trial::TrialAvatar>(trial))
        .is_some_and(|trial| trial.grant.quest().is_some());
    let listed = current_preset(world, player).is_some_and(|preset| preset.avatars.contains(&guid))
        || quest_trial;
    if !listed {
        return;
    }

    if let Some(mut teams) = world.get_mut::<Teams>(player) {
        let current = teams.current;
        if let Some(preset) = teams.presets.get_mut(&current) {
            preset.last_current = Some(guid);
        }
    }
}

/// Targeting `guid`: it leads the selected team.
pub(crate) fn lead_with(world: &mut World, player: Entity, guid: Guid) {
    let Some(mut teams) = world.get_mut::<Teams>(player) else {
        return;
    };

    let current = teams.current;
    if let Some(preset) = teams.presets.get_mut(&current) {
        preset.last_current = Some(guid);
    }

    // Syncs in co-op too, so the selected team and its trials replace the co-op team.
    if mode(world, player) == TeamMode::Mp
        && let Some(team) = preset_snapshot(world, player)
        && team.avatars.contains(&guid)
    {
        let led = MpTeam { lead: guid, ..team };
        world.entity_mut(player).insert(led);
    }

    write_active(world, player);
}

/// Initialises the saved teams: gone, repeated and surplus guids are dropped first.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };

    let rules = *world.resource::<TeamRules>();
    let mut kept = teams.clone();
    for (id, preset) in &mut kept.presets {
        clean_preset(world, player, *id, preset, rules.team_size);
    }

    fall_back(world, player, &mut kept, rules.team_size);
    // Teams 1 to 4 are put back at login; after `fall_back`, so the unborn select none.
    for id in 1..=rules.default_teams {
        kept.presets.entry(TeamId(id)).or_default();
    }

    if world.get::<Teams>(player) != Some(&kept) {
        world.entity_mut(player).insert(kept);
    }

    write_active(world, player);
}

fn clean_preset(
    world: &World,
    player: Entity,
    id: TeamId,
    preset: &mut TeamPreset,
    team_size: usize,
) {
    let mut seen = Vec::new();
    preset.avatars.retain(|guid| {
        let keep = !seen.contains(guid) && is_avatar_of(world, player, *guid);
        if !keep {
            warn!(
                "team {} of {player} drops avatar {guid}: gone or listed twice",
                id.0
            );
        }
        seen.push(*guid);

        keep
    });

    if preset.avatars.len() > team_size {
        warn!(
            "team {} of {player} has more than {team_size} avatars",
            id.0
        );
        preset.avatars.truncate(team_size);
    }

    if preset
        .last_current
        .is_some_and(|guid| !preset.avatars.contains(&guid))
    {
        preset.last_current = None;
    }
}

/// No team gives team one, an unknown current team the first, one showing no avatar the born one.
fn fall_back(world: &World, player: Entity, teams: &mut Teams, team_size: usize) {
    let shown = |guid: &Guid| avatar::by_guid(world, player, *guid).is_some();
    let choose = avatar::choose_avatar(world, player).filter(shown);
    if teams.presets.is_empty() && choose.is_some() {
        teams.presets.insert(TeamId::FIRST, TeamPreset::default());
    }

    let Some(first) = teams.presets.keys().next().copied() else {
        return;
    };

    if !teams.presets.contains_key(&teams.current) {
        warn!(
            "{player} selects team {}, which does not exist",
            teams.current.0
        );
        teams.current = first;
    }

    let preset = teams
        .presets
        .get_mut(&teams.current)
        .expect("current names a preset");
    let Some(choose) = choose else {
        return;
    };

    if !preset.avatars.iter().any(shown) && preset.avatars.len() < team_size {
        warn!("team {} of {player} shows no avatar", teams.current.0);
        preset.avatars.push(choose);
    }
}

fn is_avatar_of(world: &World, player: Entity, guid: Guid) -> bool {
    world
        .get_resource::<GuidIndex>()
        .and_then(|index| index.get(guid))
        .is_some_and(|avatar| {
            world.get::<Avatar>(avatar).is_some()
                && world.get::<ShooterAvatar>(player) != Some(&ShooterAvatar(avatar))
                && world.get::<ChildOf>(avatar).map(ChildOf::parent) == Some(player)
        })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use open_shen_types::{AvatarId, MainQuestId, QuestId, UnixMillis};

    use super::*;
    use crate::avatar::trial::{GrantMode, TrialGrant, grant};
    use crate::avatar::{self, AddNotify, by_id, obtain};
    use crate::basic::testing::{AETHER, Harness, LUMINE, NOW, OTHER_AVATAR, TRIAL, UID};
    use crate::team::change_avatar;
    use crate::team::tests::born;
    use crate::team::{LastAvatarChange, set_up_team};

    fn changed_active_team(world: &World, player: Entity) -> bool {
        world
            .entity(player)
            .get_ref::<ActiveTeam>()
            .unwrap()
            .is_changed()
    }

    const ONE: Guid = Guid(1);
    const TWO: Guid = Guid(2);
    const THREE: Guid = Guid(3);
    const REVIVED: Guid = Guid(9);

    #[test]
    fn a_share_with_room_takes_the_revived_avatar_as_its_lead() {
        let (share, lead) = revived_share(&[ONE, TWO], REVIVED, Some(TWO), 4);
        assert_eq!(share, [ONE, TWO, REVIVED]);
        assert_eq!(lead, REVIVED);
    }

    #[test]
    fn a_full_share_puts_the_revived_first_then_the_current_and_keeps_the_current_lead() {
        let (share, lead) = revived_share(&[ONE, TWO, THREE], REVIVED, Some(TWO), 3);
        assert_eq!(share, [REVIVED, TWO, ONE]);
        assert_eq!(lead, TWO);

        let (share, lead) = revived_share(&[ONE], REVIVED, Some(ONE), 1);
        assert_eq!(share, [REVIVED]);
        assert_eq!(lead, REVIVED);
    }

    #[test]
    fn a_full_share_without_a_current_avatar_fills_from_the_old_order() {
        let (share, lead) = revived_share(&[ONE, TWO], REVIVED, None, 2);
        assert_eq!(share, [REVIVED, ONE]);
        assert_eq!(lead, REVIVED);
    }

    #[test]
    fn an_equal_active_team_is_not_rewritten() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        harness.world.clear_trackers();
        write_active(&mut harness.world, player);
        assert!(!changed_active_team(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player).len(), 1);
    }

    #[test]
    fn the_avatar_data_notify_carries_every_team_and_the_current_avatar() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let data = avatar::avatar_data_notify(&harness.world, harness.player);
        let teams: Vec<_> = data
            .avatar_team_map
            .iter()
            .map(|(id, team)| (*id, team.avatar_guid_list.clone()))
            .collect();
        assert_eq!(
            teams,
            [(1, vec![guid.0]), (2, vec![]), (3, vec![]), (4, vec![])]
        );
        assert_eq!(data.cur_avatar_team_id, 1);
        assert_eq!(data.choose_avatar_guid, guid.0);
        assert!(data.backup_avatar_team_order_list.is_empty());
        assert!(data.temp_avatar_guid_list.is_empty());
    }

    #[test]
    fn a_preset_guid_that_no_longer_resolves_is_dropped_on_spawn() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        let gone = Guid::new(UID, 77);
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars.insert(0, gone);
        first.last_current = Some(gone);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let teams = restored.world.get::<Teams>(restored.player).unwrap();
        let first = &teams.presets[&TeamId::FIRST];
        assert_eq!(first.avatars, [guid]);
        assert_eq!(first.last_current, None);
        let traveler = by_id(&restored.world, restored.player, AETHER).unwrap();
        let active = restored.world.get::<ActiveTeam>(restored.player).unwrap();
        assert_eq!(active.current, traveler);
    }

    #[test]
    fn the_preset_last_current_is_the_active_current() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        obtain_into_first_team(&mut harness, OTHER_AVATAR);
        let player = harness.player;
        let other = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars.len(), 2);
        assert_eq!(active.current, other);
    }

    fn obtain_into_first_team(harness: &mut Harness, avatar_id: AvatarId) -> Guid {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let avatar::ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars.push(guid);
        first.last_current = Some(guid);
        write_active(&mut harness.world, player);

        guid
    }

    #[test]
    fn an_avatar_missing_from_the_pack_is_kept_in_the_team_but_not_shown() {
        let mut harness = Harness::spawned();
        let traveler_guid = born(&mut harness);
        let other_guid = obtain_into_first_team(&mut harness, OTHER_AVATAR);
        let other = by_id(&harness.world, harness.player, OTHER_AVATAR).unwrap();
        let unknown = Avatar { avatar_id: AvatarId(42) };
        harness.world.entity_mut(other).insert(unknown);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        let first = &world.get::<Teams>(player).unwrap().presets[&TeamId::FIRST];
        assert_eq!(first.avatars, [traveler_guid, other_guid]);
        let traveler = by_id(world, player, AETHER).unwrap();
        let active = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [traveler]);
        assert_eq!(active.current, traveler);
        let data = avatar::avatar_data_notify(world, player);
        let first = &data.avatar_team_map[&TeamId::FIRST.0];
        assert_eq!(first.avatar_guid_list, [traveler_guid.0]);
    }

    #[test]
    fn choose_avatar_guid_stays_the_born_avatar_after_a_switch() {
        let mut harness = Harness::spawned();
        let traveler_guid = born(&mut harness);
        obtain_into_first_team(&mut harness, OTHER_AVATAR);
        let player = harness.player;
        let other = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        assert_eq!(
            harness.world.get::<ActiveTeam>(player).unwrap().current,
            other
        );
        let data = avatar::avatar_data_notify(&harness.world, player);
        assert_eq!(data.choose_avatar_guid, traveler_guid.0);
    }

    #[test]
    fn an_unknown_current_team_falls_back_to_the_first() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        harness.world.get_mut::<Teams>(player).unwrap().current = TeamId(9);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        assert_eq!(world.get::<Teams>(player).unwrap().current, TeamId::FIRST);
        let traveler = by_id(world, player, AETHER).unwrap();
        assert_eq!(world.get::<ActiveTeam>(player).unwrap().current, traveler);
    }

    #[test]
    fn an_empty_current_team_gets_the_born_avatar() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        harness.world.get_mut::<Teams>(player).unwrap().current = TeamId(3);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        let teams = world.get::<Teams>(player).unwrap();
        assert_eq!(teams.current, TeamId(3));
        assert_eq!(teams.presets[&TeamId(3)].avatars, [guid]);
        let traveler = by_id(world, player, AETHER).unwrap();
        assert_eq!(world.get::<ActiveTeam>(player).unwrap().current, traveler);
    }

    #[test]
    fn no_team_at_all_gives_team_one_with_the_born_avatar() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        harness.world.entity_mut(player).insert(Teams::default());
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let teams = restored.world.get::<Teams>(restored.player).unwrap();
        let ids: Vec<_> = teams.presets.keys().map(|id| id.0).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert_eq!(teams.current, TeamId::FIRST);
        assert_eq!(teams.presets[&TeamId::FIRST].avatars, [guid]);
    }

    #[test]
    fn a_missing_default_team_comes_back_empty_on_spawn() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        teams.presets.remove(&TeamId(3));
        teams.presets.insert(TeamId(5), TeamPreset::default());
        teams.backup_order.push(TeamId(5));
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let teams = restored.world.get::<Teams>(restored.player).unwrap();
        let ids: Vec<_> = teams.presets.keys().map(|id| id.0).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5]);
        assert_eq!(teams.presets[&TeamId(3)], TeamPreset::default());
        assert_eq!(teams.backup_order, [TeamId(5)]);
    }

    #[test]
    fn repeated_and_surplus_guids_leave_the_team_on_spawn() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let other = obtain_into_first_team(&mut harness, OTHER_AVATAR);
        let lumine = obtain_into_first_team(&mut harness, LUMINE);
        let player = harness.player;
        let rules = TeamRules { team_size: 2, ..TeamRules::default() };
        harness.world.insert_resource(rules);
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars = vec![traveler, traveler, other, lumine];
        first.last_current = Some(lumine);

        on_spawned(&mut harness.world, player);
        let teams = harness.world.get::<Teams>(player).unwrap();
        let first = &teams.presets[&TeamId::FIRST];
        assert_eq!(first.avatars, [traveler, other]);
        assert_eq!(first.last_current, None);
    }

    #[test]
    fn a_player_without_avatars_has_no_active_team() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        write_active(&mut harness.world, player);
        assert!(harness.world.get::<ActiveTeam>(player).is_none());
        assert!(active_avatars(&harness.world, player).is_empty());
    }

    fn co_op(harness: &mut Harness) {
        let facts = WorldFacts { players: 2, ..WorldFacts::default() };
        harness.world.entity_mut(harness.player).insert(facts);
    }

    fn party(harness: &mut Harness) -> [Guid; 3] {
        let traveler = born(harness);
        let other = obtain_into_first_team(harness, OTHER_AVATAR);
        let lumine = obtain_into_first_team(harness, LUMINE);
        harness.sent();

        [traveler, other, lumine]
    }

    #[test]
    fn the_co_op_team_applies_only_in_co_op() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        let alone = set_mp_team(&mut harness.world, player, &[lumine], lumine, 4, |_| true);

        co_op(&mut harness);
        set_mp_team(
            &mut harness.world,
            player,
            &[lumine, traveler],
            lumine,
            2,
            |_| true,
        )
        .unwrap();

        assert_eq!(alone, Err(Retcode::FAIL));
        assert_eq!(mode(&harness.world, player), TeamMode::Mp);
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [lumine_entity, aether]);
        assert_eq!(active.current, lumine_entity);
    }

    fn in_dungeon(harness: &mut Harness, scene_id: u32) {
        let facts = WorldFacts {
            in_dungeon: true,
            scene_id: SceneId(scene_id),
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(facts);
        harness.settle();
    }

    fn guids_on_field(harness: &Harness) -> Vec<Guid> {
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        let guid = |avatar: &Entity| harness.world.get::<ObjectGuid>(*avatar).unwrap().0;

        active.avatars.iter().map(guid).collect()
    }

    #[test]
    fn a_dungeon_team_takes_the_field_and_leaves_the_saved_team_alone() {
        let mut harness = Harness::spawned();
        let [traveler, other, lumine] = party(&mut harness);
        let player = harness.player;
        let saved = harness.world.get::<Teams>(player).unwrap().clone();
        in_dungeon(&mut harness, 20_178);

        let team = [lumine, traveler];
        set_dungeon_team(&mut harness.world, player, &team, lumine, |_| true).unwrap();
        change_avatar(&mut harness.world, player, traveler, |_| true).unwrap();

        assert_eq!(mode(&harness.world, player), TeamMode::Dungeon);
        assert_eq!(guids_on_field(&harness), team);
        assert_eq!(harness.world.get::<Teams>(player), Some(&saved));

        harness
            .world
            .entity_mut(player)
            .insert(WorldFacts::default());
        harness.settle();
        assert_eq!(guids_on_field(&harness), [traveler, other, lumine]);
    }

    #[test]
    fn a_dungeon_team_does_not_follow_into_the_next_dungeon() {
        let mut harness = Harness::spawned();
        let [traveler, ..] = party(&mut harness);
        let player = harness.player;
        in_dungeon(&mut harness, 20_178);
        set_dungeon_team(&mut harness.world, player, &[traveler], traveler, |_| true).unwrap();

        in_dungeon(&mut harness, 20_181);

        assert_eq!(guids_on_field(&harness).len(), 3);
    }

    #[test]
    fn a_dungeon_team_is_refused_outside_a_dungeon_in_co_op_or_without_its_lead() {
        let mut harness = Harness::spawned();
        let [traveler, other, _] = party(&mut harness);
        let player = harness.player;
        let set = |harness: &mut Harness, guids: &[Guid]| {
            set_dungeon_team(&mut harness.world, player, guids, traveler, |_| true)
        };

        assert_eq!(set(&mut harness, &[traveler]), Err(Retcode::FAIL));
        in_dungeon(&mut harness, 20_178);
        let leaderless = set(&mut harness, &[other]);
        assert_eq!(leaderless, Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM));
        let twice = set(&mut harness, &[traveler, traveler]);
        assert_eq!(twice, Err(Retcode::DUPLICATE_AVATAR));
        let unknown = set(&mut harness, &[traveler, Guid(1)]);
        assert_eq!(unknown, Err(Retcode::CAN_NOT_FIND_AVATAR));

        co_op(&mut harness);
        harness.settle();
        assert_eq!(set(&mut harness, &[traveler]), Err(Retcode::FAIL));
        assert!(harness.world.get::<DungeonTeam>(player).is_none());
    }

    #[test]
    fn a_co_op_team_past_the_share_is_refused() {
        let mut harness = Harness::spawned();
        let [traveler, other, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let world = &mut harness.world;

        let past_share = set_mp_team(world, player, &[traveler, other], traveler, 1, |_| true);
        let unlisted = set_mp_team(world, player, &[traveler], lumine, 2, |_| true);
        let repeated = set_mp_team(world, player, &[traveler, traveler], traveler, 2, |_| true);

        assert_eq!(past_share, Err(Retcode::FAIL));
        assert_eq!(unlisted, Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM));
        assert_eq!(repeated, Err(Retcode::DUPLICATE_AVATAR));
        assert!(harness.world.get::<MpTeam>(player).is_none());
    }

    #[test]
    fn a_co_op_team_moving_the_lead_starts_the_switch_cooldown() {
        let mut harness = Harness::spawned();
        let [traveler, other, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let world = &mut harness.world;

        set_mp_team(world, player, &[lumine, other], lumine, 2, |_| true).unwrap();
        assert!(world.get::<LastAvatarChange>(player).is_none());
        set_mp_team(world, player, &[lumine, traveler], traveler, 2, |_| true).unwrap();
        let back = set_mp_team(world, player, &[lumine, traveler], lumine, 2, |_| true);

        assert_eq!(
            harness.world.get::<LastAvatarChange>(player),
            Some(&LastAvatarChange(NOW))
        );
        assert_eq!(back, Err(Retcode::AVATAR_IN_CD));
    }

    #[test]
    fn a_revive_moves_the_co_op_lead_inside_the_switch_cooldown() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        harness
            .world
            .entity_mut(player)
            .insert(LastAvatarChange(NOW));
        let world = &mut harness.world;

        let swapped = set_mp_team(world, player, &[lumine, traveler], traveler, 2, |_| true);
        harness.set_now(UnixMillis(NOW.0 + 1));
        let world = &mut harness.world;
        set_mp_team_after_revive(world, player, &[lumine, traveler], traveler, 2, |_| true)
            .unwrap();

        assert_eq!(swapped, Err(Retcode::AVATAR_IN_CD));
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.current, aether);
        let started = LastAvatarChange(UnixMillis(NOW.0 + 1));
        assert_eq!(
            harness.world.get::<LastAvatarChange>(player),
            Some(&started)
        );
    }

    #[test]
    fn a_revive_still_refuses_a_dead_lead() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let world = &mut harness.world;

        let dead =
            set_mp_team_after_revive(world, player, &[lumine, traveler], traveler, 2, |avatar| {
                avatar != aether
            });

        assert_eq!(dead, Err(Retcode::AVATAR_NOT_ALIVE));
        assert!(harness.world.get::<MpTeam>(player).is_none());
    }

    #[test]
    fn setting_up_the_current_team_in_co_op_leaves_the_field_alone() {
        let mut harness = Harness::spawned();
        let [traveler, _, _] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        harness.settle();
        let before = harness.world.get::<ActiveTeam>(player).cloned();

        let world = &mut harness.world;
        set_up_team(world, player, TeamId::FIRST, &[traveler], traveler, |_| {
            true
        })
        .unwrap();

        assert_eq!(mode(&harness.world, player), TeamMode::Mp);
        assert_eq!(harness.world.get::<ActiveTeam>(player).cloned(), before);
        assert_eq!(before.map(|team| team.avatars.len()), Some(3));
    }

    #[test]
    fn switching_in_co_op_leaves_the_preset_lead_alone() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        harness.settle();

        crate::team::change_avatar(&mut harness.world, player, traveler, |_| true).unwrap();

        let aether = by_id(&harness.world, player, AETHER).unwrap();
        assert_eq!(
            harness.world.get::<ActiveTeam>(player).unwrap().current,
            aether
        );
        let teams = harness.world.get::<Teams>(player).unwrap();
        assert_eq!(teams.presets[&TeamId::FIRST].last_current, Some(lumine));
    }

    #[test]
    fn leaving_co_op_drops_the_co_op_team() {
        let mut harness = Harness::spawned();
        let [_, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();
        let in_co_op = active_avatars(&harness.world, player).len();

        harness
            .world
            .entity_mut(player)
            .insert(WorldFacts::default());
        harness.settle();

        assert_eq!(in_co_op, 1);
        assert!(harness.world.get::<MpTeam>(player).is_none());
        assert_eq!(active_avatars(&harness.world, player).len(), 3);
        assert_eq!(
            mode(&harness.world, player),
            TeamMode::Preset(TeamId::FIRST)
        );
    }

    #[test]
    fn a_restored_co_op_team_replaces_whatever_was_set_since() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let world = &mut harness.world;
        set_mp_team(world, player, &[traveler, lumine], lumine, 2, |_| true).unwrap();
        let kept = world.get::<MpTeam>(player).cloned();
        set_mp_team(world, player, &[traveler], traveler, 1, |_| true).unwrap();

        restore_mp_team(world, player, kept.clone());

        assert_eq!(harness.world.get::<MpTeam>(player).cloned(), kept);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [aether, lumine_entity]);
        assert_eq!(active.current, lumine_entity);
    }

    #[test]
    fn restoring_outside_co_op_changes_nothing() {
        let mut harness = Harness::spawned();
        let [_, _, lumine] = party(&mut harness);
        let player = harness.player;
        let team = MpTeam { avatars: vec![lumine], lead: lumine };

        restore_mp_team(&mut harness.world, player, Some(team));

        assert!(harness.world.get::<MpTeam>(player).is_none());
        assert_eq!(active_avatars(&harness.world, player).len(), 3);
    }

    #[test]
    fn a_quest_lock_taken_in_co_op_becomes_the_share() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();

        lock::lock_guids(&mut harness.world, player, &[traveler]).unwrap();

        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert_eq!(shared.avatars, [traveler]);
        assert_eq!(shared.lead, traveler);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        assert_eq!(active_avatars(&harness.world, player), [aether]);
    }

    #[test]
    fn a_co_op_team_set_over_a_quest_lock_is_fielded() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        lock::lock_guids(&mut harness.world, player, &[traveler]).unwrap();

        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();

        assert!(lock::is_locked(&harness.world, player));
        assert_eq!(mode(&harness.world, player), TeamMode::Mp);
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        assert_eq!(active_avatars(&harness.world, player), [lumine_entity]);
    }

    #[test]
    fn a_quest_lock_held_when_co_op_starts_is_the_share() {
        let mut harness = Harness::spawned();
        let [traveler, _, _] = party(&mut harness);
        let player = harness.player;
        lock::lock_guids(&mut harness.world, player, &[traveler]).unwrap();

        co_op(&mut harness);
        harness.settle();

        assert_eq!(mode(&harness.world, player), TeamMode::Mp);
        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert_eq!(shared.avatars, [traveler]);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        assert_eq!(active_avatars(&harness.world, player), [aether]);
    }

    #[test]
    fn unlocking_in_co_op_fields_the_selected_team_led_by_the_unlock_pick() {
        let mut harness = Harness::spawned();
        let [_, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();
        lock::lock_guids(&mut harness.world, player, &[lumine]).unwrap();

        lock::unlock(&mut harness.world, player);

        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert!(shared.avatars.contains(&shared.lead));
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars.len(), 3);
        assert_eq!(active.current, aether);
    }

    #[test]
    fn unlocking_without_sync_in_co_op_fields_the_co_op_team_held_before_the_lock() {
        let mut harness = Harness::spawned();
        let [traveler, other, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let world = &mut harness.world;
        set_mp_team(world, player, &[traveler, lumine], lumine, 2, |_| true).unwrap();
        let unlocked_early = lock::unlock_without_sync(world, player);
        lock::lock_guids(world, player, &[other]).unwrap();

        let unlocked = lock::unlock_without_sync(&mut harness.world, player);

        assert!(!unlocked_early);
        assert!(unlocked);
        assert!(!lock::is_locked(&harness.world, player));
        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert_eq!(shared.avatars, [traveler, lumine]);
        assert_eq!(shared.lead, lumine);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [aether, lumine_entity]);
        assert_eq!(active.current, lumine_entity);
        let teams = harness.world.get::<Teams>(player).unwrap();
        assert_eq!(teams.presets[&TeamId::FIRST].last_current, Some(lumine));
    }

    #[test]
    fn a_relock_in_co_op_still_brings_back_the_share_from_before_the_first_lock() {
        let mut harness = Harness::spawned();
        let [traveler, other, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        let world = &mut harness.world;
        set_mp_team(world, player, &[lumine], lumine, 1, |_| true).unwrap();
        lock::lock_guids(world, player, &[traveler]).unwrap();
        lock::lock_guids(world, player, &[traveler, other]).unwrap();
        set_mp_team(world, player, &[other], other, 1, |_| true).unwrap();

        lock::unlock_without_sync(world, player);

        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert_eq!(shared.avatars, [lumine]);
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        assert_eq!(active_avatars(&harness.world, player), [lumine_entity]);
    }

    #[test]
    fn unlocking_without_sync_after_co_op_ends_puts_no_co_op_team_back() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();
        lock::lock_guids(&mut harness.world, player, &[traveler]).unwrap();
        let alone = WorldFacts::default();
        harness.world.entity_mut(player).insert(alone);
        harness.settle();

        lock::unlock_without_sync(&mut harness.world, player);

        assert!(harness.world.get::<MpTeam>(player).is_none());
        assert_eq!(
            mode(&harness.world, player),
            TeamMode::Preset(TeamId::FIRST)
        );
        assert_eq!(active_avatars(&harness.world, player).len(), 3);
    }

    #[test]
    fn unlocking_in_co_op_with_no_avatar_free_to_lead_keeps_the_lock_as_the_share() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars = vec![traveler];
        first.last_current = Some(traveler);
        co_op(&mut harness);
        lock::lock_guids(&mut harness.world, player, &[lumine]).unwrap();
        let cooling = LastAvatarChange(harness.world.resource::<WallClock>().now());
        harness.world.entity_mut(player).insert(cooling);

        lock::unlock(&mut harness.world, player);

        assert!(!lock::is_locked(&harness.world, player));
        let shared = harness.world.get::<MpTeam>(player).unwrap();
        assert_eq!(shared.avatars, [lumine]);
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        assert_eq!(active_avatars(&harness.world, player), [lumine_entity]);
    }

    #[test]
    fn switching_inside_a_co_op_lock_keeps_the_avatar_once_co_op_ends() {
        let mut harness = Harness::spawned();
        let [traveler, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        lock::lock_guids(&mut harness.world, player, &[traveler, lumine]).unwrap();
        crate::team::change_avatar(&mut harness.world, player, lumine, |_| true).unwrap();

        let alone = WorldFacts::default();
        harness.world.entity_mut(player).insert(alone);
        harness.settle();

        assert_eq!(mode(&harness.world, player), TeamMode::QuestLock);
        let lumine_entity = by_id(&harness.world, player, LUMINE).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.current, lumine_entity);
    }

    #[test]
    fn a_trial_granted_in_co_op_joins_the_field_and_leads() {
        let mut harness = Harness::spawned();
        let [_, _, lumine] = party(&mut harness);
        let player = harness.player;
        co_op(&mut harness);
        set_mp_team(&mut harness.world, player, &[lumine], lumine, 1, |_| true).unwrap();
        let quest = TrialGrant::Quest { main: MainQuestId(306), quest: QuestId(30602) };

        let world = &mut harness.world;
        let trial = grant(world, player, TRIAL, quest, GrantMode::Compare)
            .unwrap()
            .unwrap();

        let trial = avatar::trial::by_guid(&harness.world, player, trial).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert!(active.avatars.contains(&trial));
        assert_eq!(active.current, trial);
    }
}
