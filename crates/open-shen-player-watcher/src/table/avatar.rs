use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore};

use super::{Cx, crossed};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// Official `PlayerLevelWatcher`: p0 the adventure rank to reach.
pub(super) fn player_level(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::LevelUp { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn player_level_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = cx.world.get::<PlayerLevel>(cx.player)?.0;
    (cx.cur == 0 && level >= config.param(0)?).then_some(Step::Add(1))
}

/// Official `AvatarUpgradeWatcher`: p0 an avatar level; its refresh counts avatars at it.
pub(super) fn avatar_upgrade(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AvatarLevelUp { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn avatar_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = config.param(0)?;
    Some(Step::Max(count_avatars(cx, |core| core.level >= level)))
}

/// Official `AvatarPromoteWatcher`: p0 a promote level, the main character counted too.
pub(super) fn avatar_promote(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AvatarPromoted { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn avatar_promote_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let promote_level = config.param(0)?;
    let count = count_avatars(cx, |core| core.promote_level >= promote_level);
    Some(Step::Max(count))
}

/// Formal avatars only: the roster hides trial and other players' avatars.
fn count_avatars(cx: &Cx, holds: impl Fn(&AvatarCore) -> bool) -> u32 {
    let Some(mut query) = cx.world.try_query::<(Entity, &Avatar, &AvatarCore)>() else {
        return 0;
    };
    let mut count = 0;
    for (entity, avatar, core) in query.iter(cx.world) {
        let formal = avatar::by_id(cx.world, cx.player, avatar.avatar_id) == Some(entity);
        if formal && holds(core) {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;

    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Investigation, 1);

    #[test]
    fn player_level_steps_once_when_the_rank_is_crossed() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::PlayerLevel, ["8", "", "", "", ""], 1);
        harness.add(ID, &watcher);

        harness.level_up(1, 5);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.level_up(5, 9);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn player_level_refresh_finishes_a_watcher_added_above_the_rank() {
        let mut harness = Harness::new();
        harness.set_level(10);

        harness.add(
            ID,
            &config(WatcherTriggerType::PlayerLevel, ["8", "", "", "", ""], 1),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
