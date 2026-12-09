//! Styled text: what handlers answer with, before any renderer picks colors.

use std::fmt::{self, Display};

use serde::{Deserialize, Serialize};

/// What text is, never how it looks. `Error` marks bad input only: it gets carets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Plain,
    Muted,
    Heading,
    Command,
    Argument,
    Value,
    Player,
    Success,
    Warning,
    Error,
}

impl Style {
    pub const ALL: [Self; 10] = [
        Self::Plain,
        Self::Muted,
        Self::Heading,
        Self::Command,
        Self::Argument,
        Self::Value,
        Self::Player,
        Self::Success,
        Self::Warning,
        Self::Error,
    ];

    /// The name `text!` placeholders use: `{count:value}`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Muted => "muted",
            Self::Heading => "heading",
            Self::Command => "command",
            Self::Argument => "argument",
            Self::Value => "value",
            Self::Player => "player",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

/// One line of styled spans; neighbours of one style are always merged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Text(Vec<Span>);

impl Text {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn styled(style: Style, text: impl Display) -> Self {
        Self::new().with(style, text)
    }

    pub fn spans(&self) -> &[Span] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text with its styles dropped.
    pub fn to_plain(&self) -> String {
        self.0.iter().map(|span| span.text.as_str()).collect()
    }

    pub fn push(&mut self, style: Style, text: impl Display) {
        let text = text.to_string();
        if text.is_empty() {
            return;
        }

        match self.0.last_mut() {
            Some(last) if last.style == style => last.text.push_str(&text),
            _ => self.0.push(Span { text, style }),
        }
    }

    pub fn with(mut self, style: Style, text: impl Display) -> Self {
        self.push(style, text);
        self
    }

    pub fn append(mut self, other: Text) -> Self {
        for span in other.0 {
            self.push(span.style, span.text);
        }

        self
    }

    pub fn plain(self, text: impl Display) -> Self {
        self.with(Style::Plain, text)
    }

    pub fn muted(self, text: impl Display) -> Self {
        self.with(Style::Muted, text)
    }

    pub fn heading(self, text: impl Display) -> Self {
        self.with(Style::Heading, text)
    }

    pub fn command(self, text: impl Display) -> Self {
        self.with(Style::Command, text)
    }

    pub fn argument(self, text: impl Display) -> Self {
        self.with(Style::Argument, text)
    }

    pub fn value(self, text: impl Display) -> Self {
        self.with(Style::Value, text)
    }

    pub fn player(self, text: impl Display) -> Self {
        self.with(Style::Player, text)
    }

    pub fn success(self, text: impl Display) -> Self {
        self.with(Style::Success, text)
    }

    pub fn warning(self, text: impl Display) -> Self {
        self.with(Style::Warning, text)
    }

    pub fn error(self, text: impl Display) -> Self {
        self.with(Style::Error, text)
    }

    /// What `counted` writes, the count as a value and its noun plain.
    pub fn counted(self, count: i64, one: &str, many: &str) -> Self {
        let noun = match count {
            1 => one,
            _ => many,
        };

        self.value(thousands(count)).plain(" ").plain(noun)
    }

    /// What `text!` expands to; an unknown `{name}` or style panics in debug, else stays as typed.
    pub fn template(template: &str, args: &[(&str, &dyn Display)]) -> Self {
        let mut text = Self::new();
        let mut rest = template;
        while let Some(at) = rest.find(['{', '}']) {
            text.push(Style::Plain, &rest[..at]);
            rest = &rest[at..];

            if rest.starts_with("{{") || rest.starts_with("}}") {
                text.push(Style::Plain, &rest[..1]);
                rest = &rest[2..];
                continue;
            }

            let Some(close) = rest.find('}').filter(|_| rest.starts_with('{')) else {
                text.push(Style::Plain, &rest[..1]);
                rest = &rest[1..];
                continue;
            };

            let placeholder = &rest[..=close];
            let filled = fill(&placeholder[1..close], args);
            debug_assert!(filled.is_some(), "text! cannot fill {placeholder}");

            match filled {
                Some((style, value)) => text.push(style, value),
                None => text.push(Style::Plain, placeholder),
            }
            rest = &rest[close + 1..];
        }

        text.push(Style::Plain, rest);

        text
    }
}

fn fill<'a>(inner: &str, args: &[(&str, &'a dyn Display)]) -> Option<(Style, &'a dyn Display)> {
    let (name, style) = match inner.split_once(':') {
        Some((name, style)) => (name, Style::from_name(style)?),
        None => (inner, Style::Plain),
    };

    let (_, value) = args.iter().find(|(arg, _)| *arg == name)?;

    Some((style, *value))
}

impl Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|span| f.write_str(&span.text))
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self::styled(Style::Plain, text)
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::styled(Style::Plain, text)
    }
}

/// Args listed by name or `name = expr`: `text!("Gave {n:value}.", n)`.
#[macro_export]
macro_rules! text {
    ($template:literal $(,)?) => {
        $crate::Text::template($template, &[])
    };
    ($template:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::Text::template(
            $template,
            &[$((
                stringify!($name),
                &$crate::__text_arg!($name $(= $value)?) as &dyn ::std::fmt::Display,
            )),+],
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __text_arg {
    ($name:ident) => {
        $name
    };
    ($name:ident = $value:expr) => {
        $value
    };
}

/// Ordered mildest first, so the worst of several replies is their `max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub status: Status,
    pub lines: Vec<Text>,
    /// Indexes into `lines` where chat starts a new message; other frontends ignore them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<usize>,
}

impl Reply {
    pub fn new(status: Status, line: impl Into<Text>) -> Self {
        Self {
            status,
            lines: vec![line.into()],
            breaks: Vec::new(),
        }
    }

    pub fn success(line: impl Into<Text>) -> Self {
        Self::new(Status::Success, line)
    }

    pub fn info(line: impl Into<Text>) -> Self {
        Self::new(Status::Info, line)
    }

    pub fn warning(line: impl Into<Text>) -> Self {
        Self::new(Status::Warning, line)
    }

    pub fn error(line: impl Into<Text>) -> Self {
        Self::new(Status::Error, line)
    }

    pub fn line(mut self, line: impl Into<Text>) -> Self {
        self.lines.push(line.into());
        self
    }
}

/// A count as players read it, `1,000,000`; ids are never written this way.
pub fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    if value < 0 {
        out.push('-');
    }

    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }

    out
}

/// `1 point`, `2,345 points`: the count with thousands separators and the noun it takes.
pub fn counted(count: i64, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{} {many}", thousands(count)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builder_and_the_macro_give_the_same_text() {
        let (count, item, who) = (10, "Mora", "Lumine");
        let built = Text::new()
            .plain("Gave ")
            .value(count)
            .plain(" ")
            .value(item)
            .plain(" to ")
            .player(who)
            .plain(".");

        assert_eq!(
            text!(
                "Gave {count:value} {item:value} to {who:player}.",
                count,
                item,
                who
            ),
            built
        );
        assert_eq!(built.to_plain(), "Gave 10 Mora to Lumine.");
    }

    #[test]
    fn neighbouring_spans_of_one_style_merge() {
        let text = Text::new()
            .plain("a")
            .plain("")
            .plain("b")
            .value(1)
            .value(2);

        assert_eq!(
            text.spans(),
            [
                Span { text: "ab".to_owned(), style: Style::Plain },
                Span { text: "12".to_owned(), style: Style::Value },
            ]
        );
    }

    #[test]
    fn the_macro_takes_named_expressions_and_escaped_braces() {
        let text = text!("{{x}} = {n:value}{unit}", n = 2 + 3, unit = "s");

        assert_eq!(text, Text::new().plain("{x} = ").value(5).plain("s"));
    }

    #[test]
    fn an_unclosed_brace_stays_as_typed() {
        let n = 1;

        assert_eq!(
            text!("{n:value} {open", n),
            Text::new().value(1).plain(" {open")
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "text! cannot fill {missing}")]
    fn a_placeholder_with_no_argument_fails_a_debug_build() {
        let _ = text!("{missing}");
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "text! cannot fill {n:loud}")]
    fn a_placeholder_with_an_unknown_style_fails_a_debug_build() {
        let n = 1;
        let _ = text!("{n:loud}", n);
    }

    #[test]
    fn every_style_reads_back_from_its_name() {
        for style in Style::ALL {
            assert_eq!(Style::from_name(style.name()), Some(style));
        }
    }

    #[test]
    fn counts_get_thousands_separators() {
        let cases = [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (1_000_000, "1,000,000"),
        ];
        for (value, written) in cases {
            assert_eq!(thousands(value), written);
        }

        assert_eq!(thousands(-12345), "-12,345");
    }

    #[test]
    fn a_count_takes_the_singular_only_for_one() {
        assert_eq!(counted(1, "point", "points"), "1 point");
        assert_eq!(counted(0, "point", "points"), "0 points");
        assert_eq!(counted(2345, "point", "points"), "2,345 points");
    }

    #[test]
    fn a_counted_text_styles_only_the_count_and_reads_as_counted() {
        for count in [0, 1, 2345] {
            let text = Text::new().counted(count, "point", "points");

            assert_eq!(text.to_plain(), counted(count, "point", "points"));
            assert_eq!(text.spans()[0].style, Style::Value);
            assert_eq!(text.spans()[1].style, Style::Plain);
        }
    }
}
