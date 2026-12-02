use std::ops::RangeInclusive;

use open_shen_resources::{Lang, NameIndex, NameKind, NameMatch, QuestTables};
use open_shen_transport::admin::QuestAction;
use open_shen_types::MainQuestId;

/// Candidates an ambiguous name lists before the caller has to type more.
const MAX_CANDIDATES: usize = 5;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ArgError {
    #[error("missing {0}")]
    Missing(&'static str),
    #[error("{what} must be a number, got {got}")]
    NotANumber { what: &'static str, got: String },
    #[error("{what} must be in {min}..={max}")]
    OutOfRange {
        what: &'static str,
        min: i64,
        max: i64,
    },
    #[error("unexpected {0}")]
    TrailingArgs(String),
    #[error("unclosed quote")]
    UnclosedQuote,
    #[error("unknown choice {0}")]
    UnknownChoice(String),
    #[error("{what} must look like {example}, got {got}")]
    BadFormat {
        what: &'static str,
        example: &'static str,
        got: String,
    },
    #[error("no {what} is called {name}")]
    UnknownName { what: &'static str, name: String },
    #[error("{name} could be {}", .candidates.join(", "))]
    AmbiguousName {
        name: String,
        candidates: Vec<String>,
    },
    #[error("{name} is main quest {main}; finish one of its sub quests: {}", .subs.join(", "))]
    MainQuestName {
        name: String,
        main: u32,
        subs: Vec<String>,
    },
}

/// The pack's name index, the language the caller reads, and the quest tables for quest names.
pub struct Names<'a> {
    pub index: &'a NameIndex,
    pub lang: Lang,
    pub quests: &'a QuestTables,
}

/// Splits on ASCII whitespace; "double quotes" group, \" escapes a quote.
pub fn tokenize(line: &str) -> Result<Vec<String>, ArgError> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                word.get_or_insert_default().push('"');
            }
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            c if c.is_ascii_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return Err(ArgError::UnclosedQuote);
    }
    words.extend(word);
    Ok(words)
}

pub struct ArgReader<'a> {
    args: Vec<&'a str>,
    at: usize,
}

impl<'a> ArgReader<'a> {
    pub fn new(args: &'a [String]) -> Self {
        Self {
            args: args.iter().map(String::as_str).collect(),
            at: 0,
        }
    }

    pub fn u32(&mut self, what: &'static str) -> Result<u32, ArgError> {
        number(what, self.word(what)?)
    }

    pub fn i64(&mut self, what: &'static str) -> Result<i64, ArgError> {
        let word = self.word(what)?;
        word.parse().map_err(|_| not_a_number(what, word))
    }

    pub fn opt_u32(
        &mut self,
        what: &'static str,
        default: u32,
        range: RangeInclusive<u32>,
    ) -> Result<u32, ArgError> {
        let Some(word) = self.next() else {
            return Ok(default);
        };
        let value = number(what, word)?;
        if !range.contains(&value) {
            return Err(ArgError::OutOfRange {
                what,
                min: (*range.start()).into(),
                max: (*range.end()).into(),
            });
        }
        Ok(value)
    }

    /// Finite only: `inf` and `NaN` parse as floats but are no coordinate.
    pub fn f32(&mut self, what: &'static str) -> Result<f32, ArgError> {
        let word = self.word(what)?;
        match word.parse::<f32>() {
            Ok(value) if value.is_finite() => Ok(value),
            _ => Err(not_a_number(what, word)),
        }
    }

    pub fn word(&mut self, what: &'static str) -> Result<&'a str, ArgError> {
        self.next().ok_or(ArgError::Missing(what))
    }

    /// A decimal id, or a name looked up in the pack's name index for `kind`.
    pub fn id(
        &mut self,
        what: &'static str,
        kind: NameKind,
        names: &Names<'_>,
    ) -> Result<u32, ArgError> {
        let word = self.word(what)?;
        if is_decimal(word) {
            return number(what, word);
        }
        lookup(what, kind, names, word, |id| id.to_string())
    }

    /// A sub quest id, or a main quest title as its first sub quest; `finish` refuses a title.
    pub fn quest(&mut self, action: QuestAction, names: &Names<'_>) -> Result<u32, ArgError> {
        let what = "quest_id";
        let word = self.word(what)?;
        if is_decimal(word) {
            return number(what, word);
        }

        let shown = |main| match names.quests.subs_of(MainQuestId(main)).first() {
            Some(first) => first.to_string(),
            None => format!("main {main}"),
        };
        let main = lookup(what, NameKind::Quest, names, word, shown)?;
        let subs = names.quests.subs_of(MainQuestId(main));
        let Some(first) = subs.first() else {
            return Err(ArgError::UnknownName {
                what,
                name: word.to_owned(),
            });
        };
        if action == QuestAction::FINISH {
            return Err(ArgError::MainQuestName {
                name: word.to_owned(),
                main,
                subs: subs.iter().map(ToString::to_string).collect(),
            });
        }

        Ok(first.0)
    }

    /// Removes `--<name>` wherever it stands among the unread arguments.
    pub fn flag(&mut self, name: &'static str) -> bool {
        let (before, at) = (self.args.len(), self.at);
        let mut index = 0;
        self.args.retain(|word| {
            index += 1;
            index <= at || word.strip_prefix("--") != Some(name)
        });
        self.args.len() < before
    }

    /// Removes `--<name> <value>` wherever it stands among the unread arguments.
    pub fn option_u32(&mut self, name: &'static str) -> Result<Option<u32>, ArgError> {
        let unread = &self.args[self.at..];
        let Some(offset) = unread
            .iter()
            .position(|word| word.strip_prefix("--") == Some(name))
        else {
            return Ok(None);
        };

        let at = self.at + offset;
        let word = *self.args.get(at + 1).ok_or(ArgError::Missing(name))?;
        self.args.drain(at..=at + 1);

        number(name, word).map(Some)
    }

    pub fn has_more(&self) -> bool {
        self.at < self.args.len()
    }

    pub fn rest(&mut self) -> &[&'a str] {
        let start = self.at;
        self.at = self.args.len();
        &self.args[start..]
    }

    pub fn finish(self) -> Result<(), ArgError> {
        match self.args.get(self.at) {
            Some(word) => Err(ArgError::TrailingArgs((*word).to_owned())),
            None => Ok(()),
        }
    }

    fn next(&mut self) -> Option<&'a str> {
        let word = self.args.get(self.at).copied()?;
        self.at += 1;
        Some(word)
    }
}

fn is_decimal(word: &str) -> bool {
    word.bytes().all(|byte| byte.is_ascii_digit())
}

/// `shown` labels each ambiguous candidate, ideally with the id that resolves it.
fn lookup(
    what: &'static str,
    kind: NameKind,
    names: &Names<'_>,
    word: &str,
    shown: impl Fn(u32) -> String,
) -> Result<u32, ArgError> {
    match names.index.lookup(kind, names.lang, word) {
        NameMatch::One(id) => Ok(id),
        NameMatch::Many(fits) => Err(ArgError::AmbiguousName {
            name: word.to_owned(),
            candidates: fits
                .iter()
                .take(MAX_CANDIDATES)
                .map(|(id, name)| format!("{name} ({})", shown(*id)))
                .collect(),
        }),
        NameMatch::None => Err(ArgError::UnknownName {
            what,
            name: word.to_owned(),
        }),
    }
}

fn number(what: &'static str, word: &str) -> Result<u32, ArgError> {
    word.parse().map_err(|_| not_a_number(what, word))
}

fn not_a_number(what: &'static str, word: &str) -> ArgError {
    ArgError::NotANumber {
        what,
        got: word.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::{MainQuestRow, NameRow, SubQuestRow, Table};
    use open_shen_types::QuestId;

    use super::*;

    fn words(line: &str) -> Vec<String> {
        tokenize(line).unwrap()
    }

    fn index() -> NameIndex {
        let row = |kind, id, name: &str| NameRow {
            kind,
            id,
            name: name.to_owned(),
        };
        let english = vec![
            row(NameKind::Item, 104013, "Mystic Enhancement Ore"),
            row(NameKind::Item, 104012, "Fine Enhancement Ore"),
            row(NameKind::Item, 101, "Iron Chunk"),
            row(NameKind::Item, 102, "Iron Chunk Plus"),
            row(NameKind::Monster, 21010101, "Hilichurl"),
            row(NameKind::Item, 201, "Mora Alpha"),
            row(NameKind::Item, 202, "Mora Beta"),
            row(NameKind::Item, 203, "Mora Gamma"),
            row(NameKind::Item, 204, "Mora Delta"),
            row(NameKind::Item, 205, "Mora Epsilon"),
            row(NameKind::Item, 206, "Mora Zeta"),
            row(NameKind::Quest, 351, "Bound for Mondstadt"),
            row(NameKind::Quest, 352, "Twin Roads"),
            row(NameKind::Quest, 353, "Twin Roads"),
            row(NameKind::Quest, 354, "Road Without Steps"),
        ];
        NameIndex::from_rows(BTreeMap::from([(Lang::En, english)]))
    }

    /// Main quest 351 with its steps listed out of order, 353 with one step, 352 and 354 none.
    fn quests() -> QuestTables {
        let sub = |id, main, order| SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
            order,
            ..SubQuestRow::default()
        };
        let main = |id| MainQuestRow {
            id: MainQuestId(id),
            ..MainQuestRow::default()
        };
        let mains = vec![main(351), main(352), main(353), main(354)];
        let subs = vec![sub(35102, 351, 2), sub(35101, 351, 1), sub(35301, 353, 1)];
        QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        )
    }

    fn quest(line: &str, action: QuestAction) -> Result<u32, ArgError> {
        let (index, quests) = (index(), quests());
        let names = Names {
            index: &index,
            lang: Lang::En,
            quests: &quests,
        };
        let args = words(line);
        ArgReader::new(&args).quest(action, &names)
    }

    fn resolve(arg: &str, kind: NameKind) -> Result<u32, ArgError> {
        let index = index();
        let quests = quests();
        let names = Names {
            index: &index,
            lang: Lang::En,
            quests: &quests,
        };
        let args = [arg.to_owned()];
        ArgReader::new(&args).id("item", kind, &names)
    }

    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(
            words(r#"give  "Mystic Enhancement Ore"	10"#),
            ["give", "Mystic Enhancement Ore", "10"]
        );
        assert_eq!(words(r#"a"b c"d """#), ["ab cd", ""]);
        assert!(words("   ").is_empty());
    }

    #[test]
    fn an_escaped_quote_is_kept_inside_a_quoted_word() {
        assert_eq!(
            words(r#"say "a \"b\" c" d\"e"#),
            ["say", r#"a "b" c"#, r#"d"e"#]
        );
        assert_eq!(words(r"path a\b"), ["path", r"a\b"]);
    }

    #[test]
    fn a_cli_run_line_splits_back_into_its_words() {
        // Keep in sync with the CLI's `run_words_survive_the_games_line_grammar`.
        let line = r#"announce 60 "Maintenance soon" "" "say \"hi\"" "a b"\"#;
        assert_eq!(
            words(line),
            [
                "announce",
                "60",
                "Maintenance soon",
                "",
                r#"say "hi""#,
                r"a b\"
            ]
        );
    }

    #[test]
    fn an_unclosed_quote_is_an_error() {
        assert_eq!(
            tokenize(r#"give "Mystic Ore 10"#),
            Err(ArgError::UnclosedQuote)
        );
        assert_eq!(tokenize(r#"give "a\""#), Err(ArgError::UnclosedQuote));
    }

    #[test]
    fn a_missing_count_takes_the_default() {
        let args = words("202");
        let mut reader = ArgReader::new(&args);

        assert_eq!(reader.u32("item_id"), Ok(202));
        assert_eq!(reader.opt_u32("count", 1, 1..=1_000_000), Ok(1));
        assert_eq!(reader.u32("level"), Err(ArgError::Missing("level")));
        assert_eq!(reader.finish(), Ok(()));
    }

    #[test]
    fn a_count_over_the_limit_is_out_of_range() {
        let args = words("1000001 0 ten");
        let mut reader = ArgReader::new(&args);
        let out_of_range = Err(ArgError::OutOfRange {
            what: "count",
            min: 1,
            max: 1_000_000,
        });

        assert_eq!(reader.opt_u32("count", 1, 1..=1_000_000), out_of_range);
        assert_eq!(reader.opt_u32("count", 1, 1..=1_000_000), out_of_range);
        assert_eq!(
            reader.opt_u32("count", 1, 1..=1_000_000),
            Err(ArgError::NotANumber {
                what: "count",
                got: "ten".to_owned()
            })
        );
    }

    #[test]
    fn a_coordinate_must_be_finite() {
        let args = words("1.5 -20 inf NaN");
        let mut reader = ArgReader::new(&args);

        assert_eq!(reader.f32("x"), Ok(1.5));
        assert_eq!(reader.f32("y"), Ok(-20.0));
        for got in ["inf", "NaN"] {
            let refused = Err(ArgError::NotANumber {
                what: "z",
                got: got.to_owned(),
            });
            assert_eq!(reader.f32("z"), refused);
        }
    }

    #[test]
    fn leftover_arguments_are_refused() {
        let args = words("202 5 extra more");
        let mut reader = ArgReader::new(&args);
        reader.u32("item_id").unwrap();
        reader.opt_u32("count", 1, 1..=10).unwrap();

        assert_eq!(
            reader.finish(),
            Err(ArgError::TrailingArgs("extra".to_owned()))
        );
    }

    #[test]
    fn an_unread_flag_is_a_leftover() {
        let args = words("202 --froce");
        let mut reader = ArgReader::new(&args);
        reader.u32("quest_id").unwrap();

        assert!(!reader.flag("force"));
        assert_eq!(
            reader.finish(),
            Err(ArgError::TrailingArgs("--froce".to_owned()))
        );
    }

    #[test]
    fn a_flag_is_read_wherever_it_stands() {
        let args = words("--json --main 3 --live");
        let mut reader = ArgReader::new(&args);

        assert!(reader.flag("live"));
        assert!(reader.flag("json"));
        assert!(!reader.flag("json"));
        assert_eq!(reader.word("flag"), Ok("--main"));
        assert_eq!(reader.u32("main_id"), Ok(3));
        assert_eq!(reader.finish(), Ok(()));
    }

    #[test]
    fn a_valued_flag_is_read_wherever_it_stands_and_needs_its_value() {
        let args = words("title --limit 7 body");
        let mut reader = ArgReader::new(&args);

        assert_eq!(reader.option_u32("limit"), Ok(Some(7)));
        assert_eq!(reader.option_u32("limit"), Ok(None));
        assert_eq!(reader.rest(), ["title", "body"]);

        let missing = words("title --limit");
        let bad = words("--limit x");

        assert_eq!(
            ArgReader::new(&missing).option_u32("limit"),
            Err(ArgError::Missing("limit"))
        );
        assert_eq!(
            ArgReader::new(&bad).option_u32("limit"),
            Err(not_a_number("limit", "x"))
        );
    }

    #[test]
    fn rest_takes_every_unread_argument() {
        let args = words("30 Restart in five minutes");
        let mut reader = ArgReader::new(&args);
        reader.u32("seconds").unwrap();

        assert_eq!(reader.rest(), ["Restart", "in", "five", "minutes"]);
        assert!(reader.rest().is_empty());
        assert_eq!(reader.finish(), Ok(()));
    }

    #[test]
    fn a_name_resolves_to_its_id() {
        assert_eq!(resolve("hilichurl", NameKind::Monster), Ok(21010101));
        assert_eq!(
            resolve("hilichurl", NameKind::Item),
            Err(ArgError::UnknownName {
                what: "item",
                name: "hilichurl".to_owned()
            })
        );
    }

    #[test]
    fn an_exact_name_beats_a_longer_prefix() {
        assert_eq!(resolve("iron chunk", NameKind::Item), Ok(101));
        assert_eq!(resolve("iron chunk p", NameKind::Item), Ok(102));
    }

    #[test]
    fn an_ambiguous_prefix_lists_five_candidates() {
        let candidates = [
            "Mora Alpha (201)",
            "Mora Beta (202)",
            "Mora Gamma (203)",
            "Mora Delta (204)",
            "Mora Epsilon (205)",
        ];

        assert_eq!(
            resolve("mora", NameKind::Item),
            Err(ArgError::AmbiguousName {
                name: "mora".to_owned(),
                candidates: candidates.map(str::to_owned).to_vec(),
            })
        );
    }

    #[test]
    fn an_id_skips_the_name_lookup() {
        assert_eq!(resolve("999999", NameKind::Item), Ok(999999));
        assert_eq!(
            resolve("99999999999", NameKind::Item),
            Err(ArgError::NotANumber {
                what: "item",
                got: "99999999999".to_owned()
            })
        );
    }

    #[test]
    fn a_quoted_multi_word_name_resolves() {
        let args = words(r#""mystic  enhancement ore" 10"#);
        let index = index();
        let quests = quests();
        let names = Names {
            index: &index,
            lang: Lang::En,
            quests: &quests,
        };
        let mut reader = ArgReader::new(&args);

        assert_eq!(reader.id("item", NameKind::Item, &names), Ok(104013));
        assert_eq!(reader.opt_u32("count", 1, 1..=1_000_000), Ok(10));
    }

    #[test]
    fn a_name_in_a_language_the_pack_lacks_is_unknown() {
        let index = index();
        let quests = quests();
        let names = Names {
            index: &index,
            lang: Lang::Fr,
            quests: &quests,
        };
        let args = words("hilichurl");

        assert_eq!(
            ArgReader::new(&args).id("monster", NameKind::Monster, &names),
            Err(ArgError::UnknownName {
                what: "monster",
                name: "hilichurl".to_owned()
            })
        );
    }

    #[test]
    fn a_quest_name_accepts_the_first_sub_quest_of_its_main() {
        assert_eq!(quest("\"bound for\"", QuestAction::ACCEPT), Ok(35101));
        assert_eq!(quest("35102", QuestAction::ACCEPT), Ok(35102));
        assert_eq!(
            quest("hilichurl", QuestAction::ACCEPT),
            Err(ArgError::UnknownName {
                what: "quest_id",
                name: "hilichurl".to_owned()
            })
        );
        assert_eq!(
            quest("\"twin roads\"", QuestAction::ACCEPT),
            Err(ArgError::AmbiguousName {
                name: "twin roads".to_owned(),
                candidates: vec![
                    "Twin Roads (main 352)".to_owned(),
                    "Twin Roads (35301)".to_owned()
                ]
            })
        );
    }

    #[test]
    fn finishing_by_quest_name_lists_the_sub_quests() {
        let refused = quest("\"bound for mondstadt\"", QuestAction::FINISH);

        let listed = ArgError::MainQuestName {
            name: "bound for mondstadt".to_owned(),
            main: 351,
            subs: vec!["35101".to_owned(), "35102".to_owned()],
        };
        assert_eq!(
            listed.to_string(),
            "bound for mondstadt is main quest 351; finish one of its sub quests: 35101, 35102"
        );
        assert_eq!(refused, Err(listed));
        assert_eq!(quest("35102", QuestAction::FINISH), Ok(35102));
        for action in [QuestAction::ACCEPT, QuestAction::FINISH] {
            assert_eq!(
                quest("\"road without steps\"", action),
                Err(ArgError::UnknownName {
                    what: "quest_id",
                    name: "road without steps".to_owned()
                })
            );
        }
    }
}
