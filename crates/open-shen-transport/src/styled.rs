//! Styled reply lines and their status as `AdminCommandRsp` carries them.

use open_shen_commands::{Span, Status, Style, Text};

use crate::proto::{CommandStatus, StyledLine, StyledSpan, TextStyle};

impl From<Status> for CommandStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::Success => Self::SUCCESS,
            Status::Info => Self::INFO,
            Status::Warning => Self::WARNING,
            Status::Error => Self::ERROR,
        }
    }
}

/// A status this build lacks reads as success.
impl From<CommandStatus> for Status {
    fn from(status: CommandStatus) -> Self {
        match status {
            CommandStatus::INFO => Self::Info,
            CommandStatus::WARNING => Self::Warning,
            CommandStatus::ERROR => Self::Error,
            _ => Self::Success,
        }
    }
}

impl From<Style> for TextStyle {
    fn from(style: Style) -> Self {
        match style {
            Style::Plain => Self::PLAIN,
            Style::Muted => Self::MUTED,
            Style::Heading => Self::HEADING,
            Style::Command => Self::COMMAND,
            Style::Argument => Self::ARGUMENT,
            Style::Value => Self::VALUE,
            Style::Player => Self::PLAYER,
            Style::Success => Self::SUCCESS,
            Style::Warning => Self::WARNING,
            Style::Error => Self::ERROR,
        }
    }
}

impl From<&Text> for StyledLine {
    fn from(text: &Text) -> Self {
        let span = |span: &Span| StyledSpan {
            text: span.text.clone(),
            style: span.style.into(),
            ..StyledSpan::default()
        };

        Self {
            spans: text.spans().iter().map(span).collect(),
            ..Self::default()
        }
    }
}

/// A style this build lacks reads as plain.
impl From<&StyledLine> for Text {
    fn from(line: &StyledLine) -> Self {
        let mut text = Text::new();
        for span in &line.spans {
            let style = Style::ALL
                .into_iter()
                .find(|style| TextStyle::from(*style) == span.style);
            text.push(style.unwrap_or(Style::Plain), &span.text);
        }

        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_styled_line_survives_the_proto_and_back() {
        let mut text = Text::new();
        for style in Style::ALL {
            text.push(style, style.name());
        }

        let line = StyledLine::from(&text);

        assert_eq!(line.spans.len(), Style::ALL.len());
        assert_eq!(Text::from(&line), text);
    }

    #[test]
    fn every_style_has_its_own_wire_value() {
        let mut seen: Vec<TextStyle> = Style::ALL.into_iter().map(TextStyle::from).collect();
        seen.sort();
        seen.dedup();

        assert_eq!(seen.len(), Style::ALL.len());
        assert!(!seen.contains(&TextStyle::NONE));
    }

    #[test]
    fn a_status_survives_the_proto_and_an_unknown_one_reads_as_success() {
        let statuses = [
            Status::Success,
            Status::Info,
            Status::Warning,
            Status::Error,
        ];
        for status in statuses {
            assert_eq!(Status::from(CommandStatus::from(status)), status);
        }

        assert_eq!(Status::from(CommandStatus(99)), Status::Success);
    }

    #[test]
    fn an_unset_or_unknown_style_reads_as_plain() {
        let span = |text: &str, style| StyledSpan {
            text: text.to_owned(),
            style,
            ..StyledSpan::default()
        };
        let line = StyledLine {
            spans: vec![
                span("Gave ", TextStyle::NONE),
                span("10 ", TextStyle(99)),
                span("Mora", TextStyle::VALUE),
            ],
            ..StyledLine::default()
        };

        let text = Text::from(&line);

        assert_eq!(text, Text::new().plain("Gave 10 ").value("Mora"));
    }
}
