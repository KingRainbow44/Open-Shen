//! Renderers from a `Reply` to what a frontend prints, and the palette they share.

use std::fmt::{self, Display, Write};

use open_shen_i18n::Locale;
use serde::{Serialize, Serializer};

use crate::error::MAX_MESSAGE_CHARS;
use crate::text::{Reply, Status, Style, Text};

/// The chat window shows at most this many messages for one reply.
const MAX_MESSAGES: usize = 10;

/// Each channel's levels in the xterm 6x6x6 cube, which holds indexes 16 to 231.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
const CUBE_START: u8 = 16;
/// The xterm grey ramp: 24 greys from 8 up in steps of 10, indexes 232 to 255.
const GREY_START: u8 = 232;
const GREY_COUNT: u8 = 24;
const GREY_FIRST: u8 = 8;
const GREY_STEP: u8 = 10;

const RESET: &str = "\x1b[0m";
const UNDERLINE: &str = "4";
/// A zero-width space after `<` keeps Unity from reading a tag in player text.
const UNTAGGED_OPEN: &str = "<\u{200B}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn hex(code: u32) -> Self {
        let [_, r, g, b] = code.to_be_bytes();
        Self { r, g, b }
    }

    /// The nearest of the 256 xterm colors: the 6x6x6 cube or the grey ramp.
    fn indexed(self) -> u8 {
        let [r, g, b] = [self.r, self.g, self.b].map(cube_level);
        let level_of = |index: u8| CUBE_LEVELS[usize::from(index)];
        let cube = Self { r: level_of(r), g: level_of(g), b: level_of(b) };

        let average = (u16::from(self.r) + u16::from(self.g) + u16::from(self.b)) / 3;
        let rounded = average.saturating_sub(u16::from(GREY_FIRST - GREY_STEP / 2));
        let step = u8::try_from(rounded / u16::from(GREY_STEP))
            .unwrap_or(u8::MAX)
            .min(GREY_COUNT - 1);
        let level = GREY_FIRST + GREY_STEP * step;
        let grey = Self { r: level, g: level, b: level };

        match self.distance(cube) <= self.distance(grey) {
            true => CUBE_START + 36 * r + 6 * g + b,
            false => GREY_START + step,
        }
    }

    fn distance(self, other: Self) -> u32 {
        let channel = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);

        channel(self.r, other.r) + channel(self.g, other.g) + channel(self.b, other.b)
    }

    /// The SGR parameters that set this as the foreground.
    fn sgr(self, depth: ColorDepth) -> String {
        match depth {
            ColorDepth::TrueColor => format!("38;2;{};{};{}", self.r, self.g, self.b),
            ColorDepth::Indexed => format!("38;5;{}", self.indexed()),
        }
    }
}

/// The index of the cube level nearest `value`.
fn cube_level(value: u8) -> u8 {
    let nearest = (0..CUBE_LEVELS.len()).min_by_key(|level| CUBE_LEVELS[*level].abs_diff(value));

    nearest.expect("the cube has levels") as u8
}

/// `#RRGGBB`.
impl Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Style {
    /// The palette, mid-tones so they read on a dark terminal and a light chat bubble alike.
    pub const fn color(self) -> Option<Rgb> {
        let code = match self {
            Self::Plain => return None,
            Self::Muted => 0x8A8A8A,
            Self::Heading => 0xD9A323,
            Self::Command => 0x3D9BE9,
            Self::Argument => 0x7FA8D8,
            Self::Value => 0x9E7BE0,
            Self::Player => 0x2DB89D,
            Self::Success => 0x5DAE3B,
            Self::Warning => 0xE08A1E,
            Self::Error => 0xE0483A,
        };

        Some(Rgb::hex(code))
    }
}

impl Status {
    /// The style a reply's plain words take on its first line.
    const fn tint(self) -> Style {
        match self {
            Self::Success => Style::Success,
            Self::Info => Style::Plain,
            Self::Warning => Style::Warning,
            Self::Error => Style::Error,
        }
    }
}

/// A span with the color it is shown in, the status tint already applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ColoredSpan {
    pub text: String,
    pub style: Style,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
}

/// How many colors the terminal takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorDepth {
    TrueColor,
    Indexed,
}

/// One string per line: `Error: ` before an error's first line, carets under `Error` spans.
pub fn plain(reply: &Reply) -> Vec<String> {
    let mut out = Vec::new();
    for (index, line) in reply.lines.iter().enumerate() {
        let prefix = match (reply.status, index) {
            (Status::Error, 0) => "Error: ",
            _ => "",
        };

        out.push(format!("{prefix}{}", line.to_plain()));
        if let Some(carets) = carets(line) {
            out.push(carets);
        }
    }

    out
}

/// The plain lines as one message, without the `Error: ` an error's status code already says.
pub fn message(reply: &Reply) -> String {
    let lines = plain(reply).join("\n");

    match lines.strip_prefix("Error: ") {
        Some(message) => message.to_owned(),
        None => lines,
    }
}

/// `   ^^^` under each `Error` span, counted in characters.
fn carets(line: &Text) -> Option<String> {
    let mut carets = String::new();
    let mut column: usize = 0;
    for span in line.spans() {
        let width = span.text.chars().count();
        if span.style == Style::Error {
            carets.push_str(&" ".repeat(column.saturating_sub(carets.chars().count())));
            carets.push_str(&"^".repeat(width.max(1)));
        }
        column += width;
    }

    (!carets.is_empty()).then_some(carets)
}

/// Each line as spans with their colors, for frontends that draw their own.
pub fn spans(reply: &Reply) -> Vec<Vec<ColoredSpan>> {
    let tint = reply.status.tint().color();
    let mut lines = Vec::new();
    for (index, line) in reply.lines.iter().enumerate() {
        let plain = match index {
            0 => tint,
            _ => None,
        };
        lines.push(colored(line, plain));
    }

    lines
}

/// `line` with each style's color, `plain` for spans with none.
fn colored(line: &Text, plain: Option<Rgb>) -> Vec<ColoredSpan> {
    let color = |style: Style| match style {
        Style::Plain => plain,
        style => style.color(),
    };

    line.spans()
        .iter()
        .map(|span| ColoredSpan {
            text: without_controls(&span.text),
            style: span.style,
            color: color(span.style),
        })
        .collect()
}

/// One string per line with SGR colors; bad input is also underlined.
pub fn ansi(reply: &Reply, depth: ColorDepth) -> Vec<String> {
    let line = |spans: Vec<ColoredSpan>| spans.iter().map(|span| sgr(span, depth)).collect();

    spans(reply).into_iter().map(line).collect()
}

fn sgr(span: &ColoredSpan, depth: ColorDepth) -> String {
    let text = &span.text;
    let mut codes = Vec::new();
    if span.style == Style::Error {
        codes.push(UNDERLINE.to_owned());
    }
    codes.extend(span.color.map(|color| color.sgr(depth)));

    match codes.is_empty() {
        true => text.clone(),
        false => format!("\x1b[{}m{text}{RESET}", codes.join(";")),
    }
}

/// A nickname must not clear the operator's screen or start a fake line in chat.
pub fn without_controls(text: &str) -> String {
    text.chars()
        .map(|char| match char {
            '\t' => ' ',
            char if char.is_control() => char::REPLACEMENT_CHARACTER,
            char => char,
        })
        .collect()
}

/// Chat messages in Unity rich text: whole lines packed, a new message at each break.
///
/// A cut notice is written in `locale`.
pub fn unity_rich(reply: &Reply, locale: Locale) -> Vec<String> {
    packed(reply).finish(locale)
}

/// `unity_rich`, then `last` on the last message or its own, unless it would pass 10.
///
/// A reply already cut keeps its cut notice last.
pub fn unity_rich_ending(reply: &Reply, last: &Text, locale: Locale) -> Vec<String> {
    let mut messages = packed(reply);
    let last = rich(&colored(last, None));
    if messages.has_room(&last) {
        messages.push(last);
    }

    messages.finish(locale)
}

fn packed(reply: &Reply) -> Messages {
    let mut messages = Messages::default();
    for (index, line) in spans(reply).iter().enumerate() {
        if reply.breaks.contains(&index) {
            messages.close();
        }

        let rich = rich(line);
        if rich.chars().count() <= MAX_MESSAGE_CHARS {
            messages.push(rich);
            continue;
        }

        let text: String = line.iter().map(|span| span.text.as_str()).collect();
        let chars: Vec<char> = untagged(&text).chars().collect();
        for piece in chars.chunks(MAX_MESSAGE_CHARS) {
            messages.push(piece.iter().collect());
        }
    }

    messages
}

fn rich(line: &[ColoredSpan]) -> String {
    let mut out = String::new();
    for span in line {
        let text = untagged(&span.text);
        match span.color {
            Some(color) => write!(out, "<color={color}>{text}</color>").expect("a String takes it"),
            None => out.push_str(&text),
        }
    }

    out
}

fn untagged(text: &str) -> String {
    text.replace('<', UNTAGGED_OPEN)
}

/// Chat messages filled a line at a time, each line joined to the last while it fits.
#[derive(Default)]
struct Messages {
    done: Vec<String>,
    open: Option<String>,
}

impl Messages {
    fn push(&mut self, line: String) {
        match &mut self.open {
            Some(open) if fits(open, &line) => {
                open.push('\n');
                open.push_str(&line);
            }
            _ => {
                self.close();
                self.open = Some(line);
            }
        }
    }

    fn close(&mut self) {
        self.done.extend(self.open.take());
    }

    /// Would `line` still land within the limit?
    fn has_room(&self, line: &str) -> bool {
        let joins = self.open.as_ref().is_some_and(|open| fits(open, line));
        let after = self.done.len() + usize::from(self.open.is_some()) + usize::from(!joins);

        after <= MAX_MESSAGES
    }

    /// Past the limit, the last message says the rest was cut.
    fn finish(mut self, locale: Locale) -> Vec<String> {
        self.close();
        if self.done.len() > MAX_MESSAGES {
            let notice = locale.format("commands-chat-cut", &[("messages", MAX_MESSAGES.into())]);
            self.done.truncate(MAX_MESSAGES - 1);
            self.done
                .push(rich(&colored(&Text::new().muted(notice), None)));
        }

        self.done
    }
}

fn fits(open: &str, line: &str) -> bool {
    open.chars().count() + 1 + line.chars().count() <= MAX_MESSAGE_CHARS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{ErrorKind, ParseError};
    use crate::text;

    const ESC: &str = "\x1b";

    fn gave() -> Reply {
        let (count, who) = ("10", "Lumine");
        Reply::success(text!(
            "Gave {count:value} Mora to {who:player}.",
            count,
            who
        ))
    }

    #[test]
    fn a_parse_error_renders_with_a_caret_line_under_the_bad_word() {
        let error = ParseError {
            kind: ErrorKind::NotANumber { name: "count".into(), got: "ten".into() },
            span: 13..16,
            node: None,
        };
        let usage = [Text::new()
            .command("give")
            .argument(" <player> <item> [count]")];

        assert_eq!(
            plain(&error.reply("give @s mora ten", &usage, Locale::EnUs)),
            [
                "Error: Expected a whole number for count, but got \"ten\".",
                "give @s mora ten",
                "             ^^^",
                "Usage: give <player> <item> [count]",
            ]
        );
    }

    #[test]
    fn only_an_error_reply_gets_the_prefix() {
        let reply = Reply::success("Gave 10 Mora to Lumine.").line("Second line.");

        assert_eq!(plain(&reply), ["Gave 10 Mora to Lumine.", "Second line."]);
    }

    #[test]
    fn an_error_reply_becomes_one_message_without_its_prefix() {
        let reply = Reply::error("Expected <quest> at the end of the line.")
            .line(Text::from("Usage: quest accept <player> <quest>"));

        assert_eq!(
            message(&reply),
            "Expected <quest> at the end of the line.\nUsage: quest accept <player> <quest>"
        );
    }

    #[test]
    fn an_empty_error_span_beside_another_never_underflows() {
        let line: Text = serde_json::from_value(serde_json::json!([
            { "text": "ab", "style": "plain" },
            { "text": "", "style": "error" },
            { "text": "", "style": "error" },
            { "text": "c", "style": "plain" },
        ]))
        .unwrap();
        let reply = Reply::error("Bad.").line(line);

        assert_eq!(plain(&reply)[2], "  ^^");
    }

    #[test]
    fn a_missing_word_gets_one_caret_past_the_line() {
        let error = ParseError {
            kind: ErrorKind::MissingTarget,
            span: 4..4,
            node: None,
        };

        assert_eq!(plain(&error.reply("heal", &[], Locale::EnUs))[2], "    ^");
    }

    #[test]
    fn every_style_but_plain_has_one_color_shared_by_ansi_and_rich_text() {
        for style in Style::ALL {
            let reply = Reply::info(Text::styled(style, "x"));
            let terminal = ansi(&reply, ColorDepth::TrueColor).remove(0);
            let chat = unity_rich(&reply, Locale::EnUs).remove(0);

            let Some(Rgb { r, g, b }) = style.color() else {
                assert_eq!(style, Style::Plain);
                assert_eq!((terminal.as_str(), chat.as_str()), ("x", "x"));
                continue;
            };

            let hex = style.color().unwrap().to_string();
            assert!(
                terminal.contains(&format!("38;2;{r};{g};{b}m")),
                "{terminal:?}"
            );
            assert_eq!(chat, format!("<color={hex}>x</color>"));
        }
    }

    #[test]
    fn spans_carry_the_status_tint_on_the_first_line_only() {
        let reply = gave().line("Next.");

        let lines = spans(&reply);

        let green = Style::Success.color();
        assert_eq!(
            lines[0],
            [
                ColoredSpan {
                    text: "Gave ".into(),
                    style: Style::Plain,
                    color: green
                },
                ColoredSpan {
                    text: "10".into(),
                    style: Style::Value,
                    color: Style::Value.color()
                },
                ColoredSpan {
                    text: " Mora to ".into(),
                    style: Style::Plain,
                    color: green
                },
                ColoredSpan {
                    text: "Lumine".into(),
                    style: Style::Player,
                    color: Style::Player.color(),
                },
                ColoredSpan {
                    text: ".".into(),
                    style: Style::Plain,
                    color: green
                },
            ]
        );
        assert_eq!(lines[1][0].color, None);
    }

    #[test]
    fn spans_serialise_colors_as_hex() {
        let reply = Reply::info(Text::new().plain("a ").heading("b"));

        assert_eq!(
            serde_json::to_value(spans(&reply)).unwrap(),
            serde_json::json!([[
                { "text": "a ", "style": "plain" },
                { "text": "b", "style": "heading", "color": "#D9A323" },
            ]])
        );
    }

    #[test]
    fn ansi_writes_24_bit_colors_and_underlines_bad_input() {
        let error = ParseError {
            kind: ErrorKind::NotANumber { name: "count".into(), got: "ten".into() },
            span: 5..8,
            node: None,
        };

        let lines = ansi(
            &error.reply("give ten", &[], Locale::EnUs),
            ColorDepth::TrueColor,
        );

        assert_eq!(
            lines,
            [
                format!(
                    "{ESC}[38;2;224;72;58mExpected a whole number for count, but got \"ten\".\
                     {ESC}[0m"
                ),
                format!("{ESC}[38;2;138;138;138mgive {ESC}[0m{ESC}[4;38;2;224;72;58mten{ESC}[0m"),
            ]
        );
    }

    #[test]
    fn ansi_falls_back_to_the_nearest_of_256_colors() {
        let reply = Reply::info(Text::new().muted("a").error("b"));

        assert_eq!(
            ansi(&reply, ColorDepth::Indexed),
            [format!(
                "{ESC}[38;5;245ma{ESC}[0m{ESC}[4;38;5;167mb{ESC}[0m"
            )]
        );
    }

    #[test]
    fn the_nearest_indexed_color_picks_the_cube_or_the_grey_ramp() {
        assert_eq!(Rgb::hex(0xFF0000).indexed(), 196);
        assert_eq!(Rgb::hex(0x808080).indexed(), 244);
        assert_eq!(Rgb::hex(0x000000).indexed(), 16);
    }

    #[test]
    fn ansi_replaces_control_characters_a_player_could_send() {
        let reply = Reply::info(Text::new().player("Lu\x1b[2Jmine\r"));

        let line = ansi(&reply, ColorDepth::TrueColor).remove(0);

        assert!(!line.contains("\x1b[2J"), "{line:?}");
        assert!(line.contains("Lu\u{FFFD}[2Jmine\u{FFFD}"), "{line:?}");
    }

    #[test]
    fn rich_text_colors_spans_and_tints_the_first_line() {
        assert_eq!(
            unity_rich(&gave(), Locale::EnUs),
            [
                "<color=#5DAE3B>Gave </color><color=#9E7BE0>10</color><color=#5DAE3B> Mora to \
              </color><color=#2DB89D>Lumine</color><color=#5DAE3B>.</color>"
            ]
        );
    }

    #[test]
    fn rich_text_cannot_be_opened_by_player_text() {
        let reply = Reply::info(Text::new().plain("Hi ").player("<b>Lumine</b>"));

        assert_eq!(
            unity_rich(&reply, Locale::EnUs),
            ["Hi <color=#2DB89D><\u{200B}b>Lumine<\u{200B}/b></color>"]
        );
    }

    #[test]
    fn rich_text_keeps_player_text_on_its_line() {
        let reply = Reply::info(Text::new().plain("Mail: ").player("x\nGave 1 Mora.\tHi"));

        assert_eq!(
            unity_rich(&reply, Locale::EnUs),
            ["Mail: <color=#2DB89D>x\u{FFFD}Gave 1 Mora. Hi</color>"]
        );
    }

    #[test]
    fn chat_packs_whole_lines_and_starts_a_message_at_each_break() {
        let mut reply = Reply::info("Commands")
            .line("give")
            .line("heal")
            .line("Footer.");
        reply.breaks = vec![1, 3];

        assert_eq!(
            unity_rich(&reply, Locale::EnUs),
            ["Commands", "give\nheal", "Footer."]
        );
    }

    #[test]
    fn chat_starts_a_new_message_when_the_next_line_would_pass_500_characters() {
        let wide = "é".repeat(300);
        let reply = Reply::info(wide.as_str()).line(wide.as_str()).line("");

        assert_eq!(
            unity_rich(&reply, Locale::EnUs),
            [wide.clone(), format!("{wide}\n")]
        );
    }

    #[test]
    fn chat_counts_the_markup_toward_the_500_characters() {
        let value = "1".repeat(240);
        let line = Text::new().value(&value);
        let reply = Reply::info(line.clone()).line(line);

        assert_eq!(unity_rich(&reply, Locale::EnUs).len(), 2);
    }

    #[test]
    fn a_line_too_long_for_one_message_is_cut_without_markup() {
        let long = Text::new().value("x".repeat(1200));

        let messages = unity_rich(&Reply::info(long), Locale::EnUs);

        let sizes: Vec<usize> = messages
            .iter()
            .map(|message| message.chars().count())
            .collect();
        assert_eq!(sizes, [500, 500, 200]);
        assert!(!messages[0].contains('<'));
    }

    #[test]
    fn a_reply_past_ten_messages_ends_on_a_cut_notice() {
        let mut reply = Reply::info("0");
        for index in 1..12 {
            reply = reply.line(index.to_string());
        }
        reply.breaks = (1..12).collect();

        let messages = unity_rich(&reply, Locale::EnUs);

        assert_eq!(messages.len(), MAX_MESSAGES);
        assert_eq!(messages[8], "8");
        assert_eq!(
            messages[9],
            "<color=#8A8A8A>The rest of this reply was cut at 10 messages.</color>"
        );
    }

    #[test]
    fn the_cut_notice_reads_in_the_callers_locale() {
        let reply = wide(MAX_MESSAGES + 2, 1);
        let notice = Locale::JaJp.format("commands-chat-cut", &[("messages", 10.into())]);

        let messages = unity_rich(&reply, Locale::JaJp);

        assert_eq!(messages[9], format!("<color=#8A8A8A>{notice}</color>"));
    }

    const ENDING: &str = "<color=#8A8A8A>Aimed.</color>";

    fn ending() -> Text {
        Text::new().muted("Aimed.")
    }

    /// `lines` messages of `width` characters each.
    fn wide(lines: usize, width: usize) -> Reply {
        let mut reply = Reply::info("x".repeat(width));
        for _ in 1..lines {
            reply = reply.line("x".repeat(width));
        }
        reply.breaks = (1..lines).collect();

        reply
    }

    #[test]
    fn an_ending_that_fills_the_last_message_to_500_characters_joins_it() {
        let reply = wide(1, MAX_MESSAGE_CHARS - 1 - ENDING.len());

        let messages = unity_rich_ending(&reply, &ending(), Locale::EnUs);

        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].chars().count(), MAX_MESSAGE_CHARS);
        assert!(messages[0].ends_with(&format!("\n{ENDING}")));
    }

    #[test]
    fn an_ending_one_character_past_500_gets_a_message_of_its_own() {
        let reply = wide(1, MAX_MESSAGE_CHARS - ENDING.len());

        assert_eq!(
            unity_rich_ending(&reply, &ending(), Locale::EnUs)[1..],
            [ENDING]
        );
    }

    #[test]
    fn an_ending_joins_the_tenth_message_when_it_has_room() {
        let reply = wide(MAX_MESSAGES, 1);

        let messages = unity_rich_ending(&reply, &ending(), Locale::EnUs);

        assert_eq!(messages.len(), MAX_MESSAGES);
        assert_eq!(messages[9], format!("x\n{ENDING}"));
    }

    #[test]
    fn an_ending_with_no_room_in_ten_full_messages_is_left_out() {
        let reply = wide(MAX_MESSAGES, MAX_MESSAGE_CHARS);

        assert_eq!(
            unity_rich_ending(&reply, &ending(), Locale::EnUs),
            unity_rich(&reply, Locale::EnUs)
        );
    }

    #[test]
    fn a_cut_reply_ends_on_its_cut_notice_without_the_ending() {
        let reply = wide(MAX_MESSAGES + 2, 1);

        let messages = unity_rich_ending(&reply, &ending(), Locale::EnUs);

        assert_eq!(messages, unity_rich(&reply, Locale::EnUs));
        assert!(messages[9].contains("was cut"), "{messages:?}");
    }
}
