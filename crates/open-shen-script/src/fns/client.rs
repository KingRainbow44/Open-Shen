use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, FromLua, Lua, Table};
use open_shen_proto::Packet;
use open_shen_proto::game::begin_camera_scene_look_notify::KeepRotType;
use open_shen_proto::game::begin_camera_scene_look_with_template_notify::FollowType;
use open_shen_proto::game::lua_set_option_notify::LuaOptionType;
use open_shen_proto::game::perform_operation_notify::OperateType;
use open_shen_proto::game::scene_player_sound_notify::PlaySoundType;
use open_shen_proto::game::{
    BeginCameraSceneLookNotify, BeginCameraSceneLookWithTemplateNotify, CloseCommonTipsNotify,
    CommonPlayerTipsNotify, CurveEnterType, DungeonShowReminderNotify, EnterLevelCurveMoveNotify,
    EnterOceanCurrentNotify, EnterRollerCoasterNotify, LuaEnvironmentEffectNotify,
    LuaSetOptionNotify, NormalUidOpNotify, PerformOperationNotify, ScenePlayerSoundNotify,
    ServerMessageNotify, ShowClientGuideNotify, ShowClientTutorialNotify, ShowCommonTipsNotify,
    ShowTemplateReminderNotify,
};
use open_shen_types::{ConfigId, Uid, Vec3};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::{GroupError, member};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::team::CurrentAvatar;
use tracing::debug;

use super::bad;
use crate::bind::bind;
use crate::bind::cx::ScriptCx;
use crate::error::ScriptError;

const PLAIN_CURVE: i64 = 0;
const ROLLER_COASTER: i64 = 1;
const OCEAN_CURRENT: i64 = 2;

/// The client's own, in m/s. It takes a 0 as is and the player hangs in the current.
const OCEAN_CURRENT_SPEED: f32 = 12.0;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    // The proto enum under its 3.4 names, not the base proto's `KEEP_ROT_TYPE_*`.
    let keep_rot_type = lua.create_table_from([
        ("KEEP_ROT_X", KeepRotType::X.0),
        ("KEEP_ROT_XY", KeepRotType::XY.0),
    ])?;
    lua.globals().raw_set("KeepRotType", keep_rot_type)?;

    bind(lua, lib, "ShowReminder", show_reminder)?;
    bind(lua, lib, "ShowReminderRadius", show_reminder_radius)?;
    bind(lua, lib, "ShowReminderByUid", show_reminder_by_uid)?;
    bind(lua, lib, "StopReminder", stop_reminder)?;
    bind(lua, lib, "SetLimitOptimization", set_limit_optimization)?;
    bind(lua, lib, "EnterCurve", enter_curve)?;
    bind(lua, lib, "sendShowCommonTipsToClient", show_common_tips)?;
    bind(lua, lib, "sendCloseCommonTipsToClient", close_common_tips)?;
    bind(lua, lib, "ShowClientGuide", show_client_guide)?;
    bind(lua, lib, "ShowClientTutorial", show_client_tutorial)?;
    bind(lua, lib, "ShowTemplateReminder", show_template_reminder)?;
    bind(
        lua,
        lib,
        "AssignPlayerShowTemplateReminder",
        assign_player_show_template_reminder,
    )?;
    bind(
        lua,
        lib,
        "RevokePlayerShowTemplateReminder",
        revoke_player_show_template_reminder,
    )?;
    bind(
        lua,
        lib,
        "AssignPlayerUidOpNotify",
        assign_player_uid_op_notify,
    )?;
    bind(
        lua,
        lib,
        "SendServerMessageByLuaKey",
        send_server_message_by_lua_key,
    )?;
    bind(lua, lib, "ScenePlaySound", scene_play_sound)?;
    bind(lua, lib, "ShowCommonPlayerTips", show_common_player_tips)?;
    bind(
        lua,
        lib,
        "NotifyAllPlayerPerformOperation",
        notify_all_player_perform_operation,
    )?;
    bind(
        lua,
        lib,
        "SetPlayerInteractOption",
        set_player_interact_option,
    )?;
    bind(
        lua,
        lib,
        "SetEnvironmentEffectState",
        set_environment_effect_state,
    )?;
    bind(lua, lib, "BeginCameraSceneLook", begin_camera_scene_look)?;
    bind(
        lua,
        lib,
        "BeginCameraSceneLookWithTemplate",
        begin_camera_scene_look_with_template,
    )
}

/// Sends to the scene's own player only.
///
/// With none online it is still 0.
fn show_common_tips(
    cx: &mut ScriptCx,
    (title, content, close_time): (String, String, u32),
) -> Result<i64, ScriptError> {
    let notify = ShowCommonTipsNotify {
        title,
        content,
        close_time,
        ..ShowCommonTipsNotify::default()
    };
    if let Some(owner) = owner(cx) {
        send(cx.world, Recipient::Player(owner), notify);
    }

    Ok(0)
}

fn close_common_tips(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    if let Some(owner) = owner(cx) {
        send(
            cx.world,
            Recipient::Player(owner),
            CloseCommonTipsNotify::default(),
        );
    }

    Ok(0)
}

fn show_client_guide(cx: &mut ScriptCx, guide_name: String) -> Result<i64, ScriptError> {
    let notify = ShowClientGuideNotify { guide_name, ..ShowClientGuideNotify::default() };
    send(cx.world, whole_scene(cx), notify);

    Ok(0)
}

/// An empty uid set means the owner, who must be online.
///
/// Listed uids outside the scene are skipped.
fn show_client_tutorial(
    cx: &mut ScriptCx,
    (tutorial_id, uids): (u32, BTreeSet<u32>),
) -> Result<i64, ScriptError> {
    let notify = ShowClientTutorialNotify { tutorial_id, ..ShowClientTutorialNotify::default() };
    if uids.is_empty() {
        let owner = owner(cx).ok_or(ScriptError::NoPlayer(cx.frame.owner_uid))?;
        send(cx.world, Recipient::Player(owner), notify);

        return Ok(0);
    }

    let scene = cx.frame.scene;
    let uids: Vec<Uid> = uids
        .into_iter()
        .map(Uid)
        .filter(|uid| in_scene(cx.world, scene, *uid))
        .collect();
    if !uids.is_empty() {
        send(cx.world, Recipient::Players(uids), notify);
    }

    Ok(0)
}

fn show_template_reminder(
    cx: &mut ScriptCx,
    (template_reminder_id, param_list): (u32, Vec<i32>),
) -> Result<i64, ScriptError> {
    let notify = ShowTemplateReminderNotify {
        template_reminder_id,
        param_list,
        ..ShowTemplateReminderNotify::default()
    };
    send(cx.world, whole_scene(cx), notify);

    Ok(0)
}

/// One send per `uid_vec` entry in the scene, duplicates too.
///
/// The rest are skipped.
fn assign_player_show_template_reminder(
    cx: &mut ScriptCx,
    (template_reminder_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let param_list = list(&params, "param_vec")?.unwrap_or_default();
    let param_uid_list = list(&params, "param_uid_vec")?.unwrap_or_default();
    let uids: Vec<u32> = list(&params, "uid_vec")?.ok_or(missing("uid_vec"))?;
    let is_need_cache = optional(&params, "is_need_cache").unwrap_or(false);
    let notify = ShowTemplateReminderNotify {
        template_reminder_id,
        param_list,
        param_uid_list,
        is_need_cache,
        ..ShowTemplateReminderNotify::default()
    };

    let scene = cx.frame.scene;
    for uid in uids.into_iter().map(Uid) {
        if in_scene(cx.world, scene, uid) {
            send(cx.world, Recipient::Player(uid), notify.clone());
        } else {
            debug!("template reminder {template_reminder_id}: player {uid} is not in the scene");
        }
    }

    Ok(0)
}

/// Reads the five keys at once.
///
/// Each listed uid in the scene gets it.
fn assign_player_uid_op_notify(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    cx.group()?;
    let listed = |key| list::<u32>(&params, key).map(Option::unwrap_or_default);
    let notify = NormalUidOpNotify {
        param_index: required(&params, "param_index")?,
        param_list: listed("param_list")?,
        param_uid_list: listed("param_uid_list")?,
        duration: required(&params, "duration")?,
        ..NormalUidOpNotify::default()
    };

    let targets = listed("target_uid_list")?;

    let scene = cx.frame.scene;
    for uid in targets.into_iter().map(Uid) {
        if in_scene(cx.world, scene, uid) {
            send(cx.world, Recipient::Player(uid), notify.clone());
        }
    }

    Ok(0)
}

/// Revokes the reminder: no `uid_vec` (every 7.2 call passes a bare list) reaches the whole scene.
fn revoke_player_show_template_reminder(
    cx: &mut ScriptCx,
    (template_reminder_id, params): (u32, Option<Table>),
) -> Result<i64, ScriptError> {
    let listed = params.and_then(|params| optional::<mlua::Value>(&params, "uid_vec"));
    let uids: Vec<u32> = match listed {
        Some(mlua::Value::Table(table)) => table
            .sequence_values()
            .collect::<mlua::Result<_>>()
            .map_err(|error| bad("uid_vec", &error))?,
        Some(_) => {
            return Err(ScriptError::BadArgument { name: "uid_vec", message: "not a list".into() });
        }
        None => Vec::new(),
    };

    let notify = ShowTemplateReminderNotify {
        template_reminder_id,
        is_revoke: true,
        ..ShowTemplateReminderNotify::default()
    };

    if uids.is_empty() {
        send(cx.world, whole_scene(cx), notify);
        return Ok(0);
    }

    let scene = cx.frame.scene;
    for uid in uids.into_iter().map(Uid) {
        if in_scene(cx.world, scene, uid) {
            send(cx.world, Recipient::Player(uid), notify.clone());
        } else {
            debug!(
                "template reminder {template_reminder_id} revoke: player {uid} is not in the scene"
            );
        }
    }

    Ok(0)
}

const MAX_SERVER_MESSAGE_UIDS: usize = 4;

/// A listed uid that is not in the frame's scene is skipped.
fn send_server_message_by_lua_key(
    cx: &mut ScriptCx,
    (key_name, uids): (String, BTreeSet<u32>),
) -> Result<i64, ScriptError> {
    if uids.len() > MAX_SERVER_MESSAGE_UIDS {
        debug!(
            "server message {key_name:?}: {} uids, at most four",
            uids.len()
        );
        return Ok(-1);
    }

    let data = &cx.world.resource::<GameData>().0;
    let Some(index) = data.scene().server_messages.by_lua_key(&key_name) else {
        debug!("server message: no lua key {key_name:?} in the server message excel");
        return Ok(-1);
    };

    let notify = ServerMessageNotify { index, ..ServerMessageNotify::default() };
    let scene = cx.frame.scene;
    for uid in uids.into_iter().map(Uid) {
        if in_scene(cx.world, scene, uid) {
            send(cx.world, Recipient::Player(uid), notify.clone());
        }
    }

    Ok(0)
}

/// A missing key or an element that is not a `T` is an error.
///
/// A non-table reads as `None`.
fn list<T: FromLua>(params: &Table, key: &'static str) -> Result<Option<Vec<T>>, ScriptError> {
    let Some(value) = optional::<mlua::Value>(params, key) else {
        return Err(missing(key));
    };
    let Some(table) = value.as_table() else {
        return Ok(None);
    };

    table
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map(Some)
        .map_err(|error| bad(key, &error))
}

/// Sends to the scene's own player only, and -1 while that player is offline.
fn show_common_player_tips(
    cx: &mut ScriptCx,
    (notify_type, text_map_id_list): (u32, Vec<String>),
) -> Result<i64, ScriptError> {
    let owner = owner(cx).ok_or(ScriptError::NoPlayer(cx.frame.owner_uid))?;
    let notify = CommonPlayerTipsNotify {
        notify_type,
        text_map_id_list,
        ..CommonPlayerTipsNotify::default()
    };
    send(cx.world, Recipient::Player(owner), notify);

    Ok(0)
}

/// Takes `(entity_id, operate_type, index, pos, rot)`.
///
/// Only `OPERATE_TYPE_EFFECT` is a valid type.
fn notify_all_player_perform_operation(
    cx: &mut ScriptCx,
    (entity_id, operate_type, index, pos, rot): (u32, i32, u32, Table, Table),
) -> Result<i64, ScriptError> {
    let operate_type = OperateType(operate_type);
    if operate_type.name().is_none() || operate_type == OperateType::NONE {
        return Err(out_of_range("operate_type", operate_type.0));
    }

    let pos = full_vector(&pos).ok_or(missing("pos"))?;
    let rot = full_vector(&rot).ok_or(missing("rot"))?;

    let notify = PerformOperationNotify {
        entity_id,
        operate_type,
        index,
        pos: Some(to_vector(pos)),
        rot: Some(to_vector(rot)),
        ..PerformOperationNotify::default()
    };

    send(cx.world, whole_scene(cx), notify);

    Ok(0)
}

fn set_player_interact_option(
    cx: &mut ScriptCx,
    lua_set_param: String,
) -> Result<i64, ScriptError> {
    let notify = LuaSetOptionNotify {
        lua_set_param,
        option_type: LuaOptionType::PLAYER_INPUT,
        ..LuaSetOptionNotify::default()
    };
    send(cx.world, whole_scene(cx), notify);

    Ok(0)
}

fn set_environment_effect_state(
    cx: &mut ScriptCx,
    (kind, effect_alias, float_param_list, int_param_list): (u32, String, Vec<f32>, Vec<i32>),
) -> Result<i64, ScriptError> {
    let notify = LuaEnvironmentEffectNotify {
        r#type: kind,
        effect_alias,
        float_param_list,
        int_param_list,
        ..LuaEnvironmentEffectNotify::default()
    };
    send(cx.world, whole_scene(cx), notify);

    Ok(0)
}

/// Takes `{play_pos, sound_name, play_type, is_broadcast}`, all required.
fn scene_play_sound(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let play_pos = vector(&params, "play_pos").ok_or(missing("play_pos"))?;
    let sound_name: String = required(&params, "sound_name")?;
    let play_type: i32 = required(&params, "play_type")?;
    let broadcast: bool = required(&params, "is_broadcast")?;
    let notify = ScenePlayerSoundNotify {
        sound_name,
        play_pos: Some(to_vector(play_pos)),
        play_type: PlaySoundType(play_type),
        ..ScenePlayerSoundNotify::default()
    };

    deliver(cx.world, NotifyTo::new(cx, broadcast), notify.into());

    Ok(0)
}

/// Reads `look_pos` only when `look_configid` is absent.
///
/// A found gadget wins over it.
fn begin_camera_scene_look(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id: Option<u32> = optional(&params, "look_configid");
    let look_pos = match config_id {
        Some(_) => Vec3::ZERO,
        None => vector(&params, "look_pos").ok_or(missing("look_pos"))?,
    };

    let (look_pos, entity_id) = look_at(cx, config_id.unwrap_or(0), look_pos);
    let duration: f32 = required(&params, "duration")?;
    let is_force: bool = required(&params, "is_force")?;
    let broadcast: bool = required(&params, "is_broadcast")?;
    let keep_rot_type = KeepRotType(optional(&params, "keep_rot_type").unwrap_or(0));
    if keep_rot_type.name().is_none() {
        return Err(out_of_range("keep_rot_type", keep_rot_type.0));
    }

    let flag = |key| optional(&params, key).unwrap_or(false);
    let float = |key| optional(&params, key).unwrap_or(0.0);
    let uint = |key| optional(&params, key).unwrap_or(0);
    let notify = BeginCameraSceneLookNotify {
        look_pos: Some(to_vector(look_pos)),
        duration,
        is_force,
        is_recover_keep_current: optional(&params, "is_recover_keep_current").unwrap_or(true),
        is_allow_input: flag("is_allow_input"),
        is_set_follow_pos: flag("is_set_follow_pos"),
        follow_pos: Some(to_vector(
            vector(&params, "follow_pos").unwrap_or(Vec3::ZERO),
        )),
        is_force_walk: flag("is_force_walk"),
        is_change_play_mode: flag("is_change_play_mode"),
        screen_x: float("screen_x"),
        screen_y: float("screen_y"),
        is_set_screen_xy: flag("is_set_screenXY"),
        other_params: optional(&params, "other_params").unwrap_or_default(),
        keep_rot_type,
        custom_radius: float("custom_radius"),
        entity_id,
        is_abs_follow_pos: flag("is_abs_follow_pos"),
        disable_protect: uint("disable_protect"),
        blend_type: uint("blend_type"),
        blend_duration: float("blend_duration"),
        ..BeginCameraSceneLookNotify::default()
    };

    let delay = uint("delay");

    look(cx, NotifyTo::new(cx, broadcast), notify.into(), delay)
}

/// The 7.2 client takes the camera template's own timing for a negative value.
///
/// 0 means instant.
const FROM_TEMPLATE: f32 = -1.0;

/// Unlike the plain look, both `look_configid` and `look_pos` are read.
fn begin_camera_scene_look_with_template(
    cx: &mut ScriptCx,
    (template_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let config_id: Option<u32> = optional(&params, "look_configid");
    let look_pos = vector(&params, "look_pos");
    if config_id.is_none() && look_pos.is_none() {
        return Err(missing("look_pos"));
    }

    let (look_pos, entity_id) = look_at(cx, config_id.unwrap_or(0), look_pos.unwrap_or(Vec3::ZERO));
    let broadcast: bool = required(&params, "is_broadcast")?;
    let follow_type = FollowType(optional(&params, "follow_type").unwrap_or(0));
    if follow_type.name().is_none() {
        return Err(out_of_range("follow_type", follow_type.0));
    }

    let notify = BeginCameraSceneLookWithTemplateNotify {
        template_id,
        look_pos: Some(to_vector(look_pos)),
        follow_pos: Some(to_vector(
            vector(&params, "follow_pos").unwrap_or(Vec3::ZERO),
        )),
        follow_type,
        other_params: optional(&params, "other_params").unwrap_or_default(),
        entity_id,
        duration: FROM_TEMPLATE,
        blend_duration: FROM_TEMPLATE,
        exit_duration: FROM_TEMPLATE,
        ..BeginCameraSceneLookWithTemplateNotify::default()
    };

    let delay = optional(&params, "delay").unwrap_or(0);

    look(cx, NotifyTo::new(cx, broadcast), notify.into(), delay)
}

/// A gadget of the frame's group by config id: its entity id, and the position zeroed.
fn look_at(cx: &ScriptCx, config_id: u32, look_pos: Vec3) -> (Vec3, u32) {
    if config_id == 0 {
        return (look_pos, 0);
    }

    let gadget = cx
        .group()
        .ok()
        .and_then(|group| member(cx.world, group, MemberKind::Gadget, ConfigId(config_id)))
        .and_then(|gadget| cx.entity_id(gadget));
    match gadget {
        Some(id) => (Vec3::ZERO, id.raw()),
        None => {
            debug!(
                "camera look: no gadget {config_id} in group {}",
                cx.frame.group_id
            );
            (look_pos, 0)
        }
    }
}

/// A `delay` in whole seconds waits on the scene's clock.
///
/// A scene holds one such look.
fn look(cx: &mut ScriptCx, to: NotifyTo, packet: Packet, delay: u32) -> Result<i64, ScriptError> {
    if delay == 0 {
        deliver(cx.world, to, packet);
        return Ok(0);
    }

    let scene = cx.frame.scene;
    if cx.world.get::<PendingCameraLook>(scene).is_some() {
        return Err(ScriptError::BadArgument {
            name: "delay",
            message: "a delayed camera look is already waiting".into(),
        });
    }

    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: Duration::from_secs(delay.into()),
        repeat: Repeat::Once,
        owner: scene,
        callback: fire_camera_look,
        payload: 0,
    };

    schedule(cx.world, spec).map_err(GroupError::from)?;
    cx.world
        .entity_mut(scene)
        .insert(PendingCameraLook { to, packet });

    Ok(0)
}

fn fire_camera_look(world: &mut World, fired: Fired) {
    let pending = world
        .get_entity_mut(fired.owner)
        .ok()
        .and_then(|mut scene| scene.take::<PendingCameraLook>());
    if let Some(PendingCameraLook { to, packet }) = pending {
        deliver(world, to, packet);
    }
}

/// The camera look timer, holding what goes out when it fires.
#[derive(Component, Debug)]
struct PendingCameraLook {
    to: NotifyTo,
    packet: Packet,
}

/// Who a script notify goes to, resolved when it is sent.
#[derive(Clone, Copy, Debug)]
struct NotifyTo {
    scene: Entity,
    broadcast: bool,
    uid: Option<Uid>,
    host: Uid,
}

impl NotifyTo {
    fn new(cx: &ScriptCx, broadcast: bool) -> Self {
        Self {
            scene: cx.frame.scene,
            broadcast,
            uid: cx.frame.uid,
            host: cx.frame.owner_uid,
        }
    }

    /// The frame's player, else the host, while in the scene.
    fn resolve(self, world: &World) -> Option<Recipient> {
        if self.broadcast {
            return Some(Recipient::Scene { scene: self.scene, except: None });
        }
        let uid = self.uid.unwrap_or(self.host);

        in_scene(world, self.scene, uid).then_some(Recipient::Player(uid))
    }
}

fn deliver(world: &mut World, to: NotifyTo, packet: Packet) {
    match to.resolve(world) {
        Some(recipient) => world
            .resource_mut::<Outbox>()
            .send_packet(recipient, packet),
        None => debug!("script notify has no player in the scene: {to:?}"),
    }
}

fn whole_scene(cx: &ScriptCx) -> Recipient {
    Recipient::Scene { scene: cx.frame.scene, except: None }
}

/// The world owner, while online.
fn owner(cx: &ScriptCx) -> Option<Uid> {
    let uid = cx.frame.owner_uid;
    cx.world.resource::<PlayerIndex>().get(uid).map(|_| uid)
}

fn in_scene(world: &World, scene: Entity, uid: Uid) -> bool {
    world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| world.get::<ScenePresence>(player))
        .is_some_and(|presence| presence.scene == scene)
}

/// `{x, y, z}` with every axis.
///
/// Anything less reads as absent.
fn vector(params: &Table, key: &str) -> Option<Vec3> {
    full_vector(&params.get(key).ok()?)
}

fn full_vector(table: &Table) -> Option<Vec3> {
    let axis = |name: &str| table.get::<Option<f32>>(name).ok().flatten();
    Some(Vec3::new(axis("x")?, axis("y")?, axis("z")?))
}

fn required<T: FromLua>(params: &Table, key: &'static str) -> Result<T, ScriptError> {
    let value: Option<T> = params.get(key).map_err(|error| bad(key, &error))?;
    value.ok_or(missing(key))
}

/// An optional key that fails to read keeps its default.
fn optional<T: FromLua>(params: &Table, key: &str) -> Option<T> {
    params.get::<Option<T>>(key).ok().flatten()
}

fn missing(name: &'static str) -> ScriptError {
    ScriptError::BadArgument { name, message: "missing".into() }
}

fn out_of_range(name: &'static str, value: i32) -> ScriptError {
    ScriptError::BadArgument { name, message: format!("{value} is out of range") }
}

/// Notifies every scene player.
///
/// The id wraps as an unsigned int.
fn show_reminder(cx: &mut ScriptCx, reminder_id: i64) -> Result<i64, ScriptError> {
    let notify = DungeonShowReminderNotify {
        reminder_id: reminder_id as u32,
        ..DungeonShowReminderNotify::default()
    };
    let to = Recipient::Scene { scene: cx.frame.scene, except: None };
    send(cx.world, to, notify);

    Ok(0)
}

/// Answers -1 only for a uid list that does not read.
///
/// Uids outside the scene are skipped.
fn show_reminder_by_uid(
    cx: &mut ScriptCx,
    (uids, reminder_id): (BTreeSet<u32>, u32),
) -> Result<i64, ScriptError> {
    let scene = cx.frame.scene;
    let (here, away): (Vec<Uid>, Vec<Uid>) = uids
        .into_iter()
        .map(Uid)
        .partition(|uid| in_scene(cx.world, scene, *uid));
    if !away.is_empty() {
        debug!("reminder {reminder_id} skips {away:?}, not in the scene");
    }

    if !here.is_empty() {
        let notify = DungeonShowReminderNotify {
            reminder_id,
            ..DungeonShowReminderNotify::default()
        };
        send(cx.world, Recipient::Players(here), notify);
    }

    Ok(0)
}

/// Returns 0 and sends nowhere: the 7.2 client's 4838 handler shows a reminder, never stops one.
fn stop_reminder(_: &mut ScriptCx, _reminder_id: u32) -> Result<i64, ScriptError> {
    Ok(0)
}

/// Answers -1 for a uid not in the scene, else 0.
///
/// 7.2 has no `SetLimitOptimizationNotify`.
fn set_limit_optimization(
    cx: &mut ScriptCx,
    (uid, _is_active): (u32, bool),
) -> Result<i64, ScriptError> {
    let here = in_scene(cx.world, cx.frame.scene, Uid(uid));
    Ok(if here { 0 } else { -1 })
}

/// Uid, curve, point, kind, on a vehicle, speed and template.
type CurveArgs = (
    u32,
    u32,
    u32,
    Option<i64>,
    Option<bool>,
    Option<f32>,
    Option<u32>,
);

/// Puts the player on a curve of the client's level data.
///
/// -1 for a uid not in the scene. An unset `kind` is an ocean current; only a plain curve
/// takes the vehicle under the avatar with `on_vehicle`, and only with a speed and a template.
fn enter_curve(
    cx: &mut ScriptCx,
    (uid, curve_id, point_id, kind, on_vehicle, speed, template_id): CurveArgs,
) -> Result<i64, ScriptError> {
    if !in_scene(cx.world, cx.frame.scene, Uid(uid)) {
        return Ok(-1);
    }

    // The client takes each kind through its own message.
    let to = Recipient::Player(Uid(uid));
    match kind {
        None | Some(OCEAN_CURRENT) => {
            let notify = EnterOceanCurrentNotify {
                curve_id,
                point_id,
                speed: speed.unwrap_or(OCEAN_CURRENT_SPEED),
                r#type: CurveEnterType::OCEAN_CURRENT,
                ..EnterOceanCurrentNotify::default()
            };
            send(cx.world, to, notify);
        }
        Some(ROLLER_COASTER) => {
            let notify = EnterRollerCoasterNotify {
                curve_id,
                point_id,
                ..EnterRollerCoasterNotify::default()
            };
            send(cx.world, to, notify);
        }
        Some(PLAIN_CURVE) => {
            let is_vehicle = on_vehicle.unwrap_or_default();
            let speed = speed.unwrap_or_default();
            let template_id = template_id.unwrap_or_default();
            // The client stops at 0 where a curve has no speed of its own.
            if is_vehicle && speed <= 0.0 {
                return Err(ScriptError::BadArgument { name: "speed", message: speed.to_string() });
            }
            // Only the template lets a rider off before the end.
            if is_vehicle && template_id == 0 {
                return Err(ScriptError::BadArgument { name: "template_id", message: "0".into() });
            }

            let notify = EnterLevelCurveMoveNotify {
                curve_id,
                point_id,
                speed,
                template_id,
                is_vehicle,
                ..EnterLevelCurveMoveNotify::default()
            };
            send(cx.world, to, notify);
        }
        Some(other) => {
            return Err(ScriptError::BadArgument { name: "kind", message: other.to_string() });
        }
    }

    Ok(0)
}

/// `(reminder_id, {x, y, z}, radius)`: players whose current avatar is closer than `radius`.
fn show_reminder_radius(
    cx: &mut ScriptCx,
    (reminder_id, center, radius): (i64, Table, u32),
) -> Result<i64, ScriptError> {
    if radius == 0 {
        return Err(ScriptError::BadArgument { name: "radius", message: "0".into() });
    }

    let axis = |name: &'static str| -> Result<f32, ScriptError> {
        let value: Option<f32> = center.get(name).map_err(|error| bad("center", &error))?;
        value.ok_or_else(|| ScriptError::BadArgument {
            name: "center",
            message: format!("no {name}"),
        })
    };

    let center = Vec3::new(axis("x")?, axis("y")?, axis("z")?);
    let uids = players_within(cx.world, cx.frame.scene, center, radius as f32);
    if !uids.is_empty() {
        let notify = DungeonShowReminderNotify {
            reminder_id: reminder_id as u32,
            ..DungeonShowReminderNotify::default()
        };
        send(cx.world, Recipient::Players(uids), notify);
    }

    Ok(0)
}

fn players_within(world: &World, scene: Entity, center: Vec3, radius: f32) -> Vec<Uid> {
    let Some(mut avatars) = world.try_query_filtered::<(Entity, &Transform), With<CurrentAvatar>>()
    else {
        return Vec::new();
    };
    let mut uids: Vec<Uid> = avatars
        .iter(world)
        .filter(|(_, transform)| transform.pos.distance(center) < radius)
        .filter_map(|(avatar, _)| owner_of(world, avatar))
        .filter(|(player, _)| {
            world
                .get::<ScenePresence>(*player)
                .is_some_and(|presence| presence.scene == scene)
        })
        .map(|(_, uid)| uid)
        .collect();
    uids.sort();

    uids
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::*;
    use open_shen_proto::Packet;
    use open_shen_proto::game::begin_camera_scene_look_notify::KeepRotType;
    use open_shen_proto::game::begin_camera_scene_look_with_template_notify::FollowType;
    use open_shen_proto::game::lua_set_option_notify::LuaOptionType;
    use open_shen_proto::game::perform_operation_notify::OperateType;
    use open_shen_proto::game::scene_player_sound_notify::PlaySoundType;
    use open_shen_proto::game::{
        BeginCameraSceneLookNotify, BeginCameraSceneLookWithTemplateNotify, CloseCommonTipsNotify,
        CommonPlayerTipsNotify, CurveEnterType, DungeonShowReminderNotify,
        EnterLevelCurveMoveNotify, EnterOceanCurrentNotify, EnterRollerCoasterNotify,
        LuaEnvironmentEffectNotify, LuaSetOptionNotify, NormalUidOpNotify, PerformOperationNotify,
        ScenePlayerSoundNotify, ServerMessageNotify, ShowClientGuideNotify,
        ShowClientTutorialNotify, ShowCommonTipsNotify, ShowTemplateReminderNotify,
    };
    use open_shen_resources::{SceneTables, ServerMessageRow, ServerMessages};
    use open_shen_types::{ConfigId, Uid, Vec3};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::team::CurrentAvatar;

    use crate::testing::{Harness, OWNER, group_script};

    const AVATAR: Vec3 = Vec3::new(100.0, 0.0, 100.0);

    /// Owner, a sceneless player and an other-scene player at `AVATAR`.
    ///
    /// Log and who got the id.
    fn reminders(call: &str, reminder_id: u32) -> (Vec<String>, Vec<Recipient>) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let elsewhere = harness.world.spawn_empty().id();
        let mut presence = *harness.world.get::<ScenePresence>(owner).unwrap();
        presence.scene = elsewhere;
        let away = harness.world.spawn((PlayerUid(Uid(2)), presence)).id();
        let outside = harness.world.spawn(PlayerUid(Uid(3))).id();
        let transform = Transform { pos: AVATAR, rot: Vec3::ZERO };
        for player in [owner, away, outside] {
            harness
                .world
                .spawn((CurrentAvatar, transform, ChildOf(player)));
        }

        harness.world.resource_mut::<Outbox>().take();
        harness.notify(group);
        let reminder = DungeonShowReminderNotify {
            reminder_id,
            ..DungeonShowReminderNotify::default()
        };

        let packet = reminder.into();
        let sent = harness.world.resource_mut::<Outbox>().take();
        let to = sent
            .into_iter()
            .filter(|outbound| outbound.packet == packet)
            .map(|outbound| outbound.to)
            .collect();

        (harness.log(), to)
    }

    const GADGET: &str = "\
gadgets = { { config_id = 5, gadget_id = 5, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
";

    /// Owner in the scene, a guest `Uid(2)` in it and `Uid(3)` elsewhere.
    ///
    /// Log and what went out.
    fn sent(call: &str) -> (Harness, Vec<String>, Vec<(Recipient, Packet)>) {
        let mut harness = with_gadget(call);
        let sent = notify(&mut harness);
        let log = harness.log();

        (harness, log, sent)
    }

    fn with_gadget(call: &str) -> Harness {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("{GADGET}function action_call(context, evt)\n{call}\nend"),
        )
        .replace("{ triggers = {", "{ gadgets = { 5 }, triggers = {");
        let mut harness = Harness::new(&[(7, &script)]);
        harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let presence = *harness.world.get::<ScenePresence>(owner).unwrap();
        harness.world.spawn((PlayerUid(GUEST), presence));
        let elsewhere = ScenePresence {
            scene: harness.world.spawn_empty().id(),
            ..presence
        };

        harness.world.spawn((PlayerUid(AWAY), elsewhere));

        harness
    }

    fn notify(harness: &mut Harness) -> Vec<(Recipient, Packet)> {
        harness.world.resource_mut::<Outbox>().take();
        let group = harness.group(7);
        harness.notify(group);

        taken(harness)
    }

    fn taken(harness: &mut Harness) -> Vec<(Recipient, Packet)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .map(|outbound| (outbound.to, outbound.packet))
            .collect()
    }

    const GUEST: Uid = Uid(2);
    const AWAY: Uid = Uid(3);

    fn to_owner(packet: impl Into<Packet>) -> (Recipient, Packet) {
        outbound(Recipient::Player(OWNER), packet)
    }

    fn outbound(to: Recipient, packet: impl Into<Packet>) -> (Recipient, Packet) {
        (to, packet.into())
    }

    #[test]
    fn the_common_tips_go_to_the_owner_only() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.sendShowCommonTipsToClient(context, \"t\", \"c\", 3))\n\
             Record(context, ScriptLib.sendCloseCommonTipsToClient(context))",
        );
        let tips = ShowCommonTipsNotify {
            title: "t".into(),
            content: "c".into(),
            close_time: 3,
            ..ShowCommonTipsNotify::default()
        };
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(
            sent,
            [to_owner(tips), to_owner(CloseCommonTipsNotify::default())]
        );
    }

    #[test]
    fn a_tutorial_without_uids_goes_to_the_owner_and_with_uids_to_each_in_the_scene() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.ShowClientTutorial(context, 1187, {}))\n\
             Record(context, ScriptLib.ShowClientTutorial(context, 1188, { 2, 3, 2 }))",
        );
        let tutorial = |tutorial_id| ShowClientTutorialNotify {
            tutorial_id,
            ..ShowClientTutorialNotify::default()
        };
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(
            sent,
            [
                to_owner(tutorial(1187)),
                outbound(Recipient::Players(vec![GUEST]), tutorial(1188)),
            ]
        );
    }

    #[test]
    fn a_reminder_by_uid_goes_to_each_listed_uid_in_the_scene() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.ShowReminderByUid(context, { 3, 2, 1, 2 }, 400046))\n\
             Record(context, ScriptLib.ShowReminderByUid(context, { 3 }, 400047))\n\
             Record(context, ScriptLib.ShowReminderByUid(context, 1, 400048))\n\
             Record(context, ScriptLib.ShowReminderByUid(context, { \"a\" }, 400049))",
        );

        assert_eq!(log, ["7 0", "7 0", "7 -1", "7 -1"]);
        let reminder = DungeonShowReminderNotify {
            reminder_id: 400046,
            ..DungeonShowReminderNotify::default()
        };

        let both = Recipient::Players(vec![OWNER, GUEST]);
        assert_eq!(sent, [outbound(both, reminder)]);
    }

    #[test]
    fn the_guide_and_a_template_reminder_go_to_the_whole_scene() {
        let (harness, log, sent) = sent(
            "Record(context, ScriptLib.ShowClientGuide(context, \"GuideAvatarFlyInWind\"))\n\
             Record(context, ScriptLib.ShowTemplateReminder(context, 115, { 4, -5 }))",
        );
        let scene = Recipient::Scene { scene: harness.scene, except: None };
        let guide = ShowClientGuideNotify {
            guide_name: "GuideAvatarFlyInWind".into(),
            ..ShowClientGuideNotify::default()
        };

        let reminder = ShowTemplateReminderNotify {
            template_reminder_id: 115,
            param_list: vec![4, -5],
            ..ShowTemplateReminderNotify::default()
        };

        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(
            sent,
            [outbound(scene.clone(), guide), outbound(scene, reminder)]
        );
    }

    #[test]
    fn an_assigned_template_reminder_goes_to_each_listed_uid_in_the_scene() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 212, \
             { is_need_cache = true, param_vec = { 4, -5 }, param_uid_vec = { 9 }, \
             uid_vec = { 2, 3, 1 } }))",
        );
        let reminder = ShowTemplateReminderNotify {
            template_reminder_id: 212,
            param_list: vec![4, -5],
            param_uid_list: vec![9],
            is_need_cache: true,
            ..ShowTemplateReminderNotify::default()
        };
        assert_eq!(log, ["7 0"]);
        assert_eq!(
            sent,
            [
                outbound(Recipient::Player(GUEST), reminder.clone()),
                to_owner(reminder),
            ]
        );
    }

    #[test]
    fn an_assigned_template_reminder_needs_its_three_lists_and_whole_uids() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_uid_vec = {}, uid_vec = { 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_vec = {}, uid_vec = { 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_vec = {}, param_uid_vec = {} }))\n\
             Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_vec = {}, param_uid_vec = {}, uid_vec = { \"x\" } }))\n\
             Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_vec = { \"x\" }, param_uid_vec = {}, uid_vec = { 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerShowTemplateReminder(context, 191, \
             { param_vec = {}, param_uid_vec = 5, uid_vec = { 1 } }))",
        );
        let reminder = ShowTemplateReminderNotify {
            template_reminder_id: 191,
            ..ShowTemplateReminderNotify::default()
        };
        assert_eq!(log, ["7 -1", "7 -1", "7 -1", "7 -1", "7 -1", "7 0"]);
        assert_eq!(sent, [to_owner(reminder)]);
    }

    #[test]
    fn a_uid_op_notify_goes_to_each_target_in_the_scene_and_needs_all_five_keys() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.AssignPlayerUidOpNotify(context, { param_index = 11, \
             param_list = { 4 }, param_uid_list = { 2, 1 }, duration = 3, \
             target_uid_list = { 3, 2, 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerUidOpNotify(context, { param_index = 12, \
             param_list = {}, param_uid_list = {}, target_uid_list = { 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerUidOpNotify(context, { param_list = {}, \
             param_uid_list = {}, duration = 3, target_uid_list = { 1 } }))\n\
             Record(context, ScriptLib.AssignPlayerUidOpNotify(context, { param_index = 12, \
             param_list = {}, param_uid_list = {}, duration = 3 }))\n\
             Record(context, ScriptLib.AssignPlayerUidOpNotify(context, { param_index = 12, \
             param_list = { \"x\" }, param_uid_list = {}, duration = 3, target_uid_list = { 1 } }))",
        );
        let notify = NormalUidOpNotify {
            param_index: 11,
            param_list: vec![4],
            param_uid_list: vec![2, 1],
            duration: 3,
            ..NormalUidOpNotify::default()
        };
        assert_eq!(log, ["7 0", "7 -1", "7 -1", "7 -1", "7 -1"]);
        assert_eq!(
            sent,
            [
                outbound(Recipient::Player(GUEST), notify.clone()),
                to_owner(notify),
            ]
        );
    }

    #[test]
    fn revoke_template_reminder_goes_to_the_scene_or_the_listed_uids() {
        let (harness, log, sent) = sent(
            "Record(context, ScriptLib.RevokePlayerShowTemplateReminder(context, 214, { 1 }))\n\
             Record(context, ScriptLib.RevokePlayerShowTemplateReminder(context, 204, {}))\n\
             Record(context, ScriptLib.RevokePlayerShowTemplateReminder(context, 212, \
             { uid_vec = { 3, 2 } }))\n\
             Record(context, ScriptLib.RevokePlayerShowTemplateReminder(context, 199, \
             { uid_vec = { \"x\" } }))\n\
             Record(context, ScriptLib.RevokePlayerShowTemplateReminder(context, 199, \
             { uid_vec = 5 }))",
        );
        let scene = Recipient::Scene { scene: harness.scene, except: None };
        let revoke = |template_reminder_id| ShowTemplateReminderNotify {
            template_reminder_id,
            is_revoke: true,
            ..ShowTemplateReminderNotify::default()
        };

        assert_eq!(log, ["7 0", "7 0", "7 0", "7 -1", "7 -1"]);
        assert_eq!(
            sent,
            [
                outbound(scene.clone(), revoke(214)),
                outbound(scene, revoke(204)),
                outbound(Recipient::Player(GUEST), revoke(212)),
            ]
        );
    }

    #[test]
    fn stop_reminder_is_0_and_sends_nothing() {
        let (_, log, sent) = sent("Record(context, ScriptLib.StopReminder(context, 400046))");
        assert_eq!(log, ["7 0"]);
        assert_eq!(sent, []);
    }

    #[test]
    fn set_limit_optimization_is_minus_1_for_a_uid_outside_the_scene_and_sends_nothing() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.SetLimitOptimization(context, 1, true))\n\
             Record(context, ScriptLib.SetLimitOptimization(context, 2, false))\n\
             Record(context, ScriptLib.SetLimitOptimization(context, 3, true))\n\
             Record(context, ScriptLib.SetLimitOptimization(context, 9, true))",
        );
        assert_eq!(log, ["7 0", "7 0", "7 -1", "7 -1"]);
        assert_eq!(sent, []);
    }

    #[test]
    fn enter_curve_sends_each_kind_its_own_message() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.EnterCurve(context, 1, 50101001, 3, OceanCurrent))\n\
             Record(context, ScriptLib.EnterCurve(context, 1, 10005, 0, CurveKind.OceanCurrent, false, 40))\n\
             Record(context, ScriptLib.EnterCurve(context, 1, 7, 1, CurveKind.RollerCoaster))\n\
             Record(context, ScriptLib.EnterCurve(context, 1, 8, 2, CurveKind.defaultCurveKind, true, 9, 5202))",
        );
        assert_eq!(log, ["7 0"; 4]);

        let current = |curve_id, point_id, speed| EnterOceanCurrentNotify {
            curve_id,
            point_id,
            speed,
            r#type: CurveEnterType::OCEAN_CURRENT,
            ..EnterOceanCurrentNotify::default()
        };
        let coaster = EnterRollerCoasterNotify {
            curve_id: 7,
            point_id: 1,
            ..EnterRollerCoasterNotify::default()
        };
        let curve = EnterLevelCurveMoveNotify {
            curve_id: 8,
            point_id: 2,
            speed: 9.0,
            template_id: 5202,
            is_vehicle: true,
            ..EnterLevelCurveMoveNotify::default()
        };
        assert_eq!(
            sent,
            [
                to_owner(current(50101001, 3, 12.0)),
                to_owner(current(10005, 0, 40.0)),
                to_owner(coaster),
                to_owner(curve),
            ]
        );
    }

    #[test]
    fn a_vehicle_enters_no_curve_it_would_be_stuck_on() {
        let (_, _, sent) = sent(
            "pcall(ScriptLib.EnterCurve, context, 1, 8, 0, CurveKind.defaultCurveKind, true)\n\
             pcall(ScriptLib.EnterCurve, context, 1, 8, 0, CurveKind.defaultCurveKind, true, 0, 5202)\n\
             pcall(ScriptLib.EnterCurve, context, 1, 8, 0, CurveKind.defaultCurveKind, true, 9)\n\
             ScriptLib.EnterCurve(context, 1, 8, 0, CurveKind.defaultCurveKind)",
        );

        let on_foot = EnterLevelCurveMoveNotify {
            curve_id: 8,
            ..EnterLevelCurveMoveNotify::default()
        };
        assert_eq!(sent, [to_owner(on_foot)]);
    }

    #[test]
    fn enter_curve_is_minus_1_for_a_uid_outside_the_scene_and_sends_nothing() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.EnterCurve(context, 3, 50101001, 0, OceanCurrent))\n\
             Record(context, ScriptLib.EnterCurve(context, 9, 50101001, 0, OceanCurrent))",
        );
        assert_eq!(log, ["7 -1", "7 -1"]);
        assert_eq!(sent, []);
    }

    #[test]
    fn a_server_message_by_lua_key_goes_to_the_listed_uids_in_the_scene() {
        let mut harness = with_gadget(
            "Record(context, ScriptLib.SendServerMessageByLuaKey(context, \
             \"HOMEOWRLD_DUPLICATE_GALLERY\", { 3, 2, 1, 2 }))",
        );
        harness.set_scene_tables(server_messages());
        let sent = notify(&mut harness);
        let message = ServerMessageNotify { index: 9, ..ServerMessageNotify::default() };
        assert_eq!(harness.log(), ["7 0"]);
        assert_eq!(
            sent,
            [
                to_owner(message.clone()),
                outbound(Recipient::Player(GUEST), message),
            ]
        );
    }

    #[test]
    fn a_server_message_by_lua_key_is_minus_1_for_an_unknown_key_or_over_four_uids() {
        let mut harness = with_gadget(
            "Record(context, ScriptLib.SendServerMessageByLuaKey(context, \"NO_SUCH_KEY\", { 1 }))\n\
             Record(context, ScriptLib.SendServerMessageByLuaKey(context, \
             \"HOMEOWRLD_DUPLICATE_GALLERY\", { 1, 2, 3, 4, 5 }))",
        );
        harness.set_scene_tables(server_messages());
        let sent = notify(&mut harness);
        assert_eq!(harness.log(), ["7 -1", "7 -1"]);
        assert_eq!(sent, []);
    }

    fn server_messages() -> SceneTables {
        let row = ServerMessageRow {
            id: 9,
            lua_keys: vec!["HOMEOWRLD_DUPLICATE_GALLERY".to_owned()],
        };
        SceneTables {
            server_messages: ServerMessages::from_rows("ServerMessage", &[row]).unwrap(),
            ..SceneTables::default()
        }
    }

    #[test]
    fn common_player_tips_go_to_the_owner_with_their_text_map_ids() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.ShowCommonPlayerTips(context, 1, { \"TITLE\", \"DESC\" }))",
        );
        let tips = CommonPlayerTipsNotify {
            notify_type: 1,
            text_map_id_list: vec!["TITLE".into(), "DESC".into()],
            ..CommonPlayerTipsNotify::default()
        };
        assert_eq!(log, ["7 0"]);
        assert_eq!(sent, [to_owner(tips)]);
    }

    #[test]
    fn a_perform_operation_needs_the_effect_type_and_full_vectors() {
        let (harness, log, sent) = sent(
            "local pos = { x = 1, y = 2, z = 3 }\n\
             Record(context, ScriptLib.NotifyAllPlayerPerformOperation(context, 77, 1, 2, pos, { x = 0, y = 90, z = 0 }))\n\
             Record(context, ScriptLib.NotifyAllPlayerPerformOperation(context, 77, 0, 2, pos, pos))\n\
             Record(context, ScriptLib.NotifyAllPlayerPerformOperation(context, 77, 2, 2, pos, pos))\n\
             Record(context, ScriptLib.NotifyAllPlayerPerformOperation(context, 77, 1, 2, pos, { x = 0, y = 90 }))",
        );
        let operation = PerformOperationNotify {
            entity_id: 77,
            operate_type: OperateType::EFFECT,
            index: 2,
            pos: Some(to_vector(Vec3::new(1.0, 2.0, 3.0))),
            rot: Some(to_vector(Vec3::new(0.0, 90.0, 0.0))),
            ..PerformOperationNotify::default()
        };

        let scene = Recipient::Scene { scene: harness.scene, except: None };
        assert_eq!(log, ["7 0", "7 -1", "7 -1", "7 -1"]);
        assert_eq!(sent, [outbound(scene, operation)]);
    }

    #[test]
    fn an_interact_option_and_an_environment_effect_go_to_the_whole_scene() {
        let (harness, log, sent) = sent(
            "Record(context, ScriptLib.SetPlayerInteractOption(context, \"true DisableXiaoDungeon\"))\n\
             Record(context, ScriptLib.SetEnvironmentEffectState(context, 4, \"Eff_Rain\", { -3698, 210.5, -1756 }, { 0 }))",
        );
        let option = LuaSetOptionNotify {
            lua_set_param: "true DisableXiaoDungeon".into(),
            option_type: LuaOptionType::PLAYER_INPUT,
            ..LuaSetOptionNotify::default()
        };

        let effect = LuaEnvironmentEffectNotify {
            r#type: 4,
            effect_alias: "Eff_Rain".into(),
            float_param_list: vec![-3698.0, 210.5, -1756.0],
            int_param_list: vec![0],
            ..LuaEnvironmentEffectNotify::default()
        };

        let scene = Recipient::Scene { scene: harness.scene, except: None };
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(
            sent,
            [outbound(scene.clone(), option), outbound(scene, effect)]
        );
    }

    #[test]
    fn a_sound_needs_is_broadcast_and_without_a_player_reaches_the_host() {
        let (harness, log, sent) = sent(
            "local pos = { x = 1, y = 2, z = 3 }\n\
             Record(context, ScriptLib.ScenePlaySound(context, { play_pos = pos, sound_name = \"s\", play_type = 1 }))\n\
             Record(context, ScriptLib.ScenePlaySound(context, { play_pos = pos, sound_name = \"s\", play_type = 1, is_broadcast = false }))\n\
             Record(context, ScriptLib.ScenePlaySound(context, { play_pos = pos, sound_name = \"s\", play_type = 1, is_broadcast = true }))",
        );
        let sound = ScenePlayerSoundNotify {
            sound_name: "s".into(),
            play_pos: Some(to_vector(Vec3::new(1.0, 2.0, 3.0))),
            play_type: PlaySoundType::START,
            ..ScenePlayerSoundNotify::default()
        };

        let scene = Recipient::Scene { scene: harness.scene, except: None };
        assert_eq!(log, ["7 -1", "7 0", "7 0"]);
        assert_eq!(sent, [to_owner(sound.clone()), outbound(scene, sound)]);
    }

    #[test]
    fn a_camera_look_by_config_id_carries_the_gadgets_entity_id_and_no_position() {
        let (harness, log, sent) = sent(
            "Record(context, ScriptLib.BeginCameraSceneLook(context, { look_configid = 5, duration = 2, is_force = true, is_broadcast = false }))\n\
             Record(context, ScriptLib.BeginCameraSceneLook(context, { look_pos = { x = 1, y = 2, z = 3 }, duration = 2, is_force = true }))\n\
             Record(context, ScriptLib.BeginCameraSceneLookWithTemplate(context, 3, { look_configid = 0, look_pos = { x = 1, y = 2, z = 3 }, follow_type = 2, is_broadcast = true }))",
        );
        let group = harness.group(7);
        let gadget =
            open_shen_world_group::member(&harness.world, group, MemberKind::Gadget, ConfigId(5))
                .unwrap();
        let gadget_id = harness.world.get::<InScene>(gadget).unwrap().id;
        let look = BeginCameraSceneLookNotify {
            look_pos: Some(to_vector(Vec3::ZERO)),
            follow_pos: Some(to_vector(Vec3::ZERO)),
            duration: 2.0,
            is_force: true,
            is_recover_keep_current: true,
            entity_id: gadget_id.raw(),
            ..BeginCameraSceneLookNotify::default()
        };

        let template = BeginCameraSceneLookWithTemplateNotify {
            template_id: 3,
            look_pos: Some(to_vector(Vec3::new(1.0, 2.0, 3.0))),
            follow_pos: Some(to_vector(Vec3::ZERO)),
            follow_type: FollowType::SET_ABS_FOLLOW_POS,
            duration: -1.0,
            blend_duration: -1.0,
            exit_duration: -1.0,
            ..BeginCameraSceneLookWithTemplateNotify::default()
        };

        let scene = Recipient::Scene { scene: harness.scene, except: None };
        assert_eq!(log, ["7 0", "7 -1", "7 0"]);
        assert_eq!(sent, [to_owner(look), outbound(scene, template)]);
    }

    #[test]
    fn a_template_camera_look_leaves_its_timing_to_the_template() {
        let (_, log, sent) = sent(
            "Record(context, ScriptLib.BeginCameraSceneLookWithTemplate(context, 1, { look_configid = 0, look_pos = { x = 1, y = 2, z = 3 }, is_broadcast = false, delay = 0 }))",
        );
        let template = BeginCameraSceneLookWithTemplateNotify {
            template_id: 1,
            look_pos: Some(to_vector(Vec3::new(1.0, 2.0, 3.0))),
            follow_pos: Some(to_vector(Vec3::ZERO)),
            duration: -1.0,
            blend_duration: -1.0,
            exit_duration: -1.0,
            ..BeginCameraSceneLookWithTemplateNotify::default()
        };
        assert_eq!(log, ["7 0"]);
        assert_eq!(sent, [to_owner(template)]);
    }

    #[test]
    fn keep_rot_type_is_a_global_with_officials_two_members() {
        let (_, log, sent) = sent(
            "local pos = { x = 1, y = 2, z = 3 }\n\
             Record(context, ScriptLib.BeginCameraSceneLook(context, { look_pos = pos, duration = 1, is_force = true, is_broadcast = false, keep_rot_type = KeepRotType.KEEP_ROT_X }))\n\
             Record(context, ScriptLib.BeginCameraSceneLook(context, { look_pos = pos, duration = 1, is_force = true, is_broadcast = false, keep_rot_type = KeepRotType.KEEP_ROT_XY }))",
        );
        let look = |keep_rot_type| BeginCameraSceneLookNotify {
            look_pos: Some(to_vector(Vec3::new(1.0, 2.0, 3.0))),
            follow_pos: Some(to_vector(Vec3::ZERO)),
            duration: 1.0,
            is_force: true,
            is_recover_keep_current: true,
            keep_rot_type,
            ..BeginCameraSceneLookNotify::default()
        };
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(
            sent,
            [
                to_owner(look(KeepRotType::X)),
                to_owner(look(KeepRotType::XY))
            ]
        );
    }

    #[test]
    fn a_delayed_camera_look_waits_its_delay_and_a_second_one_is_refused() {
        let mut harness = with_gadget(
            "Record(context, ScriptLib.BeginCameraSceneLook(context, { look_pos = { x = 1, y = 2, z = 3 }, duration = 1, is_force = true, is_broadcast = false, delay = 2 }))\n\
             Record(context, ScriptLib.BeginCameraSceneLook(context, { look_pos = { x = 1, y = 2, z = 3 }, duration = 1, is_force = true, is_broadcast = false, delay = 2 }))",
        );
        let looks = |sent: Vec<(Recipient, Packet)>| -> Vec<(Recipient, Packet)> {
            sent.into_iter()
                .filter(|(_, packet)| matches!(packet, Packet::BeginCameraSceneLookNotify(_)))
                .collect()
        };

        let early = looks(notify(&mut harness));
        harness.advance(Duration::from_secs(1));
        let before = looks(taken(&mut harness));
        harness.advance(Duration::from_secs(1));
        let fired = looks(taken(&mut harness));

        assert_eq!(harness.log(), ["7 0", "7 -1"]);
        assert!(
            early.is_empty() && before.is_empty(),
            "{early:?} {before:?}"
        );
        assert_eq!(fired.len(), 1, "{fired:?}");
        assert_eq!(fired[0].0, Recipient::Player(OWNER));
    }

    #[test]
    fn show_reminder_radius_reaches_only_players_whose_avatar_is_inside() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 110 }, 20))\n\
             Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 130 }, 20))",
            5,
        );
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(to, [Recipient::Players(vec![OWNER])]);
    }

    #[test]
    fn show_reminder_radius_needs_a_radius_and_a_full_center() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 100 }, 0))\n\
             Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, z = 100 }, 20))",
            5,
        );
        assert_eq!(log, ["7 -1", "7 -1"]);
        assert!(to.is_empty(), "{to:?}");
    }

    #[test]
    fn a_negative_reminder_id_wraps_to_u32_as_official_casts_it() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, -1074246794, { x = 100, y = 0, z = 100 }, 20))\n\
             Record(context, ScriptLib.ShowReminder(context, -1074246794))",
            3_220_720_502,
        );
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(to.len(), 2, "{to:?}");
        assert_eq!(to[0], Recipient::Players(vec![OWNER]));
        assert!(
            matches!(to[1], Recipient::Scene { except: None, .. }),
            "{to:?}"
        );
    }
}
