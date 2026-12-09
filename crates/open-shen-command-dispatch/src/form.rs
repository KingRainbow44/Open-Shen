//! What a parsed line's handler and audit rows go by: its target, args and canonical form.

use open_shen_commands::reader::quote;
use open_shen_commands::{ArgValue, Args, CommandTree, Parsed, PlayerSpec, RAW_WORDS, Reply};

use crate::dispatch::Line;
use crate::expand::{Aim, aim};

/// A parsed line with its target, and the args and canonical form its handler goes by.
pub(crate) struct Aimed {
    pub aim: Aim,
    pub args: Args,
    pub form: Form,
    /// The remembered target, when the line fell back on it.
    pub remembered: Option<PlayerSpec>,
}

/// What a line's canonical form is built from: its parse, or a legacy line's words.
pub(crate) enum Form {
    Tree(Parsed),
    Legacy(Vec<String>),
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
}

pub(crate) fn aimed<H>(
    tree: &CommandTree<H>,
    parsed: &Parsed,
    line: &Line<'_>,
    caller: open_shen_commands::Caller,
) -> Result<Aimed, Reply> {
    let mut words: Vec<String> = parsed.args.strs(RAW_WORDS).map_or_else(
        |_| Vec::new(),
        |words| words.into_iter().map(str::to_owned).collect(),
    );
    let typed = parsed.target.filter(|_| !parsed.target_left_out());
    let before = words.len();
    let aim = aim(tree.target(), typed, &mut words, line.remembered, caller)?;
    // `aim` takes a legacy line's own target out of its words.
    let own = typed.is_some() || words.len() < before;
    let remembered = line.remembered.filter(|_| aim != Aim::Nobody && !own);

    // A legacy line has no player slot, so `aim` took its target out of the words.
    let legacy = parsed.target.is_none() && (aim != Aim::Nobody || parsed.args.has(RAW_WORDS));
    let (args, form) = match legacy {
        true => (legacy_args(&words), Form::Legacy(words)),
        false => (parsed.args.clone(), Form::Tree(parsed.clone())),
    };

    Ok(Aimed { aim, args, form, remembered })
}

fn legacy_args(words: &[String]) -> Args {
    let words = words
        .iter()
        .map(|word| ArgValue::Word(word.as_str().into()))
        .collect();

    [(RAW_WORDS, ArgValue::List(words))].into_iter().collect()
}

/// `give @100000001 202 10`: the name, the target, then the words as the handler gets them.
fn legacy_line<H>(tree: &CommandTree<H>, target: Option<PlayerSpec>, words: &[String]) -> String {
    let target = target.map(|target| target.to_string());
    let words = words.iter().map(|word| quote(word, false));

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

    #[test]
    fn a_legacy_line_reads_back_with_its_target_first_and_its_words_quoted() {
        let registry =
            CommandRegistry::new(vec![legacy("mail", "command.mail", TargetRule::Player, ())])
                .unwrap();
        let words = ["hi there".to_owned(), "202".to_owned()];
        let target = Some(PlayerSpec::Uid(Uid(100_000_002)));

        let line = legacy_line(&registry.commands()[0], target, &words);

        assert_eq!(line, r#"mail @100000002 "hi there" 202"#);
    }

    #[test]
    fn legacy_args_hand_the_words_over_in_order() {
        let words = ["a".to_owned(), "b c".to_owned()];

        assert_eq!(legacy_args(&words).strs(RAW_WORDS), Ok(vec!["a", "b c"]));
    }
}
