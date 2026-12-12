//! The `game` imports and world timers, answered by the game's glue for the running world call.

use std::sync::OnceLock;

use crate::state::InstanceState;
use crate::unsupported::unsupported;
use crate::wit::events::QuestState;
use crate::wit::game::{self, AdminOp, EntityInfo, OpError, OpOutcome, PlayerInfo};
use crate::wit::host::TimerRepeat;
use crate::wit::types::{HostError, InstanceKind, Vec3};

const GAME_READ: &str = "game.read";
const SYSTEM_MESSAGE: &str = "game.write.system_message";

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
    pub send_system_message: fn(u32, String) -> Result<(), HostError>,
    pub set_timer: fn(u64, TimerRepeat, u64) -> Result<u64, HostError>,
    pub cancel_timer: fn(u64),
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

impl InstanceState {
    fn game_read(&self) -> Result<&'static GameImports, HostError> {
        self.require(GAME_READ)?;
        imports(self.kind())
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

    fn run_op(&mut self, _uid: u32, _op: AdminOp) -> Result<OpOutcome, OpError> {
        Err(OpError::Unavailable(
            "game.run-op is not supported on this server yet".into(),
        ))
    }

    fn send_system_message(&mut self, uid: u32, text: String) -> Result<(), HostError> {
        self.require(SYSTEM_MESSAGE)?;
        self.mutate()?;
        (imports(self.kind())?.send_system_message)(uid, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Loaded;
    use crate::wit::game::Host as _;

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
}
