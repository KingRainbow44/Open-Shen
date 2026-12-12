//! Answers packet hooks both ways by config lines: `pass|drop <name>`, `replace <name> <hex>`.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

static RULES: OnceLock<Vec<Rule>> = OnceLock::new();

struct Rule {
    name: String,
    action: PacketAction,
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
        _target: PacketTarget,
        kind: u16,
        _body: Vec<u8>,
    ) -> PacketAction {
        let hooked = |rule: &&Rule| packets::kind_of(&rule.name) == Some(kind);
        let rule = RULES.get().into_iter().flatten().find(hooked);

        rule.map_or(PacketAction::Pass, |rule| rule.action.clone())
    }
}

fn rule(line: &str) -> Option<Rule> {
    let mut words = line.split_whitespace();
    let (verb, name) = (words.next()?, words.next()?.to_owned());
    let action = match verb {
        "pass" => PacketAction::Pass,
        "drop" => PacketAction::Drop,
        "replace" => PacketAction::Replace(hex(words.next().unwrap_or_default())?),
        _ => return None,
    };

    Some(Rule { name, action })
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

export_plugin!(PacketRules);
