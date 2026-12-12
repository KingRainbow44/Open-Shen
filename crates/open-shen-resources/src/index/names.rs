use std::collections::BTreeMap;

use open_shen_i18n::Locale;
use serde::Deserialize;
use tracing::warn;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

/// The first pack minor that writes every kind below and marks aliases.
const NAME_KINDS_MINOR: u32 = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NameKind {
    Item,
    Monster,
    Gadget,
    Avatar,
    Quest,
    Scene,
    Dungeon,
    Activity,
    Gallery,
    GroupLink,
    DailyTask,
    RandTask,
    AbyssWarLevel,
    HomeModule,
    ExpeditionPath,
    GcgChar,
    GcgCard,
    /// Keyed by the card game level id, not the world level row's.
    GcgWorldLevel,
    /// Keyed by the level 1 area id.
    ExploreArea,
    EffigyChallenge,
    Effigy2Level,
    SlabDungeon,
    AmusementStage,
    ChessMap,
    MpPlay,
    HideAndSeekMap,
    ProductMcoin,
    ProductCard,
    LevelTag,
    MonsterAffix,
    /// Ability and modifier names, the same in every language.
    ServerBuff,
    /// The client's `OPEN_STATE_*` enum names, the same in every language.
    OpenState,
    /// A kind a newer pack added. Its rows are dropped when the index is built.
    #[serde(other)]
    Unknown,
}

/// The text map languages of the 7.2 client.
///
/// The file suffix is the upper-case name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang {
    Chs,
    Cht,
    De,
    En,
    Es,
    Fr,
    Id,
    It,
    Jp,
    Kr,
    Pt,
    Ru,
    Th,
    Tr,
    Vi,
}

impl Lang {
    pub const ALL: [Self; 15] = [
        Self::Chs,
        Self::Cht,
        Self::De,
        Self::En,
        Self::Es,
        Self::Fr,
        Self::Id,
        Self::It,
        Self::Jp,
        Self::Kr,
        Self::Pt,
        Self::Ru,
        Self::Th,
        Self::Tr,
        Self::Vi,
    ];

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Chs => "CHS",
            Self::Cht => "CHT",
            Self::De => "DE",
            Self::En => "EN",
            Self::Es => "ES",
            Self::Fr => "FR",
            Self::Id => "ID",
            Self::It => "IT",
            Self::Jp => "JP",
            Self::Kr => "KR",
            Self::Pt => "PT",
            Self::Ru => "RU",
            Self::Th => "TH",
            Self::Tr => "TR",
            Self::Vi => "VI",
        }
    }
}

impl From<Lang> for Locale {
    fn from(lang: Lang) -> Self {
        match lang {
            Lang::Chs => Self::ZhCn,
            Lang::Cht => Self::ZhTw,
            Lang::De => Self::DeDe,
            Lang::En => Self::EnUs,
            Lang::Es => Self::EsEs,
            Lang::Fr => Self::FrFr,
            Lang::Id => Self::IdId,
            Lang::It => Self::ItIt,
            Lang::Jp => Self::JaJp,
            Lang::Kr => Self::KoKr,
            Lang::Pt => Self::PtPt,
            Lang::Ru => Self::RuRu,
            Lang::Th => Self::ThTh,
            Lang::Tr => Self::TrTr,
            Lang::Vi => Self::ViVn,
        }
    }
}

impl From<Locale> for Lang {
    fn from(locale: Locale) -> Self {
        match locale {
            Locale::ZhCn => Self::Chs,
            Locale::ZhTw => Self::Cht,
            Locale::DeDe => Self::De,
            Locale::EnUs => Self::En,
            Locale::EsEs => Self::Es,
            Locale::FrFr => Self::Fr,
            Locale::IdId => Self::Id,
            Locale::ItIt => Self::It,
            Locale::JaJp => Self::Jp,
            Locale::KoKr => Self::Kr,
            Locale::PtPt => Self::Pt,
            Locale::RuRu => Self::Ru,
            Locale::ThTh => Self::Th,
            Locale::TrTr => Self::Tr,
            Locale::ViVn => Self::Vi,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NameMatch {
    One(u32),
    Many(Vec<(u32, String)>),
    None,
}

/// One entry of `Index/Names/<LANG>.json`.
///
/// An id can carry several names.
#[derive(Debug, Deserialize)]
pub struct NameRow {
    pub kind: NameKind,
    pub id: u32,
    pub name: String,
    /// Is this a hand-written alias or a code name rather than a display name?
    #[serde(default)]
    pub alias: bool,
}

#[derive(Debug, Default)]
pub struct NameIndex {
    by_lang: BTreeMap<Lang, LangNames>,
}

/// `entries` sorted by normalised name, then id.
///
/// `by_id` indexes them by kind, id, display names before aliases, then name.
#[derive(Debug)]
struct LangNames {
    entries: Box<[NameEntry]>,
    by_id: Box<[usize]>,
}

#[derive(Debug)]
pub struct NameEntry {
    pub kind: NameKind,
    pub id: u32,
    pub name: Box<str>,
    pub alias: bool,
    key: Box<str>,
}

impl NameIndex {
    pub fn from_rows(languages: BTreeMap<Lang, Vec<NameRow>>) -> Self {
        let by_lang = languages
            .into_iter()
            .map(|(lang, rows)| (lang, LangNames::new(rows)))
            .collect();
        Self { by_lang }
    }

    /// Reads every `Index/Names/<LANG>.json` present.
    ///
    /// A missing language is not an error.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let minor = pack.manifest().format_minor;
        if minor < NAME_KINDS_MINOR {
            warn!(
                "Index/Names: pack format_minor {minor} predates {NAME_KINDS_MINOR}, names of \
                 dungeons, activities, open states and the other command kinds find nothing"
            );
        }

        let mut languages = BTreeMap::new();
        let mut errors = Vec::new();
        for lang in Lang::ALL {
            let path = format!("Index/Names/{}.json", lang.suffix());
            if !pack.exists(&path) {
                continue;
            }

            match read_json::<Vec<NameRow>>(pack, &path) {
                Ok(rows) => {
                    let unknown = rows.iter().filter(|r| r.kind == NameKind::Unknown).count();
                    if unknown > 0 {
                        warn!("{path}: {unknown} names of an unknown kind, skipped");
                    }
                    languages.insert(lang, rows);
                }
                Err(error) => errors.push(error),
            }
        }

        if languages.is_empty() && errors.is_empty() {
            warn!("Index/Names: no language files, every name lookup finds nothing");
        }

        if errors.is_empty() {
            Ok(Self::from_rows(languages))
        } else {
            Err(errors)
        }
    }

    pub fn lookup(&self, kind: NameKind, lang: Lang, text: &str) -> NameMatch {
        let key = normalise(text);
        let Some(names) = self.by_lang.get(&lang) else {
            return NameMatch::None;
        };

        let entries = &names.entries;

        if key.is_empty() {
            return NameMatch::None;
        }

        let start = entries.partition_point(|entry| *entry.key < *key);
        let candidates = &entries[start..];
        let exact = candidates.iter().take_while(|entry| *entry.key == *key);
        let found = fits(kind, exact);
        if found != NameMatch::None {
            return found;
        }

        fits(
            kind,
            candidates
                .iter()
                .take_while(|entry| entry.key.starts_with(&key)),
        )
    }

    /// The id's least display name in `lang`, else its least alias. Never another language's.
    pub fn name(&self, kind: NameKind, lang: Lang, id: u32) -> Option<&str> {
        let names = self.by_lang.get(&lang)?;
        let at = names
            .by_id
            .partition_point(|&index| names.entries[index].id_key() < (kind, id));
        let entry = &names.entries[*names.by_id.get(at)?];

        (entry.id_key() == (kind, id)).then_some(&*entry.name)
    }

    /// Every name of `kind` starting with `prefix` in any case, aliases too, in name order.
    pub fn prefixed<'a>(
        &'a self,
        kind: NameKind,
        lang: Lang,
        prefix: &str,
    ) -> impl Iterator<Item = &'a NameEntry> + 'a {
        let key = normalise(prefix);
        let entries = self
            .by_lang
            .get(&lang)
            .map_or(&[][..], |names| &names.entries[..]);
        let start = entries.partition_point(|entry| *entry.key < *key);

        entries[start..]
            .iter()
            .take_while(move |entry| entry.key.starts_with(&key))
            .filter(move |entry| entry.kind == kind)
    }

    pub fn has(&self, lang: Lang) -> bool {
        self.by_lang.contains_key(&lang)
    }

    pub fn len(&self) -> usize {
        self.by_lang.values().map(|names| names.entries.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl LangNames {
    fn new(rows: Vec<NameRow>) -> Self {
        let mut entries: Vec<NameEntry> = rows
            .into_iter()
            .filter(|row| row.kind != NameKind::Unknown)
            .map(|row| NameEntry {
                kind: row.kind,
                id: row.id,
                key: normalise(&row.name).into(),
                name: row.name.into(),
                alias: row.alias,
            })
            .collect();
        entries.sort_by(|a, b| (&a.key, a.id).cmp(&(&b.key, b.id)));

        let mut by_id: Vec<usize> = (0..entries.len()).collect();
        by_id.sort_by(|&a, &b| {
            let (a, b) = (&entries[a], &entries[b]);
            (a.id_key(), a.alias, &a.name).cmp(&(b.id_key(), b.alias, &b.name))
        });

        Self { entries: entries.into(), by_id: by_id.into() }
    }
}

impl NameEntry {
    fn id_key(&self) -> (NameKind, u32) {
        (self.kind, self.id)
    }
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Each fitting id once, by its least fitting display name, else its least fitting alias.
fn fits<'a>(kind: NameKind, entries: impl Iterator<Item = &'a NameEntry>) -> NameMatch {
    let mut fits: Vec<&NameEntry> = entries.filter(|entry| entry.kind == kind).collect();
    fits.sort_by_key(|entry| (entry.id, entry.alias, &entry.name));
    fits.dedup_by_key(|entry| entry.id);

    match fits.as_slice() {
        [] => NameMatch::None,
        [one] => NameMatch::One(one.id),
        _ => NameMatch::Many(
            fits.iter()
                .map(|entry| (entry.id, entry.name.to_string()))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::ResourcesConfig;

    fn row(kind: NameKind, id: u32, name: &str) -> NameRow {
        NameRow { kind, id, name: name.to_owned(), alias: false }
    }

    fn alias(kind: NameKind, id: u32, name: &str) -> NameRow {
        NameRow { alias: true, ..row(kind, id, name) }
    }

    fn english(rows: Vec<NameRow>) -> NameIndex {
        NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)]))
    }

    #[test]
    fn every_text_map_language_is_one_locale_and_back() {
        let tags = Lang::ALL.map(|lang| (lang.suffix(), Locale::from(lang).tag()));

        assert_eq!(
            tags,
            [
                ("CHS", "zh-CN"),
                ("CHT", "zh-TW"),
                ("DE", "de-DE"),
                ("EN", "en-US"),
                ("ES", "es-ES"),
                ("FR", "fr-FR"),
                ("ID", "id-ID"),
                ("IT", "it-IT"),
                ("JP", "ja-JP"),
                ("KR", "ko-KR"),
                ("PT", "pt-PT"),
                ("RU", "ru-RU"),
                ("TH", "th-TH"),
                ("TR", "tr-TR"),
                ("VI", "vi-VN"),
            ]
        );
        for locale in Locale::ALL {
            assert_eq!(Locale::from(Lang::from(locale)), locale);
        }
    }

    #[test]
    fn name_lookup_ignores_case_and_runs_of_whitespace() {
        let index = english(vec![row(NameKind::Item, 101, "Iron  Chunk")]);

        let found = index.lookup(NameKind::Item, Lang::En, "  iron \t CHUNK ");

        assert_eq!(found, NameMatch::One(101));
    }

    #[test]
    fn an_exact_name_wins_over_a_prefix() {
        let index = english(vec![
            row(NameKind::Item, 102, "Iron Chunk Plus"),
            row(NameKind::Item, 101, "Iron Chunk"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "iron chunk"),
            NameMatch::One(101)
        );
    }

    #[test]
    fn a_prefix_that_fits_one_entry_is_that_entry() {
        let index = english(vec![
            row(NameKind::Item, 101, "Iron Chunk"),
            row(NameKind::Item, 201, "Sweet Flower"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "sweet"),
            NameMatch::One(201)
        );
    }

    #[test]
    fn a_name_shared_by_two_ids_is_many_in_id_order() {
        let index = english(vec![
            row(NameKind::Item, 300, "Fish"),
            row(NameKind::Item, 120, "Fish"),
            row(NameKind::Item, 400, "Fishing Rod"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "fish"),
            NameMatch::Many(vec![(120, "Fish".to_owned()), (300, "Fish".to_owned())])
        );
        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "fi"),
            NameMatch::Many(vec![
                (120, "Fish".to_owned()),
                (300, "Fish".to_owned()),
                (400, "Fishing Rod".to_owned()),
            ])
        );
    }

    #[test]
    fn a_many_lists_each_id_once_by_its_display_name() {
        let index = english(vec![
            row(NameKind::Avatar, 10000005, "Traveler"),
            row(NameKind::Avatar, 10000007, "Traveler"),
            alias(NameKind::Avatar, 10000005, "Traveler (male)"),
            alias(NameKind::Avatar, 10000007, "Traveler (female)"),
            row(NameKind::Avatar, 10000007, "Traveler Twin"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Avatar, Lang::En, "trav"),
            NameMatch::Many(vec![
                (10000005, "Traveler".to_owned()),
                (10000007, "Traveler".to_owned()),
            ])
        );
    }

    #[test]
    fn one_id_with_two_fitting_names_is_one() {
        let index = english(vec![
            row(NameKind::Scene, 3, "Fixture World"),
            row(NameKind::Scene, 3, "Fixture Worldmap"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Scene, Lang::En, "fix"),
            NameMatch::One(3)
        );
    }

    #[test]
    fn name_lookup_in_a_language_the_pack_lacks_finds_nothing() {
        let pack = PackDir::open(&ResourcesConfig {
            path: PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/pack-minimal"
            )),
        })
        .unwrap();

        let index = NameIndex::load(&pack).unwrap();

        assert!(index.has(Lang::En));
        assert!(!index.has(Lang::De));
        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "fixture ore"),
            NameMatch::One(101)
        );
        assert_eq!(
            index.lookup(NameKind::Item, Lang::De, "fixture ore"),
            NameMatch::None
        );
    }

    #[test]
    fn name_lookup_only_matches_the_asked_kind() {
        let index = english(vec![
            row(NameKind::Monster, 21010101, "Hilichurl"),
            row(NameKind::Gadget, 70000001, "Hilichurl"),
        ]);

        assert_eq!(
            index.lookup(NameKind::Gadget, Lang::En, "hilichurl"),
            NameMatch::One(70000001)
        );
        assert_eq!(
            index.lookup(NameKind::Avatar, Lang::En, "hilichurl"),
            NameMatch::None
        );
    }

    #[test]
    fn a_name_row_of_an_unknown_kind_is_dropped() {
        let rows: Vec<NameRow> = serde_json::from_str(
            r#"[
                {"kind": "ITEM", "id": 101, "name": "Iron Chunk"},
                {"kind": "NEWER_KIND", "id": 102, "name": "Iron Chair"}
            ]"#,
        )
        .unwrap();

        let index = english(rows);

        assert_eq!(index.len(), 1);
        assert_eq!(
            index.lookup(NameKind::Unknown, Lang::En, "iron"),
            NameMatch::None
        );
    }

    #[test]
    fn every_kind_the_pack_tool_writes_reads_back_as_that_kind() {
        let kinds = [
            ("ITEM", NameKind::Item),
            ("MONSTER", NameKind::Monster),
            ("GADGET", NameKind::Gadget),
            ("AVATAR", NameKind::Avatar),
            ("QUEST", NameKind::Quest),
            ("SCENE", NameKind::Scene),
            ("DUNGEON", NameKind::Dungeon),
            ("ACTIVITY", NameKind::Activity),
            ("GALLERY", NameKind::Gallery),
            ("GROUP_LINK", NameKind::GroupLink),
            ("DAILY_TASK", NameKind::DailyTask),
            ("RAND_TASK", NameKind::RandTask),
            ("ABYSS_WAR_LEVEL", NameKind::AbyssWarLevel),
            ("HOME_MODULE", NameKind::HomeModule),
            ("EXPEDITION_PATH", NameKind::ExpeditionPath),
            ("GCG_CHAR", NameKind::GcgChar),
            ("GCG_CARD", NameKind::GcgCard),
            ("GCG_WORLD_LEVEL", NameKind::GcgWorldLevel),
            ("EXPLORE_AREA", NameKind::ExploreArea),
            ("EFFIGY_CHALLENGE", NameKind::EffigyChallenge),
            ("EFFIGY2_LEVEL", NameKind::Effigy2Level),
            ("SLAB_DUNGEON", NameKind::SlabDungeon),
            ("AMUSEMENT_STAGE", NameKind::AmusementStage),
            ("CHESS_MAP", NameKind::ChessMap),
            ("MP_PLAY", NameKind::MpPlay),
            ("HIDE_AND_SEEK_MAP", NameKind::HideAndSeekMap),
            ("PRODUCT_MCOIN", NameKind::ProductMcoin),
            ("PRODUCT_CARD", NameKind::ProductCard),
            ("LEVEL_TAG", NameKind::LevelTag),
            ("MONSTER_AFFIX", NameKind::MonsterAffix),
            ("SERVER_BUFF", NameKind::ServerBuff),
            ("OPEN_STATE", NameKind::OpenState),
        ];
        let rows: Vec<serde_json::Value> = kinds
            .iter()
            .map(|(label, _)| serde_json::json!({"kind": label, "id": 7, "name": label}))
            .collect();

        let rows: Vec<NameRow> = serde_json::from_value(rows.into()).unwrap();
        let index = english(rows);

        assert_eq!(index.len(), kinds.len());
        for (label, kind) in kinds {
            assert_eq!(
                index.lookup(kind, Lang::En, label),
                NameMatch::One(7),
                "{label}"
            );
        }
    }

    #[test]
    fn an_alias_leaves_the_display_name_alone() {
        let rows: Vec<NameRow> = serde_json::from_str(
            r#"[
                {"kind": "AVATAR", "id": 10000007, "name": "Traveler"},
                {"kind": "AVATAR", "id": 10000007, "name": "Lumine", "alias": true},
                {"kind": "MONSTER", "id": 28010101, "name": "Animal_Boar_01", "alias": true}
            ]"#,
        )
        .unwrap();

        let index = english(rows);

        assert_eq!(
            index.name(NameKind::Avatar, Lang::En, 10000007),
            Some("Traveler")
        );
        assert_eq!(
            index.name(NameKind::Monster, Lang::En, 28010101),
            Some("Animal_Boar_01")
        );
    }

    #[test]
    fn name_gives_an_ids_first_name_and_none_for_an_unknown_id_or_language() {
        let index = english(vec![
            row(NameKind::Item, 101, "Iron Chunk"),
            row(NameKind::Monster, 102, "Hilichurl"),
        ]);

        assert_eq!(
            index.name(NameKind::Item, Lang::En, 101),
            Some("Iron Chunk")
        );
        assert_eq!(index.name(NameKind::Item, Lang::En, 102), None);
        assert_eq!(index.name(NameKind::Monster, Lang::En, 101), None);
        assert_eq!(index.name(NameKind::Item, Lang::En, 103), None);
        assert_eq!(index.name(NameKind::Item, Lang::De, 101), None);
    }

    #[test]
    fn name_gives_the_least_of_an_ids_names_in_plain_string_order() {
        let index = english(vec![
            row(NameKind::Scene, 3, "fixture world"),
            row(NameKind::Scene, 3, "Fixture Worldmap"),
            row(NameKind::Scene, 3, "Fixture World"),
            row(NameKind::Scene, 2, "Aardvark"),
            row(NameKind::Item, 3, "Aardvark"),
        ]);

        assert_eq!(
            index.name(NameKind::Scene, Lang::En, 3),
            Some("Fixture World")
        );
    }

    #[test]
    fn name_does_not_depend_on_the_order_of_the_rows() {
        let rows = || {
            vec![
                row(NameKind::Avatar, 7, "Traveller"),
                row(NameKind::Item, 7, "Apple"),
                row(NameKind::Avatar, 7, "Aether"),
                row(NameKind::Avatar, 6, "Lumine"),
            ]
        };

        let forward = english(rows());
        let mut reversed = rows();
        reversed.reverse();

        let reversed = english(reversed);

        for index in [&forward, &reversed] {
            assert_eq!(index.name(NameKind::Avatar, Lang::En, 7), Some("Aether"));
            assert_eq!(index.name(NameKind::Avatar, Lang::En, 6), Some("Lumine"));
            assert_eq!(index.name(NameKind::Item, Lang::En, 7), Some("Apple"));
        }
    }

    #[test]
    fn prefixed_lists_every_fitting_name_of_the_kind_in_name_order() {
        let index = english(vec![
            row(NameKind::Item, 102, "Iron Chunk Plus"),
            row(NameKind::Item, 101, "Iron Chunk"),
            alias(NameKind::Item, 101, "iron ore"),
            row(NameKind::Monster, 103, "Iron Golem"),
            row(NameKind::Item, 104, "Sweet Flower"),
        ]);

        let found: Vec<(u32, &str)> = index
            .prefixed(NameKind::Item, Lang::En, "IRON")
            .map(|entry| (entry.id, &*entry.name))
            .collect();

        assert_eq!(
            found,
            [
                (101, "Iron Chunk"),
                (102, "Iron Chunk Plus"),
                (101, "iron ore")
            ]
        );
        assert_eq!(index.prefixed(NameKind::Item, Lang::En, "").count(), 4);
        assert_eq!(index.prefixed(NameKind::Item, Lang::De, "").count(), 0);
    }

    #[test]
    fn an_empty_text_finds_nothing() {
        let index = english(vec![row(NameKind::Item, 101, "Iron Chunk")]);

        assert_eq!(
            index.lookup(NameKind::Item, Lang::En, "   "),
            NameMatch::None
        );
    }
}
