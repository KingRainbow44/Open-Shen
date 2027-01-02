//! The red points the client has marked as seen.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{MarkSeenRedPointReq, MarkSeenRedPointRsp, SeenRedPointNotify};

/// The 7.3 client numbers 871 red points, which fill 28 words.
const MAX_SEEN_WORDS: usize = 64;

const MAX_VERSION_LEN: usize = 64;

/// Saved: the client's own bits, which the server only keeps.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenRedPoints {
    pub words: Vec<u32>,
    /// The client version that last marked one.
    pub version: String,
}

impl SeenRedPoints {
    fn mark(&mut self, req: MarkSeenRedPointReq) {
        for (index, word) in req.seen_word_map {
            let index = index as usize;
            if index >= MAX_SEEN_WORDS {
                continue;
            }

            if index >= self.words.len() {
                self.words.resize(index + 1, 0);
            }

            self.words[index] = word;
        }

        // A mark alone carries no version.
        if !req.version.is_empty() && req.version.len() <= MAX_VERSION_LEN {
            self.version = req.version;
        }
    }
}

pub(crate) fn on_mark_seen(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MarkSeenRedPointReq,
) -> MarkSeenRedPointRsp {
    world
        .entity_mut(ctx.player)
        .entry::<SeenRedPoints>()
        .or_default()
        .into_mut()
        .mark(req);

    MarkSeenRedPointRsp::default()
}

/// Sent even when empty: the client marks nothing until it has one.
pub(super) fn notify(world: &mut World, player: Entity, recipient: Recipient) {
    let seen = world
        .get::<SeenRedPoints>(player)
        .cloned()
        .unwrap_or_default();

    let notify = SeenRedPointNotify {
        seen_word_list: seen.words,
        version: seen.version,
        ..Default::default()
    };

    send(world, recipient, notify);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::basic::testing::{Harness, NOW};

    fn request(words: &[(u32, u32)], version: &str) -> MarkSeenRedPointReq {
        MarkSeenRedPointReq {
            seen_word_map: words.iter().copied().collect::<BTreeMap<_, _>>(),
            version: version.to_owned(),
            ..Default::default()
        }
    }

    fn login_notify(harness: &mut Harness) -> SeenRedPointNotify {
        harness.sent();
        let player = harness.player;
        crate::basic::notify_all(&mut harness.world, player);

        harness
            .sent()
            .into_iter()
            .find_map(|packet| SeenRedPointNotify::try_from(packet).ok())
            .expect("the login sends the seen red points")
    }

    #[test]
    fn a_first_login_sends_an_empty_list() {
        let notify = login_notify(&mut Harness::spawned());
        assert!(notify.seen_word_list.is_empty());
    }

    #[test]
    fn a_marked_red_point_is_still_seen_after_a_relog() {
        let mut harness = Harness::spawned();
        harness.snapshot();
        let ctx = harness.ctx();
        // Red point 733, one of The Hunt Begins!
        let marked = request(&[(22, 1 << 29)], "");

        let reply = on_mark_seen(&mut harness.world, &ctx, marked);
        assert_eq!(reply.retcode, 0);

        let envelope = harness.snapshot();
        let notify = login_notify(&mut Harness::restored(&envelope, NOW, false));
        assert_eq!(notify.seen_word_list.len(), 23);
        assert_eq!(notify.seen_word_list[22], 1 << 29);
    }

    #[test]
    fn a_word_is_replaced_and_the_others_are_kept() {
        let mut seen = SeenRedPoints::default();
        seen.mark(request(&[(0, 0b11), (1, 7)], ""));
        seen.mark(request(&[(0, 0b01)], ""));
        assert_eq!(seen.words, [0b01, 7]);
    }

    #[test]
    fn a_mark_without_a_version_keeps_the_last_one() {
        let mut seen = SeenRedPoints::default();
        seen.mark(request(&[], "7.3.0"));
        seen.mark(request(&[(0, 1)], ""));
        assert_eq!(seen.version, "7.3.0");
    }

    #[test]
    fn a_forged_word_index_or_version_is_dropped() {
        let mut seen = SeenRedPoints::default();
        let long = "7".repeat(MAX_VERSION_LEN + 1);
        seen.mark(request(&[(MAX_SEEN_WORDS as u32, 1), (u32::MAX, 1)], &long));
        assert_eq!(seen, SeenRedPoints::default());
    }
}
