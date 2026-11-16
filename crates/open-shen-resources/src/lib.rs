//! Resource pack reader and typed tables: the pack directory, its manifest, JSON reads, lookups.

mod area;
mod binout;
mod config;
mod error;
mod excel;
mod formula;
mod index;
mod json;
mod load;
mod manifest;
mod names;
mod pack;
mod table;

pub use area::{Area, AvatarTables, ItemTables, SceneTables, WeaponTables};
pub use binout::scene_point::{ScenePoint, ScenePointKind, ScenePoints};
pub use config::ResourcesConfig;
pub use error::{LoadError, PackError};
pub use excel::avatar::{
    AddProp, AvatarCostumeRow, AvatarCurveRow, AvatarPromoteRow, AvatarRow, AvatarSkillDepotRow,
    AvatarSkillRow, CurveInfo, PropGrowCurve,
};
pub use excel::item::{ConstValueRow, ConstValues, SpeedLimits};
pub use excel::player::{OpenStateRow, PlayerLevelRow};
pub use excel::scene::SceneRow;
pub use excel::weapon::{WeaponCurveRow, WeaponPromoteRow, WeaponProp, WeaponRow};
pub use formula::level::player_level_for_exp;
pub use formula::prop::{BaseProps, avatar_base_props, weapon_base_props};
pub use index::{PathHash, PathHashIndex};
pub use json::{Presence, read_dir, read_json, read_rows};
pub use load::ResourcePack;
pub use manifest::{PACK_FORMAT, PackManifest};
pub use names::{Lang, NameEntry, NameIndex, NameKind, NameMatch, NameRow};
pub use pack::PackDir;
pub use table::{MultiTable, Row, Table};
