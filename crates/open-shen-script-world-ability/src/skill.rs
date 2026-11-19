use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_world_ability::set_allow_use_skill;
use open_shen_world_scene::scene::players_in_scene;
use tracing::debug;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "SetIsAllowUseSkill", set_is_allow_use_skill)
}

/// Official: every player of the frame's scene, and 0 even when none changed.
fn set_is_allow_use_skill(cx: &mut ScriptCx, allowed: u32) -> Result<i64, ScriptError> {
    let allowed = allowed != 0;
    for uid in players_in_scene(cx.world, cx.frame.scene) {
        let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        if !set_allow_use_skill(cx.world, player, allowed) {
            debug!("player {uid:?} already has is_allow_use_skill {allowed}");
        }
    }

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_proto::game::CanUseSkillNotify;
    use open_shen_world_ability::SkillLock;

    use crate::testing::{Harness, OWNER};

    fn allowed(harness: &Harness) -> bool {
        harness
            .world
            .get::<SkillLock>(harness.player())
            .copied()
            .unwrap_or_default()
            .allowed
    }

    #[test]
    fn the_skill_lock_reaches_only_players_in_the_frame_scene() {
        let mut harness = Harness::new("Record(context, ScriptLib.SetIsAllowUseSkill(context, 0))");
        assert_eq!(harness.call(), ["0"]);
        assert!(allowed(&harness));
        assert!(harness.sent::<CanUseSkillNotify>().is_empty());

        harness.enter_owner();
        assert_eq!(harness.call(), ["0"]);
        assert!(!allowed(&harness));
        let sent = harness.sent::<CanUseSkillNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert!(!sent[0].1.is_can_use_skill);
    }

    #[test]
    fn the_skill_lock_skips_a_player_standing_in_another_scene() {
        let mut harness = Harness::new("Record(context, ScriptLib.SetIsAllowUseSkill(context, 0))");
        let elsewhere = harness.other_scene();
        harness.enter_owner_in(elsewhere);

        assert_eq!(harness.call(), ["0"]);
        assert!(allowed(&harness));
        assert!(harness.sent::<CanUseSkillNotify>().is_empty());
    }

    #[test]
    fn locking_skills_twice_returns_0_and_sends_once() {
        let mut harness = Harness::new("Record(context, ScriptLib.SetIsAllowUseSkill(context, 0))");
        harness.enter_owner();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.sent::<CanUseSkillNotify>().len(), 1);
    }
}
