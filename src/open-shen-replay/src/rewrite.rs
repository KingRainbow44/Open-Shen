//! Session-bound values in recorded client bodies, swapped for the ones this replay got.

use std::collections::HashMap;

use serde_json::Value as Json;

use crate::recording::Received;

const CLIENT_CLOCK: &str = "client_time";
const UNIX_SECONDS: std::ops::Range<u64> = 1_000_000_000..10_000_000_000;
/// Entity ids carry their type above bit 24, so smaller numbers are counts and config ids.
const ENTITY_ID_FLOOR: u64 = 1 << 24;

/// Learns golden -> replayed values from replies and rewrites outgoing bodies with them.
pub(crate) struct Rewriter {
    golden: HashMap<String, Vec<Json>>,
    seen: HashMap<String, usize>,
    entities: HashMap<u64, u64>,
    scene_tokens: HashMap<u64, u64>,
    clock_shift_secs: i64,
}

impl Rewriter {
    /// `clock_shift_secs` is the replay's start minus the recording's start.
    pub fn new(golden: &[Received], clock_shift_secs: i64) -> Self {
        let mut by_kind: HashMap<String, Vec<Json>> = HashMap::new();
        for reply in golden {
            by_kind
                .entry(reply.kind.clone())
                .or_default()
                .push(reply.body.clone());
        }
        Self {
            golden: by_kind,
            seen: HashMap::new(),
            entities: HashMap::new(),
            scene_tokens: HashMap::new(),
            clock_shift_secs,
        }
    }

    /// Pairs a reply with the golden reply of its kind and occurrence and notes what moved.
    pub fn learn(&mut self, kind: &str, reply: &Json) {
        let occurrence = self.seen.entry(kind.to_owned()).or_default();
        let index = *occurrence;
        *occurrence += 1;
        let Some(golden) = self.golden.get(kind).and_then(|bodies| bodies.get(index)) else {
            return;
        };
        let mut learned = Vec::new();
        pair_values(None, golden, reply, &mut learned);
        for (class, recorded, replayed) in learned {
            let map = match class {
                Class::Entity => &mut self.entities,
                Class::SceneToken => &mut self.scene_tokens,
            };
            map.insert(recorded, replayed);
        }
    }

    pub fn rewrite(&self, body: &mut Json) {
        self.rewrite_value(None, body);
    }

    fn rewrite_value(&self, key: Option<&str>, value: &mut Json) {
        match value {
            Json::Object(object) => {
                for (key, inner) in object.iter_mut() {
                    self.rewrite_value(Some(key), inner);
                }
            }
            Json::Array(items) => {
                for item in items {
                    self.rewrite_value(key, item);
                }
            }
            Json::Number(number) => {
                let Some(recorded) = number.as_u64() else {
                    return;
                };
                if let Some(replayed) = self.replacement(key, recorded) {
                    *value = Json::from(replayed);
                }
            }
            _ => {}
        }
    }

    fn replacement(&self, key: Option<&str>, recorded: u64) -> Option<u64> {
        let class = key.and_then(class_of);
        if class == Some(Class::SceneToken) {
            return self.scene_tokens.get(&recorded).copied();
        }
        if key == Some(CLIENT_CLOCK) && UNIX_SECONDS.contains(&recorded) {
            return recorded.checked_add_signed(self.clock_shift_secs);
        }
        if class == Some(Class::Entity) || recorded >= ENTITY_ID_FLOOR {
            return self.entities.get(&recorded).copied();
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Entity,
    SceneToken,
}

fn class_of(key: &str) -> Option<Class> {
    if key == "enter_scene_token" {
        Some(Class::SceneToken)
    } else if key.contains("entity_id") {
        Some(Class::Entity)
    } else {
        None
    }
}

/// Walks both bodies side by side and lists each session-bound number that moved.
fn pair_values(
    key: Option<&str>,
    golden: &Json,
    reply: &Json,
    learned: &mut Vec<(Class, u64, u64)>,
) {
    match (golden, reply) {
        (Json::Object(golden), Json::Object(reply)) => {
            for (key, inner) in golden {
                if let Some(replayed) = reply.get(key) {
                    pair_values(Some(key), inner, replayed, learned);
                }
            }
        }
        (Json::Array(golden), Json::Array(reply)) => {
            for (inner, replayed) in golden.iter().zip(reply) {
                pair_values(key, inner, replayed, learned);
            }
        }
        (Json::Number(golden), Json::Number(reply)) => {
            let (Some(class), Some(recorded), Some(replayed)) =
                (key.and_then(class_of), golden.as_u64(), reply.as_u64())
            else {
                return;
            };
            if recorded != replayed {
                learned.push((class, recorded, replayed));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn golden(kind: &str, body: Json) -> Received {
        Received {
            at_ms: 0,
            kind: kind.into(),
            body,
        }
    }

    const AVATAR: u64 = 16_777_432;
    const REPLAYED_AVATAR: u64 = 16_777_500;

    #[test]
    fn an_entity_id_the_server_assigned_differently_is_rewritten_wherever_it_appears() {
        let recorded = [golden(
            "SceneEntityAppearNotify",
            json!({"entity_list": [{"entity_id": AVATAR}]}),
        )];
        let mut rewriter = Rewriter::new(&recorded, 0);
        rewriter.learn(
            "SceneEntityAppearNotify",
            &json!({"entity_list": [{"entity_id": REPLAYED_AVATAR}]}),
        );

        let mut body =
            json!({"caster_id": AVATAR, "invokes": [{"entity_id": AVATAR}], "skill_id": 7});
        rewriter.rewrite(&mut body);
        assert_eq!(
            body,
            json!({"caster_id": REPLAYED_AVATAR, "invokes": [{"entity_id": REPLAYED_AVATAR}], "skill_id": 7})
        );
    }

    #[test]
    fn replies_pair_with_the_golden_reply_of_the_same_occurrence() {
        let recorded = [
            golden("PlayerEnterSceneNotify", json!({"enter_scene_token": 100})),
            golden("PlayerEnterSceneNotify", json!({"enter_scene_token": 200})),
        ];
        let mut rewriter = Rewriter::new(&recorded, 0);
        rewriter.learn("PlayerEnterSceneNotify", &json!({"enter_scene_token": 111}));
        rewriter.learn("PlayerEnterSceneNotify", &json!({"enter_scene_token": 222}));

        let mut first = json!({"enter_scene_token": 100});
        let mut second = json!({"enter_scene_token": 200});
        rewriter.rewrite(&mut first);
        rewriter.rewrite(&mut second);
        assert_eq!(
            (first, second),
            (
                json!({"enter_scene_token": 111}),
                json!({"enter_scene_token": 222})
            )
        );
    }

    #[test]
    fn a_scene_token_value_is_not_taken_for_an_entity_elsewhere() {
        let recorded = [golden(
            "PlayerEnterSceneNotify",
            json!({"enter_scene_token": 3170}),
        )];
        let mut rewriter = Rewriter::new(&recorded, 0);
        rewriter.learn("PlayerEnterSceneNotify", &json!({"enter_scene_token": 9}));

        let mut body = json!({"count": 3170});
        rewriter.rewrite(&mut body);
        assert_eq!(body, json!({"count": 3170}));
    }

    #[test]
    fn small_numbers_equal_to_a_learned_entity_stay_put() {
        let recorded = [golden("EntityFightPropNotify", json!({"entity_id": 5}))];
        let mut rewriter = Rewriter::new(&recorded, 0);
        rewriter.learn("EntityFightPropNotify", &json!({"entity_id": 6}));

        let mut body = json!({"entity_id": 5, "count": 5});
        rewriter.rewrite(&mut body);
        assert_eq!(body, json!({"entity_id": 6, "count": 5}));
    }

    #[test]
    fn the_client_clock_moves_by_the_replay_offset() {
        let rewriter = Rewriter::new(&[], 3600);
        let mut body = json!({"client_time": 1_796_326_481u64, "ue_time": 67.4, "fps": 37});
        rewriter.rewrite(&mut body);
        assert_eq!(
            body,
            json!({"client_time": 1_796_330_081u64, "ue_time": 67.4, "fps": 37})
        );
    }

    #[test]
    fn a_reply_with_no_golden_counterpart_teaches_nothing() {
        let mut rewriter = Rewriter::new(&[], 0);
        rewriter.learn(
            "SceneEntityAppearNotify",
            &json!({"entity_id": REPLAYED_AVATAR}),
        );
        let mut body = json!({"entity_id": AVATAR});
        rewriter.rewrite(&mut body);
        assert_eq!(body, json!({"entity_id": AVATAR}));
    }
}
