//! Starts rock-seed launchers for the Chasm wedge puzzles on a server whose `ExecuteGadgetLua`
//! action runs on the wrong entity, rides the mine-entrance lift whose `TransPlayerToPos`
//! refuses a scene the player has not entered yet, steps the dream-tree amber door along the
//! states its client ability drives when that ability never fires, and re-enters the dream tree
//! once a quest step swaps its layer tags, which the 7.3 client loads only on entry.
//!
//! The 7.3 rock-seed bullet calls `ExecuteGadgetLua` on the launcher it was fired at; a server
//! that runs the action on the bullet leaves the launcher in its absorb state. The plugin also
//! rearms launchers that spawn in `GearStop` when their group reloads after the quest-start
//! notice, which the group script does not restore.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use open_shen_plugin_sdk::events::{EntityKind, QuestState};
use open_shen_plugin_sdk::game::{EntityInfo, OpOutcome};
use open_shen_plugin_sdk::prelude::*;
use open_shen_plugin_sdk::script::{self, LuaValue, LuaValues};
use open_shen_plugin_sdk::types::InstanceKind;

/// `SceneObj_Gear_ElemForce_Rock_AbsorbBullet`, fired by an avatar holding a rock seed.
const ABSORB_BULLET: u32 = 70330020;
/// `SceneObj_Area_Cyjy_Property_Prop_RockSeedLauncher_01`.
const ROCK_SEED_LAUNCHER: u32 = 70330145;
/// The launcher's absorb state, whose modifier applies the rock seed.
const LAUNCHER_DEFAULT_STATE: i64 = 0;
/// `GearStart`, the state whose client modifier fires a bullet at the wedge when hit.
const LAUNCHER_GEAR_START: i64 = 201;
/// The state a launcher spawns in; only the quest-start trigger returns it to `Default`.
const LAUNCHER_GEAR_STOP: i64 = 202;
/// Past the launcher's 5 m absorb reach and under half the 12.8 m gap between two launchers.
const LAUNCHER_REACH_M: f32 = 7.0;
/// Script calls fail while Lua runs, so a launcher spawned then is armed again after this wait.
const ARM_RETRY_MS: u64 = 300;
/// The worktop of the scene 3 lift that leads into the underground mine (group 133106456).
const LIFT_WORKTOP_GADGET: u32 = 70360001;
const LIFT_GROUP: u32 = 133106456;
const LIFT_CONFIG: u32 = 456001;
const LIFT_SCENE: u32 = 3;
const LIFT_POS: Vec3 = Vec3 { x: -695.124, y: 100.967, z: 1844.176 };
const LIFT_REACH_M: f32 = 10.0;
/// The lift option; `CYJY_Enter_Trans_Player.lua` lands the player at `LIFT_DEST_POS` in scene 6.
const LIFT_OPTION: u64 = 7;
const LIFT_DEST_SCENE: u32 = 6;
const LIFT_DEST_POS: Vec3 = Vec3 { x: 1021.0, y: 1086.0, z: 880.0 };
/// Where an entity id keeps its category; gadgets have category 4.
const ENTITY_CATEGORY_SHIFT: u32 = 27;
const GADGET_CATEGORY: u32 = 4;
/// Plugin message kinds of `SelectWorktopOptionReq` and `SelectWorktopOptionRsp`.
const SELECT_WORKTOP_OPTION_REQ: u16 = 1337;
const SELECT_WORKTOP_OPTION_RSP: u16 = 1338;

/// Scene 20132, the dream tree of main quest 3003 (dungeon 1149).
const DREAM_SCENE: u32 = 20132;
/// Step 300317, where the amber door blocks the way to the upper tree hole.
const AMBER_DOOR_STEP: u32 = 300317;
const AMBER_DOOR_GROUP: u32 = 220132006;
const AMBER_DOOR_CONFIG: u32 = 6002;
/// The guide point that spawns in group 220132011 once all three amber keys are taken.
const AMBER_KEY_GUIDE_GROUP: u32 = 220132011;
const AMBER_KEY_GUIDE_CONFIG: u32 = 11005;
/// The shut door, then the three states the door ability steps through before it can be used.
const AMBER_DOOR_DEFAULT: u32 = 0;
const AMBER_DOOR_ACTION1: u32 = 901;
const AMBER_DOOR_ACTION2: u32 = 902;
const AMBER_DOOR_ACTION3: u32 = 903;
/// The door's position; its client ability thinks within 5 m of it.
const AMBER_DOOR_POS: Vec3 = Vec3 { x: 448.442, y: 59.203, z: 458.634 };
/// How close the avatar stands before the server steps in for the client ability.
const AMBER_DOOR_REACH_M: f32 = 8.0;
/// How long the avatar stands by the shut door before the server steps in.
const AMBER_DOOR_DWELL_MS: u64 = 2_500;
/// Poll period of the dream-tree check, and its timer tag (never a `u32` entity id).
const DREAM_POLL_MS: u64 = 700;
const DREAM_POLL_TAG: u64 = 0x3003_0001;
/// The shortest gap between two dream-tree checks, so leftover timers cannot double-poll.
const DREAM_POLL_GAP_MS: u64 = 400;
/// Dream-tree steps whose finish swaps the scene's layer tags, in quest order. The 7.3 client
/// keeps the layers it entered with when the tag notice arrives mid-session; the last step puts
/// the tree back on its default layers, which any fresh entry loads.
const DREAM_LAYER_STEPS: [u32; 4] = [300315, 300316, 300317, 300318];

/// The quest steps the dream-tree report tracks, in quest order.
const DREAM_STEPS: [(u32, &str); 8] = [
    (300315, "enter"),
    (300316, "room"),
    (300317, "upper road"),
    (300321, "courtyard"),
    (300318, "top"),
    (300313, "talk"),
    (300314, "boss"),
    (300305, "after"),
];
/// Guide points of group 220132011, the amber door group and the doors, worktop and platform
/// of group 220132001 whose state the dream-tree report tracks.
const DREAM_WATCHED_GADGETS: [(u32, u32); 16] = [
    (220132011, 11007),
    (220132011, 11008),
    (220132011, 11009),
    (220132011, 11012),
    (220132011, 11015),
    (220132011, 11017),
    (220132011, 11018),
    (220132011, 11019),
    (220132011, 11020),
    (220132011, 11023),
    (220132001, 1002),
    (220132001, 1003),
    (220132001, 1008),
    (220132001, 1009),
    (220132001, 1010),
    (AMBER_DOOR_GROUP, AMBER_DOOR_CONFIG),
];

/// When the dream-tree poll last ran.
static DREAM_LAST_POLL: AtomicU64 = AtomicU64::new(0);
/// The last dream-tree report logged, so unchanged polls stay quiet.
static DREAM_REPORT: Mutex<Option<String>> = Mutex::new(None);
/// The last dream-tree avatar position logged: uid and coordinates.
static DREAM_LAST_POS: Mutex<Option<(u32, Vec3)>> = Mutex::new(None);
/// The avatar standing by the shut amber door, and since when.
static DOOR_WAIT: Mutex<Option<(u32, u64)>> = Mutex::new(None);
/// The last avatar seen in the dream tree and how many layer steps were finished then.
static DREAM_LAYER: Mutex<Option<DreamLayer>> = Mutex::new(None);

/// The last dream-tree sighting used to tell when a layer step finished mid-session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DreamLayer {
    uid: u32,
    /// How many of `DREAM_LAYER_STEPS` were finished; they finish in quest order.
    stage: u8,
}

struct RockSeedFix;

impl Plugin for RockSeedFix {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::EntitySpawned, Mode::Sync)
            .map_err(|error| format!("{error:?}"))?;
        cx.packet("select_worktop_option_req", Direction::ToServer)
            .map_err(|error| format!("{error:?}"))?;
        cx.packet("select_worktop_option_rsp", Direction::ToClient)
            .map_err(|error| format!("{error:?}"))?;
        start_dream_poll(cx.context().instance);

        Ok(())
    }

    fn on_event(event: Event) {
        let Event::EntitySpawned(batch) = event else {
            return;
        };
        for entity in &batch.entities {
            if entity.kind != EntityKind::Gadget {
                continue;
            }
            let outcome = match entity.type_id {
                ABSORB_BULLET => handle_bullet(entity.entity_id),
                ROCK_SEED_LAUNCHER => arm_launcher(entity.entity_id),
                _ => continue,
            };
            if let Err(error) = outcome {
                host::log(
                    LogLevel::Warn,
                    &format!("rock_seed_fix: gadget {}: {error:?}", entity.entity_id),
                );
                if entity.type_id == ROCK_SEED_LAUNCHER {
                    retry_arm_later(entity.entity_id);
                }
            }
        }
    }

    fn on_timer(_id: u64, tag: u64) {
        if tag == DREAM_POLL_TAG {
            if let Err(error) = dream_tick() {
                host::log(
                    LogLevel::Warn,
                    &format!("rock_seed_fix: dream tree check: {error:?}"),
                );
            }
            return;
        }
        let Ok(entity_id) = u32::try_from(tag) else {
            return;
        };
        if let Err(error) = arm_launcher(entity_id) {
            host::log(
                LogLevel::Warn,
                &format!("rock_seed_fix: retry arming launcher {entity_id}: {error:?}"),
            );
        }
    }

    fn on_packet(
        _direction: Direction,
        target: PacketTarget,
        kind: u16,
        body: Vec<u8>,
    ) -> PacketAction {
        if kind == SELECT_WORKTOP_OPTION_REQ {
            log_packet("select worktop option request", &body);
            if let PacketTarget::Player(uid) = target
                && let Err(error) = ride_lift(uid, &body)
            {
                host::log(
                    LogLevel::Warn,
                    &format!("rock_seed_fix: lift request from uid {uid}: {error:?}"),
                );
            }
        } else if kind == SELECT_WORKTOP_OPTION_RSP {
            log_packet("select worktop option response", &body);
        }

        PacketAction::Pass
    }
}

fn log_packet(what: &str, body: &[u8]) {
    host::log(
        LogLevel::Info,
        &format!(
            "rock_seed_fix: {what} ({} bytes): {}",
            body.len(),
            hex_prefix(body)
        ),
    );
}

/// Rides the mine-entrance lift to scene 6 when its worktop option is chosen.
fn ride_lift(uid: u32, body: &[u8]) -> Result<(), HostError> {
    let fields = varint_fields(body);
    let Some(gadget_field) = lift_gadget_field(&fields)? else {
        return Ok(());
    };
    if !lift_option_chosen(&fields, gadget_field) {
        return Ok(());
    }

    let Some(player) = game::player(uid)? else {
        return Ok(());
    };
    if player.scene_id != LIFT_SCENE
        || distance_sq(player.pos, LIFT_POS) > LIFT_REACH_M * LIFT_REACH_M
    {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: lift option from uid {uid} in scene {} at ({:.1}, {:.1}, {:.1}), \
                 not by the lift",
                player.scene_id, player.pos.x, player.pos.y, player.pos.z
            ),
        );
        return Ok(());
    }

    let op = AdminOp::teleport_to(LIFT_DEST_SCENE, LIFT_DEST_POS);
    match game::run_op(uid, &op) {
        Ok(OpOutcome::Done(lines)) => host::log(
            LogLevel::Info,
            &format!(
                "rock_seed_fix: rode the mine lift for uid {uid} to scene {LIFT_DEST_SCENE}: \
                 {lines:?}"
            ),
        ),
        Ok(OpOutcome::Pending(ticket)) => host::log(
            LogLevel::Warn,
            &format!("rock_seed_fix: mine lift teleport for uid {uid} is pending, ticket {ticket}"),
        ),
        Err(error) => host::log(
            LogLevel::Warn,
            &format!("rock_seed_fix: mine lift teleport for uid {uid} failed: {error:?}"),
        ),
    }

    Ok(())
}

/// The field holding the lift worktop's entity id, when `fields` names it.
fn lift_gadget_field(fields: &[(u32, u64)]) -> Result<Option<u32>, HostError> {
    for &(field, value) in fields {
        let Ok(entity_id) = u32::try_from(value) else {
            continue;
        };
        if entity_id >> ENTITY_CATEGORY_SHIFT != GADGET_CATEGORY {
            continue;
        }
        let Some(entity) = game::entity(entity_id)? else {
            continue;
        };
        if entity.kind != EntityKind::Gadget || entity.type_id != LIFT_WORKTOP_GADGET {
            continue;
        }
        let Some(ids) = group_config_of(entity_id)? else {
            continue;
        };
        if ids.group_id == LIFT_GROUP && ids.config_id == LIFT_CONFIG {
            return Ok(Some(field));
        }
    }

    Ok(None)
}

fn lift_option_chosen(fields: &[(u32, u64)], gadget_field: u32) -> bool {
    fields
        .iter()
        .any(|&(field, value)| field != gadget_field && value == LIFT_OPTION)
}

/// The varint fields of a protobuf body in order; a wire type other than varint ends the read.
fn varint_fields(body: &[u8]) -> Vec<(u32, u64)> {
    let mut fields = Vec::new();
    let mut rest = body;
    while let Some((key, after_key)) = read_varint(rest) {
        let field = (key >> 3) as u32;
        rest = match key & 7 {
            0 => {
                let Some((value, after)) = read_varint(after_key) else {
                    break;
                };
                fields.push((field, value));

                after
            }
            1 if after_key.len() >= 8 => &after_key[8..],
            2 => {
                let Some((len, after)) = read_varint(after_key) else {
                    break;
                };
                let Ok(len) = usize::try_from(len) else {
                    break;
                };
                if after.len() < len {
                    break;
                }

                &after[len..]
            }
            5 if after_key.len() >= 4 => &after_key[4..],
            _ => break,
        };
    }

    fields
}

fn read_varint(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for (index, &byte) in bytes.iter().take(10).enumerate() {
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, &bytes[index + 1..]));
        }
    }

    None
}

fn retry_arm_later(entity_id: u32) {
    let armed = host::set_timer(ARM_RETRY_MS, host::TimerRepeat::Once, u64::from(entity_id));
    if let Err(error) = armed {
        host::log(
            LogLevel::Warn,
            &format!("rock_seed_fix: cannot retry launcher {entity_id} later: {error:?}"),
        );
    }
}

/// The quest step that arms each wedge group's launchers.
fn step_of_group(group_id: u32) -> Option<u32> {
    match group_id {
        133106227 => Some(7104414),
        133106228 => Some(7104410),
        133106134 => Some(7104418),
        133106411 => Some(7104423),
        133106444 => Some(7104416),
        _ => None,
    }
}

/// Whether any player of the calling world still has `step` running.
fn step_running(step: u32) -> Result<bool, HostError> {
    for uid in game::players_in_world()? {
        if matches!(
            game::quest_state_of(uid, step)?,
            Some(QuestState::Unfinished)
        ) {
            return Ok(true);
        }
    }

    Ok(false)
}

struct EntityIds {
    group_id: u32,
    config_id: u32,
}

impl EntityIds {
    /// `None` unless both answers are positive; `ScriptLib` answers 0 or -1 on failure.
    fn from_answers(group_id: Option<i64>, config_id: Option<i64>) -> Option<Self> {
        let group_id = u32::try_from(group_id?).ok()?;
        let config_id = u32::try_from(config_id?).ok()?;
        if group_id == 0 || config_id == 0 {
            return None;
        }

        Some(Self { group_id, config_id })
    }
}

/// Resolves a placed entity's group and config. Group gadgets carry no `ConfigRef`, so `game`
/// reads report zero for both.
fn group_config_of(entity_id: u32) -> Result<Option<EntityIds>, HostError> {
    let group_id = call_number("GetGroupIdByEntityId", &[entity_id])?;
    let config_id = call_number("GetConfigIdByEntityId", &[entity_id])?;

    Ok(EntityIds::from_answers(group_id, config_id))
}

/// Returns a launcher that spawned in `GearStop` to `Default` while its step is running.
fn arm_launcher(entity_id: u32) -> Result<(), HostError> {
    let Some(ids) = group_config_of(entity_id)? else {
        return Ok(());
    };
    let Some(step) = step_of_group(ids.group_id) else {
        return Ok(());
    };
    if !step_running(step)? {
        return Ok(());
    }

    let state = call_number("GetGadgetStateByConfigId", &[ids.group_id, ids.config_id])?;
    if state == Some(LAUNCHER_DEFAULT_STATE) {
        return Ok(());
    }
    if state != Some(LAUNCHER_GEAR_STOP) {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: launcher {} of group {} spawned in state {state:?}, not \
                 {LAUNCHER_GEAR_STOP}",
                ids.config_id, ids.group_id
            ),
        );
        return Ok(());
    }

    rearm_launcher(&ids, &format!("spawned in GearStop for step {step}"))?;

    Ok(())
}

/// Marks the group started and returns one launcher to `Default`. True when the state was set.
fn rearm_launcher(ids: &EntityIds, reason: &str) -> Result<bool, HostError> {
    let marked = call_lib(
        "SetGroupVariableValueByGroup",
        vec![
            LuaValue::Text("questStarted".to_owned()),
            LuaValue::Integer(1),
            LuaValue::Integer(i64::from(ids.group_id)),
        ],
    )?;
    let armed = call_number(
        "SetGroupGadgetStateByConfigId",
        &[ids.group_id, ids.config_id, LAUNCHER_DEFAULT_STATE as u32],
    )?;
    if armed == Some(0) {
        host::log(
            LogLevel::Info,
            &format!(
                "rock_seed_fix: armed launcher {} of group {} ({reason}; questStarted returned \
                 {marked:?})",
                ids.config_id, ids.group_id
            ),
        );
    } else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: launcher {} of group {} would not arm ({reason}): {armed:?}",
                ids.config_id, ids.group_id
            ),
        );
    }

    Ok(armed == Some(0))
}

/// Puts the launcher nearest the absorb bullet into `GearStart` while it still absorbs.
fn handle_bullet(bullet_id: u32) -> Result<(), HostError> {
    let Some(bullet) = game::entity(bullet_id)? else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: bullet {bullet_id} was gone before it could be read, \
                 trying the players' positions"
            ),
        );
        return start_near_players(bullet_id);
    };
    start_launcher_at(bullet_id, bullet.scene_id, bullet.pos)
}

fn start_launcher_at(bullet_id: u32, scene_id: u32, at: Vec3) -> Result<(), HostError> {
    let near = game::entities_near(scene_id, at, LAUNCHER_REACH_M)?;
    let Some(launcher) = nearest_launcher(&near, at) else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: bullet {bullet_id} at ({:.1}, {:.1}, {:.1}) found no rock-seed \
                 launcher within {LAUNCHER_REACH_M} m",
                at.x, at.y, at.z
            ),
        );
        return Ok(());
    };
    start_launcher(bullet_id, launcher)?;

    Ok(())
}

fn start_near_players(bullet_id: u32) -> Result<(), HostError> {
    for uid in game::players_in_world()? {
        let Some(player) = game::player(uid)? else {
            continue;
        };
        let near = game::entities_near(player.scene_id, player.pos, LAUNCHER_REACH_M)?;
        let Some(launcher) = nearest_launcher(&near, player.pos) else {
            continue;
        };
        if start_launcher(bullet_id, launcher)? {
            return Ok(());
        }
    }
    host::log(
        LogLevel::Warn,
        &format!(
            "rock_seed_fix: bullet {bullet_id} is gone and no player stands by an absorbing \
             launcher"
        ),
    );

    Ok(())
}

/// Puts one absorbing launcher into `GearStart`. False when it is in another state.
fn start_launcher(bullet_id: u32, launcher: &EntityInfo) -> Result<bool, HostError> {
    let Some(ids) = group_config_of(launcher.entity_id)? else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: launcher entity {} has no group or config id",
                launcher.entity_id
            ),
        );
        return Ok(false);
    };
    let mut state = call_number("GetGadgetStateByConfigId", &[ids.group_id, ids.config_id])?;
    if state == Some(LAUNCHER_GEAR_STOP)
        && rearm_launcher(&ids, &format!("bullet {bullet_id} found it in GearStop"))?
    {
        state = Some(LAUNCHER_DEFAULT_STATE);
    }
    if state != Some(LAUNCHER_DEFAULT_STATE) {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: bullet {bullet_id} reached launcher {} of group {} in state \
                 {state:?}",
                ids.config_id, ids.group_id
            ),
        );
        return Ok(false);
    }

    let started = call_number(
        "SetGroupGadgetStateByConfigId",
        &[ids.group_id, ids.config_id, LAUNCHER_GEAR_START as u32],
    )?;
    if started == Some(0) {
        host::log(
            LogLevel::Info,
            &format!(
                "rock_seed_fix: started launcher {} of group {} for bullet {bullet_id}",
                ids.config_id, ids.group_id
            ),
        );
    } else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: launcher {} of group {} would not start: {started:?}",
                ids.config_id, ids.group_id
            ),
        );
    }

    Ok(started == Some(0))
}

/// The closest rock-seed launcher of a loaded group.
fn nearest_launcher(entities: &[EntityInfo], at: Vec3) -> Option<&EntityInfo> {
    entities
        .iter()
        .filter(|entity| entity.kind == EntityKind::Gadget && entity.type_id == ROCK_SEED_LAUNCHER)
        .min_by(|left, right| distance_sq(left.pos, at).total_cmp(&distance_sq(right.pos, at)))
}

fn distance_sq(left: Vec3, right: Vec3) -> f32 {
    let (x, y, z) = (left.x - right.x, left.y - right.y, left.z - right.z);

    x * x + y * y + z * z
}

/// Calls a `ScriptLib` function and reads its integer answer.
fn call_lib(name: &str, values: Vec<LuaValue>) -> Result<Option<i64>, HostError> {
    let returned = script::call(name, &LuaValues { values, tables: Vec::new() })?;

    Ok(match returned.values.first() {
        Some(LuaValue::Integer(number)) => Some(*number),
        _ => None,
    })
}

fn call_number(name: &str, args: &[u32]) -> Result<Option<i64>, HostError> {
    let values = args
        .iter()
        .map(|&value| LuaValue::Integer(i64::from(value)))
        .collect();

    call_lib(name, values)
}

fn hex_prefix(bytes: &[u8]) -> String {
    let shown = &bytes[..bytes.len().min(160)];
    let mut text: String = shown.iter().map(|byte| format!("{byte:02x}")).collect();
    if bytes.len() > shown.len() {
        text.push_str("...");
    }

    text
}

/// Arms the dream-tree poll on a world or thread instance, never on the service one.
fn start_dream_poll(instance: InstanceKind) {
    if matches!(instance, InstanceKind::Service) {
        return;
    }
    if let Err(error) = host::set_timer(DREAM_POLL_MS, host::TimerRepeat::Every, DREAM_POLL_TAG) {
        host::log(
            LogLevel::Warn,
            &format!("rock_seed_fix: cannot start the dream-tree poll: {error:?}"),
        );
    }
}

/// Runs the dream-tree checks once per poll: the amber door nudge and a report of changes.
fn dream_tick() -> Result<(), HostError> {
    if !dream_poll_due() {
        return Ok(());
    }

    for uid in game::players_in_world()? {
        let Some(player) = game::player(uid)? else {
            continue;
        };
        if player.scene_id != DREAM_SCENE {
            continue;
        }

        report_dream(uid)?;
        report_dream_position(uid, player.pos);
        sync_dream_layer(uid, player.pos)?;
        if matches!(
            game::quest_state_of(uid, AMBER_DOOR_STEP)?,
            Some(QuestState::Unfinished)
        ) {
            nudge_amber_door(uid, player.pos)?;
        }
    }

    Ok(())
}

/// True when at least `DREAM_POLL_GAP_MS` passed since the last check.
fn dream_poll_due() -> bool {
    let now = host::now_ms();
    let last = DREAM_LAST_POLL.load(Ordering::Relaxed);
    if now < last.saturating_add(DREAM_POLL_GAP_MS) {
        return false;
    }
    DREAM_LAST_POLL.store(now, Ordering::Relaxed);

    true
}

/// Logs the dream-tree quest steps and watched gadget states when they change.
fn report_dream(uid: u32) -> Result<(), HostError> {
    let mut report = format!("rock_seed_fix: dream tree uid {uid}:");
    for (step, name) in DREAM_STEPS {
        let state = game::quest_state_of(uid, step)?;
        report.push_str(&format!(" {step}({name})={}", quest_word(state)));
    }
    for (group, config) in DREAM_WATCHED_GADGETS {
        let state = watched_state(group, config);
        report.push_str(&format!(" {group}/{config}={state}"));
    }

    let mut last = DREAM_REPORT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if last.as_deref() == Some(report.as_str()) {
        return Ok(());
    }
    host::log(LogLevel::Info, &report);
    *last = Some(report);

    Ok(())
}

/// The word the report prints for a quest step state.
fn quest_word(state: Option<QuestState>) -> &'static str {
    match state {
        Some(QuestState::Unstarted) => "unstarted",
        Some(QuestState::Unfinished) => "running",
        Some(QuestState::Finished) => "finished",
        Some(QuestState::Failed) => "failed",
        None => "none",
    }
}

/// A watched gadget's state: `?` for a non-number answer and `absent` when the call fails.
fn watched_state(group: u32, config: u32) -> String {
    match call_number("GetGadgetStateByConfigId", &[group, config]) {
        Ok(Some(state)) => state.to_string(),
        Ok(None) => "?".to_owned(),
        Err(_) => "absent".to_owned(),
    }
}

/// Logs the dream-tree avatar's position once it moved a metre from the last logged one.
fn report_dream_position(uid: u32, pos: Vec3) {
    let mut last = DREAM_LAST_POS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((last_uid, last_pos)) = *last
        && last_uid == uid
        && distance_sq(last_pos, pos) < 1.0
    {
        return;
    }
    host::log(
        LogLevel::Info,
        &format!(
            "rock_seed_fix: dream tree uid {uid} at scene {DREAM_SCENE} ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        ),
    );
    *last = Some((uid, pos));
}

/// Re-enters the scene for an avatar whose layer steps finished since the last check, so the
/// client loads the layers the finish swapped in.
fn sync_dream_layer(uid: u32, pos: Vec3) -> Result<(), HostError> {
    let stage = dream_layer_stage(uid)?;
    let mut state = DREAM_LAYER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let seen = *state;
    if let Some(previous) = seen
        && previous.uid == uid
        && previous.stage == stage
    {
        return Ok(());
    }
    if dream_reentry_needed(seen, uid, stage) {
        reenter_dream(uid, pos, stage)?;
    }
    *state = Some(DreamLayer { uid, stage });

    Ok(())
}

/// How many of `DREAM_LAYER_STEPS` are finished for `uid`.
fn dream_layer_stage(uid: u32) -> Result<u8, HostError> {
    let mut stage = 0u8;
    for step in DREAM_LAYER_STEPS {
        if matches!(game::quest_state_of(uid, step)?, Some(QuestState::Finished)) {
            stage += 1;
        }
    }

    Ok(stage)
}

/// Whether the poll that sees `stage` finished for `uid` calls for a scene re-entry: a layer
/// step finished since the last sight of the avatar, or this first sight comes after a switch
/// the client never loaded.
fn dream_reentry_needed(seen: Option<DreamLayer>, uid: u32, stage: u8) -> bool {
    match seen {
        Some(previous) if previous.uid == uid => previous.stage != stage,
        _ => stage > 0 && usize::from(stage) < DREAM_LAYER_STEPS.len(),
    }
}

/// Teleports `uid` to their own spot in the same scene, which makes the client enter the scene
/// again and load the layer tags set since it arrived.
fn reenter_dream(uid: u32, pos: Vec3, stage: u8) -> Result<(), HostError> {
    let op = AdminOp::teleport_to(0, pos);
    match game::run_op(uid, &op) {
        Ok(OpOutcome::Done(lines)) => host::log(
            LogLevel::Info,
            &format!(
                "rock_seed_fix: dream tree uid {uid} re-entered at ({:.1}, {:.1}, {:.1}) after \
                 layer step {stage}: {lines:?}",
                pos.x, pos.y, pos.z
            ),
        ),
        Ok(OpOutcome::Pending(ticket)) => host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: dream tree re-entry for uid {uid} is pending, ticket {ticket}"
            ),
        ),
        Err(error) => host::log(
            LogLevel::Warn,
            &format!("rock_seed_fix: dream tree re-entry for uid {uid} failed: {error:?}"),
        ),
    }

    Ok(())
}

/// Steps the amber door along the states its client ability would drive while the avatar waits.
fn nudge_amber_door(uid: u32, pos: Vec3) -> Result<(), HostError> {
    let Ok(state) = call_number(
        "GetGadgetStateByConfigId",
        &[AMBER_DOOR_GROUP, AMBER_DOOR_CONFIG],
    ) else {
        return Ok(());
    };
    let Some(next) = amber_door_next(state) else {
        clear_door_wait();
        return Ok(());
    };
    if next == AMBER_DOOR_ACTION1 {
        if !amber_keys_taken() {
            clear_door_wait();
            return Ok(());
        }
        let since = door_wait_start(uid, pos);
        if !amber_door_dwell_passed(since, host::now_ms()) {
            return Ok(());
        }
    }

    set_amber_door_state(uid, state, next)
}

/// The state the amber door takes next, or None when it needs no nudge.
fn amber_door_next(state: Option<i64>) -> Option<u32> {
    match state.and_then(|state| u32::try_from(state).ok()) {
        Some(AMBER_DOOR_DEFAULT) => Some(AMBER_DOOR_ACTION1),
        Some(AMBER_DOOR_ACTION1) => Some(AMBER_DOOR_ACTION2),
        Some(AMBER_DOOR_ACTION2) => Some(AMBER_DOOR_ACTION3),
        _ => None,
    }
}

/// Whether the amber key guide stands in the dream tree: it spawns once all three keys are
/// taken.
fn amber_keys_taken() -> bool {
    matches!(
        call_number(
            "GetGadgetStateByConfigId",
            &[AMBER_KEY_GUIDE_GROUP, AMBER_KEY_GUIDE_CONFIG]
        ),
        Ok(Some(_))
    )
}

/// True once the avatar waited by the shut door for `AMBER_DOOR_DWELL_MS`.
fn amber_door_dwell_passed(since_ms: Option<u64>, now_ms: u64) -> bool {
    since_ms.is_some_and(|since| now_ms.saturating_sub(since) >= AMBER_DOOR_DWELL_MS)
}

/// Starts the wait while `uid` stands within reach of the shut door; None away from it.
fn door_wait_start(uid: u32, pos: Vec3) -> Option<u64> {
    if distance_sq(pos, AMBER_DOOR_POS) > AMBER_DOOR_REACH_M * AMBER_DOOR_REACH_M {
        clear_door_wait();
        return None;
    }
    let mut wait = DOOR_WAIT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match *wait {
        Some((waiting, since)) if waiting == uid => Some(since),
        _ => {
            let now = host::now_ms();
            *wait = Some((uid, now));

            Some(now)
        }
    }
}

fn clear_door_wait() {
    *DOOR_WAIT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// Sets the door's next state; 0 is the only success `ScriptLib` answers.
fn set_amber_door_state(uid: u32, state: Option<i64>, next: u32) -> Result<(), HostError> {
    let set = call_number(
        "SetGroupGadgetStateByConfigId",
        &[AMBER_DOOR_GROUP, AMBER_DOOR_CONFIG, next],
    )?;
    if set == Some(0) {
        host::log(
            LogLevel::Info,
            &format!(
                "rock_seed_fix: amber door {AMBER_DOOR_CONFIG} of group {AMBER_DOOR_GROUP} for \
                 uid {uid}: state {state:?} -> {next}"
            ),
        );
    } else {
        host::log(
            LogLevel::Warn,
            &format!(
                "rock_seed_fix: amber door {AMBER_DOOR_CONFIG} of group {AMBER_DOOR_GROUP} for \
                 uid {uid} refused {next}: {set:?}"
            ),
        );
    }

    Ok(())
}

export_plugin!(RockSeedFix);

#[cfg(test)]
mod tests {
    use super::*;

    fn gadget(
        entity_id: u32,
        kind: EntityKind,
        type_id: u32,
        group_id: u32,
        pos: Vec3,
    ) -> EntityInfo {
        EntityInfo {
            entity_id,
            kind,
            type_id,
            scene_id: 3,
            pos,
            group_id,
            config_id: entity_id,
            owner: None,
        }
    }

    fn at(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn every_rock_seed_wedge_group_belongs_to_its_quest_step() {
        assert_eq!(step_of_group(133106228), Some(7104410));
        assert_eq!(step_of_group(133106227), Some(7104414));
        assert_eq!(step_of_group(133106444), Some(7104416));
        assert_eq!(step_of_group(133106134), Some(7104418));
        assert_eq!(step_of_group(133106411), Some(7104423));
        assert_eq!(step_of_group(133106999), None);
    }

    #[test]
    fn the_closest_rock_seed_launcher_of_a_group_is_chosen() {
        let near = [
            gadget(
                7,
                EntityKind::Gadget,
                ROCK_SEED_LAUNCHER,
                133106228,
                at(0.0, 0.0, 4.0),
            ),
            gadget(
                2,
                EntityKind::Gadget,
                ROCK_SEED_LAUNCHER,
                133106228,
                at(12.8, 0.0, 0.0),
            ),
        ];

        let picked = nearest_launcher(&near, at(0.0, 0.0, 0.0)).unwrap();

        assert_eq!(picked.entity_id, 7);
    }

    #[test]
    fn other_gadgets_are_not_launchers() {
        let near = [
            gadget(
                1,
                EntityKind::Gadget,
                ABSORB_BULLET,
                133106228,
                at(0.0, 0.0, 0.5),
            ),
            gadget(
                2,
                EntityKind::Monster,
                ROCK_SEED_LAUNCHER,
                133106228,
                at(0.0, 0.0, 0.5),
            ),
        ];

        assert_eq!(
            nearest_launcher(&near, at(0.0, 0.0, 0.0)).map(|e| e.entity_id),
            None
        );
    }

    #[test]
    fn a_launcher_of_a_loaded_group_is_picked_when_game_reads_report_no_config() {
        let near = [gadget(
            134004,
            EntityKind::Gadget,
            ROCK_SEED_LAUNCHER,
            0,
            at(-823.0, 154.0, 1666.0),
        )];

        let picked = nearest_launcher(&near, at(-822.3, 154.4, 1666.6)).unwrap();

        assert_eq!(picked.entity_id, 134004);
    }

    #[test]
    fn script_answers_name_a_group_config_only_when_both_are_positive() {
        let ids = EntityIds::from_answers(Some(133106134), Some(134004)).unwrap();
        assert_eq!((ids.group_id, ids.config_id), (133106134, 134004));

        assert!(EntityIds::from_answers(Some(0), Some(134004)).is_none());
        assert!(EntityIds::from_answers(Some(133106134), Some(-1)).is_none());
        assert!(EntityIds::from_answers(None, Some(134004)).is_none());
    }

    #[test]
    fn varint_fields_reads_the_worktop_request_and_skips_other_wire_types() {
        let entity_id: u32 = 0x2000_03e8;
        let mut body = vec![0x08];
        body.extend(varint(entity_id));
        body.extend([0x12, 0x03, b'a', b'b', b'c', 0x10, 0x07]);

        assert_eq!(varint_fields(&body), [(1, u64::from(entity_id)), (2, 7)]);
    }

    #[test]
    fn the_lift_option_must_sit_on_another_field_than_the_gadget() {
        let fields = [(1, 0x2000_03e8), (2, LIFT_OPTION)];

        assert!(lift_option_chosen(&fields, 1));
        assert!(!lift_option_chosen(&fields, 2));
        assert!(!lift_option_chosen(&[(1, 0x2000_03e8)], 1));
    }

    #[test]
    fn the_amber_door_steps_through_its_three_client_action_states() {
        assert_eq!(amber_door_next(Some(0)), Some(901));
        assert_eq!(amber_door_next(Some(901)), Some(902));
        assert_eq!(amber_door_next(Some(902)), Some(903));
        assert_eq!(amber_door_next(Some(903)), None);
        assert_eq!(amber_door_next(Some(202)), None);
        assert_eq!(amber_door_next(None), None);
        assert_eq!(amber_door_next(Some(-1)), None);
    }

    #[test]
    fn the_amber_door_wait_passes_only_after_the_dwell() {
        assert!(!amber_door_dwell_passed(None, 10_000));
        assert!(!amber_door_dwell_passed(Some(1_000), 3_499));
        assert!(amber_door_dwell_passed(Some(1_000), 3_500));
        assert!(!amber_door_dwell_passed(Some(3_000), 1_000));
    }

    #[test]
    fn the_door_reach_covers_an_avatar_stopped_outside_the_clients_five_metres() {
        let stopped = at(447.14, 59.33, 464.87);
        let far = at(490.665, 35.619, 454.574);
        let reach = AMBER_DOOR_REACH_M * AMBER_DOOR_REACH_M;

        assert!(distance_sq(AMBER_DOOR_POS, stopped) <= reach);
        assert!(distance_sq(AMBER_DOOR_POS, far) > reach);
    }

    #[test]
    fn a_finished_layer_step_asks_for_a_scene_reentry() {
        let seen = |stage| Some(DreamLayer { uid: 7, stage });

        assert!(dream_reentry_needed(seen(0), 7, 1));
        assert!(dream_reentry_needed(seen(1), 7, 2));
        assert!(dream_reentry_needed(seen(2), 7, 3));
        assert!(dream_reentry_needed(seen(3), 7, 4));
        assert!(!dream_reentry_needed(seen(2), 7, 2));
        assert!(!dream_reentry_needed(seen(4), 7, 4));
    }

    #[test]
    fn a_first_sight_asks_for_a_reentry_only_while_the_tree_is_off_its_default_layers() {
        assert!(!dream_reentry_needed(None, 7, 0));
        assert!(dream_reentry_needed(None, 7, 1));
        assert!(dream_reentry_needed(None, 7, 3));
        assert!(!dream_reentry_needed(None, 7, 4));
        assert!(!dream_reentry_needed(
            Some(DreamLayer { uid: 8, stage: 2 }),
            7,
            4
        ));
        assert!(dream_reentry_needed(
            Some(DreamLayer { uid: 8, stage: 2 }),
            7,
            2
        ));
    }

    fn varint(mut value: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                bytes.push(byte);

                return bytes;
            }
            bytes.push(byte | 0x80);
        }
    }
}
