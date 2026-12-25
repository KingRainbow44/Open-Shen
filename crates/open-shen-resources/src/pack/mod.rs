mod archive;
pub(crate) mod layers;
pub(crate) mod manifest;

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{panic, thread};

use open_shen_types::SceneId;
use tracing::warn;

use crate::config::ResourcesConfig;
use crate::error::PackError;
use crate::pack::archive::ZipPack;
use crate::pack::manifest::{MANIFEST_PATH, PackManifest};

const SCRIPTS_DIR: &str = "Scripts";
/// Not the core count: on network storage a reader mostly waits.
const READERS: usize = 32;

/// A scene's own `Scene/<id>/scene<id>.lua`, keyed like `read_scripts` keys it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneMetaScript {
    pub scene: SceneId,
    pub path: String,
    pub source: Vec<u8>,
}

/// The pack named by `resources.path`: a directory, or a `.zip` holding one.
pub struct PackDir {
    root: PathBuf,
    source: PackSource,
    manifest: PackManifest,
    /// Plugin `overlay/` folders, highest priority first.
    layers: Vec<PathBuf>,
}

enum PackSource {
    Dir(PathBuf),
    Zip(ZipPack),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth {
    Top,
    All,
}

impl PackDir {
    /// Reads the plugin overlays `install_plugin_overlays` set, if any, under `Server/`.
    pub fn open(config: &ResourcesConfig) -> Result<Self, PackError> {
        Self::open_layered(config, layers::installed())
    }

    fn open_layered(config: &ResourcesConfig, layers: Vec<PathBuf>) -> Result<Self, PackError> {
        let root = config.path.clone();
        let root_error = |source| PackError::Io { path: root.display().to_string(), source };
        let source = match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => PackSource::Dir(root.clone()),
            Ok(_) if is_zip(&root) => PackSource::Zip(ZipPack::open(&root)?),
            Ok(_) => return Err(root_error(ErrorKind::NotADirectory.into())),
            Err(source) if source.kind() == ErrorKind::NotFound => {
                return Err(PackError::Missing(root));
            }
            Err(source) => return Err(root_error(source)),
        };

        let bytes = source.read(MANIFEST_PATH)?;
        let text = String::from_utf8(bytes).map_err(|error| PackError::Io {
            path: MANIFEST_PATH.to_owned(),
            source: io::Error::new(ErrorKind::InvalidData, error),
        })?;

        let manifest = PackManifest::parse(&text)?;

        Ok(Self { root, source, manifest, layers })
    }

    /// `resources.path` as configured: the pack directory or the zip file.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &PackManifest {
        &self.manifest
    }

    pub fn exists(&self, relative: &str) -> bool {
        confine(relative).is_ok_and(|relative| {
            let layered =
                layers::inside(&relative).is_some_and(|inner| layers::exists(&self.layers, inner));
            self.source.exists(&relative) || layered
        })
    }

    /// Every `Scripts/**/*.lua`, keyed by its `/`-separated path under `Scripts/`. None without it.
    pub fn read_scripts(&self) -> Result<Vec<(String, Vec<u8>)>, PackError> {
        let names = self.list_scripts(SCRIPTS_DIR)?;
        let sources = self.side_by_side(&names, |name| self.read(&join(SCRIPTS_DIR, name)));
        let sources = sources.into_iter().collect::<Result<Vec<_>, _>>()?;

        Ok(names.into_iter().zip(sources).collect())
    }

    /// `read` of every name on many threads, the results in the order of `names`.
    pub(crate) fn side_by_side<T: Send>(
        &self,
        names: &[String],
        read: impl Fn(&str) -> T + Sync,
    ) -> Vec<T> {
        let next = AtomicUsize::new(0);
        let drain = || {
            let mut done = Vec::new();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(name) = names.get(index) else {
                    return done;
                };
                done.push((index, read(name)));
            }
        };

        let mut done = thread::scope(|scope| {
            let readers = self.source.readers().min(names.len());
            // One that fails to start only leaves more to the others.
            let started: Vec<_> = (1..readers)
                .map_while(|_| thread::Builder::new().spawn_scoped(scope, drain).ok())
                .collect();
            let mut done = drain();
            for reader in started {
                let rest = reader.join();
                done.extend(rest.unwrap_or_else(|panic| panic::resume_unwind(panic)));
            }

            done
        });
        done.sort_unstable_by_key(|(index, _)| *index);

        done.into_iter().map(|(_, result)| result).collect()
    }

    /// A missing `directory` is no scripts: a pack may ship tables alone.
    fn list_scripts(&self, directory: &str) -> Result<Vec<String>, PackError> {
        match self.list(directory, ".lua", Depth::All) {
            Err(PackError::Io { path, source })
                if path == directory && source.kind() == ErrorKind::NotFound =>
            {
                warn!("the pack has no {directory}/; reading it as no scripts");
                Ok(Vec::new())
            }
            listed => listed,
        }
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Vec<u8>, PackError> {
        let relative = confine(relative)?;
        let Some(inner) = layers::inside(&relative).filter(|_| !self.layers.is_empty()) else {
            return self.source.read(&relative);
        };

        let own = layers::absent(self.source.read(&relative))?;
        let merged = layers::merge(&relative, own, &self.layers, inner)?;

        merged.ok_or_else(|| PackError::Io { path: relative, source: ErrorKind::NotFound.into() })
    }

    /// Files under `directory` ending in `extension`, as paths relative to it, unsorted.
    pub(crate) fn list(
        &self,
        directory: &str,
        extension: &str,
        depth: Depth,
    ) -> Result<Vec<String>, PackError> {
        let directory = confine(directory)?;
        let listed = self.source.list(&directory, extension, depth);
        let Some(inner) =
            layers::inside(&directory).filter(|inner| layers::exists(&self.layers, inner))
        else {
            return listed;
        };

        let own = match listed {
            Err(PackError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => Vec::new(),
            listed => listed?,
        };

        layers::list(&self.layers, inner, extension, depth, own)
    }
}

impl PackSource {
    /// A zip hands out one entry at a time.
    fn readers(&self) -> usize {
        match self {
            Self::Dir(_) => READERS,
            Self::Zip(_) => 1,
        }
    }

    fn read(&self, relative: &str) -> Result<Vec<u8>, PackError> {
        match self {
            Self::Dir(root) => fs::read(root.join(relative))
                .map_err(|source| PackError::Io { path: relative.to_owned(), source }),
            Self::Zip(zip) => zip.read(relative),
        }
    }

    fn exists(&self, relative: &str) -> bool {
        match self {
            Self::Dir(root) => root.join(relative).exists(),
            Self::Zip(zip) => zip.exists(relative),
        }
    }

    fn list(
        &self,
        directory: &str,
        extension: &str,
        depth: Depth,
    ) -> Result<Vec<String>, PackError> {
        match self {
            Self::Dir(root) => {
                let mut names = Vec::new();
                list_dir(root, directory, "", extension, depth, &mut names)?;

                Ok(names)
            }
            Self::Zip(zip) => zip.list(directory, extension, depth),
        }
    }
}

/// `prefix` is the path of `directory` below the one `list` was asked for.
fn list_dir(
    root: &Path,
    directory: &str,
    prefix: &str,
    extension: &str,
    depth: Depth,
    names: &mut Vec<String>,
) -> Result<(), PackError> {
    let io_error = |source| PackError::Io { path: directory.to_owned(), source };
    for entry in fs::read_dir(root.join(directory)).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let path = entry.path();
        let name = path.file_name().unwrap_or_default();
        // The listing knows the type; asking the file itself costs a disk access each.
        let kind = entry.file_type().map_err(io_error)?;
        let is_link = kind.is_symlink();
        let is_dir = depth == Depth::All && (kind.is_dir() || (is_link && path.is_dir()));
        let is_file = kind.is_file() || (is_link && path.is_file());
        if !is_dir && (!name.as_encoded_bytes().ends_with(extension.as_bytes()) || !is_file) {
            continue;
        }

        let Some(name) = name.to_str() else {
            return Err(io_error(io::Error::new(
                ErrorKind::InvalidFilename,
                format!("{} is not UTF-8", name.display()),
            )));
        };

        if is_dir {
            let nested = format!("{prefix}{name}/");
            list_dir(
                root,
                &join(directory, name),
                &nested,
                extension,
                depth,
                names,
            )?;
        } else {
            names.push(format!("{prefix}{name}"));
        }
    }

    Ok(())
}

pub(crate) fn join(directory: &str, name: &str) -> String {
    if directory.is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    }
}

/// Only each scene folder's own meta script, never its block or group scripts.
pub fn scene_meta_scripts(scripts: &[(String, Vec<u8>)]) -> Vec<SceneMetaScript> {
    let metas = scripts.iter().filter_map(|(path, source)| {
        let scene = scene_meta_id(path.strip_prefix("Scene/")?)?;
        Some(SceneMetaScript { scene, path: path.clone(), source: source.clone() })
    });

    metas.collect()
}

/// `3/scene3.lua` under `Scripts/Scene`.
///
/// `3/scene3_block3001.lua` and `3/scene4.lua` are not.
fn scene_meta_id(name: &str) -> Option<SceneId> {
    let (folder, file) = name.split_once('/')?;
    let id: u32 = folder.parse().ok()?;
    let named = file.strip_prefix("scene")?.strip_suffix(".lua")?;

    (named == folder).then_some(SceneId(id))
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

/// Refuses absolute paths and `..`, which `Path::join` would follow out of the pack.
fn confine(relative: &str) -> Result<String, PackError> {
    let mut parts = Vec::new();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str().unwrap_or_default()),
            Component::CurDir => {}
            _ => {
                return Err(PackError::Io {
                    path: relative.to_owned(),
                    source: io::Error::new(ErrorKind::InvalidInput, "path leaves the pack root"),
                });
            }
        }
    }

    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::archive::tests::{MANIFEST, TempPath, open_zip, zip_bytes};

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pack-minimal");

    fn fixture() -> PackDir {
        PackDir::open(&ResourcesConfig { path: PathBuf::from(FIXTURE) }).unwrap()
    }

    fn dir_pack(temp: &TempPath, files: &[(&str, &[u8])]) -> PackDir {
        for (relative, contents) in [("pack.toml", MANIFEST.as_bytes())].iter().chain(files) {
            let path = temp.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }

        PackDir::open(&ResourcesConfig { path: temp.0.clone() }).unwrap()
    }

    fn zip_pack(temp: &TempPath, files: &[(&str, &[u8])]) -> PackDir {
        let mut all = vec![("pack.toml", MANIFEST.as_bytes())];
        all.extend_from_slice(files);

        open_zip(temp, &zip_bytes(&all)).unwrap()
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

    #[test]
    fn read_scripts_keys_each_lua_file_by_its_path_under_scripts() {
        let files: [(&str, &[u8]); 4] = [
            ("Scripts/Common/Base.lua", b"base = 1"),
            ("Scripts/Scene/3/scene3_group133001004.lua", b"group = 1"),
            ("Scripts/Scene/3/scene3_point_array.json", b"[]"),
            ("ExcelBinOutput/Stray.lua", b"stray = 1"),
        ];
        let dir = TempPath::new("scripts-dir");
        let zip = TempPath::new("scripts.zip");

        for pack in [dir_pack(&dir, &files), zip_pack(&zip, &files)] {
            let mut scripts = pack.read_scripts().unwrap();
            scripts.sort();

            assert_eq!(
                scripts,
                [
                    ("Common/Base.lua".to_owned(), b"base = 1".to_vec()),
                    (
                        "Scene/3/scene3_group133001004.lua".to_owned(),
                        b"group = 1".to_vec()
                    ),
                ]
            );
        }
    }

    #[test]
    fn many_scripts_read_side_by_side_keep_their_own_source() {
        let files: Vec<(String, Vec<u8>)> = (0..500)
            .map(|n| {
                (
                    format!("Scripts/Common/C{n}.lua"),
                    format!("n = {n}").into_bytes(),
                )
            })
            .collect();
        let files: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, source)| (name.as_str(), source.as_slice()))
            .collect();
        let dir = TempPath::new("many-scripts-dir");

        let scripts = dir_pack(&dir, &files).read_scripts().unwrap();

        assert_eq!(scripts.len(), files.len());
        for (name, source) in scripts {
            let number = name.trim_start_matches("Common/C").trim_end_matches(".lua");
            assert_eq!(source, format!("n = {number}").into_bytes(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_script_that_vanishes_after_the_listing_fails_the_read_by_its_name() {
        let dir = TempPath::new("vanished-script-dir");
        let pack = dir_pack(&dir, &[("Scripts/Common/Kept.lua", b"kept = 1")]);
        let names = ["Scripts/Common/Kept.lua", "Scripts/Common/Gone.lua"].map(str::to_owned);

        let read = pack.side_by_side(&names, |name| pack.read(name));

        assert_eq!(read[0].as_deref().unwrap(), b"kept = 1");
        assert!(matches!(&read[1], Err(PackError::Io { path, .. }) if *path == names[1]));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_or_file_is_listed_like_its_target() {
        let dir = TempPath::new("linked-dir");
        let target = TempPath::new("linked-target");
        let pack = dir_pack(&dir, &[("Scripts/Common/Own.lua", b"own = 1")]);
        dir_pack(&target, &[("Quest/Linked.lua", b"linked = 1")]);
        let link = |to: &str, name: &str| {
            std::os::unix::fs::symlink(target.0.join(to), dir.0.join("Scripts").join(name))
                .unwrap();
        };
        link("Quest", "Quest");
        link("Quest/Linked.lua", "File.lua");

        let mut names = pack.list(SCRIPTS_DIR, ".lua", Depth::All).unwrap();
        names.sort();

        assert_eq!(names, ["Common/Own.lua", "File.lua", "Quest/Linked.lua"]);
    }

    #[test]
    fn scene_meta_scripts_are_only_each_scene_folders_own_script() {
        let files: [(&str, &[u8]); 6] = [
            ("Scripts/Scene/3/scene3.lua", b"scene = 3"),
            ("Scripts/Scene/20011/scene20011.lua", b"scene = 20011"),
            ("Scripts/Scene/3/scene3_block3001.lua", b"block = 1"),
            ("Scripts/Scene/3/scene3_group133001004.lua", b"group = 1"),
            ("Scripts/Scene/3/scene4.lua", b"stray = 1"),
            ("Scripts/Scene/groups_replacement.lua", b"stray = 2"),
        ];
        let dir = TempPath::new("scene-meta-dir");
        let zip = TempPath::new("scene-meta.zip");

        for pack in [dir_pack(&dir, &files), zip_pack(&zip, &files)] {
            let mut scripts = scene_meta_scripts(&pack.read_scripts().unwrap());
            scripts.sort_by_key(|script| script.scene);

            let expected = [
                SceneMetaScript {
                    scene: SceneId(3),
                    path: "Scene/3/scene3.lua".to_owned(),
                    source: b"scene = 3".to_vec(),
                },
                SceneMetaScript {
                    scene: SceneId(20011),
                    path: "Scene/20011/scene20011.lua".to_owned(),
                    source: b"scene = 20011".to_vec(),
                },
            ];
            assert_eq!(scripts, expected);
        }
    }

    #[test]
    fn a_pack_without_a_scene_folder_reads_as_no_scene_meta_scripts() {
        let dir = TempPath::new("no-scene-dir");
        let zip = TempPath::new("no-scene.zip");
        let files: &[(&str, &[u8])] = &[("Scripts/Common/Base.lua", b"base = 1")];

        for pack in [dir_pack(&dir, files), zip_pack(&zip, files)] {
            assert_eq!(scene_meta_scripts(&pack.read_scripts().unwrap()), []);
        }
    }

    #[test]
    fn a_pack_without_a_scripts_folder_reads_as_no_scripts() {
        let dir = TempPath::new("no-scripts-dir");
        let zip = TempPath::new("no-scripts.zip");

        for pack in [dir_pack(&dir, &[]), zip_pack(&zip, &[])] {
            assert_eq!(pack.read_scripts().unwrap(), []);
            assert_eq!(scene_meta_scripts(&pack.read_scripts().unwrap()), []);
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_scripts_reports_a_file_name_that_is_not_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let temp = TempPath::new("scripts-utf8");
        let pack = dir_pack(&temp, &[("Scripts/Gadget/a.lua", b"a = 1")]);
        let name = OsStr::from_bytes(b"bad\xff.lua");
        fs::write(temp.0.join("Scripts/Gadget").join(name), "x = 1").unwrap();

        let error = pack.read_scripts().unwrap_err();

        let PackError::Io { path, source } = &error else {
            panic!("{error:?}");
        };

        assert_eq!(
            (path.as_str(), source.kind()),
            ("Scripts/Gadget", ErrorKind::InvalidFilename)
        );
    }
}
