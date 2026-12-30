use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{AvatarId, Uid};
use open_shen_world_ability::{lend_ability, take_back_ability};
use open_shen_world_scene::enter::ScenePresence;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "LendAvatarAbility", lend)?;

    bind(lua, lib, "TakeBackAvatarAbility", take_back)
}

/// Lends one of the player's avatars an ability until it is taken back or the player leaves.
fn lend(
    cx: &mut ScriptCx,
    (uid, avatar_id, ability): (u32, u32, String),
) -> Result<i64, ScriptError> {
    let player = player_in_scene(cx, Uid(uid))?;
    if !lend_ability(cx.world, player, AvatarId(avatar_id), &ability) {
        return Err(ScriptError::BadArgument {
            name: "ability",
            message: format!("{ability} is not in the pack or already lent to avatar {avatar_id}"),
        });
    }

    Ok(0)
}

/// 0 even for an ability that isn't on loan.
fn take_back(
    cx: &mut ScriptCx,
    (uid, avatar_id, ability): (u32, u32, String),
) -> Result<i64, ScriptError> {
    let player = player_in_scene(cx, Uid(uid))?;
    take_back_ability(cx.world, player, AvatarId(avatar_id), &ability);

    Ok(0)
}

fn player_in_scene(cx: &ScriptCx, uid: Uid) -> Result<Entity, ScriptError> {
    let player = cx.world.resource::<PlayerIndex>().get(uid);

    player
        .filter(|player| {
            cx.world
                .get::<ScenePresence>(*player)
                .is_some_and(|presence| presence.scene == cx.frame.scene)
        })
        .ok_or(ScriptError::NoPlayer(uid))
}

#[cfg(test)]
mod tests {
    use crate::testing::{AVATAR, Harness, LOAN, OTHER_UID, OWNER};

    #[test]
    fn a_loan_is_made_and_ended_once_for_a_player_of_the_scene() {
        let (uid, avatar) = (OWNER.0, AVATAR.0);
        let mut harness = Harness::new(&format!(
            "for _, call in ipairs({{ 'LendAvatarAbility', 'TakeBackAvatarAbility' }}) do\n\
               Record(context, ScriptLib[call](context, {uid}, {avatar}, '{LOAN}'))\n\
               Record(context, ScriptLib[call](context, {uid}, {avatar}, '{LOAN}'))\n\
               Record(context, ScriptLib[call](context, {OTHER_UID}, {avatar}, '{LOAN}'))\n\
             end"
        ));

        assert_eq!(harness.call(), ["-1"; 6], "nobody is in the scene");
        let elsewhere = harness.other_scene();
        harness.enter_owner_in(elsewhere);
        assert_eq!(harness.call(), ["-1"; 6], "the player is in another scene");
        harness.enter_owner();
        assert_eq!(harness.call(), ["0", "-1", "-1", "0", "0", "-1"]);
    }
}
