//! Answers game checks by `deny|replace|panic|spin` config lines on text, `gacha` or `scene <id>`.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

static RULES: OnceLock<Vec<Rule>> = OnceLock::new();

enum Rule {
    Deny(String),
    Replace(String, String),
    Panic(String),
    Spin(String),
}

struct ChatFilter;

impl Plugin for ChatFilter {
    fn init(cx: &Init) -> Result<(), String> {
        let _ = RULES.set(cx.config().lines().filter_map(rule).collect());
        cx.check(CheckKind::ChatSend)?;
        cx.check(CheckKind::CommandRun)?;
        cx.check(CheckKind::GachaPull)?;
        cx.check(CheckKind::SceneEnter)?;
        Ok(())
    }

    fn on_check(check: Check) -> Verdict {
        let mut subject = match check {
            Check::ChatSend(line) => line.text,
            Check::CommandRun(attempt) => attempt.line,
            Check::GachaPull(_) => "gacha".to_owned(),
            Check::SceneEnter(enter) => format!("scene {}", enter.to_scene),
            _ => return Verdict::Allow,
        };

        let mut replaced = false;
        for rule in RULES.get().into_iter().flatten() {
            match rule {
                Rule::Deny(word) if subject.contains(word.as_str()) => {
                    return Verdict::deny(&format!("{word} is not allowed"));
                }
                Rule::Replace(word, with) if subject.contains(word.as_str()) => {
                    subject = subject.replace(word.as_str(), with);
                    replaced = true;
                }
                Rule::Panic(word) if subject.contains(word.as_str()) => {
                    panic!("chat_filter panics on {word}");
                }
                Rule::Spin(word) if subject.contains(word.as_str()) => loop {
                    std::hint::spin_loop();
                },
                _ => {}
            }
        }

        match replaced {
            true => Verdict::replace_text(subject),
            false => Verdict::Allow,
        }
    }
}

/// `replace <word> <with>`; the other verbs take the rest of the line, spaces and all.
fn rule(line: &str) -> Option<Rule> {
    let (verb, rest) = line.trim().split_once(' ')?;
    let rest = rest.to_owned();

    match verb {
        "deny" => Some(Rule::Deny(rest)),
        "replace" => {
            let (word, with) = rest.split_once(' ')?;
            Some(Rule::Replace(word.to_owned(), with.to_owned()))
        }
        "panic" => Some(Rule::Panic(rest)),
        "spin" => Some(Rule::Spin(rest)),
        _ => None,
    }
}

export_plugin!(ChatFilter);
