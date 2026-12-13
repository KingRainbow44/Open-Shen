//! Argument types: what one argument parses, and how it reads back as a canonical word.

pub(crate) mod args;
pub(crate) mod lookup;
pub(crate) mod player;
pub(crate) mod position;

use open_shen_i18n::{Locale, count};
use serde::{Deserialize, Serialize};

use crate::arg::lookup::{Lookup, LookupCx, LookupKey, Resolved};
use crate::arg::player::is_decimal;
use crate::arg::position::Position;
use crate::error::{ErrorKind, closest};
use crate::reader::{Word, quote};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "id", rename_all = "snake_case")]
pub enum ArgType {
    Int {
        min: i64,
        max: i64,
    },
    /// Finite only: `inf` and `NaN` parse as floats but are no coordinate.
    Float {
        min: f32,
        max: f32,
    },
    /// Whole seconds as `90`, or `<n>d`, `<n>h`, `<n>m` and `<n>s` groups such as `1m30s`.
    Duration {
        min: i64,
        max: i64,
    },
    /// Any word; the hint is its usage, such as `<H[:M]>`.
    Word {
        hint: Box<str>,
    },
    /// One of `names` in any case, `prefix` optional: `exp` for `PROP_EXP`.
    Choice {
        names: Vec<Box<str>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix: Option<Box<str>>,
    },
    /// A decimal id or a name; `checked` sends a decimal id through the table too.
    Lookup {
        key: LookupKey,
        checked: bool,
    },
    /// `@s`, `@<uid>`, `@a`, `@w`, a uid or an online nickname; the command's target.
    Player,
    /// One player, or `x y z` of floats, `~` or `~<n>`; `~` stays unresolved in forwarded words.
    Position,
    /// A position, then an optional scene after `x y z` only.
    Location,
    /// The rest of the line, its words joined by one space.
    Greedy {
        max_chars: usize,
    },
    /// Every remaining positional word that parses as `element`.
    Repeat {
        element: Box<ArgType>,
        min: usize,
    },
    /// A type from a newer game this build lacks; the line from here passes as typed.
    #[serde(other)]
    Unknown,
}

impl ArgType {
    pub fn int(min: i64, max: i64) -> Self {
        Self::Int { min, max }
    }

    pub fn float(min: f32, max: f32) -> Self {
        Self::Float { min, max }
    }

    pub fn duration(min: i64, max: i64) -> Self {
        Self::Duration { min, max }
    }

    pub fn word(hint: &str) -> Self {
        Self::Word { hint: hint.into() }
    }

    pub fn choice(names: &[&str]) -> Self {
        Self::Choice {
            names: names.iter().map(|name| (*name).into()).collect(),
            prefix: None,
        }
    }

    /// Names that all start with `prefix`, which the caller may leave out.
    pub fn choice_prefixed(names: &[&str], prefix: &str) -> Self {
        Self::Choice {
            names: names.iter().map(|name| (*name).into()).collect(),
            prefix: Some(prefix.into()),
        }
    }

    pub fn lookup(key: LookupKey) -> Self {
        Self::Lookup { key, checked: true }
    }

    /// A decimal id passes unchecked, for a command that exists to bypass the table.
    pub fn lookup_unchecked(key: LookupKey) -> Self {
        Self::Lookup { key, checked: false }
    }

    pub fn greedy(max_chars: usize) -> Self {
        Self::Greedy { max_chars }
    }

    pub fn repeat(element: ArgType, min: usize) -> Self {
        Self::Repeat { element: Box::new(element), min }
    }

    /// A one-word value that a word shaped like a named parameter still gets tried as.
    pub(crate) fn is_typed_word(&self) -> bool {
        match self {
            // Takes any word here, but the game that knows the key may not.
            Self::Lookup { key: LookupKey::Unknown, .. } => false,
            Self::Int { .. }
            | Self::Float { .. }
            | Self::Duration { .. }
            | Self::Choice { .. }
            | Self::Lookup { .. } => true,
            _ => false,
        }
    }

    /// A type that reads exactly one word, as a repeated element or a parameter's value must.
    pub(crate) fn is_single_word(&self) -> bool {
        !matches!(
            self,
            Self::Player
                | Self::Position
                | Self::Location
                | Self::Greedy { .. }
                | Self::Repeat { .. }
        )
    }

    /// A choice's names, repeated or not.
    pub(crate) fn choice_names(&self) -> Option<&[Box<str>]> {
        match self {
            Self::Choice { names, .. } => Some(names),
            Self::Repeat { element, .. } => element.choice_names(),
            _ => None,
        }
    }

    /// What completion shows where it has nothing to insert: `<count> (1 to 1,000,000)`.
    pub fn hint(&self, name: &str, locale: Locale) -> String {
        let about = |what: String| format!("<{name}> ({what})");
        let range = |id: &str, min: i64, max: i64| {
            let args = [("min", count(min)), ("max", count(max))];
            about(locale.format(id, &args))
        };

        match self {
            Self::Int { min, max } => range("commands-hint-range", *min, *max),
            Self::Float { .. } => about(locale.text("commands-hint-float")),
            Self::Duration { min, max } if *max >= OPEN_ENDED => {
                about(locale.format("commands-hint-duration-open", &[("min", (*min).into())]))
            }
            Self::Duration { min, max } => range("commands-hint-duration", *min, *max),
            Self::Word { hint } if !hint.is_empty() => hint.to_string(),
            Self::Lookup { key: LookupKey::Unknown, .. } => format!("<{name}>"),
            Self::Lookup { key, .. } => about(locale.format(
                "commands-hint-lookup",
                &[("noun", key.noun(locale, 1).into())],
            )),
            Self::Player => about(locale.text("commands-hint-player")),
            Self::Position => "<player|x y z>".to_owned(),
            Self::Location => "<player|x y z [scene]>".to_owned(),
            Self::Greedy { .. } => format!("<{name}...>"),
            Self::Repeat { element, .. } => format!("{}...", element.hint(name, locale)),
            Self::Word { .. } | Self::Choice { .. } | Self::Unknown => format!("<{name}>"),
        }
    }

    /// Parses one word; `Player`, `Greedy` and positions are the walk's to handle.
    pub(crate) fn parse_word(
        &self,
        name: &str,
        word: &Word,
        lookup: &dyn Lookup,
        cx: &LookupCx<'_>,
    ) -> Result<ArgValue, ErrorKind> {
        let text = word.text.as_str();
        match self {
            Self::Int { min, max } => int(name, text, *min, *max),
            Self::Float { min, max } => float(name, text, *min, *max),
            Self::Duration { min, max } => duration(name, text, *min, *max),
            Self::Word { .. } | Self::Unknown => Ok(ArgValue::Word(text.into())),
            Self::Choice { names, prefix } => choice(name, text, names, prefix.as_deref()),
            Self::Lookup { key, checked } => resolve(*key, *checked, text, lookup, cx),
            Self::Repeat { element, .. } => element.parse_word(name, word, lookup, cx),
            Self::Player | Self::Position | Self::Location | Self::Greedy { .. } => {
                Err(ErrorKind::NotOneWord { name: name.into() })
            }
        }
    }
}

/// A parsed argument; `Args` reads it by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArgValue {
    Int(i64),
    Float(f32),
    Word(Box<str>),
    /// The name as the choice lists it.
    Choice(Box<str>),
    Id(u32),
    Text(Box<str>),
    List(Vec<ArgValue>),
    Position(Position),
}

impl ArgValue {
    /// Words that parse back to this value; text is always quoted, so it never reads as a literal.
    pub(crate) fn canonical(&self, out: &mut Vec<String>) {
        match self {
            Self::Int(value) => out.push(value.to_string()),
            Self::Float(value) => out.push(value.to_string()),
            Self::Id(id) => out.push(id.to_string()),
            Self::Choice(name) => out.push(quote(name, false)),
            Self::Word(text) | Self::Text(text) => out.push(quote(text, true)),
            Self::List(values) => values.iter().for_each(|value| value.canonical(out)),
            Self::Position(position) => position.canonical(out),
        }
    }

    /// One value after a parameter's `=`, which may not open a quote.
    pub(crate) fn canonical_bare(&self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Id(id) => id.to_string(),
            Self::Choice(text) | Self::Word(text) | Self::Text(text) => text.replace('"', "\\\""),
            Self::List(values) => values
                .iter()
                .map(Self::canonical_bare)
                .collect::<Vec<_>>()
                .join(","),
            // Spaced, so the parameter check refuses it; a position is never a parameter anyway.
            Self::Position(position) => {
                let mut words = Vec::new();
                position.canonical(&mut words);
                words.join(" ")
            }
        }
    }
}

fn int(name: &str, text: &str, min: i64, max: i64) -> Result<ArgValue, ErrorKind> {
    let Ok(got) = text.parse::<i64>() else {
        return Err(ErrorKind::NotANumber { name: name.into(), got: text.into() });
    };

    match (min..=max).contains(&got) {
        true => Ok(ArgValue::Int(got)),
        false => Err(ErrorKind::OutOfRange { name: name.into(), min, max, got }),
    }
}

fn float(name: &str, text: &str, min: f32, max: f32) -> Result<ArgValue, ErrorKind> {
    let got = match text.parse::<f32>() {
        Ok(got) if got.is_finite() => got,
        _ => return Err(ErrorKind::NotAFloat { name: name.into(), got: text.into() }),
    };

    match (min..=max).contains(&got) {
        true => Ok(ArgValue::Float(got)),
        false => Err(ErrorKind::FloatOutOfRange { name: name.into(), min, max, got }),
    }
}

fn duration(name: &str, text: &str, min: i64, max: i64) -> Result<ArgValue, ErrorKind> {
    let got = match duration_seconds(text) {
        Ok(got) => got,
        Err(BadDuration::Malformed) => {
            return Err(ErrorKind::NotADuration { name: name.into(), got: text.into(), min, max });
        }
        Err(BadDuration::Overflow) => {
            return Err(ErrorKind::DurationTooLong { got: text.into(), max });
        }
    };

    match (min..=max).contains(&got) {
        true => Ok(ArgValue::Int(got)),
        false => Err(ErrorKind::OutOfRange { name: name.into(), min, max, got }),
    }
}

/// Why a word reads as no duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadDuration {
    Malformed,
    /// Well formed, but past `i64::MAX` seconds.
    Overflow,
}

/// `90`, or `d`, `h`, `m` and `s` groups in that order, each once, any case: `1h30m`. No sign.
pub fn duration_seconds(text: &str) -> Result<i64, BadDuration> {
    if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.parse().map_err(|_| BadDuration::Overflow);
    }

    let mut rest = text;
    let mut units = UNITS.as_slice();
    let mut total = Some(0_i64);
    loop {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (number, tail) = rest.split_at(digits);
        let mut tail = tail.chars();
        let unit = tail.next().map(|unit| unit.to_ascii_lowercase());
        let Some(at) = units.iter().position(|(name, _)| Some(*name) == unit) else {
            return Err(BadDuration::Malformed);
        };
        if digits == 0 {
            return Err(BadDuration::Malformed);
        }

        // We keep reading past an overflow, so a malformed word isn't called too long.
        let group = number
            .parse::<i64>()
            .ok()
            .and_then(|count| count.checked_mul(units[at].1));
        total = total
            .zip(group)
            .and_then(|(total, group)| total.checked_add(group));
        units = &units[at + 1..];
        rest = tail.as_str();
        if rest.is_empty() {
            return total.ok_or(BadDuration::Overflow);
        }
    }
}

const UNITS: [(char, i64); 4] = [('d', 86_400), ('h', 3_600), ('m', 60), ('s', 1)];

/// A max this high is the `u32` getter's limit, not a rule, so the hint leaves it out.
const OPEN_ENDED: i64 = u32::MAX as i64;

fn choice(
    name: &str,
    text: &str,
    names: &[Box<str>],
    prefix: Option<&str>,
) -> Result<ArgValue, ErrorKind> {
    let prefixed = prefix.map(|prefix| format!("{prefix}{text}"));
    let found = names.iter().find(|choice| {
        choice.eq_ignore_ascii_case(text)
            || prefixed
                .as_deref()
                .is_some_and(|prefixed| choice.eq_ignore_ascii_case(prefixed))
    });

    if let Some(found) = found {
        return Ok(ArgValue::Choice(found.clone()));
    }

    let bare = names.iter().map(|choice| strip_prefix(choice, prefix));

    Err(ErrorKind::UnknownChoice {
        name: name.into(),
        got: text.into(),
        closest: closest(text, bare),
    })
}

/// `PROP_EXP` without its optional `PROP_`, as players type it.
pub(crate) fn strip_prefix<'a>(name: &'a str, prefix: Option<&str>) -> &'a str {
    prefix
        .and_then(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name)
}

fn resolve(
    key: LookupKey,
    checked: bool,
    text: &str,
    lookup: &dyn Lookup,
    cx: &LookupCx<'_>,
) -> Result<ArgValue, ErrorKind> {
    if key == LookupKey::Unknown {
        return Ok(ArgValue::Word(text.into()));
    }

    let id = match is_decimal(text) {
        true => match text.parse::<u32>() {
            Ok(id) => Some(id),
            Err(_) => return Err(ErrorKind::BadId { key, got: text.into() }),
        },
        false => None,
    };

    if let (Some(id), false) = (id, checked) {
        return Ok(ArgValue::Id(id));
    }

    match (lookup.resolve(key, text, cx), id) {
        (Resolved::One(id), _) => Ok(ArgValue::Id(id)),
        (Resolved::Word(word), _) => Ok(ArgValue::Word(word)),
        (Resolved::Many(candidates), _) => {
            Err(ErrorKind::Ambiguous { name: text.into(), key, candidates })
        }
        (Resolved::None { .. }, Some(id)) => Err(ErrorKind::NoSuchId { key, id }),
        (Resolved::None { closest }, None) => Err(ErrorKind::NoSuchName {
            key,
            name: text.into(),
            closest: closest
                .iter()
                .map(|candidate| candidate.label().into())
                .collect(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::args::Args;
    use crate::reader::read;
    use crate::testing::{MORA, Pack};

    fn parse(ty: &ArgType, text: &str) -> Result<ArgValue, ErrorKind> {
        let word = &read(text).unwrap()[0];
        let parsed = Args::default();
        let cx = LookupCx { target: None, parsed: &parsed };

        ty.parse_word("count", word, &Pack, &cx)
    }

    #[test]
    fn an_int_parses_inside_its_range_only() {
        let ty = ArgType::int(1, 1_000_000);

        assert_eq!(parse(&ty, "10"), Ok(ArgValue::Int(10)));
        assert_eq!(
            parse(&ty, "1000001").unwrap_err().to_string(),
            "The count must be from 1 to 1,000,000, but got 1,000,001."
        );
        assert_eq!(
            parse(&ty, "ten").unwrap_err().to_string(),
            "Expected a whole number for count, but got \"ten\"."
        );
    }

    #[test]
    fn a_float_must_be_finite_and_in_range() {
        let ty = ArgType::float(-10.0, 10.0);

        assert_eq!(parse(&ty, "-2.5"), Ok(ArgValue::Float(-2.5)));
        for text in ["inf", "NaN", "x"] {
            assert!(
                matches!(parse(&ty, text), Err(ErrorKind::NotAFloat { .. })),
                "{text}"
            );
        }
        assert!(matches!(
            parse(&ty, "11"),
            Err(ErrorKind::FloatOutOfRange { .. })
        ));
    }

    #[test]
    fn a_duration_reads_bare_seconds_or_descending_unit_groups_in_any_case() {
        let ty = ArgType::duration(0, i64::MAX);
        let cases = [
            ("90", 90),
            ("0", 0),
            ("007", 7),
            ("45s", 45),
            ("1m30s", 90),
            ("1h30m", 5_400),
            ("90m", 5_400),
            ("2h", 7_200),
            ("1d", 86_400),
            ("1d2h3m4s", 93_784),
            ("1d4s", 86_404),
            ("1H30M", 5_400),
            ("2D1s", 172_801),
        ];

        for (text, seconds) in cases {
            assert_eq!(parse(&ty, text), Ok(ArgValue::Int(seconds)), "{text}");
        }
    }

    #[test]
    fn a_duration_refuses_a_sign_a_repeat_or_an_ascending_unit() {
        let ty = ArgType::duration(0, i64::MAX);
        let words = [
            r#""""#,
            "m",
            "1x",
            "1m30",
            "h1",
            "1.5h",
            "30s1m",
            "1m1m",
            "1h2d",
            "1s1s",
            "+5",
            "-5",
            "+5m",
            "-1m",
            "1m-5s",
            r#""1 m""#,
            "99999999999999999999x",
            "99999999999999999999d1x",
        ];

        for text in words {
            assert!(
                matches!(parse(&ty, text), Err(ErrorKind::NotADuration { .. })),
                "{text}"
            );
        }
        assert_eq!(
            parse(&ty, "1m30").unwrap_err().to_string(),
            "Expected a duration for count, such as 90, 1m30s or 2h, but got \"1m30\"."
        );
        assert_eq!(
            parse(&ArgType::duration(1, 3_600), "soon")
                .unwrap_err()
                .to_string(),
            "Expected a duration for count, such as 90 or 1m30s, but got \"soon\"."
        );
    }

    #[test]
    fn a_duration_too_long_for_an_i64_is_too_long() {
        let ty = ArgType::duration(0, i64::MAX);
        let words = [
            "99999999999999999999",
            "99999999999999999999s",
            "106751991167301d",
            "9223372036854775807m",
            "106751991167300d16h",
        ];

        for text in words {
            assert_eq!(duration_seconds(text), Err(BadDuration::Overflow), "{text}");
            assert!(
                matches!(parse(&ty, text), Err(ErrorKind::DurationTooLong { .. })),
                "{text}"
            );
        }
        assert_eq!(
            parse(&ArgType::duration(1, 3_600), "99999999999999999999s")
                .unwrap_err()
                .to_string(),
            "\"99999999999999999999s\" is longer than the allowed 3,600 seconds."
        );
    }

    #[test]
    fn a_duration_keeps_to_its_bounds_in_seconds() {
        let ty = ArgType::duration(1, 3_600);

        assert_eq!(parse(&ty, "1h"), Ok(ArgValue::Int(3_600)));
        assert_eq!(
            parse(&ty, "1h1s").unwrap_err().to_string(),
            "The count must be from 1 to 3,600, but got 3,601."
        );
        assert!(matches!(
            parse(&ty, "0s"),
            Err(ErrorKind::OutOfRange { got: 0, .. })
        ));
    }

    #[test]
    fn a_choice_matches_in_any_case_with_its_prefix_optional() {
        let ty = ArgType::choice_prefixed(&["PROP_EXP", "PROP_LEVEL"], "PROP_");

        assert_eq!(parse(&ty, "exp"), Ok(ArgValue::Choice("PROP_EXP".into())));
        assert_eq!(
            parse(&ty, "prop_level"),
            Ok(ArgValue::Choice("PROP_LEVEL".into()))
        );
        assert_eq!(
            parse(&ty, "levle").unwrap_err().to_string(),
            "\"levle\" is not a valid count. Did you mean LEVEL?"
        );
    }

    #[test]
    fn a_name_or_a_checked_id_resolves_through_the_lookup() {
        let ty = ArgType::lookup(LookupKey::Item);

        assert_eq!(parse(&ty, "MORA"), Ok(ArgValue::Id(MORA)));
        assert_eq!(parse(&ty, "202"), Ok(ArgValue::Id(MORA)));
        assert_eq!(
            parse(&ty, "999999").unwrap_err().to_string(),
            "No item has the id 999999."
        );
        assert_eq!(
            parse(&ty, "99999999999").unwrap_err().to_string(),
            "\"99999999999\" is not a valid item id."
        );
    }

    #[test]
    fn an_unknown_name_offers_the_closest_candidates() {
        let ty = ArgType::lookup(LookupKey::Item);

        assert_eq!(
            parse(&ty, "mroa").unwrap_err().to_string(),
            "No item is called \"mroa\". Did you mean Mora (202)?"
        );
    }

    #[test]
    fn a_table_keyed_by_name_resolves_to_a_word() {
        let ty = ArgType::lookup(LookupKey::DropTag);

        assert_eq!(
            parse(&ty, "CHEST_LOW"),
            Ok(ArgValue::Word("chest_low".into()))
        );
    }

    #[test]
    fn an_unknown_key_takes_any_word_as_typed() {
        let ty = ArgType::lookup(LookupKey::Unknown);

        assert_eq!(
            parse(&ty, "Whatever"),
            Ok(ArgValue::Word("Whatever".into()))
        );
        assert_eq!(ty.hint("thing", Locale::EnUs), "<thing>");
    }

    #[test]
    fn a_player_or_greedy_type_is_an_error_here_never_a_panic() {
        for ty in [ArgType::Player, ArgType::greedy(10)] {
            assert_eq!(
                parse(&ty, "word"),
                Err(ErrorKind::NotOneWord { name: "count".into() })
            );
        }
    }

    #[test]
    fn an_unchecked_lookup_takes_any_decimal_id() {
        let ty = ArgType::lookup_unchecked(LookupKey::Item);

        assert_eq!(parse(&ty, "999999"), Ok(ArgValue::Id(999999)));
        assert_eq!(parse(&ty, "mora"), Ok(ArgValue::Id(MORA)));
    }

    #[test]
    fn an_ambiguous_name_lists_its_candidates_and_an_alias_settles_it() {
        let ty = ArgType::lookup(LookupKey::Avatar);

        assert_eq!(
            parse(&ty, "traveler").unwrap_err().to_string(),
            "\"traveler\" names 4 avatars: Traveler (10000005), Traveler (10000007), \
             Traveler (10000117), Traveler (10000118). Type the id."
        );
        assert_eq!(
            parse(&ty, r#""Traveler (male)""#),
            Ok(ArgValue::Id(10000005))
        );
    }

    #[test]
    fn every_type_describes_itself_on_the_wire() {
        let ty = ArgType::int(1, 1_000_000);

        assert_eq!(
            serde_json::to_value(&ty).unwrap(),
            serde_json::json!({ "id": "int", "min": 1, "max": 1000000 })
        );

        assert_eq!(
            serde_json::to_value(ArgType::duration(1, 3_600)).unwrap(),
            serde_json::json!({ "id": "duration", "min": 1, "max": 3600 })
        );

        let repeat = ArgType::repeat(ArgType::lookup(LookupKey::MonsterAffix), 1);
        assert_eq!(
            serde_json::to_value(&repeat).unwrap(),
            serde_json::json!({
                "id": "repeat",
                "element": { "id": "lookup", "key": "monster_affix", "checked": true },
                "min": 1
            })
        );
    }

    #[test]
    fn positions_name_themselves_on_the_wire_and_an_older_build_reads_neither() {
        let named = [
            (ArgType::Position, "position"),
            (ArgType::Location, "location"),
        ];

        for (ty, id) in named {
            let json = serde_json::to_value(&ty).unwrap();

            assert_eq!(json, serde_json::json!({ "id": id }));
            assert_eq!(serde_json::from_value::<ArgType>(json).unwrap(), ty);
        }
        let newer = serde_json::json!({ "id": "orbit" });
        assert_eq!(
            serde_json::from_value::<ArgType>(newer).unwrap(),
            ArgType::Unknown
        );
    }

    #[test]
    fn hints_name_the_shape_completion_cannot_fill() {
        assert_eq!(
            ArgType::int(1, 1_000_000).hint("count", Locale::EnUs),
            "<count> (1 to 1,000,000)"
        );
        assert_eq!(
            ArgType::duration(1, 3_600).hint("seconds", Locale::EnUs),
            "<seconds> (1 to 3,600 seconds, for example 90 or 1m30s)"
        );
        assert_eq!(
            ArgType::duration(1, i64::from(u32::MAX)).hint("seconds", Locale::EnUs),
            "<seconds> (1 second or more, for example 90 or 2h)"
        );
        assert_eq!(
            ArgType::duration(0, i64::from(u32::MAX)).hint("seconds", Locale::EnUs),
            "<seconds> (0 seconds or more, for example 90 or 2h)"
        );
        assert_eq!(
            ArgType::word("<H[:M]>").hint("time", Locale::EnUs),
            "<H[:M]>"
        );
        assert_eq!(ArgType::greedy(500).hint("text", Locale::EnUs), "<text...>");
        assert_eq!(
            ArgType::Location.hint("location", Locale::EnUs),
            "<player|x y z [scene]>"
        );
        assert_eq!(
            ArgType::lookup(LookupKey::Activity).hint("activity", Locale::EnUs),
            "<activity> (activity name or id)"
        );
    }
}
