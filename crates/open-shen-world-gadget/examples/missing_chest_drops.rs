//! Writes the `docs/data/` lists of chests, drop rows and gadget levels.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use open_shen_lua::{
    BlockGroupEntry, ChunkKey, GadgetScript, LuaError, SandboxSpec, ScriptCache, Vm, VmLimits,
};
use open_shen_resources::{
    Area, Lang, NameKind, PackDir, Presence, ResourcePack, ResourcesConfig, read_rows,
    scene_meta_scripts,
};
use open_shen_types::{BlockId, DropId, GroupId, SceneId, SceneType};
use open_shen_world_combat::gadget_combat;
use open_shen_world_gadget::GadgetType;
use open_shen_world_gadget::gather::{created_gadget_id, gather_row_for};
use open_shen_world_group::consts::SANDBOX_TABLES;

const USAGE: &str = "usage: missing_chest_drops <pack directory or zip> <output directory>";

const DROP_SUB_TABLE: &str = "Server/DropSubTable.json";

const REGENERATE: &str = "cargo run --release -p open-shen-world-gadget \
                          --example missing_chest_drops -- <pack> docs/data";

/// A common chest, as world-gadget spawns it: gadget type `Chest`, neither boss nor blossom,
/// with its `Server/ChestDropFix` row read over the script's drop fields.
struct SceneChest {
    scene: SceneId,
    block: BlockId,
    group: GroupId,
    script: GadgetScript,
    name: String,
}

/// A script gadget with no `level` whose prop row has no curve at level 0, refused at that level.
struct LevellessGadget {
    scene: SceneId,
    block: BlockId,
    group: GroupId,
    script: GadgetScript,
    name: String,
    /// Its group ignores the world level, or it sits in a dungeon: level 0 for every player.
    always: bool,
}

struct Scan {
    chests: Vec<SceneChest>,
    levelless: Vec<LevellessGadget>,
    failed: usize,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(pack), Some(out)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() })?;
    let areas = [Area::Gadget, Area::Drop, Area::Names, Area::Scene];
    let data = ResourcePack::load_from(&pack, &areas)?;
    let scripts = pack.read_scripts()?;
    let mut scenes: Vec<SceneId> = scene_meta_scripts(&scripts)
        .iter()
        .map(|meta| meta.scene)
        .collect();
    scenes.sort_unstable();
    let scan = scene_chests(scripts, &data, &scenes)?;
    let sub_rows = sub_table_ids(&pack)?;
    eprintln!(
        "{} common chests, {} level-less gadgets, {} scripts skipped",
        scan.chests.len(),
        scan.levelless.len(),
        scan.failed
    );

    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    fs::write(out.join("chest-drops.md"), bare_chests(&scan))?;
    fs::write(
        out.join("chest-empty-drop-rows.md"),
        empty_row_chests(&data, &scan),
    )?;
    fs::write(
        out.join("empty-drop-rows.md"),
        empty_rows(&data, &scan, &sub_rows),
    )?;
    fs::write(out.join("gadget-levels.md"), levelless_gadgets(&scan))?;

    Ok(())
}

/// Every common chest of every block-listed group, in scene, group and config order.
fn scene_chests(
    scripts: Vec<(String, Vec<u8>)>,
    data: &ResourcePack,
    scenes: &[SceneId],
) -> Result<Scan, Box<dyn Error>> {
    let sandbox = SandboxSpec {
        constants: [SANDBOX_TABLES, open_shen_world_gadget::SANDBOX_TABLES].concat(),
    };

    let limits = VmLimits { memory_bytes: 1 << 30, ..VmLimits::default() };
    let mut vm = Vm::new(ScriptCache::preload(scripts), &sandbox, limits)?;

    let mut chests = Vec::new();
    let mut levelless = Vec::new();
    let mut failed = 0;
    let mut seen = BTreeSet::new();
    for &scene in scenes {
        let meta = match vm.load_scene(scene) {
            Ok(meta) => meta,
            Err(error) => {
                skip(&mut failed, &format!("scene {scene}"), error)?;
                continue;
            }
        };

        for block in meta.blocks {
            let listed = match vm.load_block(scene, block) {
                Ok(listed) => listed,
                Err(error) => {
                    skip(&mut failed, &format!("scene {scene} block {block}"), error)?;
                    continue;
                }
            };

            for entry in listed.groups {
                if !seen.insert((scene, entry.id)) {
                    continue;
                }

                let group = match vm.load_group(scene, entry.id) {
                    Ok(group) => group,
                    Err(error) => {
                        skip(
                            &mut failed,
                            &format!("scene {scene} group {}", entry.id),
                            error,
                        )?;
                        continue;
                    }
                };

                vm.unload(&ChunkKey::Group(entry.id));
                push_chests(&mut chests, data, (scene, block, entry.id), &group.gadgets);
                push_levelless(&mut levelless, data, (scene, block), &entry, &group.gadgets);
            }
        }
    }

    chests.sort_by_key(|chest| (chest.scene.0, chest.group.0, chest.script.config_id.0));
    levelless.sort_by_key(|gadget| (gadget.scene.0, gadget.group.0, gadget.script.config_id.0));

    Ok(Scan { chests, levelless, failed })
}

/// Counts a script that would not load.
///
/// Out of memory stops the run, since later loads fail too.
fn skip(failed: &mut usize, script: &str, error: LuaError) -> Result<(), Box<dyn Error>> {
    if matches!(error, LuaError::Memory { .. }) {
        return Err(format!("{script}: {error}").into());
    }

    eprintln!("skipped {script}: {error}");
    *failed += 1;

    Ok(())
}

/// The ids of the pack's `Server/DropSubTable.json` rows.
///
/// The rest of the drop ids are `DropTable`.
fn sub_table_ids(pack: &PackDir) -> Result<BTreeSet<u32>, Box<dyn Error>> {
    let rows: Vec<serde_json::Value> = read_rows(pack, DROP_SUB_TABLE, Presence::Optional)?;
    let ids = rows
        .iter()
        .filter_map(|row| row["id"].as_u64())
        .filter_map(|id| u32::try_from(id).ok())
        .collect();

    Ok(ids)
}

/// The header line saying how many scripts the scan could not read, so a short list shows.
fn skipped_note(scan: &Scan, counted: &str) -> String {
    format!(
        "{} scene, block or group scripts the pack lists failed to load (the regenerate run\n\
         prints each one and why); {counted} in them are not counted here.",
        scan.failed
    )
}

fn push_chests(
    chests: &mut Vec<SceneChest>,
    data: &ResourcePack,
    (scene, block, group): (SceneId, BlockId, GroupId),
    gadgets: &[GadgetScript],
) {
    for script in gadgets
        .iter()
        .filter(|script| is_common_chest(data, script))
    {
        let created = created_gadget_id(data, script);
        let name = data.names().name(NameKind::Gadget, Lang::En, created.0);
        let mut script = script.clone();
        let fixes = &data.drops().chest_drop_fixes;
        if let Some(fix) = fixes.get(scene, group, script.config_id) {
            if let Some(id) = fix.chest_drop_id {
                script.chest_drop_id = Some(id.0);
            }
            if let Some(tag) = &fix.drop_tag {
                script.drop_tag = Some(tag.clone());
            }
        }

        chests.push(SceneChest {
            scene,
            block,
            group,
            script,
            name: name.unwrap_or_default().to_owned(),
        });
    }
}

/// Mirrors world-gadget's `spawn_gadget` refusal at level 0, the script level with no revise.
fn push_levelless(
    levelless: &mut Vec<LevellessGadget>,
    data: &ResourcePack,
    (scene, block): (SceneId, BlockId),
    entry: &BlockGroupEntry,
    gadgets: &[GadgetScript],
) {
    let dungeon = data
        .scene()
        .scenes
        .get(scene)
        .is_some_and(|row| row.scene_type == SceneType::Dungeon);
    for script in gadgets.iter().filter(|script| script.level == 0) {
        let created = created_gadget_id(data, script);
        let Some(row) = data.gadget().gadgets.get(created) else {
            continue;
        };

        if gadget_combat(data.gadget(), row, 0).is_some() {
            continue;
        }

        let name = data.names().name(NameKind::Gadget, Lang::En, created.0);
        levelless.push(LevellessGadget {
            scene,
            block,
            group: entry.id,
            script: script.clone(),
            name: name.unwrap_or_default().to_owned(),
            always: dungeon || entry.is_ignore_world_level_revise,
        });
    }
}

/// Mirrors world-gadget's `insert_kind`: a gather row wins, then the row's gadget type.
fn is_common_chest(data: &ResourcePack, script: &GadgetScript) -> bool {
    let created = created_gadget_id(data, script);
    if gather_row_for(data, created, script.point_type).is_some() {
        return false;
    }

    let chest = data
        .gadget()
        .gadgets
        .get(created)
        .is_some_and(|row| GadgetType::from_name(&row.gadget_type) == GadgetType::Chest);

    chest && script.boss_chest.is_none() && !script.is_blossom_chest
}

/// The nonzero `chest_drop_id`, as `Chest::from_script` reads it.
fn chest_drop_id(script: &GadgetScript) -> Option<u32> {
    script.chest_drop_id.filter(|&id| id != 0)
}

fn bare_chests(scan: &Scan) -> String {
    let bare: Vec<&SceneChest> = scan
        .chests
        .iter()
        .filter(|chest| chest_drop_id(&chest.script).is_none() && chest.script.drop_tag.is_none())
        .collect();

    let mut text = format!(
        r#"# Chests with no drop

{count} common chests (gadget type `Chest`, neither boss nor blossom chests) in block-listed group
scripts of the pack have no `chest_drop_id` and no `drop_tag`, and no `Server/ChestDropFix.json`
row gives them one. Opening one gives a stand-in drop chosen by the chest's kind and rarity
(`docs/agents/048_WORLD_GADGET.md`, "Chests"), not its own. The 7.1-era scripts the pack copies
lost these fields.

**What is missing:** the drop of each chest below.

**What a fix looks like:** a row naming the chest by this table's scene, group and config:

```json
{{ "sceneId": 3, "groupId": 133004176, "configId": 176010, "dropTag": "解谜低级蒙德" }}
```

with `dropTag`, a tag of the pack's `Server/ChestDrop.json` (common chests use tags such as
`解谜低级蒙德`; the tag's row at the chest's script `level` gives the drop), or `chestDropId`, a
row of `Server/DropTable.json`, or both. The server reads the row over the script's
`chest_drop_id` and `drop_tag`. Take the value from what the chest gives on the official 7.2
server, or from a script set that still has the field.

**Where the fix goes:** `overlay/common/ChestDropFix.json` in the resource pack repository, kept
sorted by `sceneId`, `groupId`, then `configId`; its `overlay/README.md` ("Chest drop fixes") has
the rules. Say in the pull request where each value came from. The next pack build carries the
row, and this list drops the chest once it is regenerated from that pack.

{skipped}

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

"#,
        count = bare.len(),
        skipped = skipped_note(scan, "chests"),
    );
    text.push_str(&chest_table(&bare, false));

    text
}

fn empty_row_chests(data: &ResourcePack, scan: &Scan) -> String {
    let drops = &data.drops().drops;
    let empty: Vec<&SceneChest> = scan
        .chests
        .iter()
        .filter(|chest| {
            chest_drop_id(&chest.script)
                .and_then(|id| drops.get(DropId(id)))
                .is_some_and(|row| row.entries.is_empty())
        })
        .collect();

    let mut text = format!(
        r#"# Chests on an empty drop row

{count} common chests in block-listed group scripts of the pack name a `chest_drop_id` whose row
in `Server/DropTable.json` or `Server/DropSubTable.json` has an empty `dropVec`. They open and
give nothing, as the official server opens a truly empty row. Row `1000100` is empty in every
source checked.

**What is missing:** the drop row's `dropVec` (see `empty-drop-rows.md`), or the chest's right
`chest_drop_id` or `drop_tag`.

**What a fix looks like:** fill the row's `dropVec` (`itemId`, `countRange` and `weight` per
entry) in the resource pack repository's `overlay/common/<Table>.json`, or
`overlay/<version>/<Table>.json` for one pack version, where `<Table>` is the row's table in
`empty-drop-rows.md`; the layout is in `docs/agents/018_RESOURCE_PACK.md`. Take the values from
what the chest gives on the official 7.2 server. When the chest should use a tag instead, give
it a `Server/ChestDropFix.json` row with `"chestDropId": 0`, which clears the script's id, and the
`dropTag` (see `chest-drops.md`).

{skipped}

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

"#,
        count = empty.len(),
        skipped = skipped_note(scan, "chests"),
    );
    text.push_str(&chest_table(&empty, true));

    text
}

fn empty_rows(data: &ResourcePack, scan: &Scan, sub_rows: &BTreeSet<u32>) -> String {
    let mut named: BTreeMap<u32, usize> = BTreeMap::new();
    for chest in &scan.chests {
        if let Some(id) = chest_drop_id(&chest.script) {
            *named.entry(id).or_default() += 1;
        }
    }

    let mut empty: Vec<u32> = data
        .drops()
        .drops
        .iter()
        .filter(|row| row.entries.is_empty())
        .map(|row| row.id.0)
        .collect();
    empty.sort_unstable();

    let mut text = format!(
        r#"# Empty drop rows

{count} rows of the pack's `Server/DropTable.json` and `Server/DropSubTable.json` (one id space)
have an empty `dropVec`: no source checked holds a real row for them. A drop that reaches one
gives nothing from it.

**What is missing:** each row's entries.

**What a fix looks like:** on the row with this `id`, in the resource pack repository's
`overlay/common/<Table>.json` (or `overlay/<version>/<Table>.json` for one pack version), with
`<Table>` from the column below, a `dropVec` of
`{{ "itemId": <item or drop id>, "countRange": "<count>", "weight": <weight> }}` entries, taken
from the official 7.2 drop data. The layout is in `docs/agents/018_RESOURCE_PACK.md`.

{skipped}

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

| Drop id | Table | Common chests naming it |
|---------|-------|-------------------------|
"#,
        count = empty.len(),
        skipped = skipped_note(scan, "chests"),
    );
    for id in empty {
        let table = if sub_rows.contains(&id) {
            "DropSubTable"
        } else {
            "DropTable"
        };
        let count = named.get(&id).copied().unwrap_or(0);
        let _ = writeln!(text, "| {id} | {table} | {count} |");
    }

    text
}

fn levelless_gadgets(scan: &Scan) -> String {
    let mut text = format!(
        r#"# Gadgets with no level

{count} gadgets in block-listed group scripts of the pack have no `level`, and their
`GadgetPropExcelConfigData` row has no `GadgetCurveExcelConfigData` curve at level 0. The server
refuses to spawn such a gadget while its level stays 0, as the official server's gadget init
fails on the missing curve: always in a dungeon or a group with `is_ignore_world_level_revise`,
else for a world owner at world level 0, since a higher world level lifts the level.

**What is missing:** each gadget's script `level`.

**What a fix looks like:** `level = <n>` on the gadget's line in the group script, with `<n>` the
level the gadget has on the official 7.2 server.

**Where the fix goes:** the group script in the resource pack repository's script set, then a
pack rebuild. Say in the pull request where each level came from.

{skipped}

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

| Scene | Block | Group | Config | Gadget | Name | Position | Refused |
|-------|-------|-------|--------|--------|------|----------|---------|
"#,
        count = scan.levelless.len(),
        skipped = skipped_note(scan, "gadgets"),
    );
    for gadget in &scan.levelless {
        let script = &gadget.script;
        let pos = script.pos;
        let refused = if gadget.always {
            "always"
        } else {
            "world level 0"
        };
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {} | {} | {:.1}, {:.1}, {:.1} | {refused} |",
            gadget.scene.0,
            gadget.block.0,
            gadget.group.0,
            script.config_id.0,
            script.gadget_id.0,
            gadget.name,
            pos.x,
            pos.y,
            pos.z,
        );
    }

    text
}

fn chest_table(chests: &[&SceneChest], drop_column: bool) -> String {
    let (head, rule) = if drop_column {
        (" Drop id |", "---------|")
    } else {
        ("", "")
    };

    let mut text = format!(
        "| Scene | Block | Group | Config | Gadget | Name | Position |{head}\n\
         |-------|-------|-------|--------|--------|------|----------|{rule}\n"
    );

    for chest in chests {
        let script = &chest.script;
        let pos = script.pos;
        let _ = write!(
            text,
            "| {} | {} | {} | {} | {} | {} | {:.1}, {:.1}, {:.1} |",
            chest.scene.0,
            chest.block.0,
            chest.group.0,
            script.config_id.0,
            script.gadget_id.0,
            chest.name,
            pos.x,
            pos.y,
            pos.z,
        );
        if drop_column {
            let _ = write!(text, " {} |", chest_drop_id(script).unwrap_or(0));
        }

        text.push('\n');
    }

    text
}
