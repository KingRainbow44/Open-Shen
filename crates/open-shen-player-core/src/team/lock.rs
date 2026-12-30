//! The quest lock team.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_types::{AvatarId, Guid, LifeState};

use super::active::{MpTeam, current_preset, lead_with, with_trials, write_active};
use super::facts::WorldFacts;
use super::presets::check_change_current;
use super::specified::SpecifiedTeam;
use crate::avatar;
use crate::avatar::force::{ForceParams, weighted_force};

/// Unsaved: a relog ends the lock.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct QuestTeamLock {
    pub(crate) guids: Vec<Guid>,
    pub(crate) lead: Guid,
    /// The co-op share the first lock replaced, which `unlock_without_sync` puts back.
    replaced: Option<MpTeam>,
}

/// Each id's formal or stronger trial avatar, else the born one.
pub fn lock_avatar_ids(
    world: &mut World,
    player: Entity,
    avatar_ids: &[AvatarId],
) -> Result<(), Retcode> {
    let mut guids = Vec::new();
    for &avatar_id in avatar_ids {
        let Some(guid) = lock_pick(world, player, avatar_id) else {
            continue;
        };
        if !guids.contains(&guid) {
            guids.push(guid);
        }
    }

    lock_guids(world, player, &guids)
}

/// Exactly these avatars, the first leading.
pub fn lock_guids(world: &mut World, player: Entity, guids: &[Guid]) -> Result<(), Retcode> {
    let Some(&lead) = guids.first() else {
        return Err(Retcode::FAIL);
    };

    let replaced = match world.get::<QuestTeamLock>(player) {
        Some(held) => held.replaced.clone(),
        None => world.get::<MpTeam>(player).cloned(),
    };

    let lock = QuestTeamLock { guids: guids.to_vec(), lead, replaced };
    let in_mp = WorldFacts::of(world, player).in_mp();

    let mut entity = world.entity_mut(player);
    entity.insert(lock).remove::<SpecifiedTeam>();
    // The lock goes into the scene team, which in co-op is the player's share.
    if in_mp {
        let share = MpTeam { avatars: guids.to_vec(), lead };
        entity.insert(share);
    }

    write_active(world, player);

    Ok(())
}

/// Unlocks without a revive.
///
/// False when no quest lock was held.
pub fn unlock(world: &mut World, player: Entity) -> bool {
    if world.get::<QuestTeamLock>(player).is_none() {
        return false;
    }

    let lead = unlock_lead(world, player);
    end_lock(world, player, lead);

    true
}

/// `unlock`, but whoever led the usual team before leads again, or its first living avatar.
pub fn unlock_to_former_lead(world: &mut World, player: Entity) -> bool {
    if world.get::<QuestTeamLock>(player).is_none() {
        return false;
    }

    let lead = former_lead(world, player);
    end_lock(world, player, lead);

    true
}

fn end_lock(world: &mut World, player: Entity, lead: Option<Guid>) {
    world
        .entity_mut(player)
        .remove::<(QuestTeamLock, SpecifiedTeam)>();
    match lead {
        Some(lead) => lead_with(world, player, lead),
        None => write_active(world, player),
    }
}

/// Drops the lock alone, without `unlock`'s preset sync, so the co-op share it replaced fields.
pub fn unlock_without_sync(world: &mut World, player: Entity) -> bool {
    let Some(lock) = world.entity_mut(player).take::<QuestTeamLock>() else {
        return false;
    };

    if let Some(share) = lock.replaced
        && WorldFacts::of(world, player).in_mp()
    {
        world.entity_mut(player).insert(share);
    }

    write_active(world, player);

    true
}

/// The first preset or trial avatar the locked lead may switch to, no life check, no revive.
fn unlock_lead(world: &World, player: Entity) -> Option<Guid> {
    let preset = current_preset(world, player)?;
    with_trials(world, player, &preset)
        .into_iter()
        .filter_map(|avatar| world.get::<ObjectGuid>(avatar).map(|guid| guid.0))
        .find(|guid| check_change_current(world, player, *guid, |_| true).is_ok())
}

fn former_lead(world: &World, player: Entity) -> Option<Guid> {
    let preset = current_preset(world, player)?;
    let living: Vec<Guid> = with_trials(world, player, &preset)
        .into_iter()
        .filter(|avatar| avatar::life_state(world, *avatar) == LifeState::Alive)
        .filter_map(|avatar| world.get::<ObjectGuid>(avatar).map(|guid| guid.0))
        .collect();

    preset
        .last_current
        .filter(|lead| living.contains(lead))
        .or_else(|| living.first().copied())
        .or(preset.last_current)
}

pub fn is_locked(world: &World, player: Entity) -> bool {
    world.get::<QuestTeamLock>(player).is_some()
}

/// The formal avatar, the trial one when it outweighs the formal or stands alone, else the born.
fn lock_pick(world: &World, player: Entity, avatar_id: AvatarId) -> Option<Guid> {
    let formal = avatar::by_id(world, player, avatar_id);
    let trial = avatar::trial::trial_avatars(world, player)
        .into_iter()
        .map(|(_, trial)| trial)
        .find(|trial| {
            world.get::<Avatar>(*trial).map(|avatar| avatar.avatar_id) == Some(avatar_id)
        });
    let picked = match (formal, trial) {
        (Some(formal), Some(trial)) if trial_outweighs(world, trial, formal) => Some(trial),
        (Some(formal), _) => Some(formal),
        (None, trial) => trial,
    };

    match picked {
        Some(avatar) => world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
        None => avatar::choose_avatar(world, player),
    }
}

fn trial_outweighs(world: &World, trial: Entity, formal: Entity) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(params) = ForceParams::from_consts(&data.item().const_values) else {
        return false;
    };

    weighted_force(world, trial, &params) > weighted_force(world, formal, &params)
}

/// The guids `ActiveTeam` shows while locked.
pub fn locked_guids(world: &World, player: Entity) -> Option<&[Guid]> {
    world
        .get::<QuestTeamLock>(player)
        .map(|lock| lock.guids.as_slice())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::trial::{DelNotify, GrantMode, TrialGrant, grant};
    use crate::avatar::{AddNotify, ObtainOutcome, WorldAvatarView, by_id, obtain};
    use crate::basic::testing::{AETHER, Harness, LUMINE, OTHER_AVATAR, TRIAL};
    use crate::team::tests::born;
    use crate::team::{LastAvatarChange, TeamId, Teams, active_avatars};

    fn gain(harness: &mut Harness, avatar_id: AvatarId) -> Guid {
        let reason = ActionReasonType::ADD_AVATAR;
        let (world, player) = (&mut harness.world, harness.player);

        match obtain(world, player, avatar_id, reason, AddNotify::Skip) {
            ObtainOutcome::Created { guid } => guid,
            outcome => panic!("no avatar: {outcome:?}"),
        }
    }

    fn entity(harness: &Harness, avatar_id: AvatarId) -> Entity {
        by_id(&harness.world, harness.player, avatar_id).unwrap()
    }

    #[test]
    fn a_quest_lock_team_replaces_the_active_team() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        gain(&mut harness, LUMINE);
        let (world, player) = (&mut harness.world, harness.player);

        lock_avatar_ids(world, player, &[LUMINE, LUMINE]).unwrap();

        let lumine = entity(&harness, LUMINE);
        assert!(is_locked(&harness.world, harness.player));
        assert_eq!(active_avatars(&harness.world, harness.player), [lumine]);
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.current, lumine);
    }

    #[test]
    fn unlock_restores_the_selected_team() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        gain(&mut harness, LUMINE);
        let (world, player) = (&mut harness.world, harness.player);
        let before = world.get::<ActiveTeam>(player).cloned();

        let unlocked_early = unlock(world, player);
        lock_avatar_ids(world, player, &[LUMINE]).unwrap();
        let unlocked = unlock(world, player);

        assert!(!unlocked_early);
        assert!(unlocked);
        assert!(!is_locked(&harness.world, harness.player));
        assert_eq!(
            harness.world.get::<ActiveTeam>(harness.player).cloned(),
            before
        );
    }

    #[test]
    fn a_lock_id_without_an_avatar_takes_the_born_avatar() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (world, player) = (&mut harness.world, harness.player);

        lock_avatar_ids(world, player, &[AvatarId(0), LUMINE]).unwrap();

        let aether = entity(&harness, AETHER);
        assert_eq!(active_avatars(&harness.world, harness.player), [aether]);
    }

    #[test]
    fn a_lock_id_held_only_as_a_trial_takes_the_trial_avatar() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let quest = TrialGrant::Quest {
            main: open_shen_types::MainQuestId(306),
            quest: open_shen_types::QuestId(30602),
        };

        let (world, player) = (&mut harness.world, harness.player);
        let trial = grant(world, player, TRIAL, quest, GrantMode::Compare)
            .unwrap()
            .unwrap();

        lock_avatar_ids(world, player, &[OTHER_AVATAR, AETHER]).unwrap();

        let trial = avatar::trial::by_guid(&harness.world, harness.player, trial).unwrap();
        let aether = entity(&harness, AETHER);
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.avatars, [trial, aether]);
        assert_eq!(active.current, trial);
    }

    #[test]
    fn an_empty_lock_is_refused() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (world, player) = (&mut harness.world, harness.player);

        let refused = lock_guids(world, player, &[]);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(!is_locked(&harness.world, harness.player));
    }

    fn set_first_team(harness: &mut Harness, avatars: &[Guid], lead: Guid) {
        let mut teams = harness.world.get_mut::<Teams>(harness.player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars = avatars.to_vec();
        first.last_current = Some(lead);
        write_active(&mut harness.world, harness.player);
    }

    fn preset_lead(harness: &Harness) -> Option<Guid> {
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        teams.presets[&TeamId::FIRST].last_current
    }

    #[test]
    fn a_quest_lock_leaves_the_preset_lead_alone() {
        let mut harness = Harness::spawned();
        let aether = born(&mut harness);
        let lumine = gain(&mut harness, LUMINE);
        set_first_team(&mut harness, &[aether, lumine], aether);
        let (world, player) = (&mut harness.world, harness.player);

        lock_guids(world, player, &[lumine, aether]).unwrap();

        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.current, entity(&harness, LUMINE));
        assert_eq!(preset_lead(&harness), Some(aether));
    }

    #[test]
    fn unlock_leads_with_the_first_team_avatar_the_lead_may_switch_to() {
        let mut harness = Harness::spawned();
        let aether = born(&mut harness);
        let lumine = gain(&mut harness, LUMINE);
        set_first_team(&mut harness, &[aether, lumine], lumine);
        let (world, player) = (&mut harness.world, harness.player);
        lock_guids(world, player, &[lumine]).unwrap();
        unlock(world, player);
        let free = world.get::<ActiveTeam>(player).unwrap().current;

        lock_guids(world, player, &[lumine]).unwrap();
        let now = world.resource::<WallClock>().now();
        world.entity_mut(player).insert(LastAvatarChange(now));
        unlock(world, player);
        let cooling = world.get::<ActiveTeam>(player).unwrap().current;

        assert_eq!(free, entity(&harness, AETHER));
        assert_eq!(cooling, entity(&harness, LUMINE));
        assert_eq!(preset_lead(&harness), Some(lumine));
    }

    #[derive(Component)]
    struct Fallen;

    #[test]
    fn a_way_out_of_the_lock_leads_with_the_former_lead_or_the_first_living_avatar() {
        let mut harness = Harness::spawned();
        let aether = born(&mut harness);
        let lumine = gain(&mut harness, LUMINE);
        let locked = gain(&mut harness, OTHER_AVATAR);
        harness.world.insert_resource(WorldAvatarView {
            life_state: Some(|world, avatar| world.get::<Fallen>(avatar).map(|_| LifeState::Dead)),
            ..WorldAvatarView::default()
        });

        let lead_after = |harness: &mut Harness, former: Guid| {
            set_first_team(harness, &[aether, lumine], former);
            let (world, player) = (&mut harness.world, harness.player);
            lock_guids(world, player, &[locked]).unwrap();
            assert!(unlock_to_former_lead(world, player));

            let team = world.get::<ActiveTeam>(player).unwrap();
            world.get::<ObjectGuid>(team.current).unwrap().0
        };

        assert_eq!(lead_after(&mut harness, lumine), lumine);
        let first = entity(&harness, AETHER);
        harness.world.entity_mut(first).insert(Fallen);
        assert_eq!(lead_after(&mut harness, lumine), lumine);
        assert_eq!(lead_after(&mut harness, aether), lumine);
    }

    #[test]
    fn removing_the_locked_trial_falls_back_to_the_selected_team() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let quest = TrialGrant::Quest {
            main: open_shen_types::MainQuestId(306),
            quest: open_shen_types::QuestId(30602),
        };

        let (world, player) = (&mut harness.world, harness.player);
        let trial = grant(world, player, TRIAL, quest, GrantMode::Compare)
            .unwrap()
            .unwrap();
        lock_guids(world, player, &[trial]).unwrap();

        avatar::trial::remove(world, player, TRIAL, DelNotify::Send);

        let aether = entity(&harness, AETHER);
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.avatars, [aether]);
        assert_eq!(active.current, aether);
        assert!(is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_locked_team_still_allows_switching() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let lumine = gain(&mut harness, LUMINE);
        let (world, player) = (&mut harness.world, harness.player);
        lock_avatar_ids(world, player, &[AETHER, LUMINE]).unwrap();
        harness.world.clear_trackers();

        let (world, player) = (&mut harness.world, harness.player);
        crate::team::change_avatar(world, player, lumine, |_| true).unwrap();

        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.current, entity(&harness, LUMINE));
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        assert_eq!(teams.current, TeamId::FIRST);
    }
}
