use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use zip::ZipArchive;
use zip::result::ZipError;

use crate::error::PackError;
use crate::manifest::MANIFEST_PATH;
use crate::pack::Depth;

/// Largest decompressed entry; must stay above the pack's largest file, `TalkExcelConfigData`.
pub(crate) const MAX_ENTRY_BYTES: u64 = 256 << 20;

/// All declared sizes summed; must stay above a whole pack, as `read_scripts` holds every script.
pub(crate) const MAX_PACK_BYTES: u64 = 2 << 30;

/// A pack inside a `.zip`, at its root or under its one top-level folder.
pub(crate) struct ZipPack {
    // One lock for every area thread: decompression queues, parsing stays parallel.
    archive: Mutex<ZipArchive<File>>,
    /// Pack-relative name to archive index; directory entries keep their trailing `/`.
    entries: BTreeMap<String, usize>,
}

impl ZipPack {
    pub(crate) fn open(path: &Path) -> Result<Self, PackError> {
        let archive_error = |error| zip_error(&path.display().to_string(), error);
        let archive = File::open(path)
            .map_err(ZipError::Io)
            .and_then(ZipArchive::new)
            .map_err(archive_error)?;
        if archive.has_duplicate_names() {
            return Err(PackError::Zip {
                path: path.display().to_string(),
                message: "two entries share one name".to_owned(),
            });
        }
        let mut names = BTreeMap::new();
        let mut refused = Vec::new();
        let mut declared = 0u64;
        for index in 0..archive.len() {
            let entry = archive.by_index_data(index).map_err(archive_error)?;
            let name = entry.name().map_err(archive_error)?.into_owned();
            declared = declared.saturating_add(entry.size());
            if !is_confined(&name) {
                refused.push((name.clone(), "entry name leaves the pack root"));
            } else if entry.is_symlink() {
                refused.push((name.clone(), "symbolic link entries are refused"));
            }
            if names.insert(name.clone(), index).is_some() {
                refused.push((name, "two entries share one name"));
            }
        }
        let prefix = pack_prefix(&names);
        if let Some((name, message)) = refused.into_iter().next() {
            let relative = prefix
                .as_deref()
                .and_then(|prefix| name.strip_prefix(prefix));
            return Err(PackError::Zip {
                path: relative.unwrap_or(&name).to_owned(),
                message: message.to_owned(),
            });
        }
        if declared > MAX_PACK_BYTES {
            return Err(PackError::Zip {
                path: path.display().to_string(),
                message: format!("entries declare more than the {MAX_PACK_BYTES} byte pack cap"),
            });
        }
        let Some(prefix) = prefix else {
            return Err(PackError::Io {
                path: MANIFEST_PATH.to_owned(),
                source: io::Error::new(
                    ErrorKind::NotFound,
                    "no pack.toml at the zip root or in its one top-level folder",
                ),
            });
        };
        let entries = names
            .into_iter()
            .filter_map(|(name, index)| {
                let relative = name.strip_prefix(&prefix)?;
                (!relative.is_empty()).then(|| (relative.to_owned(), index))
            })
            .collect();
        Ok(Self {
            archive: Mutex::new(archive),
            entries,
        })
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Vec<u8>, PackError> {
        let Some(&index) = self.entries.get(relative) else {
            return Err(not_found(relative));
        };
        let mut archive = self.archive.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = archive
            .by_index(index)
            .map_err(|error| zip_error(relative, error))?;
        let declared = entry.size();
        read_capped(entry, declared, MAX_ENTRY_BYTES).map_err(|source| PackError::Io {
            path: relative.to_owned(),
            source,
        })
    }

    pub(crate) fn exists(&self, relative: &str) -> bool {
        relative.is_empty()
            || self.entries.contains_key(relative)
            || self.under(&format!("{relative}/")).next().is_some()
    }

    pub(crate) fn list(
        &self,
        directory: &str,
        extension: &str,
        depth: Depth,
    ) -> Result<Vec<String>, PackError> {
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        let mut found = directory.is_empty();
        let mut names = Vec::new();
        for name in self.under(&prefix) {
            found = true;
            let relative = &name[prefix.len()..];
            let nested = relative.contains('/');
            if name.ends_with('/') || (nested && depth == Depth::Top) {
                continue;
            }
            if relative.ends_with(extension) {
                names.push(relative.to_owned());
            }
        }
        if !found {
            return Err(not_found(directory));
        }
        Ok(names)
    }

    fn under<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a String> {
        self.entries
            .range(prefix.to_owned()..)
            .map(|(name, _)| name)
            .take_while(move |name| name.starts_with(prefix))
    }
}

/// Bars `/x`, `x/../y`, `x/./y`, `x//y` and `x\y`; a trailing `/` marks a directory entry.
fn is_confined(name: &str) -> bool {
    let name = name.strip_suffix('/').unwrap_or(name);
    !name.contains('\\')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `""` for a pack at the zip root, `"<folder>/"` for one under the zip's only top-level folder.
fn pack_prefix(names: &BTreeMap<String, usize>) -> Option<String> {
    if names.contains_key(MANIFEST_PATH) {
        return Some(String::new());
    }
    let (folder, _) = names.keys().next()?.split_once('/')?;
    let prefix = format!("{folder}/");
    let inside = names.keys().all(|name| name.starts_with(&prefix));
    (inside && names.contains_key(&format!("{prefix}{MANIFEST_PATH}"))).then_some(prefix)
}

/// Refuses a declared size past `cap`, then stops the stream one byte past the declared size.
fn read_capped(entry: impl Read, declared: u64, cap: u64) -> io::Result<Vec<u8>> {
    if declared > cap {
        return Err(io::Error::new(
            ErrorKind::FileTooLarge,
            format!("decompressed entry passes the {cap} byte cap"),
        ));
    }
    let mut bytes = Vec::new();
    entry.take(declared + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > declared {
        return Err(io::Error::new(
            ErrorKind::FileTooLarge,
            format!("decompressed entry passes its declared {declared} bytes"),
        ));
    }
    Ok(bytes)
}

fn not_found(relative: &str) -> PackError {
    PackError::Io {
        path: relative.to_owned(),
        source: ErrorKind::NotFound.into(),
    }
}

fn zip_error(path: &str, error: ZipError) -> PackError {
    match error {
        ZipError::Io(source) => PackError::Io {
            path: path.to_owned(),
            source,
        },
        other => PackError::Zip {
            path: path.to_owned(),
            message: other.to_string(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::io::{Cursor, ErrorKind, Write};
    use std::path::PathBuf;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::config::ResourcesConfig;
    use crate::json::read_dir;
    use crate::pack::PackDir;

    pub(crate) const MANIFEST: &str = include_str!("../tests/fixtures/pack-minimal/pack.toml");

    /// A file or directory under the system temp dir, removed on drop.
    pub(crate) struct TempPath(pub(crate) PathBuf);

    impl TempPath {
        pub(crate) fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("open-shen-resources-{}-{name}", std::process::id()));
            remove(&path);
            Self(path)
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            remove(&self.0);
        }
    }

    fn remove(path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_dir_all(path);
    }

    pub(crate) fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in files {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    pub(crate) fn open_zip(temp: &TempPath, bytes: &[u8]) -> Result<PackDir, PackError> {
        fs::write(&temp.0, bytes).unwrap();
        PackDir::open(&ResourcesConfig {
            path: temp.0.clone(),
        })
    }

    fn zip_error(error: &PackError) -> (&str, &str) {
        match error {
            PackError::Zip { path, message } => (path, message),
            other => panic!("{other:?}"),
        }
    }

    /// Writer-made names patched in place; the writer refuses what these tests need.
    fn patched(bytes: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
        assert_eq!(from.len(), to.len());
        let mut bytes = bytes;
        let mut at = 0;
        while let Some(offset) = bytes[at..]
            .windows(from.len())
            .position(|window| window == from)
        {
            let start = at + offset;
            bytes[start..start + to.len()].copy_from_slice(to);
            at = start + to.len();
        }
        bytes
    }

    /// Sets the central directory's uncompressed size of every entry under `Scripts/`.
    fn declaring(bytes: Vec<u8>, size: u32) -> Vec<u8> {
        let mut bytes = bytes;
        let mut at = 0;
        while let Some(offset) = bytes[at..].windows(4).position(|w| w == b"PK\x01\x02") {
            let header = at + offset;
            let name_len = u16::from_le_bytes([bytes[header + 28], bytes[header + 29]]) as usize;
            if bytes[header + 46..header + 46 + name_len].starts_with(b"Scripts/") {
                bytes[header + 24..header + 28].copy_from_slice(&size.to_le_bytes());
            }
            at = header + 46;
        }
        bytes
    }

    #[test]
    fn an_entry_past_the_cap_or_its_declared_size_is_refused() {
        assert_eq!(read_capped(&[7u8; 10][..], 10, 10).unwrap(), [7u8; 10]);

        let declared = read_capped(&[7u8; 4][..], 11, 10).unwrap_err();
        let streamed = read_capped(&[7u8; 5][..], 4, 10).unwrap_err();

        assert_eq!(declared.kind(), ErrorKind::FileTooLarge);
        assert_eq!(streamed.kind(), ErrorKind::FileTooLarge);
    }

    #[test]
    fn a_zip_entry_past_the_cap_or_its_declared_size_is_refused_on_read() {
        let temp = TempPath::new("zip-entry-cap.zip");
        let bytes = zip_bytes(&[
            ("pack.toml", MANIFEST.as_bytes()),
            ("Scripts/a.lua", b"a = 1"),
        ]);

        // The crate's reader stops at the declared size, so it fails an under-declared entry.
        for (declared, kind) in [
            (MAX_ENTRY_BYTES as u32 + 1, ErrorKind::FileTooLarge),
            (4, ErrorKind::InvalidData),
        ] {
            let pack = open_zip(&temp, &declaring(bytes.clone(), declared)).unwrap();

            let error = pack.read("Scripts/a.lua").unwrap_err();

            let PackError::Io { path, source } = &error else {
                panic!("{declared}: {error:?}");
            };
            assert_eq!(
                (path.as_str(), source.kind()),
                ("Scripts/a.lua", kind),
                "{declared}"
            );
        }
    }

    #[test]
    fn a_zip_whose_entries_declare_more_than_the_pack_cap_is_refused() {
        let temp = TempPath::new("zip-total.zip");
        let entry_size = (MAX_PACK_BYTES / 8 - (1 << 20)) as u32;
        let scripts: Vec<String> = (0..9).map(|n| format!("Scripts/{n}.lua")).collect();
        let mut files = vec![("pack.toml", MANIFEST.as_bytes())];
        files.extend(scripts.iter().map(|name| (name.as_str(), &b""[..])));

        let fits = declaring(zip_bytes(&files[..9]), entry_size);
        let too_large = declaring(zip_bytes(&files), entry_size);

        assert!(open_zip(&temp, &fits).is_ok());
        let error = open_zip(&temp, &too_large).err().unwrap();
        let (path, message) = zip_error(&error);
        assert_eq!(path, temp.0.display().to_string());
        assert_eq!(
            message,
            format!("entries declare more than the {MAX_PACK_BYTES} byte pack cap")
        );
    }

    #[test]
    fn a_zip_entry_name_leaving_the_pack_root_is_refused() {
        let temp = TempPath::new("zip-names.zip");
        let bad_names = [
            "/x/a.json",
            "x/../a.json",
            "x/./a.json",
            "x//a.json",
            "x\\a.json",
        ];
        for folder in ["", "7.2.0/"] {
            for bad in bad_names {
                let placeholder = format!("{folder}{}", "y".repeat(bad.len()));
                let bytes = zip_bytes(&[
                    (&format!("{folder}pack.toml"), MANIFEST.as_bytes()),
                    (&placeholder, b"{}"),
                ]);
                let raw = format!("{folder}{bad}");

                let patched = patched(bytes, placeholder.as_bytes(), raw.as_bytes());
                let error = open_zip(&temp, &patched).err().unwrap();

                assert_eq!(
                    zip_error(&error),
                    (bad, "entry name leaves the pack root"),
                    "{raw}"
                );
            }
        }
    }

    #[test]
    fn a_zip_with_two_entries_of_one_name_is_refused() {
        let temp = TempPath::new("zip-duplicate.zip");
        let bytes = zip_bytes(&[
            ("pack.toml", MANIFEST.as_bytes()),
            ("a.json", b"{}"),
            ("b.json", b"[]"),
        ]);

        let error = open_zip(&temp, &patched(bytes, b"b.json", b"a.json"))
            .err()
            .unwrap();

        let (path, message) = zip_error(&error);
        assert_eq!(path, temp.0.display().to_string());
        assert_eq!(message, "two entries share one name");
    }

    #[test]
    fn two_raw_names_that_decode_to_one_are_refused() {
        let temp = TempPath::new("zip-decoded.zip");
        let bytes = zip_bytes(&[
            ("7.2.0/pack.toml", MANIFEST.as_bytes()),
            ("7.2.0/\u{c7}.json", b"{}"),
            ("7.2.0/b.json", b"[]"),
        ]);

        // Not UTF-8, so the crate reads it as CP437, where 0x80 is the same `Ç`.
        let error = open_zip(&temp, &patched(bytes, b"0/b.json", b"0/\x80.json"))
            .err()
            .unwrap();

        assert_eq!(
            zip_error(&error),
            ("\u{c7}.json", "two entries share one name")
        );
    }

    #[test]
    fn a_symbolic_link_entry_is_refused() {
        let temp = TempPath::new("zip-link.zip");
        for folder in ["", "7.2.0/"] {
            let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
            let options = SimpleFileOptions::default();
            writer
                .start_file(format!("{folder}pack.toml"), options)
                .unwrap();
            writer.write_all(MANIFEST.as_bytes()).unwrap();
            writer
                .add_symlink(format!("{folder}Scripts/link.lua"), "/etc/passwd", options)
                .unwrap();
            let bytes = writer.finish().unwrap().into_inner();

            let error = open_zip(&temp, &bytes).err().unwrap();

            assert_eq!(
                zip_error(&error),
                ("Scripts/link.lua", "symbolic link entries are refused"),
                "{folder}"
            );
        }
    }

    #[test]
    fn a_zip_without_a_manifest_at_its_root_or_in_one_folder_is_refused() {
        let temp = TempPath::new("zip-layout.zip");
        let manifest = MANIFEST.as_bytes();
        for files in [
            vec![("a.json", &b"{}"[..])],
            vec![("a/pack.toml", manifest), ("b/pack.toml", manifest)],
            vec![("a/pack.toml", manifest), ("notes.txt", b"")],
            vec![("a/b/pack.toml", manifest)],
        ] {
            let error = open_zip(&temp, &zip_bytes(&files)).err().unwrap();

            let PackError::Io { path, source } = &error else {
                panic!("{files:?}: {error:?}");
            };
            assert_eq!(
                (path.as_str(), source.kind()),
                ("pack.toml", ErrorKind::NotFound)
            );
        }
    }

    #[test]
    fn a_corrupt_zip_is_an_error_naming_the_configured_path() {
        let temp = TempPath::new("zip-corrupt.zip");

        let error = open_zip(&temp, b"not a zip").err().unwrap();

        assert_eq!(zip_error(&error).0, temp.0.display().to_string());
    }

    #[test]
    fn read_dir_and_exists_see_the_same_files_in_a_zip() {
        let temp = TempPath::new("zip-dir.zip");
        let bytes = zip_bytes(&[
            ("7.2.0/pack.toml", MANIFEST.as_bytes()),
            ("7.2.0/Server/Gcg/Skill/b.json", b"2"),
            ("7.2.0/Server/Gcg/Skill/a.json", b"1"),
            ("7.2.0/Server/Gcg/Skill/notes.txt", b"not json"),
            ("7.2.0/Server/Gcg/Skill/nested/c.json", b"3"),
        ]);
        let pack = open_zip(&temp, &bytes).unwrap();

        let files: Vec<(String, u32)> = read_dir(&pack, "Server/Gcg/Skill/").unwrap();

        assert_eq!(files, [("a.json".to_owned(), 1), ("b.json".to_owned(), 2)]);
        assert!(pack.exists("pack.toml") && pack.exists("./Server/Gcg"));
        assert!(pack.exists("Server/Gcg/Skill/nested/c.json"));
        assert!(!pack.exists("Server/Gc") && !pack.exists("7.2.0/pack.toml"));
        let errors = read_dir::<u32>(&pack, "Server/Absent").unwrap_err();
        let [PackError::Io { path, source }] = errors.as_slice() else {
            panic!("{errors:?}");
        };
        assert_eq!(
            (path.as_str(), source.kind()),
            ("Server/Absent", ErrorKind::NotFound)
        );
    }

    #[test]
    fn a_path_leaving_the_pack_root_is_refused_in_a_zip() {
        let temp = TempPath::new("zip-confine.zip");
        let pack = open_zip(&temp, &zip_bytes(&[("pack.toml", MANIFEST.as_bytes())])).unwrap();

        let error = pack.read("a/../../pack.toml").unwrap_err();

        let PackError::Io { source, .. } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(source.kind(), ErrorKind::InvalidInput);
        assert!(!pack.read("./pack.toml").unwrap().is_empty());
    }
}
