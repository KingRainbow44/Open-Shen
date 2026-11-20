use std::collections::VecDeque;

use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_types::{Retcode, Uid, UnixMillis};

/// One conversation per pair, stored under the lower uid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ChatKey {
    low: Uid,
    high: Uid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ChatSeq(pub(crate) u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatMessage {
    pub(crate) seq: ChatSeq,
    pub(crate) from: Uid,
    pub(crate) at: UnixMillis,
    pub(crate) body: ChatBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChatBody {
    Text(String),
    Icon(u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Conversation {
    /// 0 until the first message, which takes seq 1.
    pub(crate) last_seq: u32,
    /// Oldest first.
    pub(crate) messages: VecDeque<ChatMessage>,
    pub(crate) read_low: ChatSeq,
    pub(crate) read_high: ChatSeq,
}

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum ChatError {
    #[error("not friends")]
    NotFriend,
    #[error("text refused with {0:?}")]
    Text(Retcode),
}

impl ChatError {
    pub(crate) const fn retcode(self) -> Retcode {
        match self {
            Self::NotFriend => Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND,
            Self::Text(retcode) => retcode,
        }
    }
}

impl ChatKey {
    pub(crate) fn new(a: Uid, b: Uid) -> Self {
        Self {
            low: a.min(b),
            high: a.max(b),
        }
    }

    pub(crate) fn low(self) -> Uid {
        self.low
    }

    pub(crate) fn high(self) -> Uid {
        self.high
    }

    /// The partition that stores the conversation and serves every call on it.
    pub(crate) fn partition(self, map: PartitionMap) -> Partition {
        map.of_uid(self.low)
    }
}

/// The game's own check again, so a line no client could send is never stored.
pub(crate) fn check_body(body: &ChatBody) -> Result<(), ChatError> {
    match body {
        ChatBody::Text(text) => open_shen_common::check_chat_text(text).map_err(ChatError::Text),
        ChatBody::Icon(_) => Ok(()),
    }
}

impl Conversation {
    /// Keeps only the newest `keep` messages.
    pub(crate) fn append(
        &mut self,
        from: Uid,
        body: ChatBody,
        now: UnixMillis,
        keep: usize,
    ) -> &ChatMessage {
        self.last_seq += 1;
        let message = ChatMessage {
            seq: ChatSeq(self.last_seq),
            from,
            at: now,
            body,
        };
        self.messages.push_back(message);
        while self.messages.len() > keep {
            self.messages.pop_front();
        }

        self.messages.back().expect("a message was just appended")
    }

    /// The newest `count` messages below `before` (all of them without it), oldest first.
    pub(crate) fn page(&self, before: Option<ChatSeq>, count: usize) -> Vec<&ChatMessage> {
        let below = self
            .messages
            .iter()
            .filter(|message| before.is_none_or(|bound| message.seq < bound));
        let mut page: Vec<&ChatMessage> = below.rev().take(count).collect();
        page.reverse();

        page
    }

    pub(crate) fn last(&self) -> Option<&ChatMessage> {
        self.messages.back()
    }

    /// Marks everything up to the newest message read for `reader`; false when nothing moved.
    pub(crate) fn mark_read(&mut self, reader: Uid, key: ChatKey) -> bool {
        let newest = ChatSeq(self.last_seq);
        let mark = self.read_mark(reader, key);
        let moved = *mark != newest;
        *mark = newest;

        moved
    }

    /// Messages from the other side newer than `reader`'s read mark.
    pub(crate) fn unread_for(&self, reader: Uid, key: ChatKey) -> u32 {
        let read = if reader == key.low {
            self.read_low
        } else {
            self.read_high
        };
        let unread = self
            .messages
            .iter()
            .filter(|message| message.from != reader && message.seq > read)
            .count();

        u32::try_from(unread).unwrap_or(u32::MAX)
    }

    fn read_mark(&mut self, reader: Uid, key: ChatKey) -> &mut ChatSeq {
        if reader == key.low {
            &mut self.read_low
        } else {
            &mut self.read_high
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;

    const A: Uid = Uid(4);
    const B: Uid = Uid(9);

    fn text(value: &str) -> ChatBody {
        ChatBody::Text(value.into())
    }

    fn seqs(messages: &[&ChatMessage]) -> Vec<u32> {
        messages.iter().map(|message| message.seq.0).collect()
    }

    #[test]
    fn chat_key_orders_the_pair_so_both_sides_share_one_conversation() {
        assert_eq!(ChatKey::new(A, B), ChatKey::new(B, A));
        assert_eq!(
            (ChatKey::new(B, A).low(), ChatKey::new(B, A).high()),
            (A, B)
        );
    }

    #[test]
    fn a_chat_lives_in_the_partition_of_its_lower_uid() {
        let map = PartitionMap::new(NonZeroU16::new(3).unwrap());
        assert_eq!(ChatKey::new(Uid(5), Uid(7)).partition(map), Partition(2));
        assert_eq!(ChatKey::new(Uid(7), Uid(5)).partition(map), Partition(2));
        assert_eq!(ChatKey::new(Uid(9), Uid(10)).partition(map), Partition(0));
    }

    #[test]
    fn conversation_keeps_only_the_newest_history_messages() {
        let mut conversation = Conversation::default();
        for round in 0..5 {
            let at = UnixMillis(round);
            let appended = conversation.append(A, text("hi"), at, 3);
            assert_eq!(appended.seq, ChatSeq(round as u32 + 1));
        }
        assert_eq!(seqs(&conversation.page(None, 10)), [3, 4, 5]);
        assert_eq!(conversation.last().unwrap().seq, ChatSeq(5));
    }

    #[test]
    fn a_page_holds_the_newest_messages_below_its_bound_oldest_first() {
        let mut conversation = Conversation::default();
        for _ in 0..6 {
            conversation.append(A, text("hi"), UnixMillis(1), 100);
        }
        assert_eq!(seqs(&conversation.page(None, 2)), [5, 6]);
        assert_eq!(seqs(&conversation.page(Some(ChatSeq(5)), 3)), [2, 3, 4]);
        assert!(conversation.page(Some(ChatSeq(1)), 3).is_empty());
    }

    #[test]
    fn unread_count_drops_to_zero_after_mark_read() {
        let key = ChatKey::new(A, B);
        let mut conversation = Conversation::default();
        conversation.append(A, text("one"), UnixMillis(1), 100);
        conversation.append(A, text("two"), UnixMillis(2), 100);
        conversation.append(B, ChatBody::Icon(3), UnixMillis(3), 100);
        assert_eq!(conversation.unread_for(B, key), 2);
        assert_eq!(conversation.unread_for(A, key), 1);

        assert!(conversation.mark_read(B, key));
        assert!(!conversation.mark_read(B, key));
        assert_eq!(conversation.unread_for(B, key), 0);
        assert_eq!(conversation.unread_for(A, key), 1);
    }

    #[test]
    fn a_text_is_checked_as_the_game_checks_it_and_an_icon_passes() {
        let refused = |retcode| Err(ChatError::Text(retcode));
        let longest = "é".repeat(open_shen_common::CHAT_TEXT_MAX_CHARS);
        let over = "a".repeat(open_shen_common::CHAT_TEXT_MAX_CHARS + 1);

        assert_eq!(check_body(&text(&longest)), Ok(()));
        assert_eq!(check_body(&ChatBody::Icon(1)), Ok(()));
        let empty = check_body(&text(""));
        assert_eq!(empty, refused(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE));
        let long = check_body(&text(&over));
        assert_eq!(long, refused(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG));
        let tab = check_body(&text("a\tb"));
        assert_eq!(tab, refused(Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED));
        assert_eq!(ChatError::Text(Retcode::FAIL).retcode(), Retcode::FAIL);
    }
}
