//! Activity ids; they move to the types crate the day a second crate needs them.

pub use open_shen_types::ActivityScheduleId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityCondId(pub u32);

/// A `PlayerExhibitionExcelConfig` id: a per-player counter scripts write and settles show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExhibitionId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExhibitionSeriesId(pub u32);
