//! Activity ids; they move to the types crate the day a second crate needs them.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityId(pub u32);

/// A calendar entry's id; a new one for the same activity starts it over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityScheduleId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityCondId(pub u32);

/// A `PlayerExhibitionExcelConfig` id: a per-player counter scripts write and settles show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExhibitionId(pub u32);

impl ExhibitionId {
    /// The rule 7.2 `ExhibitionListExcelConfigData` rows follow: `seriesID` = `id / 1000`.
    pub const fn series(self) -> ExhibitionSeriesId {
        ExhibitionSeriesId(self.0 / 1000)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExhibitionSeriesId(pub u32);
