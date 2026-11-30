//! The bounce conjuring tables: each chapter's gallery and watchers, the activity's stay.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const CHAPTER_EXCEL: &str = "ExcelBinOutput/BounceConjuringChapterExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/BounceConjuringPreviewExcelConfigData.json";

/// `BounceConjuringChapterExcelConfigData`, one gallery of the activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BounceConjuringChapterRow {
    pub chapter_id: u32,
    pub gallery_id: u32,
    /// From 1, the activity's first day.
    pub open_day: u32,
    /// `NewActivityWatcherConfigData` ids the chapter adds, listed by no activity row.
    pub watcher_id_list: Vec<u32>,
}

impl Row for BounceConjuringChapterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.chapter_id
    }
}

/// `BounceConjuringPreviewExcelConfigData`, official's `getActivityStayTime` source.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BounceConjuringPreviewRow {
    pub id: u32,
    pub activity_id: u32,
    /// Days the content stays open; it closes at the start of the day after.
    pub activity_stay_time: u32,
}

impl Row for BounceConjuringPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct BounceConjuringTables {
    pub chapters: Table<BounceConjuringChapterRow>,
    pub previews: Table<BounceConjuringPreviewRow>,
}

impl BounceConjuringTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            chapters: super::activity::table(pack, CHAPTER_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.chapters.len(), self.previews.len()]
    }

    /// Official `findChapterIdByGalleryId`.
    pub fn chapter_of_gallery(&self, gallery_id: u32) -> Option<&BounceConjuringChapterRow> {
        self.chapters
            .iter()
            .find(|row| row.gallery_id == gallery_id)
    }

    /// Official `getActivityStayTime`, 0 for an activity no preview row names.
    pub fn stay_days(&self, activity_id: u32) -> u32 {
        let preview = self
            .previews
            .iter()
            .find(|row| row.activity_id == activity_id);
        preview.map_or(0, |row| row.activity_stay_time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let chapter = r#"{"DraftID": 4001, "chapterId": 1, "descTextMapHash": 3696885130,
            "galleryId": 7006, "id": 1, "newBallList": [2], "openDay": 1, "otherBallList": [1],
            "otherItemList": [7, 8], "pos": [-246.5, 120.0, 493.0], "upItemList": [],
            "watcherIdList": [1503202, 1503203]}"#;
        let preview = r#"{"activityId": 5032, "activityStayTime": 10, "id": 1, "matchID": 1002,
            "preQuestId": 7900706, "questWatcherID": 1503208, "rewardPreviewId": 31801}"#;

        let chapter: BounceConjuringChapterRow = serde_json::from_str(chapter).unwrap();
        let preview: BounceConjuringPreviewRow = serde_json::from_str(preview).unwrap();

        assert_eq!(
            (chapter.chapter_id, chapter.gallery_id, chapter.open_day),
            (1, 7006, 1)
        );
        assert_eq!(chapter.watcher_id_list, [1_503_202, 1_503_203]);
        assert_eq!(
            (preview.activity_id, preview.activity_stay_time),
            (5032, 10)
        );
    }

    #[test]
    fn a_gallery_finds_its_chapter_and_an_activity_its_stay() {
        let chapter = |chapter_id, gallery_id| BounceConjuringChapterRow {
            chapter_id,
            gallery_id,
            ..BounceConjuringChapterRow::default()
        };
        let preview = BounceConjuringPreviewRow {
            id: 1,
            activity_id: 5032,
            activity_stay_time: 10,
        };
        let chapters = vec![chapter(1, 7006), chapter(2, 7013)];
        let tables = BounceConjuringTables {
            chapters: Table::from_rows(CHAPTER_EXCEL, chapters).unwrap(),
            previews: Table::from_rows(PREVIEW_EXCEL, vec![preview]).unwrap(),
        };

        let found = tables.chapter_of_gallery(7013).map(|row| row.chapter_id);

        assert_eq!(found, Some(2));
        assert!(tables.chapter_of_gallery(7014).is_none());
        assert_eq!((tables.stay_days(5032), tables.stay_days(5033)), (10, 0));
    }
}
