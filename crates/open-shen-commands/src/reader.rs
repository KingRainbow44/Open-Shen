//! The line grammar: words split on ASCII whitespace, `"..."` groups and `\"` escapes a quote.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// Byte offsets into the line, quotes and escapes included.
    pub span: Range<usize>,
    /// Any part of it stood inside quotes, so it is never a literal, selector or parameter.
    pub quoted: bool,
}

/// A line read up to its end, even with a quote still open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub words: Vec<Word>,
    /// Where the quote left open at the end of the line starts.
    pub open_quote: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unclosed quote at byte {at}")]
pub struct UnclosedQuote {
    pub at: usize,
}

/// Splits a whole line; an unclosed quote is an error.
pub fn read(line: &str) -> Result<Vec<Word>, UnclosedQuote> {
    let read = read_partial(line);
    match read.open_quote {
        Some(at) => Err(UnclosedQuote { at }),
        None => Ok(read.words),
    }
}

/// Splits a line that may still be being typed, as completion sees it.
pub fn read_partial(line: &str) -> Words {
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut open_quote = None;

    let mut chars = line.char_indices().peekable();
    while let Some((at, character)) = chars.next() {
        let end = at + character.len_utf8();
        match character {
            '\\' if matches!(chars.peek(), Some((_, '"'))) => {
                chars.next();
                let word = word.get_or_insert_with(|| Word::starting(at));
                word.text.push('"');
                word.span.end = end + 1;
            }
            '"' => {
                open_quote = match open_quote {
                    Some(_) => None,
                    None => Some(at),
                };
                let word = word.get_or_insert_with(|| Word::starting(at));
                word.quoted = true;
                word.span.end = end;
            }
            _ if character.is_ascii_whitespace() && open_quote.is_none() => {
                words.extend(word.take());
            }
            _ => {
                let word = word.get_or_insert_with(|| Word::starting(at));
                word.text.push(character);
                word.span.end = end;
            }
        }
    }

    words.extend(word);

    Words { words, open_quote }
}

/// Writes a word back so `read` gives it again; `force` quotes even a plain word.
pub fn quote(word: &str, force: bool) -> String {
    let grouped = word.contains(|c: char| c.is_ascii_whitespace() || c == '"');
    if !word.is_empty() && !grouped && !force {
        return word.to_owned();
    }

    // A backslash right before the closing quote would escape it, so trailing ones stay outside.
    let body = word.trim_end_matches('\\');
    let trailing = &word[body.len()..];

    format!("\"{}\"{trailing}", body.replace('"', "\\\""))
}

impl Word {
    fn starting(at: usize) -> Self {
        Self { text: String::new(), span: at..at, quoted: false }
    }

    /// Writes the word back so `read` gives the same text, quoted only if it was.
    pub fn typed(&self) -> String {
        match self.quoted {
            true => quote(&self.text, true),
            // A bare word holds no whitespace, so escaping its quotes keeps it bare.
            false => self.text.replace('"', "\\\""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(line: &str) -> Vec<String> {
        read(line)
            .unwrap()
            .into_iter()
            .map(|word| word.text)
            .collect()
    }

    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(
            texts(r#"give  "Mystic Enhancement Ore"	10"#),
            ["give", "Mystic Enhancement Ore", "10"]
        );
        assert_eq!(texts(r#"a"b c"d """#), ["ab cd", ""]);
        assert!(texts("   ").is_empty());
    }

    #[test]
    fn an_escaped_quote_is_kept_inside_a_quoted_word() {
        assert_eq!(
            texts(r#"say "a \"b\" c" d\"e"#),
            ["say", r#"a "b" c"#, r#"d"e"#]
        );
        assert_eq!(texts(r"path a\b"), ["path", r"a\b"]);
    }

    #[test]
    fn a_cli_run_line_splits_back_into_its_words() {
        // Keep in sync with the CLI's `run_words_survive_the_games_line_grammar`.
        let line = r#"announce 60 "Maintenance soon" "" "say \"hi\"" "a b"\"#;
        assert_eq!(
            texts(line),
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
        assert_eq!(read(r#"give "Mystic Ore 10"#), Err(UnclosedQuote { at: 5 }));
        assert_eq!(read(r#"give "a\""#), Err(UnclosedQuote { at: 5 }));
    }

    #[test]
    fn each_word_spans_its_bytes_in_the_line() {
        let words = read(r#"give "é b" x\"y"#).unwrap();
        let spans: Vec<_> = words.iter().map(|word| word.span.clone()).collect();

        assert_eq!(spans, [0..4, 5..11, 12..16]);
        assert_eq!(&r#"give "é b" x\"y"#[5..11], r#""é b""#);
    }

    #[test]
    fn a_word_with_any_quoted_part_is_marked_quoted() {
        let quoted: Vec<_> = read(r#"lv90 "lv90" a"b" """#)
            .unwrap()
            .iter()
            .map(|word| word.quoted)
            .collect();

        assert_eq!(quoted, [false, true, true, true]);
        assert!(!read(r#"d\"e"#).unwrap()[0].quoted);
    }

    #[test]
    fn a_partial_line_reports_where_its_open_quote_starts() {
        let read = read_partial(r#"give "mystic en"#);

        assert_eq!(read.open_quote, Some(5));
        assert_eq!(read.words[1].text, "mystic en");
        assert_eq!(read.words[1].span, 5..15);
    }

    #[test]
    fn a_word_written_back_as_typed_reads_back_alike() {
        let line = r#""x=5" "rain" x=5 a"b" d\"e x\\"y "" say"#;
        let words = read(line).unwrap();

        let typed: Vec<String> = words.iter().map(Word::typed).collect();

        let again = read(&typed.join(" ")).unwrap();
        let alike = |word: &Word| (word.text.clone(), word.quoted);
        assert_eq!(
            again.iter().map(alike).collect::<Vec<_>>(),
            words.iter().map(alike).collect::<Vec<_>>()
        );
        assert_eq!(typed[..4], [r#""x=5""#, r#""rain""#, "x=5", r#""ab""#]);
    }

    #[test]
    fn quoting_a_word_reads_back_to_the_same_word() {
        for word in ["mora", "", "a b", r#"say "hi""#, r"a b\", r"a\b", r"x\\"] {
            for force in [false, true] {
                assert_eq!(texts(&quote(word, force)), [word], "{word:?} {force}");
            }
        }

        assert_eq!(quote("mora", false), "mora");
        assert_eq!(quote("mora", true), r#""mora""#);
    }
}
