//! Renderers from a `Reply` to what a frontend prints; plain text for a non-TTY and audit.

use crate::text::{Reply, Status, Style, Text};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{ErrorKind, ParseError};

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
            plain(&error.reply("give @s mora ten", &usage)),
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

        assert_eq!(plain(&error.reply("heal", &[]))[2], "    ^");
    }
}
