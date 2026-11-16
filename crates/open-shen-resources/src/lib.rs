//! Resource pack reader and typed tables: the pack directory, its manifest, JSON reads, lookups.

mod config;
mod error;
mod excel;
mod index;
mod json;
mod manifest;
mod names;
mod pack;
mod table;

pub use config::ResourcesConfig;
pub use error::{LoadError, PackError};
pub use excel::item::{ConstValueRow, ConstValues, SpeedLimits};
pub use index::{PathHash, PathHashIndex};
pub use json::{Presence, read_dir, read_json, read_rows};
pub use manifest::{PACK_FORMAT, PackManifest};
pub use names::{Lang, NameEntry, NameIndex, NameKind, NameMatch, NameRow};
pub use pack::PackDir;
pub use table::{MultiTable, Row, Table};
