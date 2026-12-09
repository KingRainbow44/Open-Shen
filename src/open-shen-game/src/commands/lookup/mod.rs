//! The game's `Lookup` over the pack, and the enum choices command trees take.

pub mod choices;
mod groups;
mod tables;

use std::collections::HashSet;

use open_shen_commands::{Candidate, Lookup, LookupCx, LookupKey, Resolved};
use open_shen_resources::{Lang, NameEntry, NameKind, NameMatch, ResourcePack};
use open_shen_types::MainQuestId;

pub use groups::{GROUP_ARG, GroupFacts, GroupIndex};
pub use tables::{LEVEL_TYPE_ARG, SCENE_ARG};

/// Past this, completion keeps only the rest of the last name's ids.
const MAX_SUGGESTED: usize = 50;
const MAX_CLOSEST: usize = 3;

/// Resolves names in the caller's language, falling back to English as display does.
pub struct PackLookup<'a> {
    pack: &'a ResourcePack,
    lang: Lang,
    /// `None` passes every group, suite, config and variable for the target to check.
    groups: Option<&'a GroupIndex>,
}

impl<'a> PackLookup<'a> {
    pub fn new(pack: &'a ResourcePack, lang: Lang) -> Self {
        Self { pack, lang, groups: None }
    }

    pub fn with_groups(self, groups: Option<&'a GroupIndex>) -> Self {
        Self { groups, ..self }
    }

    fn by_id(&self, key: LookupKey, id: u32, cx: &LookupCx<'_>) -> Resolved {
        match tables::has_row(self.pack, key, id, cx) {
            true => Resolved::One(id),
            false => Resolved::None { closest: Vec::new() },
        }
    }

    fn by_name(&self, key: LookupKey, kind: NameKind, word: &str) -> Resolved {
        let names = self.pack.names();
        let found = match names.lookup(kind, self.lang, word) {
            NameMatch::None if self.lang != Lang::En => names.lookup(kind, Lang::En, word),
            found => found,
        };

        let mut found = match found {
            NameMatch::One(id) => {
                let name = names.name(kind, self.lang, id);
                let name = name.or_else(|| names.name(kind, Lang::En, id));
                self.candidates(key, id, name.unwrap_or(word))
            }
            NameMatch::Many(fits) => fits
                .iter()
                .flat_map(|(id, name)| self.candidates(key, *id, name))
                .collect(),
            NameMatch::None => return Resolved::None { closest: self.closest(key, kind, word) },
        };

        match found.len() {
            0 => Resolved::None { closest: Vec::new() },
            1 => Resolved::One(found.remove(0).id),
            _ => Resolved::Many(found),
        }
    }

    /// The caller's names of `kind` by prefix, else English ones.
    fn entries(&self, kind: NameKind, prefix: &str) -> impl Iterator<Item = &'a NameEntry> {
        let names = self.pack.names();
        let has_own = names.prefixed(kind, self.lang, prefix).next().is_some();
        let lang = match has_own {
            true => self.lang,
            false => Lang::En,
        };

        names.prefixed(kind, lang, prefix)
    }

    /// A quest name stands for its main's first sub quest, a running quest's for every one.
    fn candidates(&self, key: LookupKey, id: u32, name: &str) -> Vec<Candidate> {
        let subs = self.pack.quest().subs_of(MainQuestId(id));
        let subs = match key {
            LookupKey::Quest => &subs[..subs.len().min(1)],
            LookupKey::RunningQuest => subs,
            _ => {
                let detail = tables::detail(self.pack, key, id);
                return vec![Candidate { id, name: name.into(), detail: detail.into() }];
            }
        };

        let detail: Box<str> = format!("main quest {id}").into();
        subs.iter()
            .map(|sub| Candidate {
                id: sub.0,
                name: name.into(),
                detail: detail.clone(),
            })
            .collect()
    }

    /// Edit distance as the core's own "did you mean" counts it, three at most.
    fn closest(&self, key: LookupKey, kind: NameKind, word: &str) -> Vec<Candidate> {
        let word = word.to_lowercase();
        let length = word.chars().count();
        let cutoff = (length / 2).max(2);

        let mut langs = vec![self.lang, Lang::En];
        langs.dedup();

        let names = self.pack.names();
        let mut scored: Vec<(usize, &NameEntry)> = langs
            .into_iter()
            .flat_map(|lang| names.prefixed(kind, lang, ""))
            .filter(|entry| entry.name.chars().count().abs_diff(length) <= cutoff)
            .map(|entry| {
                let distance = strsim::damerau_levenshtein(&word, &entry.name.to_lowercase());
                (distance, entry)
            })
            .filter(|(distance, _)| *distance <= cutoff)
            .collect();
        scored.sort_by(|(a, a_entry), (b, b_entry)| {
            (a, &a_entry.name, a_entry.id).cmp(&(b, &b_entry.name, b_entry.id))
        });

        let mut seen = HashSet::new();
        scored
            .into_iter()
            .filter(|(_, entry)| seen.insert(entry.id))
            .flat_map(|(_, entry)| self.candidates(key, entry.id, &entry.name))
            .take(MAX_CLOSEST)
            .collect()
    }

    fn drop_tags(&self, prefix: &str) -> Vec<Candidate> {
        let prefix = prefix.to_lowercase();
        let mut tags: Vec<&str> = self
            .pack
            .drops()
            .chest_drops
            .tags()
            .filter(|tag| tag.to_lowercase().starts_with(&prefix))
            .collect();
        tags.sort_unstable();

        tags.into_iter()
            .take(MAX_SUGGESTED)
            .map(|tag| Candidate { id: 0, name: tag.into(), detail: "".into() })
            .collect()
    }
}

impl Lookup for PackLookup<'_> {
    fn resolve(&self, key: LookupKey, word: &str, cx: &LookupCx<'_>) -> Resolved {
        if let Some(groups) = self.groups.filter(|_| GroupIndex::answers(key)) {
            return groups.resolve(key, word, cx);
        }

        if matches!(
            key,
            LookupKey::DropTag | LookupKey::GroupVar | LookupKey::Unknown
        ) {
            return Resolved::Word(word.into());
        }

        if is_decimal(word) {
            return match word.parse() {
                Ok(id) => self.by_id(key, id, cx),
                Err(_) => Resolved::None { closest: Vec::new() },
            };
        }

        match tables::name_kind(key, cx) {
            Some(kind) => self.by_name(key, kind, word),
            None => Resolved::None { closest: Vec::new() },
        }
    }

    fn suggest(&self, key: LookupKey, prefix: &str, cx: &LookupCx<'_>) -> Vec<Candidate> {
        if let Some(groups) = self.groups.filter(|_| GroupIndex::answers(key)) {
            return groups.suggest(key, prefix, cx);
        }

        if key == LookupKey::DropTag {
            return self.drop_tags(prefix);
        }

        let Some(kind) = tables::name_kind(key, cx) else {
            return ids_by_prefix(tables::ids(self.pack, key, cx), prefix);
        };

        let mut found: Vec<Candidate> = Vec::new();
        for entry in self.entries(kind, prefix) {
            let full = found.len() >= MAX_SUGGESTED;
            if full && found.last().is_none_or(|last| *last.name != *entry.name) {
                break;
            }

            for candidate in self.candidates(key, entry.id, &entry.name) {
                if !found.contains(&candidate) {
                    found.push(candidate);
                }
            }
        }

        found
    }
}

fn ids_by_prefix(mut ids: Vec<u32>, prefix: &str) -> Vec<Candidate> {
    ids.retain(|id| id.to_string().starts_with(prefix));
    ids.sort_unstable();
    ids.dedup();

    ids.into_iter()
        .take(MAX_SUGGESTED)
        .map(|id| Candidate { id, name: id.to_string().into(), detail: "".into() })
        .collect()
}

fn is_decimal(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_commands::{ArgValue, Args};
    use open_shen_resources::{
        ActivityTables, CharAmusementStageRow, CharAmusementTables, ChessMapRow, ChessTables,
        EffigyChallengeRow, EffigyTables, EffigyV2LevelRow, ExpeditionPathRow, FungusCultivateRow,
        FungusRow, FungusTables, GcgBossLevelRow, GcgCardRow, GcgCharRow, GcgTables,
        GcgWeekLevelRow, HideAndSeekMapRow, HideAndSeekTables, HomeModuleRow, HomeTables,
        IrodoriChessLevelRow, IrodoriChessTables, IrodoriFlowerThemeRow, MonsterRow, MonsterTables,
        NameIndex, NameRow, NewActivityRow, ProductCardRow, ProductMcoinRow, Row, ShopTables,
        SlabLoopDungeonRow, SlabTables, Table, VintageHuntingRow,
    };
    use open_shen_types::MonsterId;

    use super::*;
    use crate::runtime::testing::fixture_pack;

    const MORA: u32 = 202;
    const ORE: u32 = 900001;
    const ORE_CHUNK: u32 = 900002;
    const WOODEN: u32 = 21010101;
    const FIERY: u32 = 21010201;
    const PROLOGUE: u32 = 901;
    const PROLOGUE_FIRST: u32 = 90101;
    const PROLOGUE_NEXT: u32 = 90102;
    const BOSS_NORMAL: u32 = 5017;
    const BOSS_HARD: u32 = 5021;

    /// An id each checked key's table holds: the fixture's, else one `rows_pack` adds.
    const ROWS: [(LookupKey, u32); 41] = [
        (LookupKey::Activity, 5001),
        (LookupKey::AmusementStage, 5002),
        (LookupKey::Avatar, 10000901),
        (LookupKey::ChessMap, 5003),
        (LookupKey::DailyTask, 9101),
        (LookupKey::Dungeon, 1),
        (LookupKey::Effigy2Level, 5004),
        (LookupKey::EffigyChallenge, 5005),
        (LookupKey::ExpeditionPath, 5006),
        (LookupKey::ExploreArea, 1),
        (LookupKey::Fungus, 5007),
        (LookupKey::FungusCultivate, 5008),
        (LookupKey::Gadget, 70210101),
        (LookupKey::Gallery, 9001),
        (LookupKey::GcgCard, 5014),
        (LookupKey::GcgChar, 5015),
        (LookupKey::GcgGuest, 5016),
        (LookupKey::GcgLevel, BOSS_NORMAL),
        (LookupKey::GroupLink, 20160112),
        (LookupKey::HideAndSeekMap, 5009),
        (LookupKey::HomeModule, 5018),
        (LookupKey::IrodoriLevel, 5010),
        (LookupKey::IrodoriTheme, 5011),
        (LookupKey::Item, ORE),
        (LookupKey::LevelTag, 5),
        (LookupKey::MainQuest, PROLOGUE),
        (LookupKey::Monster, WOODEN),
        (LookupKey::MonsterAffix, 9009),
        (LookupKey::MpPlay, 9),
        (LookupKey::OpenState, 1),
        (LookupKey::Point, 2),
        (LookupKey::ProductCard, 5019),
        (LookupKey::ProductMcoin, 5020),
        (LookupKey::Quest, PROLOGUE_FIRST),
        (LookupKey::RandTask, 1),
        (LookupKey::RunningQuest, PROLOGUE_FIRST),
        (LookupKey::Scene, 3),
        (LookupKey::ServerBuff, 90001),
        (LookupKey::SlabDungeon, 5012),
        (LookupKey::Talk, PROLOGUE_FIRST),
        (LookupKey::VintageHunt, 5013),
    ];

    struct Case {
        key: LookupKey,
        word: &'static str,
        resolved: Resolved,
    }

    fn row(kind: NameKind, id: u32, name: &str) -> NameRow {
        NameRow { kind, id, name: name.to_owned(), alias: false }
    }

    fn monster(id: u32, code: &str) -> MonsterRow {
        MonsterRow {
            id: MonsterId(id),
            monster_name: code.to_owned(),
            ..MonsterRow::default()
        }
    }

    fn candidate(id: u32, name: &str, detail: &str) -> Candidate {
        Candidate { id, name: name.into(), detail: detail.into() }
    }

    fn none() -> Resolved {
        Resolved::None { closest: Vec::new() }
    }

    /// The fixture pack, two Hilichurls, and Mora named in Japanese too.
    fn pack() -> ResourcePack {
        let english = vec![
            row(NameKind::Item, MORA, "Mora"),
            row(NameKind::Item, ORE, "Fixture Ore"),
            row(NameKind::Item, ORE_CHUNK, "Fixture Ore Chunk"),
            row(NameKind::Monster, WOODEN, "Hilichurl"),
            row(NameKind::Monster, FIERY, "Hilichurl"),
            row(NameKind::Quest, PROLOGUE, "Fixture Prologue"),
        ];
        let japanese = vec![row(NameKind::Item, MORA, "モラ")];

        let mut pack = fixture_pack();
        let names = BTreeMap::from([(Lang::En, english), (Lang::Jp, japanese)]);
        pack.set_names(NameIndex::from_rows(names));

        let monsters = vec![monster(WOODEN, "Hili_Wooden"), monster(FIERY, "Hili_Fire")];
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("Monster", monsters).unwrap(),
            ..MonsterTables::default()
        });

        pack
    }

    fn one<R: Row>(row: R) -> Table<R> {
        Table::from_rows("rows", vec![row]).unwrap()
    }

    /// The fixture pack, plus a row in each checked table the fixture leaves empty.
    fn rows_pack() -> ResourcePack {
        let mut pack = fixture_pack();
        pack.set_activity(ActivityTables {
            activities: one(NewActivityRow { activity_id: 5001, ..Default::default() }),
            char_amusement: CharAmusementTables {
                stages: one(CharAmusementStageRow { stage_id: 5002, ..Default::default() }),
                ..Default::default()
            },
            chess: ChessTables {
                maps: one(ChessMapRow { chess_map_id: 5003, ..Default::default() }),
                ..Default::default()
            },
            effigy: EffigyTables {
                v2_levels: one(EffigyV2LevelRow { id: 5004, ..Default::default() }),
                challenges: one(EffigyChallengeRow { id: 5005, ..Default::default() }),
                ..Default::default()
            },
            expedition_paths: one(ExpeditionPathRow { id: 5006, ..Default::default() }),
            fungus: FungusTables {
                fungus: one(FungusRow { id: 5007, ..Default::default() }),
                cultivates: one(FungusCultivateRow { cultivate_id: 5008, ..Default::default() }),
                ..Default::default()
            },
            hide_and_seek: HideAndSeekTables {
                maps: one(HideAndSeekMapRow { id: 5009, ..Default::default() }),
                ..Default::default()
            },
            irodori_chess: IrodoriChessTables {
                levels: one(IrodoriChessLevelRow { level_id: 5010, ..Default::default() }),
                ..Default::default()
            },
            irodori_flower_themes: one(IrodoriFlowerThemeRow {
                theme_id: 5011,
                ..Default::default()
            }),
            slab: SlabTables {
                loop_dungeons: one(SlabLoopDungeonRow { id: 5012, ..Default::default() }),
                ..Default::default()
            },
            vintage_hunts: one(VintageHuntingRow { id: 5013, ..Default::default() }),
            ..Default::default()
        });
        pack.set_gcg(GcgTables {
            cards: one(GcgCardRow { id: 5014, ..Default::default() }),
            characters: one(GcgCharRow { id: 5015, ..Default::default() }),
            week_levels: one(GcgWeekLevelRow { id: 5016, ..Default::default() }),
            boss_levels: one(GcgBossLevelRow {
                id: 1,
                normal_level_id: BOSS_NORMAL,
                hard_level_id: BOSS_HARD,
                ..Default::default()
            }),
            ..Default::default()
        });
        pack.set_home(HomeTables {
            modules: one(HomeModuleRow { id: 5018, ..Default::default() }),
            ..Default::default()
        });
        pack.set_shop(ShopTables {
            card_products: one(ProductCardRow { config_id: 5019, ..Default::default() }),
            mcoin_products: one(ProductMcoinRow { config_id: 5020, ..Default::default() }),
            ..Default::default()
        });

        pack
    }

    /// Scene 3 and a boss level type parsed, as a point and a duel level need.
    fn parsed_before() -> Args {
        let level_type = ArgValue::Choice("BOSS".into());
        [(SCENE_ARG, ArgValue::Id(3)), (LEVEL_TYPE_ARG, level_type)]
            .into_iter()
            .collect()
    }

    fn resolve_in(pack: &ResourcePack, parsed: &Args, key: LookupKey, word: &str) -> Resolved {
        let cx = LookupCx { target: None, parsed };
        PackLookup::new(pack, Lang::En).resolve(key, word, &cx)
    }

    fn suggest_in(pack: &ResourcePack, parsed: &Args, key: LookupKey, prefix: &str) -> Vec<u32> {
        let cx = LookupCx { target: None, parsed };
        let found = PackLookup::new(pack, Lang::En).suggest(key, prefix, &cx);

        found.iter().map(|candidate| candidate.id).collect()
    }

    fn resolve(pack: &ResourcePack, lang: Lang, key: LookupKey, word: &str) -> Resolved {
        let parsed = Args::default();
        let cx = LookupCx { target: None, parsed: &parsed };

        PackLookup::new(pack, lang).resolve(key, word, &cx)
    }

    fn suggest(pack: &ResourcePack, lang: Lang, key: LookupKey, prefix: &str) -> Vec<Candidate> {
        let parsed = Args::default();
        let cx = LookupCx { target: None, parsed: &parsed };

        PackLookup::new(pack, lang).suggest(key, prefix, &cx)
    }

    #[test]
    fn a_decimal_id_resolves_only_when_the_keys_table_holds_it() {
        let pack = pack();
        let cases = [
            Case {
                key: LookupKey::Item,
                word: "202",
                resolved: Resolved::One(MORA),
            },
            Case {
                key: LookupKey::Item,
                word: "999999",
                resolved: none(),
            },
            Case {
                key: LookupKey::Monster,
                word: "21010101",
                resolved: Resolved::One(WOODEN),
            },
            Case {
                key: LookupKey::Avatar,
                word: "10000901",
                resolved: Resolved::One(10000901),
            },
            Case {
                key: LookupKey::Scene,
                word: "3",
                resolved: Resolved::One(3),
            },
            Case {
                key: LookupKey::Talk,
                word: "90101",
                resolved: Resolved::One(90101),
            },
            Case { key: LookupKey::Talk, word: "5", resolved: none() },
            Case {
                key: LookupKey::Quest,
                word: "90102",
                resolved: Resolved::One(90102),
            },
            Case {
                key: LookupKey::Quest,
                word: "901",
                resolved: none(),
            },
            Case {
                key: LookupKey::MainQuest,
                word: "901",
                resolved: Resolved::One(PROLOGUE),
            },
            Case {
                key: LookupKey::Group,
                word: "133",
                resolved: Resolved::One(133),
            },
            Case {
                key: LookupKey::GcgLevel,
                word: "999",
                resolved: Resolved::One(999),
            },
            Case {
                key: LookupKey::Item,
                word: "4294967296",
                resolved: none(),
            },
        ];

        for case in cases {
            let found = resolve(&pack, Lang::En, case.key, case.word);

            assert_eq!(found, case.resolved, "{:?} {}", case.key, case.word);
        }
    }

    #[test]
    fn every_checked_key_refuses_an_id_no_table_holds() {
        let pack = pack();
        let unchecked = [
            LookupKey::DropTag,
            LookupKey::GcgLevel,
            LookupKey::Group,
            LookupKey::GroupConfig,
            LookupKey::GroupVar,
            LookupKey::Point,
            LookupKey::Suite,
        ];

        for key in LookupKey::ALL.iter().filter(|key| !unchecked.contains(key)) {
            assert_eq!(
                resolve(&pack, Lang::En, *key, "4000000000"),
                none(),
                "{key:?}"
            );
        }
    }

    #[test]
    fn every_named_key_resolves_and_suggests_its_names() {
        let world: Args = [(LEVEL_TYPE_ARG, ArgValue::Choice("WORLD".into()))]
            .into_iter()
            .collect();
        let cx = LookupCx { target: None, parsed: &world };
        let named: Vec<(LookupKey, NameKind)> = LookupKey::ALL
            .iter()
            .filter(|key| !matches!(key, LookupKey::Quest | LookupKey::RunningQuest))
            .filter_map(|key| tables::name_kind(*key, &cx).map(|kind| (*key, kind)))
            .collect();
        let rows = named
            .iter()
            .map(|(key, kind)| row(*kind, 7, key.name()))
            .collect();

        let mut pack = fixture_pack();
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)])));

        for (key, _) in named {
            let resolved = resolve_in(&pack, &world, key, key.name());

            assert_eq!(resolved, Resolved::One(7), "{key:?}");
            assert_eq!(suggest_in(&pack, &world, key, key.name()), [7], "{key:?}");
        }
    }

    #[test]
    fn every_checked_key_resolves_an_id_its_table_holds() {
        let pack = rows_pack();
        let parsed = parsed_before();

        for (key, id) in ROWS {
            let found = resolve_in(&pack, &parsed, key, &id.to_string());

            assert_eq!(found, Resolved::One(id), "{key:?}");
        }
    }

    #[test]
    fn every_key_without_names_completes_its_ids_by_prefix() {
        let pack = rows_pack();
        let parsed = parsed_before();
        let cx = LookupCx { target: None, parsed: &parsed };
        let by_world = [
            LookupKey::DropTag,
            LookupKey::Group,
            LookupKey::GroupConfig,
            LookupKey::GroupVar,
            LookupKey::Suite,
            LookupKey::Unknown,
        ];
        let id_only = LookupKey::ALL
            .iter()
            .filter(|key| tables::name_kind(**key, &cx).is_none() && !by_world.contains(key));

        for key in id_only {
            let (_, id) = ROWS.iter().find(|(row_key, _)| row_key == key).unwrap();
            let prefix = &id.to_string()[..1];

            assert!(
                suggest_in(&pack, &parsed, *key, prefix).contains(id),
                "{key:?}"
            );
            assert!(suggest_in(&pack, &parsed, *key, "8").is_empty(), "{key:?}");
        }
    }

    #[test]
    fn a_gcg_level_is_checked_against_its_level_types_table() {
        let mut pack = rows_pack();
        let names = vec![row(NameKind::GcgWorldLevel, 11001, "Swan")];
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, names)])));
        let level_type = |name: &str| -> Args {
            [(LEVEL_TYPE_ARG, ArgValue::Choice(name.into()))]
                .into_iter()
                .collect()
        };
        let (boss, world, guide) = (
            level_type("BOSS"),
            level_type("WORLD"),
            level_type("GUIDE_GROUP"),
        );
        let level = LookupKey::GcgLevel;

        assert_eq!(
            resolve_in(&pack, &boss, level, "5021"),
            Resolved::One(BOSS_HARD)
        );
        assert_eq!(resolve_in(&pack, &boss, level, "999"), none());
        assert_eq!(resolve_in(&pack, &boss, level, "swan"), none());
        assert_eq!(
            resolve_in(&pack, &world, level, "swan"),
            Resolved::One(11001)
        );
        assert_eq!(resolve_in(&pack, &guide, level, "999"), Resolved::One(999));
        assert_eq!(
            suggest_in(&pack, &boss, level, ""),
            [BOSS_NORMAL, BOSS_HARD]
        );
        assert_eq!(suggest_in(&pack, &world, level, "sw"), [11001]);
    }

    #[test]
    fn a_quest_title_stands_for_its_first_sub_quest() {
        let pack = pack();

        assert_eq!(
            resolve(&pack, Lang::En, LookupKey::Quest, "fixture prologue"),
            Resolved::One(PROLOGUE_FIRST)
        );
        assert_eq!(
            resolve(&pack, Lang::En, LookupKey::MainQuest, "fixture prologue"),
            Resolved::One(PROLOGUE)
        );
        assert_eq!(
            suggest(&pack, Lang::En, LookupKey::Quest, "fix"),
            [candidate(
                PROLOGUE_FIRST,
                "Fixture Prologue",
                "main quest 901"
            )]
        );
    }

    #[test]
    fn a_quest_title_lists_its_steps_for_a_running_quest() {
        let pack = pack();
        let steps = vec![
            candidate(PROLOGUE_FIRST, "Fixture Prologue", "main quest 901"),
            candidate(PROLOGUE_NEXT, "Fixture Prologue", "main quest 901"),
        ];

        assert_eq!(
            resolve(&pack, Lang::En, LookupKey::RunningQuest, "fixture prologue"),
            Resolved::Many(steps.clone())
        );
        assert_eq!(
            resolve(&pack, Lang::En, LookupKey::RunningQuest, "90102"),
            Resolved::One(PROLOGUE_NEXT)
        );
        assert_eq!(
            suggest(&pack, Lang::En, LookupKey::RunningQuest, "fix"),
            steps
        );
    }

    #[test]
    fn a_title_shared_with_mains_that_have_no_sub_quests_narrows_to_the_rest() {
        let rows = vec![
            row(NameKind::Quest, PROLOGUE, "Twin Title"),
            row(NameKind::Quest, 998, "Twin Title"),
            row(NameKind::Quest, 998, "Lone Title"),
            row(NameKind::Quest, 999, "Lone Title"),
        ];
        let mut pack = fixture_pack();
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)])));

        let twin = resolve(&pack, Lang::En, LookupKey::Quest, "twin title");
        let lone = resolve(&pack, Lang::En, LookupKey::Quest, "lone title");

        assert_eq!(twin, Resolved::One(PROLOGUE_FIRST));
        assert_eq!(lone, none());
    }

    #[test]
    fn a_name_the_callers_language_lacks_resolves_in_english() {
        let pack = pack();
        let cases = [
            (Lang::Jp, "モラ", Resolved::One(MORA)),
            (Lang::Jp, "mora", Resolved::One(MORA)),
            (Lang::En, "モラ", none()),
        ];

        for (lang, word, resolved) in cases {
            assert_eq!(
                resolve(&pack, lang, LookupKey::Item, word),
                resolved,
                "{word}"
            );
        }
    }

    #[test]
    fn an_ambiguous_name_lists_each_id_with_its_telling_field() {
        let pack = pack();

        let found = resolve(&pack, Lang::En, LookupKey::Monster, "hilichurl");

        let expected = vec![
            candidate(WOODEN, "Hilichurl", "Hili_Wooden"),
            candidate(FIERY, "Hilichurl", "Hili_Fire"),
        ];
        assert_eq!(found, Resolved::Many(expected));
    }

    fn closest_ids(pack: &ResourcePack, lang: Lang, word: &str) -> Vec<u32> {
        let Resolved::None { closest } = resolve(pack, lang, LookupKey::Item, word) else {
            panic!("{word} resolved");
        };

        closest.iter().map(|candidate| candidate.id).collect()
    }

    #[test]
    fn an_unknown_name_offers_the_closest_names_in_english_too() {
        let pack = pack();

        assert_eq!(closest_ids(&pack, Lang::En, "mroa"), [MORA]);
        assert_eq!(closest_ids(&pack, Lang::Jp, "mroa"), [MORA]);
    }

    #[test]
    fn the_closest_names_list_each_id_once() {
        let alias = NameRow {
            alias: true,
            ..row(NameKind::Item, 7, "Iron Chunks")
        };
        let rows = vec![
            row(NameKind::Item, 7, "Iron Chunk"),
            alias,
            row(NameKind::Item, 8, "Iron Chunkr"),
        ];
        let mut pack = fixture_pack();
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)])));

        assert_eq!(closest_ids(&pack, Lang::En, "iron chunkz"), [7, 8]);
    }

    #[test]
    fn suggestions_list_names_by_prefix_then_fall_back_to_english() {
        let pack = pack();

        for lang in [Lang::En, Lang::Jp] {
            let found: Vec<(u32, String)> = suggest(&pack, lang, LookupKey::Item, "fixture o")
                .into_iter()
                .map(|candidate| (candidate.id, candidate.name.into()))
                .collect();

            let expected = [
                (ORE, "Fixture Ore".to_owned()),
                (ORE_CHUNK, "Fixture Ore Chunk".to_owned()),
            ];
            assert_eq!(found, expected, "{lang:?}");
        }
    }

    #[test]
    fn a_full_suggestion_list_still_takes_every_id_of_its_last_name() {
        let mut rows: Vec<NameRow> = (0..MAX_SUGGESTED as u32 - 1)
            .map(|id| row(NameKind::Item, id + 1, &format!("Item {id:02}")))
            .collect();
        rows.extend((100..103).map(|id| row(NameKind::Item, id, "Item Twin")));
        rows.push(row(NameKind::Item, 200, "Item Zed"));

        let mut pack = fixture_pack();
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)])));

        let found = suggest(&pack, Lang::En, LookupKey::Item, "item");

        assert_eq!(found.len(), MAX_SUGGESTED + 2);
        assert!(found.iter().all(|candidate| &*candidate.name != "Item Zed"));
    }

    #[test]
    fn drop_tags_pass_as_words_and_complete_from_the_chest_drops() {
        let pack = pack();

        let tags: Vec<Box<str>> = suggest(&pack, Lang::En, LookupKey::DropTag, "PUZ")
            .into_iter()
            .map(|candidate| candidate.name)
            .collect();

        assert_eq!(tags, ["puzzle low".into()]);
        assert_eq!(
            resolve(&pack, Lang::En, LookupKey::DropTag, "any tag"),
            Resolved::Word("any tag".into())
        );
    }

    #[test]
    fn a_point_is_checked_once_its_scene_is_parsed() {
        let pack = pack();
        let lookup = PackLookup::new(&pack, Lang::En);
        let in_scene: Args = [(SCENE_ARG, ArgValue::Id(3))].into_iter().collect();
        let no_scene = Args::default();

        let point = |parsed: &Args, word| {
            let cx = LookupCx { target: None, parsed };
            lookup.resolve(LookupKey::Point, word, &cx)
        };

        assert_eq!(point(&in_scene, "2"), Resolved::One(2));
        assert_eq!(point(&in_scene, "9"), none());
        assert_eq!(point(&no_scene, "9"), Resolved::One(9));
        assert_eq!(suggest_in(&pack, &in_scene, LookupKey::Point, ""), [1, 2]);
        assert!(suggest_in(&pack, &no_scene, LookupKey::Point, "").is_empty());
    }
}
