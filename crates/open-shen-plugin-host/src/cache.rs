use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use tracing::{debug, warn};
use wasmtime::Engine;
use wasmtime::component::Component;

use crate::host::hex;

const KEY_FILE: &str = "plugin-cache.key";
const KEY_BYTES: usize = 32;
const TAG_BYTES: usize = 32;

/// Compiled plugins under `[plugins] cache_dir`, keyed by module hash and engine config.
///
/// Each file carries an HMAC under a key only this host knows, since `deserialize` trusts its input.
pub(crate) struct CompileCache {
    dir: PathBuf,
    key: [u8; KEY_BYTES],
}

impl CompileCache {
    /// Creates the folder and the key on first use.
    pub(crate) fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let key_path = dir.join(KEY_FILE);
        let key = match fs::read(&key_path) {
            Ok(bytes) => bytes.try_into().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "the cache key is not 32 bytes")
            })?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => write_key(&key_path)?,
            Err(error) => return Err(error),
        };

        Ok(Self { dir: dir.to_owned(), key })
    }

    /// Compiles `wasm`, or loads the copy this cache wrote for it.
    pub(crate) fn component(
        &self,
        engine: &Engine,
        wasm: &[u8],
        sha256: &[u8; 32],
    ) -> wasmtime::Result<Component> {
        let name = file_name(engine, sha256);
        let path = self.dir.join(&name);
        if let Some(component) = self.load(engine, &path, &name) {
            return Ok(component);
        }

        let component = Component::new(engine, wasm)?;
        if let Err(error) = self.store(&path, &name, &component) {
            warn!("plugin cache: could not write {}: {error}", path.display());
        }

        Ok(component)
    }

    fn load(&self, engine: &Engine, path: &Path, name: &str) -> Option<Component> {
        let file = fs::read(path).ok()?;
        let (tag, artifact) = file.split_at_checked(TAG_BYTES)?;
        if self.mac(name, artifact).verify_slice(tag).is_err() {
            warn!(
                "plugin cache: {} was not written by this host",
                path.display()
            );
            return None;
        }

        // SAFETY: the tag proves this host serialised these bytes under this name.
        match unsafe { Component::deserialize(engine, artifact) } {
            Ok(component) => Some(component),
            Err(error) => {
                debug!("plugin cache: {} is stale: {error}", path.display());
                None
            }
        }
    }

    fn store(&self, path: &Path, name: &str, component: &Component) -> wasmtime::Result<()> {
        let artifact = component.serialize()?;
        let tag = self.mac(name, &artifact).finalize().into_bytes();

        let mut file = fs::File::create(path)?;
        file.write_all(&tag)?;
        file.write_all(&artifact)?;

        Ok(())
    }

    fn mac(&self, name: &str, artifact: &[u8]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("HMAC takes any key length");
        mac.update(name.as_bytes());
        mac.update(artifact);

        mac
    }
}

fn file_name(engine: &Engine, sha256: &[u8; 32]) -> String {
    let mut hasher = DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    let module = hex(sha256);

    format!("{module}-{:016x}.cwasm", hasher.finish())
}

fn write_key(path: &Path) -> io::Result<[u8; KEY_BYTES]> {
    let key: [u8; KEY_BYTES] = rand::random();
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(&key)?;

    Ok(key)
}

#[cfg(test)]
mod tests {
    use sha2::Digest;

    use super::*;
    use crate::engine::engine;
    use crate::testing::{TempDir, fixture};

    #[test]
    fn a_reopened_cache_loads_the_file_it_wrote() {
        let dir = TempDir::new("cache-reuse");
        let wasm = fixture("noop");
        let sha256 = Sha256::digest(&wasm).into();
        let name = file_name(engine(), &sha256);

        let cache = CompileCache::open(dir.path()).unwrap();
        cache.component(engine(), &wasm, &sha256).unwrap();

        let reopened = CompileCache::open(dir.path()).unwrap();
        assert!(
            reopened
                .load(engine(), &dir.path().join(&name), &name)
                .is_some()
        );
    }

    #[test]
    fn a_file_this_host_did_not_write_is_never_deserialised() {
        let dir = TempDir::new("cache-forged");
        let wasm = fixture("noop");
        let sha256 = Sha256::digest(&wasm).into();
        let name = file_name(engine(), &sha256);

        let cache = CompileCache::open(dir.path()).unwrap();
        let artifact = Component::new(engine(), &wasm)
            .unwrap()
            .serialize()
            .unwrap();
        let mut forged = vec![0; TAG_BYTES];
        forged.extend_from_slice(&artifact);
        fs::write(dir.path().join(&name), forged).unwrap();

        assert!(
            cache
                .load(engine(), &dir.path().join(&name), &name)
                .is_none()
        );
        assert!(cache.component(engine(), &wasm, &sha256).is_ok());
    }
}
