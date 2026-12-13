//! The `storage` imports: player data through the game, local and world rows held in this process.

use crate::imports::game;
use crate::imports::kv;
use crate::instance::state::InstanceState;
use crate::plugin::store::StoreError;
use crate::wit::storage;
use crate::wit::types::HostError;

const STORAGE_LOCAL: &str = "storage.local";
const STORAGE_PLAYER: &str = "storage.player";

impl storage::Host for InstanceState {
    fn player_get(&mut self, uid: u32) -> Result<Option<Vec<u8>>, HostError> {
        self.require(STORAGE_PLAYER)?;
        (game::imports(self.kind())?.player_data)(uid)
    }

    fn player_set(&mut self, uid: u32, value: Option<Vec<u8>>) -> Result<(), HostError> {
        self.require(STORAGE_PLAYER)?;
        self.mutate()?;
        (game::imports(self.kind())?.set_player_data)(uid, value)
    }

    fn kv_get(&mut self, key: String) -> Result<u64, HostError> {
        kv::get(self, key)
    }

    fn kv_put(&mut self, key: String, value: Vec<u8>) -> Result<u64, HostError> {
        kv::put(self, key, value)
    }

    fn kv_delete(&mut self, key: String) -> Result<u64, HostError> {
        kv::delete(self, key)
    }

    fn kv_list(&mut self, prefix: String) -> Result<u64, HostError> {
        kv::list(self, prefix)
    }

    fn kv_cas(
        &mut self,
        key: String,
        expected: Option<u64>,
        value: Option<Vec<u8>>,
    ) -> Result<u64, HostError> {
        kv::cas(self, key, expected, value)
    }

    fn kv_watch(&mut self, prefix: String) -> Result<(), HostError> {
        kv::watch(self, prefix)
    }

    fn local_get(&mut self, key: String) -> Result<Option<Vec<u8>>, HostError> {
        self.require(STORAGE_LOCAL)?;
        Ok(self.plugin().local().get(&key))
    }

    fn local_set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), HostError> {
        self.require(STORAGE_LOCAL)?;
        let cap = self.plugin().store_cap();
        self.plugin()
            .local()
            .set(key, value, cap)
            .map_err(store_error)
    }

    fn local_cas(
        &mut self,
        key: String,
        expected: Option<Vec<u8>>,
        value: Option<Vec<u8>>,
    ) -> Result<bool, HostError> {
        self.require(STORAGE_LOCAL)?;
        let cap = self.plugin().store_cap();
        self.plugin()
            .local()
            .cas(key, expected.as_deref(), value, cap)
            .map_err(store_error)
    }

    fn world_get(&mut self, key: String) -> Result<Option<Vec<u8>>, HostError> {
        let world = self.world.ok_or(HostError::WrongInstance)?;

        Ok(self.plugin().worlds().get(world, &key))
    }

    fn world_set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), HostError> {
        let world = self.world.ok_or(HostError::WrongInstance)?;

        let cap = self.plugin().store_cap();
        self.plugin()
            .worlds()
            .set(world, key, value, cap)
            .map_err(store_error)
    }
}

fn store_error(error: StoreError) -> HostError {
    match error {
        StoreError::Full | StoreError::OutOfBytes => HostError::LimitReached(error.to_string()),
        StoreError::KeyTooLong | StoreError::ValueTooLong => {
            HostError::InvalidArgument(error.to_string())
        }
    }
}
