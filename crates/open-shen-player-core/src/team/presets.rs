//! Team requests, where the dungeon, transfer and current avatar checks are the caller's.

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{AvatarTeamAllDataNotify, AvatarTeamUpdateNotify, Retcode};
use open_shen_types::{Guid, UnixMillis};
use tracing::warn;

use super::active::{avatar_team, place_active, set_lead, team_map, write_active};
use super::facts::WorldFacts;
use super::lock;
use super::{TeamId, TeamPreset, TeamRules, Teams};
use crate::avatar;
use crate::basic::profile::{CharError, check_chars};

/// Unsaved: a relog outlasts its cooldown.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastAvatarChange(pub UnixMillis);

/// From the formal check on.
pub fn set_up_team(
    world: &mut World,
    player: Entity,
    team: TeamId,
    guids: &[Guid],
    current: Guid,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    if guids
        .iter()
        .any(|guid| avatar::by_guid(world, player, *guid).is_none())
    {
        return Err(Retcode::FAIL);
    }

    current_avatar(world, player).ok_or(Retcode::FAIL)?;
    let teams = world.get::<Teams>(player).ok_or(Retcode::FAIL)?;
    if !teams.presets.contains_key(&team) {
        return Err(Retcode::CAN_NOT_FIND_TEAM);
    }

    if guids.len() > world.resource::<TeamRules>().team_size {
        return Err(Retcode::FAIL);
    }

    check_distinct(guids)?;
    let is_current = teams.current == team;
    if is_current {
        check_can_take_field(world, player, guids, &alive)?;
    }

    avatar::by_guid_with_trials(world, player, current).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let is_trial = avatar::trial::by_guid(world, player, current).is_some();
    if is_current && !is_trial && !guids.contains(&current) {
        return Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM);
    }

    check_change_current(world, player, current, &alive)?;

    let preset = edit_preset(world, player, team, |preset| {
        preset.avatars = guids.to_vec();
        if is_current {
            preset.last_current = Some(current);
        }
    });

    let notify = AvatarTeamUpdateNotify {
        avatar_team_map: [(team.0, avatar_team(world, player, &preset))].into(),
        temp_avatar_guid_list: avatar::trial::temp_guid_list(world, player),
        ..Default::default()
    };

    send_to_player(world, player, notify);
    if is_current {
        refresh_active(world, player);
    }

    Ok(())
}

/// Enters the saved team.
///
/// Its lock team is not built.
pub(crate) fn takes_new_avatar(world: &World, player: Entity) -> bool {
    if WorldFacts::of(world, player).in_mp() || lock::is_locked(world, player) {
        return false;
    }
    let formal = world
        .get::<Teams>(player)
        .and_then(|teams| teams.presets.get(&teams.current))
        .map_or(0, |preset| {
            let avatars = preset.avatars.iter();
            avatars
                .filter(|guid| avatar::by_guid(world, player, **guid).is_some())
                .count()
        });

    formal <= 3
}

/// `guid` goes last on the current team, the lead stays.
pub(crate) fn append_to_current(world: &mut World, player: Entity, guid: Guid) {
    let (team, mut guids) = world
        .get::<Teams>(player)
        .map(|teams| {
            let preset = teams.presets.get(&teams.current);
            let avatars = preset.map(|preset| preset.avatars.clone());

            (teams.current, avatars.unwrap_or_default())
        })
        .unwrap_or_default();
    guids.push(guid);
    let lead = current_avatar(world, player).map_or(Guid(0), |(_, lead)| lead);

    // The lead stays, so no life check can refuse the append.
    if let Err(retcode) = set_up_team(world, player, team, &guids, lead, |_| true) {
        warn!("{guid:?} not added to team {}: {retcode:?}", team.0);
    }
}

/// Chooses over the shown avatars.
///
/// The first fit to field leads.
pub fn choose_team(
    world: &mut World,
    player: Entity,
    team: TeamId,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    let guids: Vec<Guid> = world
        .get::<Teams>(player)
        .and_then(|teams| teams.presets.get(&team))
        .map(|preset| preset.avatars.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|guid| avatar::by_guid(world, player, *guid).is_some())
        .collect();
    check_can_take_field(world, player, &guids, &alive)?;
    let lead = guids
        .iter()
        .copied()
        .find(|guid| check_change_current(world, player, *guid, &alive).is_ok())
        .ok_or(Retcode::FAIL)?;

    edit_preset(world, player, team, |preset| {
        preset.last_current = Some(lead)
    });

    world
        .get_mut::<Teams>(player)
        .expect("checked above")
        .current = team;
    refresh_active(world, player);

    Ok(())
}

/// Changes the avatar without an `is_move` position.
pub fn change_avatar(
    world: &mut World,
    player: Entity,
    guid: Guid,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    if guid == Guid(0) {
        return Err(Retcode::FAIL);
    }

    let target = avatar::by_guid_with_trials(world, player, guid);
    let on_team = world
        .get::<ActiveTeam>(player)
        .is_some_and(|team| target.is_some_and(|target| team.avatars.contains(&target)));
    if !on_team {
        return Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM);
    }

    if current_avatar(world, player).map(|(_, current)| current) == Some(guid) {
        return Ok(());
    }

    check_change_current(world, player, guid, &alive)?;

    set_lead(world, player, guid);
    refresh_active(world, player);

    Ok(())
}

/// No cooldown and no life check, the caller picks.
pub fn replace_current(world: &mut World, player: Entity, avatar: Entity) -> Result<(), Retcode> {
    let on_team = world
        .get::<ActiveTeam>(player)
        .is_some_and(|team| team.avatars.contains(&avatar));
    let guid = world
        .get::<ObjectGuid>(avatar)
        .filter(|_| on_team)
        .ok_or(Retcode::FAIL)?
        .0;

    set_lead(world, player, guid);
    // Swaps without the switch's quest accept checks.
    place_active(world, player);

    Ok(())
}

/// Renames the team without the word filter.
///
/// Returns the trimmed name it saved.
pub fn rename(
    world: &mut World,
    player: Entity,
    team: TeamId,
    name: &str,
) -> Result<String, Retcode> {
    let max_chars = world.resource::<TeamRules>().name_max_chars;
    let mut teams = world.get_mut::<Teams>(player).ok_or(Retcode::FAIL)?;
    let preset = teams
        .presets
        .get_mut(&team)
        .ok_or(Retcode::CAN_NOT_FIND_TEAM)?;

    let name = name.trim();
    if name.is_empty() {
        return Err(Retcode::FAIL);
    }

    match check_chars(name, max_chars) {
        Err(CharError::Bad) => return Err(Retcode::NICKNAME_UTF8_ERROR),
        Err(CharError::TooMany) => return Err(Retcode::NICKNAME_TOO_LONG),
        Ok(()) => {}
    }

    preset.name = name.to_owned();

    Ok(preset.name.clone())
}

/// The lowest free id past the formal teams.
pub fn add_backup(world: &mut World, player: Entity) -> Result<TeamId, Retcode> {
    let rules = *world.resource::<TeamRules>();
    let mut teams = world.get_mut::<Teams>(player).ok_or(Retcode::FAIL)?;
    if teams.presets.len() >= rules.max_teams as usize {
        return Err(Retcode::FULL_BACKUP_TEAM);
    }

    let id = (rules.default_teams + 1..=rules.max_teams)
        .map(TeamId)
        .find(|id| !teams.presets.contains_key(id))
        .ok_or(Retcode::FAIL)?;
    teams.presets.insert(id, TeamPreset::default());
    teams.backup_order.push(id);
    send_all_data(world, player);

    Ok(id)
}

pub fn del_backup(world: &mut World, player: Entity, team: TeamId) -> Result<(), Retcode> {
    let default_teams = world.resource::<TeamRules>().default_teams;
    let mut teams = world.get_mut::<Teams>(player).ok_or(Retcode::FAIL)?;
    if team.0 <= default_teams || !teams.presets.contains_key(&team) {
        return Err(Retcode::BACKUP_TEAM_ID_NOT_VALID);
    }

    if teams.current == team {
        return Err(Retcode::BACKUP_TEAM_IS_CUR_TEAM);
    }

    teams.presets.remove(&team);
    teams.backup_order.retain(|id| *id != team);
    send_all_data(world, player);

    Ok(())
}

/// Drags `from` to the place of `to`, the teams between move up or down one.
///
/// A place keeps its id, so the teams swap ids and the current one is followed.
pub fn move_team(
    world: &mut World,
    player: Entity,
    from: TeamId,
    to: TeamId,
) -> Result<(), Retcode> {
    let default_teams = world.resource::<TeamRules>().default_teams;
    let mut held = world.get_mut::<Teams>(player).ok_or(Retcode::FAIL)?;
    let teams = &mut *held;
    let backups = teams.backup_order.iter().copied();
    let places: Vec<TeamId> = (1..=default_teams).map(TeamId).chain(backups).collect();
    let place_of = |team| places.iter().position(|place| *place == team);
    let (Some(start), Some(end)) = (place_of(from), place_of(to)) else {
        return Err(Retcode::CAN_NOT_FIND_TEAM);
    };

    let mut order = places.clone();
    let moved = order.remove(start);
    order.insert(end, moved);

    let mut presets = std::mem::take(&mut teams.presets);
    let current = teams.current;
    for (place, team) in places.into_iter().zip(order) {
        if let Some(preset) = presets.remove(&team) {
            teams.presets.insert(place, preset);
        }

        if team == current {
            teams.current = place;
        }
    }

    send_all_data(world, player);

    Ok(())
}

/// Switching to the current avatar always passes.
pub(super) fn check_change_current(
    world: &World,
    player: Entity,
    guid: Guid,
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    let changes = check_new_current(world, player, guid, alive)?;
    let cooldown = world.resource::<TeamRules>().change_avatar_cd;
    let now = world.resource::<WallClock>().now();
    let cooling = world
        .get::<LastAvatarChange>(player)
        .is_some_and(|last| now < last.0.saturating_add(cooldown));
    if changes && cooling {
        return Err(Retcode::AVATAR_IN_CD);
    }

    Ok(())
}

/// `check_change_current` short of the cooldown.
///
/// True when `guid` is not the current avatar.
pub(super) fn check_new_current(
    world: &World,
    player: Entity,
    guid: Guid,
    alive: impl Fn(Entity) -> bool,
) -> Result<bool, Retcode> {
    let (current, current_guid) = current_avatar(world, player).ok_or(Retcode::FAIL)?;
    if guid == current_guid {
        return Ok(false);
    }

    if !alive(current) {
        return Err(Retcode::CUR_AVATAR_NOT_ALIVE);
    }

    let target =
        avatar::by_guid_with_trials(world, player, guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    if !alive(target) {
        return Err(Retcode::AVATAR_NOT_ALIVE);
    }

    Ok(true)
}

pub(super) fn check_can_take_field(
    world: &World,
    player: Entity,
    guids: &[Guid],
    alive: impl Fn(Entity) -> bool,
) -> Result<(), Retcode> {
    check_distinct(guids)?;
    let mut avatars = Vec::with_capacity(guids.len());
    for guid in guids {
        avatars.push(avatar::by_guid(world, player, *guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?);
    }

    if !avatars.iter().any(|avatar| alive(*avatar)) {
        return Err(Retcode::AVATAR_NOT_ALIVE);
    }

    let any_lead = guids
        .iter()
        .any(|guid| check_change_current(world, player, *guid, &alive).is_ok());
    if !any_lead {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

fn check_distinct(guids: &[Guid]) -> Result<(), Retcode> {
    let repeated = guids
        .iter()
        .enumerate()
        .any(|(at, guid)| guids[..at].contains(guid));
    if repeated {
        return Err(Retcode::DUPLICATE_AVATAR);
    }

    Ok(())
}

pub(super) fn current_avatar(world: &World, player: Entity) -> Option<(Entity, Guid)> {
    let current = world.get::<ActiveTeam>(player)?.current;
    Some((current, world.get::<ObjectGuid>(current)?.0))
}

fn edit_preset(
    world: &mut World,
    player: Entity,
    team: TeamId,
    edit: impl FnOnce(&mut TeamPreset),
) -> TeamPreset {
    let mut teams = world
        .get_mut::<Teams>(player)
        .expect("checked by the caller");
    let preset = teams.presets.get_mut(&team).expect("checked by the caller");
    edit(preset);

    preset.clone()
}

/// Rewrites `ActiveTeam` and starts the cooldown when the current avatar moved.
pub(super) fn refresh_active(world: &mut World, player: Entity) {
    let before = current_avatar(world, player);
    write_active(world, player);
    if current_avatar(world, player) != before {
        let now = world.resource::<WallClock>().now();
        world.entity_mut(player).insert(LastAvatarChange(now));
    }
}

/// 3.4 has no `cur_avatar_team_id`, the 7.2 client reads it.
fn send_all_data(world: &mut World, player: Entity) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };
    let notify = AvatarTeamAllDataNotify {
        avatar_team_map: team_map(world, player, teams),
        backup_avatar_team_order_list: teams.backup_order.iter().map(|id| id.0).collect(),
        cur_avatar_team_id: teams.current.0,
        temp_avatar_guid_list: avatar::trial::temp_guid_list(world, player),
        ..Default::default()
    };
    send_to_player(world, player, notify);
}

fn send_to_player<M: Command>(world: &mut World, player: Entity, message: M) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), message);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::AvatarId;

    use super::*;
    use crate::avatar::trial::{GrantMode, TrialGrant, grant};
    use crate::avatar::{AddNotify, ObtainOutcome, by_guid, obtain};
    use crate::basic::testing::{Harness, LUMINE, NOW, OTHER_AVATAR, TRIAL};
    use crate::team::tests::{avatar_changes, born};

    /// The traveler alone in team 1, with two more avatars owned.
    fn party() -> (Harness, [Guid; 3]) {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let other = gain(&mut harness, OTHER_AVATAR);
        let lumine = gain(&mut harness, LUMINE);
        harness.sent();

        (harness, [traveler, other, lumine])
    }

    fn gain(harness: &mut Harness, avatar_id: AvatarId) -> Guid {
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            harness.player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        guid
    }

    fn granted_trial(harness: &mut Harness) -> Guid {
        let quest = TrialGrant::Quest {
            main: open_shen_types::MainQuestId(306),
            quest: open_shen_types::QuestId(30602),
        };

        let guid = grant(
            &mut harness.world,
            harness.player,
            TRIAL,
            quest,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        harness.sent();

        guid
    }

    fn all_alive(_: Entity) -> bool {
        true
    }

    fn living(harness: &Harness, guids: &[Guid]) -> impl Fn(Entity) -> bool + use<> {
        let living: Vec<Entity> = guids
            .iter()
            .map(|guid| by_guid(&harness.world, harness.player, *guid).unwrap())
            .collect();
        move |avatar| living.contains(&avatar)
    }

    fn current(harness: &Harness) -> Guid {
        let world = &harness.world;
        let active = world.get::<ActiveTeam>(harness.player).unwrap();

        world.get::<ObjectGuid>(active.current).unwrap().0
    }

    fn teams(harness: &Harness) -> &Teams {
        harness.world.get::<Teams>(harness.player).unwrap()
    }

    fn set_up(harness: &mut Harness, team: u32, guids: &[Guid], lead: Guid) -> Result<(), Retcode> {
        let (world, player) = (&mut harness.world, harness.player);
        set_up_team(world, player, TeamId(team), guids, lead, all_alive)
    }

    fn change(harness: &mut Harness, guid: Guid) -> Result<(), Retcode> {
        change_avatar(&mut harness.world, harness.player, guid, all_alive)
    }

    #[test]
    fn setting_up_the_current_team_fields_it_and_notifies_the_team() {
        let (mut harness, [traveler, other, _]) = party();
        set_up(&mut harness, 1, &[traveler, other], other).unwrap();

        assert_eq!(
            teams(&harness).presets[&TeamId(1)].avatars,
            [traveler, other]
        );
        assert_eq!(current(&harness), other);
        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let notify = AvatarTeamUpdateNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(notify.avatar_team_map.len(), 1);
        let first = &notify.avatar_team_map[&1];
        assert_eq!(first.avatar_guid_list, [traveler.0, other.0]);
    }

    #[test]
    fn the_current_team_can_be_set_up_while_a_trial_avatar_leads() {
        let (mut harness, [traveler, _, lumine]) = party();
        let trial = granted_trial(&mut harness);

        set_up(&mut harness, 1, &[traveler, lumine], trial).unwrap();

        assert_eq!(current(&harness), trial);
        let sent = harness.sent();
        let notify = AvatarTeamUpdateNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(notify.temp_avatar_guid_list, [trial.0]);
    }

    #[test]
    fn the_all_team_data_notify_lists_the_trial_avatars() {
        let (mut harness, _) = party();
        let trial = granted_trial(&mut harness);

        add_backup(&mut harness.world, harness.player).unwrap();

        let sent = harness.sent();
        let all = AvatarTeamAllDataNotify::try_from(sent.last().unwrap().clone()).unwrap();
        assert_eq!(all.temp_avatar_guid_list, [trial.0]);
    }

    #[test]
    fn setting_up_another_team_leaves_the_field_alone() {
        let (mut harness, [traveler, _, lumine]) = party();
        set_up(&mut harness, 2, &[lumine], traveler).unwrap();
        set_up(&mut harness, 3, &[], traveler).unwrap();

        let teams = teams(&harness);
        assert_eq!(teams.presets[&TeamId(2)].avatars, [lumine]);
        assert!(teams.presets[&TeamId(3)].avatars.is_empty());
        assert_eq!(teams.current, TeamId(1));
        assert_eq!(current(&harness), traveler);
    }

    #[test]
    fn a_set_up_is_refused_in_check_order() {
        let (mut harness, [traveler, other, _]) = party();
        let unknown = Guid(traveler.0 + 999);
        let cases = [
            (1, vec![traveler, unknown], traveler, Retcode::FAIL),
            (9, vec![traveler], traveler, Retcode::CAN_NOT_FIND_TEAM),
            (
                1,
                vec![traveler, traveler],
                traveler,
                Retcode::DUPLICATE_AVATAR,
            ),
            (1, vec![], traveler, Retcode::AVATAR_NOT_ALIVE),
            (1, vec![traveler], unknown, Retcode::CAN_NOT_FIND_AVATAR),
            (1, vec![traveler], other, Retcode::AVATAR_NOT_EXIST_IN_TEAM),
        ];
        for (team, guids, lead, code) in cases {
            assert_eq!(set_up(&mut harness, team, &guids, lead), Err(code));
        }

        assert_eq!(teams(&harness).presets[&TeamId(1)].avatars, [traveler]);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_current_team_needs_a_living_lead() {
        let (mut harness, [traveler, other, _]) = party();
        let player = harness.player;
        let guids = [traveler, other];
        let only_traveler = living(&harness, &[traveler]);
        let nobody = living(&harness, &[]);
        let world = &mut harness.world;

        let dead_lead = set_up_team(world, player, TeamId(1), &guids, other, only_traveler);
        assert_eq!(dead_lead, Err(Retcode::AVATAR_NOT_ALIVE));
        let all_dead = set_up_team(world, player, TeamId(1), &guids, traveler, nobody);
        assert_eq!(all_dead, Err(Retcode::AVATAR_NOT_ALIVE));
    }

    #[test]
    fn choosing_a_team_fields_its_first_living_avatar() {
        let (mut harness, [traveler, other, lumine]) = party();
        set_up(&mut harness, 2, &[lumine, other], traveler).unwrap();
        harness.sent();
        let alive = living(&harness, &[traveler, other]);
        let player = harness.player;

        choose_team(&mut harness.world, player, TeamId(2), alive).unwrap();
        assert_eq!(teams(&harness).current, TeamId(2));
        assert_eq!(current(&harness), other);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn choosing_a_team_passes_over_an_avatar_the_pack_hides() {
        let (mut harness, [traveler, other, lumine]) = party();
        set_up(&mut harness, 2, &[lumine, other], traveler).unwrap();
        let hidden = by_guid(&harness.world, harness.player, lumine).unwrap();
        let unknown = Avatar { avatar_id: AvatarId(42) };
        harness.world.entity_mut(hidden).insert(unknown);
        let player = harness.player;

        choose_team(&mut harness.world, player, TeamId(2), all_alive).unwrap();
        assert_eq!(current(&harness), other);
        assert_eq!(teams(&harness).presets[&TeamId(2)].avatars, [lumine, other]);
    }

    #[test]
    fn choosing_an_empty_or_missing_team_is_refused() {
        let (mut harness, _) = party();
        let (world, player) = (&mut harness.world, harness.player);
        let empty = choose_team(world, player, TeamId(2), all_alive);
        assert_eq!(empty, Err(Retcode::AVATAR_NOT_ALIVE));
        let missing = choose_team(world, player, TeamId(9), all_alive);
        assert_eq!(missing, Err(Retcode::AVATAR_NOT_ALIVE));
        assert_eq!(teams(&harness).current, TeamId(1));
    }

    #[test]
    fn changing_avatar_follows_the_cooldown() {
        let (mut harness, [traveler, other, _]) = party();
        set_up(&mut harness, 1, &[traveler, other], traveler).unwrap();

        assert_eq!(change(&mut harness, other), Ok(()));
        assert_eq!(current(&harness), other);
        let first = &teams(&harness).presets[&TeamId(1)];
        assert_eq!(first.last_current, Some(other));
        assert_eq!(change(&mut harness, traveler), Err(Retcode::AVATAR_IN_CD));
        assert_eq!(change(&mut harness, other), Ok(()));

        harness.set_now(UnixMillis(NOW.0 + 1_000));
        assert_eq!(change(&mut harness, traveler), Ok(()));
        assert_eq!(current(&harness), traveler);
    }

    #[test]
    fn changing_avatar_is_refused_off_the_team_or_dead() {
        let (mut harness, [traveler, other, lumine]) = party();
        set_up(&mut harness, 1, &[traveler, other], traveler).unwrap();
        let only_traveler = living(&harness, &[traveler]);
        let only_other = living(&harness, &[other]);
        let (world, player) = (&mut harness.world, harness.player);

        let off_team = change_avatar(world, player, lumine, all_alive);
        assert_eq!(off_team, Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM));
        let zero = change_avatar(world, player, Guid(0), all_alive);
        assert_eq!(zero, Err(Retcode::FAIL));
        let dead_target = change_avatar(world, player, other, only_traveler);
        assert_eq!(dead_target, Err(Retcode::AVATAR_NOT_ALIVE));
        let dead_current = change_avatar(world, player, other, only_other);
        assert_eq!(dead_current, Err(Retcode::CUR_AVATAR_NOT_ALIVE));
        assert_eq!(current(&harness), traveler);
    }

    #[test]
    fn replacing_the_current_avatar_skips_the_cooldown_and_starts_none() {
        let (mut harness, [traveler, other, _]) = party();
        set_up(&mut harness, 1, &[traveler, other], traveler).unwrap();
        change(&mut harness, other).unwrap();
        let player = harness.player;
        let back = by_guid(&harness.world, player, traveler).unwrap();
        harness.set_now(UnixMillis(NOW.0 + 500));

        replace_current(&mut harness.world, player, back).unwrap();

        assert_eq!(current(&harness), traveler);
        let first = &teams(&harness).presets[&TeamId(1)];
        assert_eq!(first.last_current, Some(traveler));
        harness.set_now(UnixMillis(NOW.0 + 1_000));
        assert_eq!(change(&mut harness, other), Ok(()));
    }

    #[test]
    fn a_switch_raises_current_avatar_changed_and_a_death_swap_does_not() {
        let (mut harness, [traveler, other, _]) = party();
        set_up(&mut harness, 1, &[traveler, other], traveler).unwrap();
        let before = avatar_changes(&mut harness).len();

        change(&mut harness, other).unwrap();
        let player = harness.player;
        let back = by_guid(&harness.world, player, traveler).unwrap();
        replace_current(&mut harness.world, player, back).unwrap();

        assert_eq!(current(&harness), traveler);
        assert_eq!(avatar_changes(&mut harness)[before..], [(traveler, other)]);
    }

    #[test]
    fn replacing_with_an_avatar_off_the_team_is_refused() {
        let (mut harness, [traveler, _, lumine]) = party();
        let player = harness.player;
        let outside = by_guid(&harness.world, player, lumine).unwrap();

        let refused = replace_current(&mut harness.world, player, outside);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert_eq!(current(&harness), traveler);
    }

    fn rename_team(harness: &mut Harness, team: u32, name: &str) -> Result<String, Retcode> {
        rename(&mut harness.world, harness.player, TeamId(team), name)
    }

    #[test]
    fn a_team_name_over_sixteen_chars_is_refused() {
        let (mut harness, _) = party();
        let sixteen = "Sixteen chars ok";
        assert_eq!(
            rename_team(&mut harness, 2, sixteen),
            Ok(sixteen.to_owned())
        );
        let refused = rename_team(&mut harness, 2, "Seventeen chars!!");
        assert_eq!(refused, Err(Retcode::NICKNAME_TOO_LONG));
        assert_eq!(teams(&harness).presets[&TeamId(2)].name, sixteen);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_team_name_is_trimmed_and_shown_in_the_team_map() {
        let (mut harness, _) = party();
        assert_eq!(
            rename_team(&mut harness, 1, "  Main  "),
            Ok("Main".to_owned())
        );
        add_backup(&mut harness.world, harness.player).unwrap();
        let sent = harness.sent();
        let all = AvatarTeamAllDataNotify::try_from(sent.last().unwrap().clone()).unwrap();
        assert_eq!(all.avatar_team_map[&1].team_name, "Main");
    }

    #[test]
    fn a_team_name_is_refused_in_check_order() {
        let (mut harness, _) = party();
        let cases = [
            (9, "Name", Retcode::CAN_NOT_FIND_TEAM),
            (1, "   ", Retcode::FAIL),
            (1, "Tab\tname", Retcode::NICKNAME_UTF8_ERROR),
            (1, "Crab \u{1F980}", Retcode::NICKNAME_UTF8_ERROR),
        ];
        for (team, name, code) in cases {
            assert_eq!(rename_team(&mut harness, team, name), Err(code));
        }

        assert!(teams(&harness).presets[&TeamId(1)].name.is_empty());
    }

    #[test]
    fn backups_take_the_lowest_free_id_up_to_twenty_teams() {
        let (mut harness, [traveler, ..]) = party();
        let (world, player) = (&mut harness.world, harness.player);
        let ids: Vec<u32> = (0..16)
            .map(|_| add_backup(world, player).unwrap().0)
            .collect();
        assert_eq!(ids, (5..=20).collect::<Vec<_>>());
        assert_eq!(add_backup(world, player), Err(Retcode::FULL_BACKUP_TEAM));
        del_backup(world, player, TeamId(6)).unwrap();
        assert_eq!(add_backup(world, player), Ok(TeamId(6)));

        let order: Vec<u32> = teams(&harness).backup_order.iter().map(|id| id.0).collect();
        let expected: Vec<u32> = [5].into_iter().chain(7..=20).chain([6]).collect();
        assert_eq!(order, expected);
        let sent = harness.sent();
        let last = AvatarTeamAllDataNotify::try_from(sent.last().unwrap().clone()).unwrap();
        assert_eq!(last.backup_avatar_team_order_list, order);
        assert_eq!(last.cur_avatar_team_id, 1);
        assert_eq!(last.avatar_team_map.len(), 20);
        assert_eq!(last.avatar_team_map[&1].avatar_guid_list, [traveler.0]);
    }

    /// Teams 1 to 4 and backups 5 and 6 under names `a` to `f`, team 2 current.
    fn six_named_teams() -> Harness {
        let (mut harness, _) = party();
        let (world, player) = (&mut harness.world, harness.player);
        add_backup(world, player).unwrap();
        add_backup(world, player).unwrap();
        for (team, name) in (1..=6).zip(["a", "b", "c", "d", "e", "f"]) {
            rename(world, player, TeamId(team), name).unwrap();
        }
        world.get_mut::<Teams>(player).unwrap().current = TeamId(2);
        harness.sent();

        harness
    }

    fn names(harness: &Harness) -> String {
        let teams = teams(harness);

        teams.presets.values().map(|preset| &*preset.name).collect()
    }

    #[test]
    fn a_dragged_team_takes_the_place_and_the_ones_between_close_up() {
        for (from, to, order, current) in [(1, 3, "bcadef", 1), (5, 2, "aebcdf", 3)] {
            let mut harness = six_named_teams();

            let moved = move_team(&mut harness.world, harness.player, TeamId(from), TeamId(to));

            assert_eq!(moved, Ok(()));
            assert_eq!(names(&harness), order, "{from} to {to}");
            assert_eq!(teams(&harness).current, TeamId(current));
            assert_eq!(teams(&harness).backup_order, [TeamId(5), TeamId(6)]);
            let sent = harness.sent();
            let all = AvatarTeamAllDataNotify::try_from(sent[0].clone()).unwrap();
            assert_eq!(all.cur_avatar_team_id, current);
            assert_eq!(
                all.avatar_team_map[&to].team_name,
                ["a", "e"][from as usize / 5]
            );
        }
    }

    #[test]
    fn the_current_team_is_followed_where_it_is_dragged_and_keeps_the_field() {
        let mut harness = six_named_teams();
        let on_field = current(&harness);

        move_team(&mut harness.world, harness.player, TeamId(2), TeamId(6)).unwrap();

        assert_eq!(names(&harness), "acdefb");
        assert_eq!(teams(&harness).current, TeamId(6));
        assert_eq!(current(&harness), on_field);
    }

    #[test]
    fn a_team_without_a_place_is_not_moved() {
        let mut harness = six_named_teams();

        for (from, to) in [(7, 1), (1, 7), (0, 1)] {
            let refused = move_team(&mut harness.world, harness.player, TeamId(from), TeamId(to));
            assert_eq!(refused, Err(Retcode::CAN_NOT_FIND_TEAM));
        }

        assert_eq!(names(&harness), "abcdef");
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn only_a_backup_that_is_not_current_can_be_deleted() {
        let (mut harness, _) = party();
        let (world, player) = (&mut harness.world, harness.player);
        let backup = add_backup(world, player).unwrap();
        world.get_mut::<Teams>(player).unwrap().current = backup;
        harness.sent();
        let (world, player) = (&mut harness.world, harness.player);

        let formal = del_backup(world, player, TeamId(2));
        assert_eq!(formal, Err(Retcode::BACKUP_TEAM_ID_NOT_VALID));
        let missing = del_backup(world, player, TeamId(7));
        assert_eq!(missing, Err(Retcode::BACKUP_TEAM_ID_NOT_VALID));
        let selected = del_backup(world, player, backup);
        assert_eq!(selected, Err(Retcode::BACKUP_TEAM_IS_CUR_TEAM));
        assert!(harness.sent().is_empty());
        assert!(teams(&harness).presets.contains_key(&backup));
    }
}
