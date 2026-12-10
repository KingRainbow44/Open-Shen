//! Parse errors with their span in the line, and `Failure`, what a handler refuses with.

use std::fmt::{self, Display};
use std::ops::Range;

use open_shen_types::Uid;

use crate::lookup::Candidate;
use crate::text::{Reply, Text, counted, thousands};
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
    pub fn reply(&self, line: &str, usage: &[Text]) -> Reply {
        let mut reply = Reply::error(self.kind.to_string()).line(echo(line, &self.span));
        for usage in usage {
            reply = reply.line(Text::new().plain("Usage: ").append(usage.clone()));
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

impl Display for Expectation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(name) => f.write_str(name),
            Self::Argument(name) => write!(f, "<{name}>"),
            Self::Target => f.write_str("<player>"),
            Self::Parameter => f.write_str("a named parameter"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ErrorKind {
    #[error("The quote that starts here is never closed.")]
    UnclosedQuote,
    #[error("There is no command called \"{name}\".{}", did_you_mean_or_help(.closest))]
    UnknownCommand {
        name: Box<str>,
        closest: Vec<Box<str>>,
    },
    #[error("{}{}", expected_message(.expected, .got.as_deref()), did_you_mean(.closest))]
    Expected {
        expected: Vec<Expectation>,
        got: Option<Box<str>>,
        closest: Vec<Box<str>>,
    },
    #[error(
        "This command needs a target. Type @s, a uid or a nickname, or remember one with target."
    )]
    MissingTarget,
    #[error("Expected a whole number for {name}, but got \"{got}\".")]
    NotANumber { name: Box<str>, got: Box<str> },
    #[error("Expected a number for {name}, but got \"{got}\".")]
    NotAFloat { name: Box<str>, got: Box<str> },
    #[error(
        "Expected a duration for {name}, such as {}, but got \"{got}\".",
        duration_examples(*.min, *.max)
    )]
    NotADuration {
        name: Box<str>,
        got: Box<str>,
        min: i64,
        max: i64,
    },
    #[error("\"{got}\" is longer than the allowed {} seconds.", thousands(*.max))]
    DurationTooLong { got: Box<str>, max: i64 },
    #[error("The {name} must be from {} to {}, but got {}.", thousands(*.min), thousands(*.max), thousands(*.got))]
    OutOfRange {
        name: Box<str>,
        min: i64,
        max: i64,
        got: i64,
    },
    #[error("The {name} must be from {min} to {max}, but got {got}.")]
    FloatOutOfRange {
        name: Box<str>,
        min: f32,
        max: f32,
        got: f32,
    },
    #[error("\"{got}\" is not a valid {name}.{}", did_you_mean(.closest))]
    UnknownChoice {
        name: Box<str>,
        got: Box<str>,
        closest: Vec<Box<str>>,
    },
    #[error("\"{got}\" is not a valid {noun} id.")]
    BadId { noun: &'static str, got: Box<str> },
    #[error("No {noun} has the id {id}.")]
    NoSuchId { noun: &'static str, id: u32 },
    #[error("No {noun} is called \"{name}\".{}", did_you_mean(.closest))]
    NoSuchName {
        noun: &'static str,
        name: Box<str>,
        closest: Vec<Box<str>>,
    },
    #[error("{}", ambiguous(.name, .plural, .candidates))]
    Ambiguous {
        name: Box<str>,
        plural: &'static str,
        candidates: Vec<Candidate>,
    },
    #[error("\"{got}\" is not a target. Type @s, @a, @w, @<uid>, a uid or a nickname.")]
    BadSelector { got: Box<str> },
    #[error("Only a player can target @s. Type a uid or a nickname instead.")]
    SelfNeedsPlayer,
    #[error("No known player has the uid {uid}. Write @{uid} to target it anyway.")]
    UnknownUid { uid: Uid },
    #[error(
        "\"{word}\" reads both as the target and as <{argument}> for the remembered target. \
         Write the target as @<uid> or @s."
    )]
    AmbiguousTarget { word: Box<str>, argument: Box<str> },
    #[error(
        "This server cannot read <{name}>, so it cannot find the target in this line. \
         Name the target with target, or the request's target, and leave it out of the line."
    )]
    TargetPastUnknown { name: Box<str> },
    #[error(
        "\"{word}\" comes after <{name}>, which this server cannot read, so it cannot be the \
         target. Quote it if it is not a player, or leave it out and name the target with \
         target or the request's target."
    )]
    PlayerPastUnknown { word: Box<str>, name: Box<str> },
    #[error("\"{got}\" is not a valid uid.")]
    BadUid { got: Box<str> },
    #[error("No online player is called \"{name}\".")]
    NoSuchPlayer { name: Box<str> },
    #[error("\"{name}\" names {} online players: {}. Type the uid instead.", .uids.len(), list(.uids))]
    AmbiguousPlayer { name: Box<str>, uids: Vec<Uid> },
    #[error("Expected a coordinate for {axis}, such as 120, ~ or ~-5, but got \"{got}\".")]
    NotACoordinate { axis: &'static str, got: Box<str> },
    #[error(
        "A position is one player or three coordinates, x y z, but got {}.",
        counted(*.got as i64, "coordinate", "coordinates")
    )]
    ShortPosition { got: usize },
    #[error(
        "\"{got}\" names more than one player, and a position names one. Type @<uid> or a nickname."
    )]
    ManyAsPosition { got: Box<str> },
    #[error(
        "A scene may only follow three coordinates, x y z, so \"{got}\" cannot follow a player."
    )]
    SceneAfterPlayer { got: Box<str> },
    #[error("The {name} is {chars} characters long, over the limit of {max}.")]
    TooLong {
        name: Box<str>,
        chars: usize,
        max: usize,
    },
    #[error("The {name} needs at least {min} values, but got {got}.")]
    TooFew {
        name: Box<str>,
        min: usize,
        got: usize,
    },
    #[error("The command is incomplete.")]
    Incomplete,
    #[error("The command ends before \"{got}\".")]
    Unexpected { got: Box<str> },
    #[error("There is no parameter called \"{got}\". This command takes {}.", list(.in_scope))]
    UnknownParameter {
        got: Box<str>,
        in_scope: Vec<Box<str>>,
    },
    #[error("\"{got}\" reads as a named parameter. To use it as <{name}>, quote it.")]
    ParameterShaped { got: Box<str>, name: Box<str> },
    #[error("The {name} cannot be read from a single word.")]
    NotOneWord { name: Box<str> },
    #[error("The parameter {name} is given twice, as \"{first}\" and \"{second}\".")]
    RepeatedParameter {
        name: Box<str>,
        first: Box<str>,
        second: Box<str>,
    },
    #[error("There is no page {page}. Type help {pages} for the last page.")]
    NoSuchPage { page: u32, pages: u32 },
}

/// `a`, `a or b`, `a, b or c`.
fn either<T: Display>(items: &[T]) -> String {
    joined(items, "or")
}

fn list<T: Display>(items: &[T]) -> String {
    joined(items, "and")
}

fn joined<T: Display>(items: &[T], last: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., tail] => {
            let rest: Vec<String> = rest.iter().map(ToString::to_string).collect();
            format!("{} {last} {tail}", rest.join(", "))
        }
    }
}

fn expected_message(expected: &[Expectation], got: Option<&str>) -> String {
    match got {
        Some(got) => format!("Expected {}, but got \"{got}\".", either(expected)),
        None => format!("Expected {} at the end of the line.", either(expected)),
    }
}

/// Our duration forms that fit the slot, or its minimum when none do.
fn duration_examples(min: i64, max: i64) -> String {
    let fits: Vec<&str> = [("90", 90), ("1m30s", 90), ("2h", 7_200)]
        .into_iter()
        .filter(|(_, seconds)| (min..=max).contains(seconds))
        .map(|(form, _)| form)
        .collect();

    match fits.is_empty() {
        true => min.to_string(),
        false => either(&fits),
    }
}

fn did_you_mean(closest: &[Box<str>]) -> String {
    match closest.is_empty() {
        true => String::new(),
        false => format!(" Did you mean {}?", either(closest)),
    }
}

fn did_you_mean_or_help(closest: &[Box<str>]) -> String {
    match closest.is_empty() {
        true => " Type help to list the commands.".to_owned(),
        false => did_you_mean(closest),
    }
}

/// `"Traveler" names 4 avatars: A (1), B (2), and 2 more. Type the id.`
fn ambiguous(name: &str, plural: &str, candidates: &[Candidate]) -> String {
    let head = format!("\"{name}\" names {} {plural}: ", candidates.len());
    let tail = ". Type the id.";
    let labels: Vec<String> = candidates.iter().map(Candidate::label).collect();

    for shown in (1..=labels.len()).rev() {
        let more = labels.len() - shown;
        let more = match more {
            0 => String::new(),
            more => format!(", and {more} more"),
        };

        let message = format!("{head}{}{more}{tail}", labels[..shown].join(", "));
        if message.chars().count() <= MAX_MESSAGE_CHARS || shown == 1 {
            return message;
        }
    }

    format!("{head}none{tail}")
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
            plural: "avatars",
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
            plural: "monsters",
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

        let reply = error.reply("give @s mora ten", &usage);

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

        let reply = error.reply("heal", &[]);

        assert_eq!(reply.lines[1], Text::new().muted("heal").error(" "));
    }
}
