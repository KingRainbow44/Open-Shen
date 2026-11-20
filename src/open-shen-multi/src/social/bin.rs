use open_shen_common::proto::{ChatMessageBin, FriendAskBin, FriendBin, chat_message_bin};
use open_shen_transport::proto::PeerEditKind;
use open_shen_types::{Uid, UnixMillis};

use super::chat::{ChatBody, ChatMessage, ChatSeq, Conversation};
use super::record::{Friendship, Half, SocialRecord};
use crate::proto::{ChatBin, SocialBin};

impl SocialRecord {
    pub(crate) fn to_bin(&self) -> SocialBin {
        SocialBin {
            friends: self.friend_bins(),
            asks_in: self.ask_bins(),
            blacklist: self.blacklist.iter().map(|uid| uid.0).collect(),
            chat_peers: self.chat_peers.iter().map(|uid| uid.0).collect(),
            ..SocialBin::default()
        }
    }

    pub(crate) fn from_bin(bin: SocialBin) -> Self {
        let friends = bin.friends.into_iter().map(|friend| {
            let friendship = Friendship {
                since: UnixMillis(friend.since_ms),
                remark: friend.remark,
            };
            (Uid(friend.uid), friendship)
        });
        let asks_in = bin
            .asks_in
            .into_iter()
            .map(|ask| (Uid(ask.uid), UnixMillis(ask.at_ms)));

        Self {
            friends: friends.collect(),
            asks_in: asks_in.collect(),
            blacklist: bin.blacklist.into_iter().map(Uid).collect(),
            chat_peers: bin.chat_peers.into_iter().map(Uid).collect(),
        }
    }

    pub(crate) fn friend_bins(&self) -> Vec<FriendBin> {
        let friends = self.friends.iter().map(|(uid, friendship)| FriendBin {
            uid: uid.0,
            since_ms: friendship.since.0,
            remark: friendship.remark.clone(),
            ..FriendBin::default()
        });
        friends.collect()
    }

    pub(crate) fn ask_bins(&self) -> Vec<FriendAskBin> {
        let asks = self.asks_in.iter().map(|(uid, at)| FriendAskBin {
            uid: uid.0,
            at_ms: at.0,
            ..FriendAskBin::default()
        });
        asks.collect()
    }
}

impl ChatMessage {
    pub(crate) fn to_bin(&self) -> ChatMessageBin {
        let body = match &self.body {
            ChatBody::Text(text) => chat_message_bin::Body::Text(text.clone()),
            ChatBody::Icon(icon) => chat_message_bin::Body::Icon(*icon),
        };
        ChatMessageBin {
            seq: self.seq.0,
            from: self.from.0,
            at_ms: self.at.0,
            body: Some(body),
            ..ChatMessageBin::default()
        }
    }

    /// A stored message with no body is dropped; nothing ever writes one.
    pub(crate) fn from_bin(bin: ChatMessageBin) -> Option<Self> {
        let body = match bin.body? {
            chat_message_bin::Body::Text(text) => ChatBody::Text(text),
            chat_message_bin::Body::Icon(icon) => ChatBody::Icon(icon),
        };
        Some(Self {
            seq: ChatSeq(bin.seq),
            from: Uid(bin.from),
            at: UnixMillis(bin.at_ms),
            body,
        })
    }
}

impl Conversation {
    pub(crate) fn to_bin(&self) -> ChatBin {
        ChatBin {
            last_seq: self.last_seq,
            messages: self.messages.iter().map(ChatMessage::to_bin).collect(),
            read_low: self.read_low.0,
            read_high: self.read_high.0,
            ..ChatBin::default()
        }
    }

    pub(crate) fn from_bin(bin: ChatBin) -> Self {
        Self {
            last_seq: bin.last_seq,
            messages: bin
                .messages
                .into_iter()
                .filter_map(ChatMessage::from_bin)
                .collect(),
            read_low: ChatSeq(bin.read_low),
            read_high: ChatSeq(bin.read_high),
        }
    }
}

impl Half {
    /// The wire kind and the time it carries.
    pub(crate) fn to_peer(self) -> (PeerEditKind, UnixMillis) {
        let none = UnixMillis(0);
        match self {
            Self::Ask => (PeerEditKind::ASK, none),
            Self::Asked { at } => (PeerEditKind::ASKED, at),
            Self::Accept { at } => (PeerEditKind::ACCEPT, at),
            Self::Accepted { at } => (PeerEditKind::ACCEPTED, at),
            Self::Reject => (PeerEditKind::REJECT, none),
            Self::Delete => (PeerEditKind::DELETE, none),
            Self::Deleted => (PeerEditKind::DELETED, none),
            Self::Block => (PeerEditKind::BLOCK, none),
            Self::Blocked => (PeerEditKind::BLOCKED, none),
            Self::ChatPeer => (PeerEditKind::CHAT_PEER, none),
        }
    }

    pub(crate) fn from_peer(kind: PeerEditKind, at: UnixMillis) -> Option<Self> {
        let half = match kind {
            PeerEditKind::ASK => Self::Ask,
            PeerEditKind::ASKED => Self::Asked { at },
            PeerEditKind::ACCEPT => Self::Accept { at },
            PeerEditKind::ACCEPTED => Self::Accepted { at },
            PeerEditKind::REJECT => Self::Reject,
            PeerEditKind::DELETE => Self::Delete,
            PeerEditKind::DELETED => Self::Deleted,
            PeerEditKind::BLOCK => Self::Block,
            PeerEditKind::BLOCKED => Self::Blocked,
            PeerEditKind::CHAT_PEER => Self::ChatPeer,
            PeerEditKind(_) => return None,
        };
        Some(half)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::chat::ChatKey;

    #[test]
    fn a_social_record_round_trips_through_its_bin() {
        let mut record = SocialRecord::default();
        let friendship = Friendship {
            since: UnixMillis(5),
            remark: "r".into(),
        };
        record.friends.insert(Uid(2), friendship);
        record.asks_in.insert(Uid(3), UnixMillis(6));
        record.blacklist.insert(Uid(4));
        record.chat_peers.insert(Uid(2));

        let bin = record.to_bin();
        assert_eq!(bin.friends, record.friend_bins());
        assert_eq!(bin.asks_in, record.ask_bins());
        assert_eq!(SocialRecord::from_bin(bin), record);
    }

    #[test]
    fn a_conversation_round_trips_through_its_bin() {
        let key = ChatKey::new(Uid(1), Uid(2));
        let mut conversation = Conversation::default();
        conversation.append(Uid(1), ChatBody::Text("hi".into()), UnixMillis(7), 100);
        conversation.append(Uid(2), ChatBody::Icon(3), UnixMillis(8), 100);
        conversation.mark_read(Uid(2), key);

        let bin = conversation.to_bin();
        assert_eq!((bin.last_seq, bin.read_low, bin.read_high), (2, 0, 2));
        assert_eq!(Conversation::from_bin(bin), conversation);
        assert_eq!(conversation.last().unwrap().seq, ChatSeq(2));
    }

    #[test]
    fn every_half_round_trips_through_its_peer_kind() {
        let at = UnixMillis(9);
        let halves = [
            Half::Ask,
            Half::Asked { at },
            Half::Accept { at },
            Half::Accepted { at },
            Half::Reject,
            Half::Delete,
            Half::Deleted,
            Half::Block,
            Half::Blocked,
            Half::ChatPeer,
        ];
        for half in halves {
            let (kind, at) = half.to_peer();
            assert_eq!(Half::from_peer(kind, at), Some(half));
        }
        assert_eq!(Half::from_peer(PeerEditKind::NONE, at), None);
    }
}
