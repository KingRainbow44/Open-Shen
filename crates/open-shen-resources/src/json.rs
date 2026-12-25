use std::io::ErrorKind;

use serde::de::DeserializeOwned;
use tracing::warn;

use crate::error::PackError;
use crate::pack::{Depth, PackDir, join};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Required,
    Optional,
}

pub fn read_json<T: DeserializeOwned>(pack: &PackDir, relative: &str) -> Result<T, PackError> {
    let bytes = pack.read(relative)?;
    serde_json::from_slice(&bytes).map_err(|error| json_error(relative, &error))
}

/// `read_json` of each path side by side, in the order of `paths`.
pub(crate) fn read_each<T: DeserializeOwned + Send>(
    pack: &PackDir,
    paths: &[String],
) -> Vec<Result<T, PackError>> {
    pack.side_by_side(paths, |path| read_json(pack, path))
}

/// An Optional file that is absent yields an empty Vec and one warn! naming the file.
pub fn read_rows<R: DeserializeOwned>(
    pack: &PackDir,
    relative: &str,
    presence: Presence,
) -> Result<Vec<R>, PackError> {
    match read_json(pack, relative) {
        Err(PackError::Io { ref source, .. })
            if presence == Presence::Optional && source.kind() == ErrorKind::NotFound =>
        {
            warn!("{relative}: optional table is absent, loading it empty");
            Ok(Vec::new())
        }
        result => result,
    }
}

/// Every `*.json` directly in `relative`, sorted by file name, each parsed independently.
pub fn read_dir<T: DeserializeOwned + Send>(
    pack: &PackDir,
    relative: &str,
) -> Result<Vec<(String, T)>, Vec<PackError>> {
    let directory = relative.trim_end_matches('/');
    let mut names = pack
        .list(directory, ".json", Depth::Top)
        .map_err(|error| vec![error])?;
    names.sort();

    let paths: Vec<String> = names.iter().map(|name| join(directory, name)).collect();

    let mut files = Vec::with_capacity(names.len());
    let mut errors = Vec::new();
    for (name, read) in names.into_iter().zip(read_each(pack, &paths)) {
        match read {
            Ok(value) => files.push((name, value)),
            Err(error) => errors.push(error),
        }
    }

    if errors.is_empty() {
        Ok(files)
    } else {
        Err(errors)
    }
}

fn json_error(relative: &str, error: &serde_json::Error) -> PackError {
    let (line, column) = (error.line(), error.column());
    let message = error.to_string();
    // serde_json's Display appends the position, which the path prefix already carries.
    let message = message
        .strip_suffix(&format!(" at line {line} column {column}"))
        .unwrap_or(&message)
        .to_owned();

    PackError::Json { path: relative.to_owned(), line, column, message }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde::Deserialize;

    use super::*;
    use crate::config::ResourcesConfig;

    const MANIFEST: &str = include_str!("../tests/fixtures/pack-minimal/pack.toml");

    #[derive(Debug, Deserialize, PartialEq)]
    struct Row {
        id: u32,
    }

    /// A pack written under the system temp dir, removed on drop.
    struct TempPack {
        root: PathBuf,
        pack: PackDir,
    }

    impl TempPack {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let root = std::env::temp_dir()
                .join(format!("open-shen-resources-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for (relative, contents) in [("pack.toml", MANIFEST)].iter().chain(files) {
                let path = root.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, contents).unwrap();
            }

            let pack = PackDir::open(&ResourcesConfig { path: root.clone() }).unwrap();

            Self { root, pack }
        }
    }

    impl Drop for TempPack {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_json_syntax_error_reports_the_file_line_and_column() {
        let temp = TempPack::new(
            "syntax",
            &[("Server/Broken.json", "[\n  {\"id\": 1},\n  {\"id\" 2}\n]\n")],
        );

        let error = read_json::<Vec<Row>>(&temp.pack, "Server/Broken.json").unwrap_err();

        let PackError::Json { path, line, column, message } = &error else {
            panic!("{error:?}");
        };

        assert_eq!(
            (path.as_str(), *line, *column),
            ("Server/Broken.json", 3, 9)
        );
        assert_eq!(message, "expected `:`");
        assert_eq!(error.to_string(), "Server/Broken.json:3:9: expected `:`");
    }

    #[test]
    fn an_absent_optional_table_loads_empty() {
        let temp = TempPack::new("optional", &[]);

        let rows: Vec<Row> =
            read_rows(&temp.pack, "ExcelBinOutput/Absent.json", Presence::Optional).unwrap();

        assert!(rows.is_empty());
    }

    #[test]
    fn an_absent_required_table_is_an_error_naming_the_file() {
        let temp = TempPack::new("required", &[]);

        let error = read_rows::<Row>(&temp.pack, "ExcelBinOutput/Absent.json", Presence::Required)
            .unwrap_err();

        let PackError::Io { path, source } = &error else {
            panic!("{error:?}");
        };

        assert_eq!(path, "ExcelBinOutput/Absent.json");
        assert_eq!(source.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn read_dir_returns_files_in_name_order() {
        let temp = TempPack::new(
            "dir",
            &[
                ("Server/Gcg/Skill/b.json", "{\"id\": 2}"),
                ("Server/Gcg/Skill/a.json", "{\"id\": 1}"),
                ("Server/Gcg/Skill/c.json", "{\"id\": 3}"),
                ("Server/Gcg/Skill/notes.txt", "not json"),
                ("Server/Gcg/Skill/nested/d.json", "{\"id\": 4}"),
            ],
        );

        let files: Vec<(String, Row)> = read_dir(&temp.pack, "Server/Gcg/Skill").unwrap();

        let expected = [("a.json", 1), ("b.json", 2), ("c.json", 3)]
            .map(|(name, id)| (name.to_owned(), Row { id }));
        assert_eq!(files, expected);
    }

    #[test]
    fn read_dir_of_the_pack_root_reads_inside_the_pack() {
        let temp = TempPack::new("dir-root", &[("a.json", "{\"id\": 1}")]);

        for directory in ["", "/"] {
            let files: Vec<(String, Row)> = read_dir(&temp.pack, directory).unwrap();

            assert_eq!(
                files,
                [("a.json".to_owned(), Row { id: 1 })],
                "{directory:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_dir_reports_a_json_file_whose_name_is_not_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let temp = TempPack::new("dir-utf8", &[("Server/Kind/a.json", "{\"id\": 1}")]);
        let name = OsStr::from_bytes(b"bad\xff.json");
        fs::write(temp.root.join("Server/Kind").join(name), "{").unwrap();

        let errors = read_dir::<Row>(&temp.pack, "Server/Kind").unwrap_err();

        let [PackError::Io { path, source }] = errors.as_slice() else {
            panic!("{errors:?}");
        };

        assert_eq!(path, "Server/Kind");
        assert_eq!(source.kind(), ErrorKind::InvalidFilename);
    }

    #[test]
    fn read_dir_reports_every_broken_file() {
        let temp = TempPack::new(
            "dir-errors",
            &[
                ("Server/Kind/a.json", "{\"id\": 1}"),
                ("Server/Kind/b.json", "{"),
                ("Server/Kind/c.json", "{\"id\": \"three\"}"),
            ],
        );

        let errors = read_dir::<Row>(&temp.pack, "Server/Kind").unwrap_err();

        let paths: Vec<_> = errors
            .iter()
            .map(|error| match error {
                PackError::Json { path, .. } => path.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(paths, ["Server/Kind/b.json", "Server/Kind/c.json"]);
    }
}
