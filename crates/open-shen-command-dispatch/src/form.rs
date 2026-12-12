//! What a parsed line's handler and audit rows go by: its target, args and canonical form.

use std::borrow::Cow;

use open_shen_commands::reader::quote;
use open_shen_commands::{ArgValue, Args, CommandTree, Parsed, PlayerSpec, RAW_WORDS, Reply};
use open_shen_i18n::Locale;

use crate::dispatch::Line;
use crate::expand::{Aim, aim};

/// A parsed line with its target, and the args and canonical form its handler goes by.
pub(crate) struct Aimed {
    pub aim: Aim,
    pub args: Args,
    pub form: Form,
    /// Did the line fall back on the remembered target?
    pub remembered: bool,
}

/// What a line's canonical form is built from: its parse, or a legacy line's words.
pub(crate) enum Form {
    Tree(Parsed),
    Legacy(Vec<LegacyWord>),
}

/// A legacy line's word as its handler reads it, and as typed, quotes kept.
pub(crate) struct LegacyWord {
    plain: String,
    typed: String,
}

impl AsRef<str> for LegacyWord {
    fn as_ref(&self) -> &str {
        &self.plain
    }
}

impl Form {
    /// The canonical line with `target` in its slot, as an audit row shows it.
    pub(crate) fn line<H>(&self, tree: &CommandTree<H>, target: Option<PlayerSpec>) -> String {
        match self {
            Self::Tree(parsed) => {
                let mut parsed = parsed.clone();
                parsed.target = target;
                parsed.canonical_line_with_target(tree)
            }
            Self::Legacy(words) => legacy_line(tree, target, words),
        }
    }

    /// The parsed line's canonical words without its target; none for a legacy line.
    pub(crate) fn words(&self) -> &[String] {
        match self {
            Self::Tree(parsed) => parsed.canonical_words(),
            Self::Legacy(_) => &[],
        }
    }

    /// The words as typed after the command's name, quotes kept, without its target.
    pub(crate) fn raw(&self) -> Cow<'_, [String]> {
        match self {
            Self::Tree(parsed) => Cow::Borrowed(parsed.raw_words()),
            Self::Legacy(words) => words.iter().map(|word| word.typed.clone()).collect(),
        }
    }
}

pub(crate) fn aimed<H>(
    tree: &CommandTree<H>,
    parsed: &Parsed,
    line: &Line<'_>,
    caller: open_shen_commands::Caller,
) -> Result<Aimed, Reply> {
    let plain = parsed.args.strs(RAW_WORDS).unwrap_or_default();
    // A legacy tree's raw words are its only argument, so they pair up one to one.
    let mut words: Vec<LegacyWord> = plain
        .into_iter()
        .zip(parsed.raw_words())
        .map(|(plain, typed)| LegacyWord { plain: plain.to_owned(), typed: typed.clone() })
        .collect();
    let typed = parsed.target.filter(|_| !parsed.target_left_out());
    let before = words.len();
    let aim = aim(
        tree.target(),
        typed,
        &mut words,
        line.remembered,
        line.remembers,
        caller,
    )
    .map_err(|refused| Reply::error(parsed.args.locale().text(refused)))?;
    let own = typed.is_some() || words.len() < before;
    let remembered = line.remembered.is_some() && aim != Aim::Nobody && !own;

    // A legacy line has no player slot, so `aim` took its target out of the words.
    let legacy = parsed.target.is_none() && (aim != Aim::Nobody || parsed.args.has(RAW_WORDS));
    let (args, form) = match legacy {
        true => (
            legacy_args(&words, parsed.args.locale()),
            Form::Legacy(words),
        ),
        false => (parsed.args.clone(), Form::Tree(parsed.clone())),
    };

    Ok(Aimed { aim, args, form, remembered })
}

fn legacy_args(words: &[LegacyWord], locale: Locale) -> Args {
    let words = words
        .iter()
        .map(|word| ArgValue::Word(word.plain.as_str().into()))
        .collect();
    let args: Args = [(RAW_WORDS, ArgValue::List(words))].into_iter().collect();

    args.with_locale(locale)
}

/// `give @100000001 202 10`: the name, the target, then the words as the handler gets them.
fn legacy_line<H>(
    tree: &CommandTree<H>,
    target: Option<PlayerSpec>,
    words: &[LegacyWord],
) -> String {
    let target = target.map(|target| target.to_string());
    let words = words.iter().map(|word| quote(&word.plain, false));

    std::iter::once(tree.name().to_owned())
        .chain(target)
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{CommandRegistry, TargetRule, legacy};
    use open_shen_types::Uid;

    use super::*;

    fn plain(words: &[&str]) -> Vec<LegacyWord> {
        let word = |word: &&str| LegacyWord {
            plain: (*word).to_owned(),
            typed: quote(word, false),
        };

        words.iter().map(word).collect()
    }

    #[test]
    fn a_legacy_line_reads_back_with_its_target_first_and_its_words_quoted() {
        let registry =
            CommandRegistry::new(vec![legacy("mail", "command.mail", TargetRule::Player, ())])
                .unwrap();
        let words = plain(&["hi there", "202"]);
        let target = Some(PlayerSpec::Uid(Uid(100_000_002)));

        let line = legacy_line(&registry.commands()[0], target, &words);

        assert_eq!(line, r#"mail @100000002 "hi there" 202"#);
    }

    #[test]
    fn legacy_args_hand_the_words_over_in_order() {
        let words = plain(&["a", "b c"]);

        let args = legacy_args(&words, Locale::JaJp);

        assert_eq!(args.strs(RAW_WORDS), Ok(vec!["a", "b c"]));
        assert_eq!(args.locale(), Locale::JaJp);
    }
}
