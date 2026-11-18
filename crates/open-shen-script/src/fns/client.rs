use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::DungeonShowReminderNotify;

use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "ShowReminder", show_reminder)
}

/// Official `Scene::notifyAllPlayer`.
fn show_reminder(cx: &mut ScriptCx, reminder_id: u32) -> Result<i64, ScriptError> {
    let notify = DungeonShowReminderNotify {
        reminder_id,
        ..DungeonShowReminderNotify::default()
    };
    let to = Recipient::Scene {
        scene: cx.frame.scene,
        except: None,
    };
    send(cx.world, to, notify);
    Ok(0)
}
