//! The world chat channel's notify, and its enter and leave lines.

use open_shen_ecs::prelude::{WallClock, World};
use open_shen_proto::game::{ChatInfo, PlayerChatNotify, chat_info};
use open_shen_types::Uid;

/// Official `CHANNEL_TEAM`, the channel every player of a world is in.
pub(super) const WORLD_CHANNEL: u32 = 0;

/// Official `ChatInfo.SystemHintType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    EnterWorld,
    LeaveWorld,
}

impl Hint {
    const fn code(self) -> u32 {
        match self {
            Self::EnterWorld => 1,
            Self::LeaveWorld => 2,
        }
    }
}

/// Official `notifyEnterWorldChatChannel` and `notifyLeaveWorldChatChannel` line for `uid`.
pub(super) fn hint(world: &World, uid: Uid, hint: Hint) -> PlayerChatNotify {
    let system_hint = chat_info::SystemHint {
        r#type: hint.code(),
        ..chat_info::SystemHint::default()
    };
    let chat_info = ChatInfo {
        uid: uid.0,
        time: now(world),
        content: Some(chat_info::Content::SystemHint(system_hint)),
        ..ChatInfo::default()
    };
    world_line(chat_info)
}

/// The world clock in the seconds a `ChatInfo.time` carries.
pub(super) fn now(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now().as_secs();
    u32::try_from(now).unwrap_or(u32::MAX)
}

pub(super) fn world_line(chat_info: ChatInfo) -> PlayerChatNotify {
    PlayerChatNotify {
        chat_info: Some(chat_info),
        channel_id: WORLD_CHANNEL,
        ..PlayerChatNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST};

    #[test]
    fn a_hint_is_a_system_line_from_the_player_on_the_world_channel() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        world.insert_resource(WallClock::new(UnixMillis(1_700_000_123_456)));

        let entered = hint(&world, GUEST, Hint::EnterWorld);
        let left = hint(&world, GUEST, Hint::LeaveWorld);

        let line = |code| ChatInfo {
            uid: GUEST.0,
            time: 1_700_000_123,
            content: Some(chat_info::Content::SystemHint(chat_info::SystemHint {
                r#type: code,
                ..chat_info::SystemHint::default()
            })),
            ..ChatInfo::default()
        };
        assert_eq!((entered.channel_id, left.channel_id), (0, 0));
        assert_eq!(entered.chat_info, Some(line(1)));
        assert_eq!(left.chat_info, Some(line(2)));
    }
}
