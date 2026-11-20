//! The quest lock team, official `quest_lock_team_avatar_guid_vec_`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_types::{AvatarId, Guid};

use super::active::write_active;
use crate::avatar;
use crate::avatar::force::{ForceParams, weighted_force};

/// Unsaved, as official: a relog ends the lock.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct QuestTeamLock(pub(crate) Vec<Guid>);

/// Official `lockTeamAvatarByQuest`: each id's formal or stronger trial avatar, else the born one.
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

/// Official `setUpTrialAvatar*AndLockTeam`'s lock: exactly these avatars, the first leading.
pub fn lock_guids(world: &mut World, player: Entity, guids: &[Guid]) -> Result<(), Retcode> {
    let Some(&lead) = guids.first() else {
        return Err(Retcode::FAIL);
    };

    world
        .entity_mut(player)
        .insert(QuestTeamLock(guids.to_vec()));
    super::active::lead_with(world, player, lead);
    Ok(())
}

/// Official `unlockTeamAvatarByQuest`; false when no quest lock was held.
pub fn unlock(world: &mut World, player: Entity) -> bool {
    if world.entity_mut(player).take::<QuestTeamLock>().is_none() {
        return false;
    }

    write_active(world, player);
    true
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
pub(super) fn locked_guids(world: &World, player: Entity) -> Option<&[Guid]> {
    world
        .get::<QuestTeamLock>(player)
        .map(|lock| lock.0.as_slice())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::trial::{GrantMode, TrialGrant, grant};
    use crate::avatar::{AddNotify, ObtainOutcome, by_id, obtain};
    use crate::basic::testing::{AETHER, Harness, LUMINE, OTHER_AVATAR, TRIAL};
    use crate::team::tests::born;
    use crate::team::{TeamId, Teams, active_avatars};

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
