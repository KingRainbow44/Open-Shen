//! Parse errors with their span in the line, and `Failure`, what a handler refuses with.

use std::fmt::{self, Display};
use std::ops::Range;

use open_shen_i18n::{FluentValue, Locale, count};
use open_shen_types::Uid;

use crate::arg::lookup::{Candidate, LookupKey};
use crate::text::{Reply, Text};
use crate::tree::NodeId;

/// One chat message; an ambiguity lists only the candidates that fit in it.
pub const MAX_MESSAGE_CHARS: usize = 500;

/// How many names "Did you mean" offers.
const MAX_CLOSEST: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub kind: ErrorKind,
    /// Byte offsets into the line; empty at its end when a word is missing.
    pub span: Range<usize>,
    /// Where the walk stood, which picks the usage lines shown under the error.
    pub node: Option<NodeId>,
}

impl ParseError {
    /// The message, the line with the bad word marked, then `usage`.
    pub fn reply(&self, line: &str, usage: &[Text], locale: Locale) -> Reply {
        let mut reply = Reply::error(self.kind.message(locale)).line(echo(line, &self.span));
        for usage in usage {
            let label = format!("{} ", locale.text("commands-usage"));
            reply = reply.line(Text::new().plain(label).append(usage.clone()));
        }

        reply
    }
}

fn echo(line: &str, span: &Range<usize>) -> Text {
    let start = span.start.min(line.len());
    let end = span.end.clamp(start, line.len());
    let marked = match &line[start..end] {
        "" => " ",
        word => word,
    };

    Text::new()
        .muted(&line[..start])
        .error(marked)
        .muted(&line[end..])
}

/// One thing the walk would have accepted where it stopped.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Expectation {
    Literal(Box<str>),
    Argument(Box<str>),
    Target,
    Parameter,
}

impl Expectation {
    fn text(&self, locale: Locale) -> String {
        match self {
            Self::Literal(name) => name.to_string(),
            Self::Argument(name) => format!("<{name}>"),
            Self::Target => "<player>".to_owned(),
            Self::Parameter => locale.text("commands-expected-parameter"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ErrorKind {
    UnclosedQuote,
    UnknownCommand {
        name: Box<str>,
        closest: Vec<Box<str>>,
    },
    Expected {
        expected: Vec<Expectation>,
        got: Option<Box<str>>,
        closest: Vec<Box<str>>,
    },
    MissingTarget,
    NotANumber {
        name: Box<str>,
        got: Box<str>,
    },
    NotAFloat {
        name: Box<str>,
        got: Box<str>,
    },
    NotADuration {
        name: Box<str>,
        got: Box<str>,
        min: i64,
        max: i64,
    },
    DurationTooLong {
        got: Box<str>,
        max: i64,
    },
    OutOfRange {
        name: Box<str>,
        min: i64,
        max: i64,
        got: i64,
    },
    FloatOutOfRange {
        name: Box<str>,
        min: f32,
        max: f32,
        got: f32,
    },
    UnknownChoice {
        name: Box<str>,
        got: Box<str>,
        closest: Vec<Box<str>>,
    },
    BadId {
        key: LookupKey,
        got: Box<str>,
    },
    NoSuchId {
        key: LookupKey,
        id: u32,
    },
    NoSuchName {
        key: LookupKey,
        name: Box<str>,
        closest: Vec<Box<str>>,
    },
    Ambiguous {
        name: Box<str>,
        key: LookupKey,
        candidates: Vec<Candidate>,
    },
    BadSelector {
        got: Box<str>,
    },
    SelfNeedsPlayer,
    UnknownUid {
        uid: Uid,
    },
    AmbiguousTarget {
        word: Box<str>,
        argument: Box<str>,
    },
    TargetPastUnknown {
        name: Box<str>,
    },
    PlayerPastUnknown {
        word: Box<str>,
        name: Box<str>,
    },
    BadUid {
        got: Box<str>,
    },
    NoSuchPlayer {
        name: Box<str>,
    },
    AmbiguousPlayer {
        name: Box<str>,
        uids: Vec<Uid>,
    },
    NotACoordinate {
        axis: &'static str,
        got: Box<str>,
    },
    ShortPosition {
        got: usize,
    },
    ManyAsPosition {
        got: Box<str>,
    },
    SceneAfterPlayer {
        got: Box<str>,
    },
    TooLong {
        name: Box<str>,
        chars: usize,
        max: usize,
    },
    TooFew {
        name: Box<str>,
        min: usize,
        got: usize,
    },
    Incomplete,
    Unexpected {
        got: Box<str>,
    },
    UnknownParameter {
        got: Box<str>,
        in_scope: Vec<Box<str>>,
    },
    ParameterShaped {
        got: Box<str>,
        name: Box<str>,
    },
    NotOneWord {
        name: Box<str>,
    },
    RepeatedParameter {
        name: Box<str>,
        first: Box<str>,
        second: Box<str>,
    },
    NoSuchPage {
        page: u32,
        pages: u32,
    },
}

impl ErrorKind {
    pub fn message(&self, locale: Locale) -> String {
        let noun = |key: &LookupKey| FluentValue::from(key.noun(locale, 1));

        match self {
            Self::UnclosedQuote => locale.text("commands-error-unclosed-quote"),
            Self::UnknownCommand { name, closest } => {
                let unknown =
                    locale.format("commands-error-unknown-command", &[("name", arg(name))]);
                let hint = match closest.is_empty() {
                    true => locale.text("commands-type-help"),
                    false => did_you_mean(closest, locale),
                };
                sentences(unknown, hint)
            }
            Self::Expected { expected, got, closest } => {
                let expected: Vec<String> = expected.iter().map(|e| e.text(locale)).collect();
                let expected = arg(&either(&expected, locale));
                let message = match got {
                    Some(got) => locale.format(
                        "commands-error-expected",
                        &[("expected", expected), ("got", arg(got))],
                    ),
                    None => {
                        locale.format("commands-error-expected-at-end", &[("expected", expected)])
                    }
                };
                sentences(message, did_you_mean(closest, locale))
            }
            Self::MissingTarget => locale.text("commands-error-missing-target"),
            Self::NotANumber { name, got } => locale.format(
                "commands-error-not-a-number",
                &[("name", arg(name)), ("got", arg(got))],
            ),
            Self::NotAFloat { name, got } => locale.format(
                "commands-error-not-a-float",
                &[("name", arg(name)), ("got", arg(got))],
            ),
            Self::NotADuration { name, got, min, max } => locale.format(
                "commands-error-not-a-duration",
                &[
                    ("name", arg(name)),
                    ("examples", arg(&duration_examples(*min, *max, locale))),
                    ("got", arg(got)),
                ],
            ),
            Self::DurationTooLong { got, max } => locale.format(
                "commands-error-duration-too-long",
                &[("got", arg(got)), ("max", count(*max))],
            ),
            Self::OutOfRange { name, min, max, got } => locale.format(
                "commands-error-out-of-range",
                &[
                    ("name", arg(name)),
                    ("min", count(*min)),
                    ("max", count(*max)),
                    ("got", count(*got)),
                ],
            ),
            Self::FloatOutOfRange { name, min, max, got } => locale.format(
                "commands-error-out-of-range",
                &[
                    ("name", arg(name)),
                    ("min", arg(&min.to_string())),
                    ("max", arg(&max.to_string())),
                    ("got", arg(&got.to_string())),
                ],
            ),
            Self::UnknownChoice { name, got, closest } => {
                let message = locale.format(
                    "commands-error-unknown-choice",
                    &[("got", arg(got)), ("name", arg(name))],
                );
                sentences(message, did_you_mean(closest, locale))
            }
            Self::BadId { key, got } => locale.format(
                "commands-error-bad-id",
                &[("got", arg(got)), ("noun", noun(key))],
            ),
            Self::NoSuchId { key, id } => locale.format(
                "commands-error-no-such-id",
                &[("noun", noun(key)), ("id", (*id).into())],
            ),
            Self::NoSuchName { key, name, closest } => {
                let message = locale.format(
                    "commands-error-no-such-name",
                    &[("noun", noun(key)), ("name", arg(name))],
                );
                sentences(message, did_you_mean(closest, locale))
            }
            Self::Ambiguous { name, key, candidates } => ambiguous(name, *key, candidates, locale),
            Self::BadSelector { got } => {
                locale.format("commands-error-bad-selector", &[("got", arg(got))])
            }
            Self::SelfNeedsPlayer => locale.text("commands-error-self-needs-player"),
            Self::UnknownUid { uid } => locale.format(
                "commands-error-unknown-uid",
                &[("uid", arg(&uid.to_string()))],
            ),
            Self::AmbiguousTarget { word, argument } => locale.format(
                "commands-error-ambiguous-target",
                &[("word", arg(word)), ("argument", arg(argument))],
            ),
            Self::TargetPastUnknown { name } => {
                locale.format("commands-error-target-past-unknown", &[("name", arg(name))])
            }
            Self::PlayerPastUnknown { word, name } => locale.format(
                "commands-error-player-past-unknown",
                &[("word", arg(word)), ("name", arg(name))],
            ),
            Self::BadUid { got } => locale.format("commands-error-bad-uid", &[("got", arg(got))]),
            Self::NoSuchPlayer { name } => {
                locale.format("commands-error-no-such-player", &[("name", arg(name))])
            }
            Self::AmbiguousPlayer { name, uids } => locale.format(
                "commands-error-ambiguous-player",
                &[
                    ("name", arg(name)),
                    ("count", uids.len().into()),
                    ("uids", arg(&list(uids, locale))),
                ],
            ),
            Self::NotACoordinate { axis, got } => locale.format(
                "commands-error-not-a-coordinate",
                &[("axis", arg(axis)), ("got", arg(got))],
            ),
            Self::ShortPosition { got } => {
                locale.format("commands-error-short-position", &[("got", (*got).into())])
            }
            Self::ManyAsPosition { got } => {
                locale.format("commands-error-many-as-position", &[("got", arg(got))])
            }
            Self::SceneAfterPlayer { got } => {
                locale.format("commands-error-scene-after-player", &[("got", arg(got))])
            }
            Self::TooLong { name, chars, max } => locale.format(
                "commands-error-too-long",
                &[
                    ("name", arg(name)),
                    ("chars", (*chars).into()),
                    ("max", (*max).into()),
                ],
            ),
            Self::TooFew { name, min, got } => locale.format(
                "commands-error-too-few",
                &[
                    ("name", arg(name)),
                    ("min", (*min).into()),
                    ("got", (*got).into()),
                ],
            ),
            Self::Incomplete => locale.text("commands-error-incomplete"),
            Self::Unexpected { got } => {
                locale.format("commands-error-unexpected", &[("got", arg(got))])
            }
            Self::UnknownParameter { got, in_scope } => locale.format(
                "commands-error-unknown-parameter",
                &[("got", arg(got)), ("params", arg(&list(in_scope, locale)))],
            ),
            Self::ParameterShaped { got, name } => locale.format(
                "commands-error-parameter-shaped",
                &[("got", arg(got)), ("name", arg(name))],
            ),
            Self::NotOneWord { name } => {
                locale.format("commands-error-not-one-word", &[("name", arg(name))])
            }
            Self::RepeatedParameter { name, first, second } => locale.format(
                "commands-error-repeated-parameter",
                &[
                    ("name", arg(name)),
                    ("first", arg(first)),
                    ("second", arg(second)),
                ],
            ),
            Self::NoSuchPage { page, pages } => locale.format(
                "commands-error-no-such-page",
                &[("page", (*page).into()), ("pages", (*pages).into())],
            ),
        }
    }
}

impl Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Locale::EnUs))
    }
}

impl std::error::Error for ErrorKind {}

fn arg(value: &str) -> FluentValue<'static> {
    FluentValue::from(value.to_owned())
}

/// `a`, `a or b`, `a, b or c`.
fn either<T: Display>(items: &[T], locale: Locale) -> String {
    joined(items, "commands-list-or", locale)
}

fn list<T: Display>(items: &[T], locale: Locale) -> String {
    joined(items, "commands-list-and", locale)
}

fn joined<T: Display>(items: &[T], last: &str, locale: Locale) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., tail] => {
            let rest: Vec<String> = rest.iter().map(ToString::to_string).collect();
            let args = [
                (
                    "rest",
                    FluentValue::from(rest.join(&locale.text("commands-list-separator"))),
                ),
                ("last", FluentValue::from(tail.to_string())),
            ];
            locale.format(last, &args)
        }
    }
}

/// Two sentences as one message, the second left out when empty.
fn sentences(first: String, second: String) -> String {
    match second.is_empty() {
        true => first,
        false => format!("{first} {second}"),
    }
}

/// Our duration forms that fit the slot, or its minimum when none do.
fn duration_examples(min: i64, max: i64, locale: Locale) -> String {
    let fits: Vec<&str> = [("90", 90), ("1m30s", 90), ("2h", 7_200)]
        .into_iter()
        .filter(|(_, seconds)| (min..=max).contains(seconds))
        .map(|(form, _)| form)
        .collect();

    match fits.is_empty() {
        true => min.to_string(),
        false => either(&fits, locale),
    }
}

fn did_you_mean(closest: &[Box<str>], locale: Locale) -> String {
    match closest.is_empty() {
        true => String::new(),
        false => locale.format(
            "commands-did-you-mean",
            &[("names", either(closest, locale).into())],
        ),
    }
}

/// `"Traveler" names 4 avatars: A (1), B (2), and 2 more. Type the id.`
fn ambiguous(name: &str, key: LookupKey, candidates: &[Candidate], locale: Locale) -> String {
    let message = |shown: String| {
        let args = [
            ("name", FluentValue::from(name.to_owned())),
            ("count", candidates.len().into()),
            ("things", key.noun(locale, candidates.len()).into()),
            ("candidates", shown.into()),
        ];
        locale.format("commands-error-ambiguous", &args)
    };
    let labels: Vec<String> = candidates.iter().map(Candidate::label).collect();

    for shown in (1..=labels.len()).rev() {
        let listed = labels[..shown].join(", ");
        let listed = match labels.len() - shown {
            0 => listed,
            more => locale.format(
                "commands-and-more",
                &[("shown", listed.into()), ("more", more.into())],
            ),
        };

        let message = message(listed);
        if message.chars().count() <= MAX_MESSAGE_CHARS || shown == 1 {
            return message;
        }
    }

    message(locale.text("commands-none"))
}

/// Up to three of `names` closest to `word` by edit distance, in any case.
pub fn closest<'a>(word: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<Box<str>> {
    let word = word.to_lowercase();
    let cutoff = (word.chars().count() / 2).max(2);

    let mut scored: Vec<(usize, &str)> = names
        .into_iter()
        .map(|name| {
            (
                strsim::damerau_levenshtein(&word, &name.to_lowercase()),
                name,
            )
        })
        .filter(|(distance, _)| *distance <= cutoff)
        .collect();
    scored.sort();
    scored.dedup_by(|a, b| a.1 == b.1);

    scored
        .into_iter()
        .take(MAX_CLOSEST)
        .map(|(_, name)| name.into())
        .collect()
}

/// Why a handler refused: a `Text` for the caller, and a kind the router maps to its codes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{text}")]
pub struct Failure {
    pub kind: FailureKind,
    pub text: Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Refused,
    NotFound,
    Invalid,
    /// A handler bug, such as reading an argument its tree never declared.
    Internal,
}

impl Failure {
    pub fn new(kind: FailureKind, text: impl Into<Text>) -> Self {
        Self { kind, text: text.into() }
    }

    pub fn refused(text: impl Into<Text>) -> Self {
        Self::new(FailureKind::Refused, text)
    }

    pub fn not_found(text: impl Into<Text>) -> Self {
        Self::new(FailureKind::NotFound, text)
    }

    pub fn invalid(text: impl Into<Text>) -> Self {
        Self::new(FailureKind::Invalid, text)
    }

    pub fn internal(text: impl Into<Text>) -> Self {
        Self::new(FailureKind::Internal, text)
    }

    pub fn reply(&self) -> Reply {
        Reply::error(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Status, Style};

    fn candidate(id: u32, name: &str, detail: &str) -> Candidate {
        Candidate { id, name: name.into(), detail: detail.into() }
    }

    #[test]
    fn the_echoed_line_is_muted_around_the_bad_word() {
        let echo = echo("give @s mora ten", &(13..16));

        let styled: Vec<_> = echo
            .spans()
            .iter()
            .map(|s| (s.text.as_str(), s.style))
            .collect();
        assert_eq!(
            styled,
            [("give @s mora ", Style::Muted), ("ten", Style::Error)]
        );
    }

    #[test]
    fn merged_expectations_read_as_one_sentence() {
        let kind = ErrorKind::Expected {
            expected: vec![
                Expectation::Literal("self".into()),
                Expectation::Literal("config".into()),
                Expectation::Literal("gadget".into()),
                Expectation::Argument("entity".into()),
            ],
            got: Some("x".into()),
            closest: Vec::new(),
        };

        assert_eq!(
            kind.to_string(),
            "Expected self, config, gadget or <entity>, but got \"x\"."
        );
    }

    #[test]
    fn an_unknown_command_offers_the_closest_names() {
        let names = ["give", "gcg", "gacha", "heal", "kick", "godmode", "gibe"];
        let closest = closest("gvie", names);
        let kind = ErrorKind::UnknownCommand { name: "gvie".into(), closest };

        assert_eq!(
            kind.to_string(),
            "There is no command called \"gvie\". Did you mean give or gibe?"
        );
    }

    #[test]
    fn nothing_close_offers_nothing() {
        assert!(closest("xyzzy", ["give", "heal"]).is_empty());
    }

    #[test]
    fn an_unknown_command_with_nothing_close_points_at_help() {
        let kind = ErrorKind::UnknownCommand { name: "xyzzy".into(), closest: Vec::new() };

        assert_eq!(
            kind.to_string(),
            "There is no command called \"xyzzy\". Type help to list the commands."
        );
    }

    #[test]
    fn did_you_mean_offers_at_most_three_names() {
        let names = ["gave", "give", "gibe", "gyve"];

        let kind = ErrorKind::UnknownCommand {
            name: "gove".into(),
            closest: closest("gove", names),
        };

        assert_eq!(
            kind.to_string(),
            "There is no command called \"gove\". Did you mean gave, give or gyve?"
        );
    }

    #[test]
    fn an_ambiguous_name_lists_what_fits_one_message() {
        let few = vec![
            candidate(10000005, "Traveler", "male"),
            candidate(10000007, "Traveler", ""),
        ];
        let kind = ErrorKind::Ambiguous {
            name: "Traveler".into(),
            key: LookupKey::Avatar,
            candidates: few,
        };

        assert_eq!(
            kind.to_string(),
            "\"Traveler\" names 2 avatars: Traveler, male (10000005), Traveler (10000007). \
             Type the id."
        );

        let many = (0..100)
            .map(|id| candidate(id, "Tenebrous Mimiflora", ""))
            .collect();
        let kind = ErrorKind::Ambiguous {
            name: "mimi".into(),
            key: LookupKey::Monster,
            candidates: many,
        };
        let message = kind.to_string();

        assert!(message.chars().count() <= MAX_MESSAGE_CHARS, "{message}");
        assert!(message.ends_with("more. Type the id."), "{message}");
    }

    #[test]
    fn a_parse_error_reply_marks_the_bad_word_and_shows_the_usage() {
        let error = ParseError {
            kind: ErrorKind::NotANumber { name: "count".into(), got: "ten".into() },
            span: 13..16,
            node: None,
        };
        let usage = [Text::new()
            .command("give")
            .argument(" <player> <item> [count]")];

        let reply = error.reply("give @s mora ten", &usage, Locale::EnUs);

        assert_eq!(reply.status, Status::Error);
        assert_eq!(reply.lines[1].spans()[1].style, Style::Error);
        assert_eq!(reply.lines[1].spans()[1].text, "ten");
        assert_eq!(
            reply.lines[2].to_plain(),
            "Usage: give <player> <item> [count]"
        );
    }

    #[test]
    fn a_missing_word_is_marked_after_the_line() {
        let error = ParseError {
            kind: ErrorKind::MissingTarget,
            span: 4..4,
            node: None,
        };

        let reply = error.reply("heal", &[], Locale::EnUs);

        assert_eq!(reply.lines[1], Text::new().muted("heal").error(" "));
    }
}
