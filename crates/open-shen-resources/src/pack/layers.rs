//! Server plugins' `overlay/` folders, read under the pack's own `Server/` rows.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::Value;
use tracing::warn;

use crate::error::PackError;
use crate::pack::{Depth, list_dir};

const SERVER_DIR: &str = "Server";

/// Set once, before the first pack opens.
static PLUGIN_OVERLAYS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// The `overlay/` folders every pack opened from now on reads, highest priority first.
pub fn install_plugin_overlays(dirs: Vec<PathBuf>) {
    // The all-in-one binary's roles each install the same set.
    if let Err(dirs) = PLUGIN_OVERLAYS.set(dirs)
        && PLUGIN_OVERLAYS.get() != Some(&dirs)
    {
        warn!("plugin overlays were already installed; keeping the first set");
    }
}

pub(crate) fn installed() -> Vec<PathBuf> {
    PLUGIN_OVERLAYS.get().cloned().unwrap_or_default()
}

/// The path below `Server/` that a layer would hold, or None outside it.
pub(crate) fn inside(relative: &str) -> Option<&str> {
    if relative == SERVER_DIR {
        return Some("");
    }

    relative.strip_prefix(SERVER_DIR)?.strip_prefix('/')
}

pub(crate) fn exists(layers: &[PathBuf], inner: &str) -> bool {
    layers.iter().any(|layer| layer.join(inner).exists())
}

/// The names of every layer under `inner`, added to the pack's own `names`.
pub(crate) fn list(
    layers: &[PathBuf],
    inner: &str,
    extension: &str,
    depth: Depth,
    names: Vec<String>,
) -> Result<Vec<String>, PackError> {
    let mut all: BTreeSet<String> = names.into_iter().collect();
    for layer in layers.iter().filter(|layer| layer.join(inner).is_dir()) {
        let mut found = Vec::new();
        list_dir(layer, inner, "", extension, depth, &mut found)?;
        all.extend(found);
    }

    Ok(all.into_iter().collect())
}

/// The pack's rows, then each layer's new keys; an object comes from the pack, else the top layer.
pub(crate) fn merge(
    relative: &str,
    pack: Option<Vec<u8>>,
    layers: &[PathBuf],
    inner: &str,
) -> Result<Option<Vec<u8>>, PackError> {
    let files: Vec<PathBuf> = layers
        .iter()
        .map(|layer| layer.join(inner))
        .filter(|file| file.is_file())
        .collect();
    if files.is_empty() {
        return Ok(pack);
    }

    let mut rows = match &pack {
        // Malformed bytes go back as they are, so the table's reader reports them.
        Some(bytes) => match serde_json::from_slice(bytes) {
            Ok(Value::Array(rows)) => rows,
            _ => return Ok(pack),
        },
        None => Vec::new(),
    };

    let fields = key_fields(relative);
    let mut held = HashSet::new();
    for (row, entry) in rows.iter().enumerate() {
        let key = key(entry, fields).map_err(|field| keyless(relative, row, field))?;
        held.insert(key);
    }

    for file in &files {
        let layer = read_layer(file)?;
        let Value::Array(layer_rows) = layer else {
            if pack.is_none() && rows.is_empty() {
                return Ok(Some(serde_json::to_vec(&layer).expect("a JSON value")));
            }
            continue;
        };

        let path = file.display().to_string();
        let mut own = HashSet::new();
        for (row, entry) in layer_rows.into_iter().enumerate() {
            let key = key(&entry, fields).map_err(|field| keyless(&path, row, field))?;
            if !own.insert(key.clone()) {
                return Err(PackError::DuplicateKey { path, row: row + 1, key });
            }
            if held.insert(key) {
                rows.push(entry);
            }
        }
    }

    Ok(Some(serde_json::to_vec(&rows).expect("a JSON value")))
}

fn read_layer(file: &Path) -> Result<Value, PackError> {
    let path = file.display().to_string();
    let bytes = fs::read(file).map_err(|source| PackError::Io { path: path.clone(), source })?;

    serde_json::from_slice(&bytes).map_err(|error| PackError::Json {
        path,
        line: error.line(),
        column: error.column(),
        message: error.to_string(),
    })
}

/// The row's key fields as JSON, or the first field it lacks.
fn key(row: &Value, fields: &'static [&'static str]) -> Result<String, &'static str> {
    let mut parts = Vec::with_capacity(fields.len());
    for &field in fields {
        parts.push(row.get(field).ok_or(field)?);
    }

    Ok(serde_json::to_string(&parts).expect("JSON values"))
}

/// Row `index` of `path` lacks key field `field`; the pack tool refuses it too.
fn keyless(path: &str, index: usize, field: &str) -> PackError {
    PackError::Invalid {
        path: path.to_owned(),
        row: index + 1,
        message: format!("no key field `{field}`"),
    }
}

/// Keep in sync with the pack tool's overlay keys.
fn key_fields(relative: &str) -> &'static [&'static str] {
    let table = Path::new(relative)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();

    match table {
        "ActivitySchedule" | "OpActivitySchedule" | "SignInSchedule" => &["scheduleId"],
        "ChestDrop" | "MonsterDropTag" => &["dropTag", "minLevel"],
        "ChestDropFix" => &["sceneId", "groupId", "configId"],
        "DropMaterial" => &["itemId"],
        "DropSubfield" => &["id", "maxLevel"],
        "EntityDropSubfield" => &["entityType", "entityId"],
        "GachaPool" => &["poolId", "itemId"],
        "GachaProbRuleConfig" => &["gachaProbRuleId"],
        "GachaWishConfig" => &["gachaType"],
        "GadgetController" => &["gadgetId"],
        "GroupLinksBundleDefault" => &["bundleId"],
        "ItemLimit" => &["itemLimitType", "itemType", "indexValue"],
        "NewActivityCondGroupExcelConfigData" => &["condGroupId"],
        "NewActivityItemLimit" => &["activityType"],
        "OutputControlLimit" => &["itemLimitType"],
        "QuestAccept" => &["subId"],
        "ReliquaryMainStatWeight" => &["mainPropId"],
        "ReliquaryPowerupWeight" => &["multiple"],
        "ReliquarySubStatWeight" => &["affixId"],
        "RoleCombatLevelFight" => &["previewId", "levelType"],
        "RoleCombatRound" => &["difficultyId", "round", "tarot"],
        "VisionLevel" => &["level"],
        "WorldSpawns" => &["sceneId", "groupId"],
        _ => &["id"],
    }
}

/// None for a file the pack doesn't hold, so a layer may add a table the pack lacks.
pub(crate) fn absent(read: Result<Vec<u8>, PackError>) -> Result<Option<Vec<u8>>, PackError> {
    match read {
        Ok(bytes) => Ok(Some(bytes)),
        Err(PackError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::config::ResourcesConfig;
    use crate::pack::PackDir;

    const MANIFEST: &str = include_str!("../../tests/fixtures/pack-minimal/pack.toml");

    /// A pack and two plugin overlays, `high` read before `low`, removed on drop.
    struct Layered {
        root: PathBuf,
        pack: PackDir,
    }

    impl Layered {
        fn new(test: &str, files: &[(&str, &str)]) -> Self {
            let root = std::env::temp_dir().join(format!(
                "open-shen-resources-layers-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            for (relative, contents) in [("pack/pack.toml", MANIFEST)].iter().chain(files) {
                let path = root.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, contents).unwrap();
            }

            let config = ResourcesConfig { path: root.join("pack") };
            let layers = vec![root.join("high"), root.join("low")];
            let pack = PackDir::open_layered(&config, layers).unwrap();

            Self { root, pack }
        }

        fn rows(&self, relative: &str) -> Value {
            serde_json::from_slice(&self.pack.read(relative).unwrap()).unwrap()
        }
    }

    impl Drop for Layered {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn overlay_rows_apply_under_the_operators_in_priority_order() {
        let layered = Layered::new(
            "rows",
            &[
                ("pack/Server/Thing.json", r#"[{"id": 1, "v": "pack"}]"#),
                (
                    "high/Thing.json",
                    r#"[{"id": 1, "v": "high"}, {"id": 2, "v": "high"}]"#,
                ),
                (
                    "low/Thing.json",
                    r#"[{"id": 2, "v": "low"}, {"id": 3, "v": "low"}]"#,
                ),
            ],
        );

        let expected = json!([
            {"id": 1, "v": "pack"},
            {"id": 2, "v": "high"},
            {"id": 3, "v": "low"},
        ]);
        assert_eq!(layered.rows("Server/Thing.json"), expected);
    }

    #[test]
    fn rows_merge_on_the_tables_own_key() {
        let layered = Layered::new(
            "keyed",
            &[
                (
                    "pack/Server/ChestDrop.json",
                    r#"[{"dropTag": "a", "minLevel": 1}]"#,
                ),
                (
                    "low/ChestDrop.json",
                    r#"[{"dropTag": "a", "minLevel": 1, "v": 0}, {"dropTag": "a", "minLevel": 2}]"#,
                ),
            ],
        );

        let expected = json!([{"dropTag": "a", "minLevel": 1}, {"dropTag": "a", "minLevel": 2}]);
        assert_eq!(layered.rows("Server/ChestDrop.json"), expected);
    }

    #[test]
    fn a_table_only_a_plugin_ships_is_read_and_listed() {
        let layered = Layered::new(
            "plugin-only",
            &[
                ("pack/Server/Kind/a.json", r#"{"id": 1}"#),
                ("low/Extra.json", r#"[{"id": 9}]"#),
                ("low/Kind/b.json", r#"{"id": 2}"#),
                ("high/Kind/a.json", r#"{"id": 3}"#),
            ],
        );

        assert!(layered.pack.exists("Server/Extra.json"));
        assert_eq!(layered.rows("Server/Extra.json"), json!([{"id": 9}]));
        assert_eq!(layered.rows("Server/Kind/a.json"), json!({"id": 1}));
        assert_eq!(layered.rows("Server/Kind/b.json"), json!({"id": 2}));
        let names = layered
            .pack
            .list("Server/Kind", ".json", Depth::Top)
            .unwrap();
        assert_eq!(names, ["a.json", "b.json"]);
    }

    #[test]
    fn a_key_twice_in_one_overlay_fails_naming_it() {
        let layered = Layered::new(
            "duplicate",
            &[("high/Thing.json", r#"[{"id": 4}, {"id": 4}]"#)],
        );

        let error = layered.pack.read("Server/Thing.json").unwrap_err();

        assert!(
            matches!(error, PackError::DuplicateKey { row: 2, .. }),
            "{error}"
        );
    }

    #[test]
    fn a_row_without_its_key_field_fails_naming_it() {
        let layered = Layered::new(
            "keyless",
            &[("high/Thing.json", r#"[{"id": 4}, {"woodId": 5}]"#)],
        );

        let error = layered.pack.read("Server/Thing.json").unwrap_err();

        let PackError::Invalid { row, message, .. } = &error else {
            panic!("{error}");
        };

        assert_eq!(*row, 2);
        assert!(message.contains("`id`"), "{message}");
    }

    #[test]
    fn files_outside_server_never_read_a_layer() {
        let layered = Layered::new("outside", &[("high/pack.toml", "nonsense")]);

        assert_eq!(layered.pack.read("pack.toml").unwrap(), MANIFEST.as_bytes());
    }
}
