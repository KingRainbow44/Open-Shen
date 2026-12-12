//! The `game` and `script` imports, answered by the game's glue for the running world call.

use std::sync::OnceLock;

use bytes::Bytes;
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::ServiceKind;
use open_shen_transport::admin::AdminOp;
use open_shen_types::PermissionNode;

use crate::op::{admin_op, write_node};
use crate::state::InstanceState;
use crate::unsupported::unsupported;
use crate::wit::events::QuestState;
use crate::wit::game::{self, AdminOp as WitAdminOp, EntityInfo, OpError, OpOutcome, PlayerInfo};
use crate::wit::host::TimerRepeat;
use crate::wit::packets::PacketTarget;
use crate::wit::script::{self, LuaValues};
use crate::wit::types::{HostError, InstanceKind, Vec3};

const GAME_READ: &str = "game.read";
const SYSTEM_MESSAGE: &str = "game.write.system_message";
/// Runs an op on a player outside the calling world.
pub const ADMIN_OP: &str = "admin.op";
const SCRIPT_CALL: &str = "script.call";
const SCRIPT_DEFINE: &str = "script.define";
/// `ScriptLib` names one plugin may define.
const MAX_DEFINITIONS: usize = 64;

/// Where `run-op` may find its player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Only in the calling world.
    World,
    /// Anywhere in the region, through the admin router.
    Region,
}

/// What the game answers for a world or thread instance.
///
/// Each reads the world of the running call.
#[derive(Clone, Copy, Debug)]
pub struct GameImports {
    pub player: fn(u32) -> Result<Option<PlayerInfo>, HostError>,
    pub players_in_world: fn() -> Result<Vec<u32>, HostError>,
    pub entity: fn(u32) -> Result<Option<EntityInfo>, HostError>,
    pub entities_near: fn(u32, Vec3, f32) -> Result<Vec<EntityInfo>, HostError>,
    pub count_item: fn(u32, u32) -> Result<u32, HostError>,
    pub quest_state_of: fn(u32, u32) -> Result<Option<QuestState>, HostError>,
    /// Its capability is already checked; a pending answer goes back to the asking instance.
    pub run_op: fn(u32, AdminOp, Reach, InstanceKind) -> Result<OpOutcome, OpError>,
    pub send_system_message: fn(u32, String) -> Result<(), HostError>,
    pub set_timer: fn(u64, TimerRepeat, u64) -> Result<u64, HostError>,
    pub cancel_timer: fn(u64),
    pub player_data: fn(u32) -> Result<Option<Vec<u8>>, HostError>,
    pub set_player_data: fn(u32, Option<Vec<u8>>) -> Result<(), HostError>,
    /// A `ScriptLib` function by name, its capability already checked.
    pub script_call: fn(&str, LuaValues) -> Result<LuaValues, HostError>,
    /// Its capability and decode already checked, as for `inject_from_client`.
    pub send_to_client: fn(PacketTarget, Packet) -> Result<(), HostError>,
    pub inject_from_client: fn(PacketTarget, MessageKind, Bytes) -> Result<(), HostError>,
}

static IMPORTS: OnceLock<GameImports> = OnceLock::new();

/// Called once by the game before its first world call.
///
/// A second call keeps the first table.
pub fn install_game_imports(imports: GameImports) {
    let _ = IMPORTS.set(imports);
}

/// The installed table, for a world or thread instance only.
pub(crate) fn imports(kind: InstanceKind) -> Result<&'static GameImports, HostError> {
    if matches!(kind, InstanceKind::Service | InstanceKind::Worker(_)) {
        return Err(HostError::WrongInstance);
    }

    IMPORTS
        .get()
        .ok_or_else(|| unsupported("the game interface outside a game"))
}

/// `<family>.` and the name in lowercase, since permission words have no capitals.
fn script_node(family: &str, name: &str) -> Result<String, HostError> {
    let node = format!("{family}.{}", name.to_ascii_lowercase());
    let word = name.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if !word || PermissionNode::parse(&node).is_err() {
        return Err(HostError::InvalidArgument(format!(
            "`{name}` is no ScriptLib name"
        )));
    }

    Ok(node)
}

impl InstanceState {
    fn game_read(&self) -> Result<&'static GameImports, HostError> {
        self.require(GAME_READ)?;
        imports(self.kind())
    }

    fn checked_op(&mut self, op: WitAdminOp) -> Result<(AdminOp, Reach), OpError> {
        let op = admin_op(op);
        let node = write_node(&op);
        if self.require(&node).is_err() {
            return Err(OpError::Denied(node));
        }
        self.mutate()
            .map_err(|_| OpError::Unavailable("the mutations of this call are used up".into()))?;

        let reach = match self.require(ADMIN_OP) {
            Ok(()) => Reach::Region,
            Err(_) => Reach::World,
        };

        Ok((op, reach))
    }
}

impl game::Host for InstanceState {
    fn player(&mut self, uid: u32) -> Result<Option<PlayerInfo>, HostError> {
        (self.game_read()?.player)(uid)
    }

    fn players_in_world(&mut self) -> Result<Vec<u32>, HostError> {
        (self.game_read()?.players_in_world)()
    }

    fn entity(&mut self, entity_id: u32) -> Result<Option<EntityInfo>, HostError> {
        (self.game_read()?.entity)(entity_id)
    }

    fn entities_near(
        &mut self,
        scene_id: u32,
        pos: Vec3,
        radius: f32,
    ) -> Result<Vec<EntityInfo>, HostError> {
        (self.game_read()?.entities_near)(scene_id, pos, radius)
    }

    fn count_item(&mut self, uid: u32, item: u32) -> Result<u32, HostError> {
        (self.game_read()?.count_item)(uid, item)
    }

    fn quest_state_of(&mut self, uid: u32, quest_id: u32) -> Result<Option<QuestState>, HostError> {
        (self.game_read()?.quest_state_of)(uid, quest_id)
    }

    fn run_op(&mut self, uid: u32, op: WitAdminOp) -> Result<OpOutcome, OpError> {
        let (op, reach) = self.checked_op(op)?;
        let imports = imports(self.kind()).map_err(|error| match error {
            HostError::Unavailable(why) => OpError::Unavailable(why),
            _ => OpError::Unavailable("run-op needs a world or thread instance".into()),
        })?;

        (imports.run_op)(uid, op, reach, self.kind())
    }

    fn send_system_message(&mut self, uid: u32, text: String) -> Result<(), HostError> {
        self.require(SYSTEM_MESSAGE)?;
        self.mutate()?;
        (imports(self.kind())?.send_system_message)(uid, text)
    }
}

impl script::Host for InstanceState {
    fn call(&mut self, name: String, args: LuaValues) -> Result<LuaValues, HostError> {
        self.require(&script_node(SCRIPT_CALL, &name)?)?;
        self.mutate()?;
        (imports(self.kind())?.script_call)(&name, args)
    }

    fn define(&mut self, name: String) -> Result<(), HostError> {
        self.registering()?;
        self.require(&script_node(SCRIPT_DEFINE, &name)?)?;
        let service = self.plugin().identity().kind;
        if service != ServiceKind::Game {
            let service = service.label();
            return Err(HostError::Unavailable(format!(
                "{service} runs no scene Lua"
            )));
        }

        let mut registrations = self.code().registrations_mut();
        if registrations.scripts().len() >= MAX_DEFINITIONS {
            return Err(HostError::LimitReached("script definitions".into()));
        }
        registrations.define_script(name);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Loaded;
    use crate::wit::game::Host as _;
    use crate::wit::script::Host as _;
    use crate::wit::types::ItemCount;

    const GRANT: &str = "game.write.grant_items";

    fn grant() -> WitAdminOp {
        WitAdminOp::GrantItems(vec![ItemCount { item: 202, count: 1 }])
    }

    fn no_values() -> LuaValues {
        LuaValues { values: Vec::new(), tables: Vec::new() }
    }

    #[test]
    fn a_read_without_its_capability_answers_denied() {
        let loaded = Loaded::new("game-read-denied", "noop", &[]);
        let read = loaded
            .world(1)
            .call(|_, store| Ok(store.data_mut().players_in_world()));
        assert!(matches!(read, Ok(Err(HostError::Denied(node))) if node == GAME_READ));
    }

    #[test]
    fn a_call_makes_at_most_64_mutations_and_the_next_call_starts_over() {
        let loaded = Loaded::new("mutations", "noop", &[SYSTEM_MESSAGE]);
        let mut world = loaded.world(1);
        let mut send = || {
            world.call(|_, store| {
                let state = store.data_mut();
                let sent: Vec<_> = (0..=64)
                    .map(|_| state.send_system_message(1, "hi".into()))
                    .collect();
                Ok(sent)
            })
        };

        for sent in [send().unwrap(), send().unwrap()] {
            assert!(!matches!(sent[63], Err(HostError::LimitReached(_))));
            assert!(matches!(sent[64], Err(HostError::LimitReached(_))));
        }
    }

    #[test]
    fn a_service_instance_has_no_world_to_read() {
        assert!(matches!(
            imports(InstanceKind::Service),
            Err(HostError::WrongInstance)
        ));
    }

    #[test]
    fn an_op_kind_the_plugin_was_not_granted_is_denied_by_its_node() {
        let loaded = Loaded::new("op-denied", "noop", &[GRANT]);
        let ran = loaded.world(1).call(|_, store| {
            let teleport = WitAdminOp::TeleportToPlayer(10_002);
            Ok(store.data_mut().run_op(10_001, teleport))
        });

        assert!(
            matches!(ran, Ok(Err(OpError::Denied(node))) if node == "game.write.teleport_to_player")
        );
    }

    #[test]
    fn a_granted_op_kind_passes_its_check_and_counts_as_a_mutation() {
        let loaded = Loaded::new("op-granted", "noop", &[GRANT]);
        let ran = loaded.world(1).call(|_, store| {
            let ran = store.data_mut().run_op(10_001, grant());
            Ok((ran, store.data().mutations))
        });

        let (ran, mutations) = ran.unwrap();
        assert!(matches!(ran, Err(OpError::Unavailable(_))), "{ran:?}");
        assert_eq!(mutations, 1);
    }

    #[test]
    fn script_call_needs_the_node_of_its_function() {
        let loaded = Loaded::new(
            "script-call",
            "noop",
            &["script.call.getgroupvariablevalue"],
        );
        let called = loaded.world(1).call(|_, store| {
            let state = store.data_mut();
            let set = state.call("SetGroupVariableValue".into(), no_values());
            let get = state.call("GetGroupVariableValue".into(), no_values());
            Ok((set, get))
        });

        let (set, get) = called.unwrap();
        let denied = "script.call.setgroupvariablevalue";
        assert!(matches!(set, Err(HostError::Denied(node)) if node == denied));
        assert!(matches!(get, Err(HostError::Unavailable(_))), "{get:?}");
    }

    #[test]
    fn script_call_refuses_a_name_no_permission_word_can_hold() {
        let loaded = Loaded::new("script-call-name", "noop", &["script.call.*"]);
        let called = loaded
            .world(1)
            .call(|_, store| Ok(store.data_mut().call("Get.Var".into(), no_values())));

        assert!(matches!(called, Ok(Err(HostError::InvalidArgument(_)))));
    }
}
