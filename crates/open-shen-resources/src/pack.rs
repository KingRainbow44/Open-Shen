use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::config::ResourcesConfig;
use crate::error::PackError;
use crate::manifest::{MANIFEST_PATH, PackManifest};

pub struct PackDir {
    root: PathBuf,
    manifest: PackManifest,
}

impl PackDir {
    pub fn open(config: &ResourcesConfig) -> Result<Self, PackError> {
        let root = config.path.clone();
        let root_error = |source| PackError::Io {
            path: root.display().to_string(),
            source,
        };
        match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(root_error(ErrorKind::NotADirectory.into())),
            Err(source) if source.kind() == ErrorKind::NotFound => {
                return Err(PackError::Missing(root));
            }
            Err(source) => return Err(root_error(source)),
        }
        let text =
            fs::read_to_string(root.join(MANIFEST_PATH)).map_err(|source| PackError::Io {
                path: MANIFEST_PATH.to_owned(),
                source,
            })?;
        let manifest = PackManifest::parse(&text)?;
        Ok(Self { root, manifest })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &PackManifest {
        &self.manifest
    }

    /// Handed to `open-shen-lua`; this crate never reads the scripts.
    pub fn scripts_root(&self) -> PathBuf {
        self.root.join("Scripts")
    }

    pub fn exists(&self, relative: &str) -> bool {
        self.path(relative).is_ok_and(|path| path.exists())
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Vec<u8>, PackError> {
        fs::read(self.path(relative)?).map_err(|source| PackError::Io {
            path: relative.to_owned(),
            source,
        })
    }

    /// Refuses absolute paths and `..`, which `Path::join` would follow out of the pack.
    pub(crate) fn path(&self, relative: &str) -> Result<PathBuf, PackError> {
        let inside = Path::new(relative)
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
        if !inside {
            return Err(PackError::Io {
                path: relative.to_owned(),
                source: io::Error::new(ErrorKind::InvalidInput, "path leaves the pack root"),
            });
        }
        Ok(self.root.join(relative))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pack-minimal");

    fn fixture() -> PackDir {
        PackDir::open(&ResourcesConfig {
            path: PathBuf::from(FIXTURE),
        })
        .unwrap()
    }

    #[test]
    fn a_path_leaving_the_pack_root_is_refused() {
        let pack = fixture();

        let absolute = format!("{FIXTURE}/pack.toml");
        for relative in [
            "../pack-minimal/pack.toml",
            "a/../../pack-minimal/pack.toml",
            &absolute,
        ] {
            let error = pack.read(relative).unwrap_err();

            let PackError::Io { path, source } = &error else {
                panic!("{relative}: {error:?}");
            };
            assert_eq!(
                (path.as_str(), source.kind()),
                (relative, ErrorKind::InvalidInput)
            );
            assert!(!pack.exists(relative), "{relative}");
        }
    }

    #[test]
    fn a_path_inside_the_pack_root_is_read() {
        let pack = fixture();

        assert!(pack.exists("./pack.toml"));
        assert!(!pack.read("pack.toml").unwrap().is_empty());
    }
}
