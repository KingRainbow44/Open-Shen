use open_shen_ecs::prelude::*;
use open_shen_proto::game::CanUseSkillNotify;

/// On the player, runtime only: official `PlayerAvatarComp` saves no flag, so a login allows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillLock {
    pub allowed: bool,
}

impl Default for SkillLock {
    fn default() -> Self {
        Self { allowed: true }
    }
}

/// Official `setIsAllowUseSkill`: false and nothing sent when the flag already matches.
pub fn set_allow_use_skill(world: &mut World, player: Entity, allowed: bool) -> bool {
    let current = world.get::<SkillLock>(player).copied().unwrap_or_default();
    if current.allowed == allowed {
        return false;
    }
    world.entity_mut(player).insert(SkillLock { allowed });

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = CanUseSkillNotify {
            is_can_use_skill: allowed,
            ..CanUseSkillNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, OWNER};

    #[test]
    fn a_new_player_is_allowed_to_use_skills() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        assert!(!set_allow_use_skill(&mut harness.world, player, true));
        assert!(harness.sent::<CanUseSkillNotify>().is_empty());
    }

    #[test]
    fn setting_the_same_skill_lock_value_sends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        assert!(set_allow_use_skill(&mut harness.world, player, false));
        assert!(!set_allow_use_skill(&mut harness.world, player, false));

        let sent = harness.sent::<CanUseSkillNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert!(!sent[0].1.is_can_use_skill);
    }
}
