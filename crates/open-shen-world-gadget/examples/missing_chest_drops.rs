//! Writes the `docs/wiki/missing-resources/` lists of chests and drop rows the pack leaves empty.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use open_shen_lua::{ChunkKey, GadgetScript, SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_resources::{Area, Lang, NameKind, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{BlockId, DropId, GroupId, SceneId};
use open_shen_world_gadget::GadgetType;
use open_shen_world_gadget::gather::{created_gadget_id, gather_row_for};

const USAGE: &str = "usage: missing_chest_drops <pack directory or zip> <output directory>";

const REGENERATE: &str = "cargo run --release -p open-shen-world-gadget \
                          --example missing_chest_drops -- <pack> docs/wiki/missing-resources";

/// A common chest, as world-gadget spawns it: gadget type `Chest`, neither boss nor blossom.
struct SceneChest {
    scene: SceneId,
    block: BlockId,
    group: GroupId,
    script: GadgetScript,
    name: String,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(pack), Some(out)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() })?;
    let data = ResourcePack::load_from(&pack, &[Area::Gadget, Area::Drop, Area::Names])?;
    let mut scenes: Vec<SceneId> = pack
        .read_scene_meta_scripts()?
        .iter()
        .map(|meta| meta.scene)
        .collect();
    scenes.sort_unstable();
    let chests = scene_chests(&pack, &data, &scenes)?;

    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    fs::write(out.join("chest-drops.md"), bare_chests(&chests))?;
    fs::write(
        out.join("chest-empty-drop-rows.md"),
        empty_row_chests(&data, &chests),
    )?;
    fs::write(out.join("empty-drop-rows.md"), empty_rows(&data, &chests))?;

    Ok(())
}

/// Every common chest of every block-listed group, in scene, group and config order.
fn scene_chests(
    pack: &PackDir,
    data: &ResourcePack,
    scenes: &[SceneId],
) -> Result<Vec<SceneChest>, Box<dyn Error>> {
    let sandbox = SandboxSpec {
        constants: [
            open_shen_world_group::consts::SANDBOX_TABLES,
            open_shen_world_gadget::SANDBOX_TABLES,
        ]
        .concat(),
    };
    let limits = VmLimits {
        memory_bytes: 1 << 30,
        ..VmLimits::default()
    };
    let mut vm = Vm::new(ScriptCache::preload(pack.read_scripts()?), &sandbox, limits)?;

    let mut chests = Vec::new();
    let mut seen = BTreeSet::new();
    for &scene in scenes {
        let Ok(meta) = vm.load_scene(scene) else {
            continue;
        };
        for block in meta.blocks {
            let Ok(listed) = vm.load_block(scene, block) else {
                continue;
            };
            for entry in listed.groups {
                if !seen.insert((scene, entry.id)) {
                    continue;
                }
                let Ok(group) = vm.load_group(scene, entry.id) else {
                    continue;
                };
                vm.unload(&ChunkKey::Group(entry.id));
                push_chests(&mut chests, data, (scene, block, entry.id), &group.gadgets);
            }
        }
    }

    chests.sort_by_key(|chest| (chest.scene.0, chest.group.0, chest.script.config_id.0));

    Ok(chests)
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
        chests.push(SceneChest {
            scene,
            block,
            group,
            script: script.clone(),
            name: name.unwrap_or_default().to_owned(),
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

    chest && !script.is_boss_chest && !script.is_blossom_chest
}

/// The nonzero `chest_drop_id`, as `Chest::from_script` reads it.
fn chest_drop_id(script: &GadgetScript) -> Option<u32> {
    script.chest_drop_id.filter(|&id| id != 0)
}

fn bare_chests(chests: &[SceneChest]) -> String {
    let bare: Vec<&SceneChest> = chests
        .iter()
        .filter(|chest| chest_drop_id(&chest.script).is_none() && chest.script.drop_tag.is_none())
        .collect();

    let mut text = format!(
        r#"# Chests with no drop

{count} common chests (gadget type `Chest`, neither boss nor blossom chests) in block-listed group
scripts of the pack have no `chest_drop_id` and no `drop_tag`. Opening one answers `FAIL` and it
stays closed, as the official server does for a chest with no drop. The 7.1-era scripts the pack
copies lost these fields.

**What is missing:** the drop of each chest below.

**What a fix looks like:** in `Scripts/Scene/<scene>/scene<scene>_group<group>.lua`, on the
`gadgets` entry with this `config_id`, add either `drop_tag = "<tag>"`, a tag of the pack's
`Server/ChestDrop.json` (common chests use tags such as `解谜低级蒙德`; the tag's row at the
entry's `level` gives the drop), or `chest_drop_id = <id>`, a row of `Server/DropTable.json`.
Take the value from what the chest gives on the official 7.2 server, or from a script set that
still has the field. The fix belongs in the resource pack repository, which builds the pack's
`Scripts/`.

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

"#,
        count = bare.len(),
    );
    text.push_str(&chest_table(&bare, false));

    text
}

fn empty_row_chests(data: &ResourcePack, chests: &[SceneChest]) -> String {
    let drops = &data.drops().drops;
    let empty: Vec<&SceneChest> = chests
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

**What a fix looks like:** fill the row's `dropVec` in the pack's `Server/` overlay (`itemId`,
`countRange` and `weight` per entry), or, when the chest should use a tag, replace its
`chest_drop_id` with `drop_tag = "<tag>"` from `Server/ChestDrop.json` in its group script. Take
the values from what the chest gives on the official 7.2 server. The fix belongs in the resource
pack repository.

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

"#,
        count = empty.len(),
    );
    text.push_str(&chest_table(&empty, true));

    text
}

fn empty_rows(data: &ResourcePack, chests: &[SceneChest]) -> String {
    let mut named: BTreeMap<u32, usize> = BTreeMap::new();
    for chest in chests {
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

**What a fix looks like:** on the row with this `id`, in the pack's `Server/` overlay, a
`dropVec` of `{{ "itemId": <item or drop id>, "countRange": "<count>", "weight": <weight> }}`
entries, taken from the official 7.2 drop data. The fix belongs in the resource pack repository.

**Regenerate:** `{REGENERATE}`.
Do not edit this file by hand.

| Drop id | Common chests naming it |
|---------|-------------------------|
"#,
        count = empty.len(),
    );
    for id in empty {
        let _ = writeln!(text, "| {id} | {} |", named.get(&id).copied().unwrap_or(0));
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
