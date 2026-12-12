//! Answers packet hooks both ways by the rules in its config, one per line.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

static RULES: OnceLock<Vec<Rule>> = OnceLock::new();

struct Rule {
    name: String,
    /// Only bodies equal to it match; any body when None.
    when: Option<Vec<u8>>,
    verb: Verb,
}

enum Verb {
    Answer(PacketAction),
    /// Also sends this message and body, toward the client or as the client's own.
    Send(Direction, String, Vec<u8>),
}

struct PacketRules;

impl Plugin for PacketRules {
    fn init(cx: &Init) -> Result<(), String> {
        let rules: Vec<Rule> = cx.config().lines().filter_map(rule).collect();
        for rule in &rules {
            cx.packet(&rule.name, Direction::ToServer)?;
            cx.packet(&rule.name, Direction::ToClient)?;
        }

        let _ = RULES.set(rules);
        Ok(())
    }

    fn on_packet(
        _direction: Direction,
        target: PacketTarget,
        kind: u16,
        body: Vec<u8>,
    ) -> PacketAction {
        let matching = |rule: &&Rule| {
            packets::kind_of(&rule.name) == Some(kind)
                && rule.when.as_ref().is_none_or(|when| *when == body)
        };

        let mut answer = None;
        for rule in RULES.get().into_iter().flatten().filter(matching) {
            match &rule.verb {
                Verb::Answer(action) => {
                    answer.get_or_insert_with(|| action.clone());
                }
                Verb::Send(toward, sent, sent_body) => send(&target, *toward, sent, sent_body),
            }
        }

        answer.unwrap_or(PacketAction::Pass)
    }
}

fn send(target: &PacketTarget, toward: Direction, name: &str, body: &[u8]) {
    let Some(kind) = packets::kind_of(name) else {
        return;
    };

    let sent = match toward {
        Direction::ToClient => packets::send_to_client(target, kind, body),
        Direction::ToServer => packets::inject_from_client(target, kind, body),
    };
    if let Err(error) = sent {
        host::log(LogLevel::Warn, &format!("{name} not sent: {error:?}"));
    }
}

/// `pass|drop <name> [<when>]`, `replace <name> <hex>`, `send|inject <name> <sent> [<hex>]`.
fn rule(line: &str) -> Option<Rule> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (&verb, &name) = (words.first()?, words.get(1)?);
    let third = words.get(2).copied();
    let when = match third {
        Some(text) if matches!(verb, "pass" | "drop") => Some(hex(text)?),
        _ => None,
    };

    let sent = || Some((third?.to_owned(), hex(words.get(3).unwrap_or(&""))?));
    let verb = match verb {
        "pass" => Verb::Answer(PacketAction::Pass),
        "drop" => Verb::Answer(PacketAction::Drop),
        "replace" => Verb::Answer(PacketAction::Replace(hex(third?)?)),
        "send" => {
            let (name, body) = sent()?;
            Verb::Send(Direction::ToClient, name, body)
        }
        "inject" => {
            let (name, body) = sent()?;
            Verb::Send(Direction::ToServer, name, body)
        }
        _ => return None,
    };

    Some(Rule { name: name.to_owned(), when, verb })
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

export_plugin!(PacketRules);
