use std::fs;
use std::path::{Path, PathBuf};

use crate::config::ResourcesConfig;
use crate::error::PackError;
use crate::manifest::{MANIFEST_PATH, PackManifest};

pub struct PackDir {
    root: PathBuf,
    manifest: PackManifest,
}

impl PackDir {
    pub fn open(config: &ResourcesConfig) -> Result<Self, PackError> {
        if !config.path.is_dir() {
            return Err(PackError::Missing(config.path.clone()));
        }
        let root = config.path.clone();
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
        self.root.join(relative).exists()
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Vec<u8>, PackError> {
        fs::read(self.root.join(relative)).map_err(|source| PackError::Io {
            path: relative.to_owned(),
            source,
        })
    }
}
