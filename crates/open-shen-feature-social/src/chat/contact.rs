//! The server contact the game's chat commands talk through: its profile, history and answers.

use std::collections::VecDeque;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::chat_info::Content;
use open_shen_proto::game::{ChatInfo, PrivateChatNotify};
use open_shen_types::{AvatarId, Uid, UnixMillis};

/// Below dbgate's `first_uid`, so no player can hold it.
pub const SERVER_CONTACT_UID: Uid = Uid(99);

const HISTORY_LINES: usize = 100;

/// The game installs it only with `[game.console] chat`; without it there is no contact.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactProfile {
    pub nickname: String,
    pub signature: String,
    pub head_avatar_id: AvatarId,
    pub name_card_id: u32,
}

/// Runtime only: the contact's history dies with the session.
#[derive(Component, Debug, Default)]
pub struct ContactChat {
    lines: VecDeque<ChatInfo>,
    next_sequence: u32,
}

/// One line a player sent the contact, executed by the game's console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactMessage {
    pub uid: Uid,
    pub text: String,
}

impl Intent for ContactMessage {}

impl ContactChat {
    /// The last `count` lines, oldest first.
    pub fn last(&self, count: usize) -> Vec<ChatInfo> {
        let skip = self.lines.len().saturating_sub(count);
        self.lines.iter().skip(skip).cloned().collect()
    }

    fn push(&mut self, mut line: ChatInfo) -> ChatInfo {
        self.next_sequence += 1;
        line.sequence = self.next_sequence;
        if self.lines.len() == HISTORY_LINES {
            self.lines.pop_front();
        }

        self.lines.push_back(line.clone());

        line
    }
}

pub fn is_contact(world: &World, uid: Uid) -> bool {
    uid == SERVER_CONTACT_UID && world.contains_resource::<ContactProfile>()
}

/// One line of a command's answer, sent to `player` from the contact and kept in its history.
pub fn reply(world: &mut World, player: Entity, text: &str) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    record(world, player, SERVER_CONTACT_UID, uid, text);
}

/// Keeps a line between `player` and the contact and sends it to `player`, its sender or not.
pub(crate) fn record(world: &mut World, player: Entity, from: Uid, to: Uid, text: &str) {
    let viewer = if from == SERVER_CONTACT_UID { to } else { from };
    let line = ChatInfo {
        uid: from.0,
        to_uid: to.0,
        time: seconds(world.resource::<WallClock>().now()),
        content: Some(Content::Text(text.to_owned())),
        ..ChatInfo::default()
    };

    let mut chat = world.entity_mut(player);
    let line = match chat.get_mut::<ContactChat>() {
        Some(mut chat) => chat.push(line),
        None => {
            let mut fresh = ContactChat::default();
            let line = fresh.push(line);
            chat.insert(fresh);

            line
        }
    };

    let notify = PrivateChatNotify {
        chat_info: Some(line),
        ..PrivateChatNotify::default()
    };

    send(world, Recipient::Player(viewer), notify);
}

pub(crate) fn seconds(now: UnixMillis) -> u32 {
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_proto::Packet;

    use super::*;

    pub(crate) const UID: Uid = Uid(100_000_001);

    pub(crate) fn world_with_player() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.init_resource::<ContactProfile>();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        let player = spawn_player(&mut world, UID).unwrap();

        (world, player)
    }

    /// The chat lines sent so far, in send order.
    pub(crate) fn sent_lines(world: &mut World) -> Vec<(Recipient, ChatInfo)> {
        let sent = world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .filter_map(|sent| match sent.packet {
                Packet::PrivateChatNotify(notify) => Some((sent.to, notify.chat_info?)),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn text(line: &ChatInfo) -> &str {
        match &line.content {
            Some(Content::Text(text)) => text,
            _ => "",
        }
    }

    #[test]
    fn the_contact_uid_is_below_the_first_player_uid() {
        let dbgate = include_str!("../../../../src/open-shen-dbgate/src/config.rs");
        let first_uid = dbgate
            .lines()
            .find_map(|line| line.trim().strip_prefix("first_uid: "))
            .expect("dbgate's default first_uid");
        let first_uid: u32 = first_uid
            .trim_end_matches(',')
            .replace('_', "")
            .parse()
            .unwrap();

        assert!(SERVER_CONTACT_UID.0 < first_uid);
    }

    #[test]
    fn a_reply_comes_from_the_contact_at_the_world_time() {
        let (mut world, player) = world_with_player();

        reply(&mut world, player, "gave 10 x 104003");

        let [(to, line)] = sent_lines(&mut world).try_into().unwrap();
        assert_eq!(to, Recipient::Player(UID));
        assert_eq!((line.uid, line.to_uid), (SERVER_CONTACT_UID.0, UID.0));
        assert_eq!((line.time, line.sequence), (1_795_003_200, 1));
        assert_eq!(text(&line), "gave 10 x 104003");
    }

    #[test]
    fn contact_history_keeps_the_last_100_lines() {
        let (mut world, player) = world_with_player();

        for n in 1..=105 {
            reply(&mut world, player, &n.to_string());
        }

        let chat = world.get::<ContactChat>(player).unwrap();
        let kept = chat.last(usize::MAX);
        assert_eq!(kept.len(), 100);
        assert_eq!((text(&kept[0]), kept[0].sequence), ("6", 6));
        assert_eq!(text(&kept[99]), "105");
        let last_two: Vec<_> = chat.last(2).iter().map(|line| line.sequence).collect();
        assert_eq!(last_two, [104, 105]);
    }
}
