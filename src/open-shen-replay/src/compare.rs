//! Replies against the golden: kind order first, then fields, minus what is allowed to move.

use std::fmt;

use serde_json::{Map, Value as Json};

use crate::recording::Received;

/// Pushes on a timer or a ping. Their count depends on how long the run took, not on the build.
const NOISY_KINDS: [&str; 6] = [
    "PingRsp",
    "PlayerTimeNotify",
    "PlayerGameTimeNotify",
    "WorldPlayerRTTNotify",
    "SceneTimeNotify",
    "ServerTimeNotify",
];

/// The replay sends no `key_id`, so the server answers without one.
const REPLAY_IGNORES: [&str; 1] = ["GetPlayerTokenRsp.key_id"];

#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Same,
    Diff(String),
}

/// One `ignore` entry: a kind (or `*`) and a field path whose segments may be `*`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IgnoreRule {
    kind: String,
    path: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Rules {
    pub watch: Vec<String>,
    pub ignore: Vec<IgnoreRule>,
}

impl IgnoreRule {
    /// `Kind.path.to.field`.
    ///
    /// A bare kind ignores the whole body, so only its order counts.
    pub fn parse(text: &str) -> Self {
        let mut segments = text.split('.').map(str::to_owned);
        let kind = segments.next().unwrap_or_default();
        Self { kind, path: segments.collect() }
    }

    fn covers(&self, kind: &str, path: &[String]) -> bool {
        (self.kind == "*" || self.kind == kind)
            && self.path.len() <= path.len()
            && self
                .path
                .iter()
                .zip(path)
                .all(|(rule, segment)| rule == "*" || rule == segment)
    }
}

pub(crate) fn compare(golden: &[Received], replies: &[Received], rules: &Rules) -> Verdict {
    let mut rules = rules.clone();
    rules
        .ignore
        .extend(REPLAY_IGNORES.iter().map(|rule| IgnoreRule::parse(rule)));
    let rules = &rules;

    let golden = watched(golden, rules);
    let replies = watched(replies, rules);

    // Replies past the golden's end only show the replay ran its settle time.
    for (index, expected) in golden.iter().enumerate() {
        let got = replies
            .get(index)
            .map_or("none", |reply| reply.kind.as_str());
        if expected.kind != got {
            let kind = &expected.kind;
            return Verdict::Diff(format!("order #{}: golden {kind}, got {got}", index + 1));
        }
    }

    let mut occurrences: Vec<(&str, usize)> = Vec::new();
    for (expected, got) in golden.iter().zip(&replies) {
        let kind = expected.kind.as_str();
        let occurrence = match occurrences.iter_mut().find(|(seen, _)| *seen == kind) {
            Some((_, count)) => {
                *count += 1;
                *count
            }
            None => {
                occurrences.push((kind, 1));
                1
            }
        };
        let walk = Walk { kind, rules };
        if let Some(difference) = walk.first_difference(&mut Vec::new(), &expected.body, &got.body)
        {
            return Verdict::Diff(format!("{kind} #{occurrence} {difference}"));
        }
    }

    Verdict::Same
}

fn watched<'a>(stream: &'a [Received], rules: &Rules) -> Vec<&'a Received> {
    let wanted = |kind: &str| {
        if rules.watch.is_empty() {
            !NOISY_KINDS.contains(&kind)
        } else {
            rules.watch.iter().any(|watched| watched == kind)
        }
    };
    stream.iter().filter(|reply| wanted(&reply.kind)).collect()
}

/// Ids, clocks and secrets the server draws afresh on every run.
fn is_volatile(key: &str) -> bool {
    key.ends_with("time")
        || key.ends_with("_ms")
        || key.ends_with("guid")
        || key.ends_with("token")
        || key.ends_with("seed")
        || key.ends_with("sign")
        || key.contains("rand")
        || key.contains("entity_id")
}

struct Walk<'a> {
    kind: &'a str,
    rules: &'a Rules,
}

impl Walk<'_> {
    fn first_difference(
        &self,
        path: &mut Vec<String>,
        expected: &Json,
        got: &Json,
    ) -> Option<String> {
        if self
            .rules
            .ignore
            .iter()
            .any(|rule| rule.covers(self.kind, path))
        {
            return None;
        }

        match (expected, got) {
            (Json::Object(expected), Json::Object(got)) => {
                self.object_difference(path, expected, got)
            }
            (Json::Array(expected), Json::Array(got)) => self.array_difference(path, expected, got),
            _ if expected == got => None,
            _ => Some(describe(path, Some(expected), Some(got))),
        }
    }

    fn object_difference(
        &self,
        path: &mut Vec<String>,
        expected: &Map<String, Json>,
        got: &Map<String, Json>,
    ) -> Option<String> {
        let keys = expected
            .keys()
            .chain(got.keys().filter(|key| !expected.contains_key(*key)));
        for key in keys {
            if is_volatile(key) {
                continue;
            }
            path.push(key.clone());
            let found = match (expected.get(key), got.get(key)) {
                (Some(expected), Some(got)) => self.first_difference(path, expected, got),
                (expected, got) => self.missing(path, expected, got),
            };
            path.pop();
            if found.is_some() {
                return found;
            }
        }

        None
    }

    fn array_difference(
        &self,
        path: &mut Vec<String>,
        expected: &[Json],
        got: &[Json],
    ) -> Option<String> {
        for index in 0..expected.len().max(got.len()) {
            path.push(index.to_string());
            let found = match (expected.get(index), got.get(index)) {
                (Some(expected), Some(got)) => self.first_difference(path, expected, got),
                (expected, got) => self.missing(path, expected, got),
            };
            path.pop();
            if found.is_some() {
                return found;
            }
        }

        None
    }

    fn missing(
        &self,
        path: &[String],
        expected: Option<&Json>,
        got: Option<&Json>,
    ) -> Option<String> {
        if self
            .rules
            .ignore
            .iter()
            .any(|rule| rule.covers(self.kind, path))
        {
            return None;
        }

        Some(describe(path, expected, got))
    }
}

fn describe(path: &[String], expected: Option<&Json>, got: Option<&Json>) -> String {
    let show = |value: Option<&Json>| value.map_or_else(|| "none".to_owned(), Json::to_string);
    format!(
        "{}: golden {}, got {}",
        path.join("."),
        show(expected),
        show(got)
    )
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same => write!(f, "SAME"),
            Self::Diff(first) => write!(f, "DIFF {first}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reply(kind: &str, body: Json) -> Received {
        Received { at_ms: 0, kind: kind.into(), body }
    }

    fn rules(watch: &[&str], ignore: &[&str]) -> Rules {
        Rules {
            watch: watch.iter().map(|kind| (*kind).to_owned()).collect(),
            ignore: ignore.iter().map(|rule| IgnoreRule::parse(rule)).collect(),
        }
    }

    #[test]
    fn identical_streams_are_the_same() {
        let golden = [reply("ReunionBriefInfoRsp", json!({}))];
        assert_eq!(compare(&golden, &golden, &Rules::default()), Verdict::Same);
    }

    #[test]
    fn a_changed_field_is_a_diff_naming_its_kind_occurrence_and_path() {
        let golden = [
            reply("GetShopRsp", json!({"shop": {"shop_type": 1}})),
            reply(
                "GetShopRsp",
                json!({"shop": {"shop_type": 2, "goods": [{"id": 1}, {"id": 2}]}}),
            ),
        ];
        let replies = [
            reply("GetShopRsp", json!({"shop": {"shop_type": 1}})),
            reply(
                "GetShopRsp",
                json!({"shop": {"shop_type": 2, "goods": [{"id": 1}, {"id": 3}]}}),
            ),
        ];
        assert_eq!(
            compare(&golden, &replies, &Rules::default()),
            Verdict::Diff("GetShopRsp #2 shop.goods.1.id: golden 2, got 3".into())
        );
    }

    #[test]
    fn a_missing_field_is_a_diff() {
        let golden = [reply("ReunionBriefInfoRsp", json!({"retcode": 1}))];
        let replies = [reply("ReunionBriefInfoRsp", json!({}))];
        assert_eq!(
            compare(&golden, &replies, &Rules::default()),
            Verdict::Diff("ReunionBriefInfoRsp #1 retcode: golden 1, got none".into())
        );
    }

    #[test]
    fn a_reply_out_of_order_is_a_diff_at_the_first_mismatch() {
        let golden = [
            reply("PlayerDataNotify", json!({})),
            reply("PlayerLoginRsp", json!({})),
        ];
        let replies = [
            reply("PlayerLoginRsp", json!({})),
            reply("PlayerDataNotify", json!({})),
        ];
        assert_eq!(
            compare(&golden, &replies, &Rules::default()),
            Verdict::Diff("order #1: golden PlayerDataNotify, got PlayerLoginRsp".into())
        );
    }

    #[test]
    fn a_missing_reply_is_a_diff() {
        let golden = [
            reply("PlayerDataNotify", json!({})),
            reply("PlayerLoginRsp", json!({})),
        ];
        let replies = [reply("PlayerDataNotify", json!({}))];
        assert_eq!(
            compare(&golden, &replies, &Rules::default()),
            Verdict::Diff("order #2: golden PlayerLoginRsp, got none".into())
        );
    }

    #[test]
    fn replies_past_the_end_of_the_golden_are_not_compared() {
        let golden = [reply("PlayerLoginRsp", json!({}))];
        let replies = [
            reply("PlayerLoginRsp", json!({})),
            reply("ScenePlayerInfoNotify", json!({})),
        ];
        assert_eq!(compare(&golden, &replies, &Rules::default()), Verdict::Same);
    }

    #[test]
    fn a_bare_kind_rule_leaves_only_the_order_of_that_kind() {
        let golden = [reply("PlayerDataNotify", json!({"nick_name": "a"}))];
        let replies = [reply("PlayerDataNotify", json!({"nick_name": "b"}))];
        assert_eq!(
            compare(&golden, &replies, &rules(&[], &["PlayerDataNotify"])),
            Verdict::Same
        );
    }

    #[test]
    fn noisy_pushes_and_unwatched_kinds_are_left_out() {
        let golden = [
            reply("PingRsp", json!({"seq": 1})),
            reply("GetShopRsp", json!({"shop_type": 1})),
            reply("ReunionBriefInfoRsp", json!({})),
        ];
        let replies = [
            reply("ReunionBriefInfoRsp", json!({})),
            reply("GetShopRsp", json!({"shop_type": 9})),
        ];
        assert_eq!(
            compare(&golden, &replies, &rules(&["ReunionBriefInfoRsp"], &[])),
            Verdict::Same
        );
    }

    #[test]
    fn volatile_fields_never_differ() {
        let golden = [reply(
            "GetPlayerTokenRsp",
            json!({"uid": 9, "secret_key_seed": "1", "server_rand_key": "a", "sign": "b", "token": "c", "server_time": "5", "entity_id": 7, "guid": "8"}),
        )];
        let replies = [reply(
            "GetPlayerTokenRsp",
            json!({"uid": 9, "secret_key_seed": "2", "token": "d", "server_time": "6", "entity_id": 70, "guid": "80"}),
        )];
        assert_eq!(compare(&golden, &replies, &Rules::default()), Verdict::Same);
    }

    #[test]
    fn ignore_rules_drop_a_path_in_one_kind_with_wildcards() {
        let golden = [
            reply(
                "PlayerStoreNotify",
                json!({"item_list": [{"count": 1, "id": 5}]}),
            ),
            reply("GetShopRsp", json!({"item_list": [{"count": 1}]})),
        ];
        let replies = [
            reply(
                "PlayerStoreNotify",
                json!({"item_list": [{"count": 2, "id": 5}]}),
            ),
            reply("GetShopRsp", json!({"item_list": [{"count": 2}]})),
        ];
        let ignored = rules(&[], &["PlayerStoreNotify.item_list.*.count"]);
        assert_eq!(
            compare(&golden, &replies, &ignored),
            Verdict::Diff("GetShopRsp #1 item_list.0.count: golden 1, got 2".into())
        );
        let everywhere = rules(&[], &["*.item_list.*.count"]);
        assert_eq!(compare(&golden, &replies, &everywhere), Verdict::Same);
    }

    #[test]
    fn the_key_id_the_replay_never_sends_is_not_a_diff() {
        let golden = [reply("GetPlayerTokenRsp", json!({"uid": 9, "key_id": 5}))];
        let replies = [reply("GetPlayerTokenRsp", json!({"uid": 9}))];
        assert_eq!(compare(&golden, &replies, &Rules::default()), Verdict::Same);
    }
}
