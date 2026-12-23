//! Internal protobuf shapes and small rules several crates share, package `open_shen.common`.

pub mod proto;

use open_shen_types::{ItemCount, Retcode, Vec3};

/// Mail limits on a `MailText`.
///
/// Multi refuses a mail past them.
pub const MAIL_TITLE_MAX_BYTES: usize = 300;
pub const MAIL_CONTENT_MAX_BYTES: usize = 3000;
pub const MAIL_SENDER_MAX_BYTES: usize = 60;

/// Longest private chat line, slot 1 of the 7.2 `CONST_VALUE_MP_CHAT_PARAM` row.
pub const CHAT_TEXT_MAX_CHARS: usize = 80;

/// Refuses an empty or unsupported private chat line, as the game and multi both check it.
pub fn check_chat_text(text: &str) -> Result<(), Retcode> {
    if text.is_empty() {
        return Err(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
    }

    check_utf8_len(text, CHAT_TEXT_MAX_CHARS).map_err(|refusal| match refusal {
        Utf8Refusal::Unsupported => Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED,
        Utf8Refusal::TooLong => Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG,
    })
}

/// Each caller maps the refusal to its own retcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Utf8Refusal {
    /// A control character or a four byte one (an emoji).
    Unsupported,
    TooLong,
}

/// Whichever refusal comes first in `text` wins.
pub fn check_utf8_len(text: &str, max_chars: usize) -> Result<(), Utf8Refusal> {
    for (count, character) in text.chars().enumerate() {
        if character <= '\u{1f}' || character.len_utf8() > 3 {
            return Err(Utf8Refusal::Unsupported);
        }
        if count == max_chars {
            return Err(Utf8Refusal::TooLong);
        }
    }

    Ok(())
}

/// Minimum gap between two lines, slot 2 of the 7.2 `CONST_VALUE_MP_CHAT_PARAM` row.
pub const CHAT_INTERVAL_SECS: u32 = 1;
/// Flood check window, slot 3 of the same row.
pub const CHAT_CHECK_WINDOW_SECS: u32 = 8;
/// Lines allowed in the window, one more starts the cooldown. Slot 4 of the same row.
pub const CHAT_CHECK_COUNT: u32 = 8;
/// Cooldown length, slot 5 of the same row.
pub const CHAT_COOLDOWN_SECS: u32 = 60;

/// The per-player chat flood check, kept apart for each channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatPace {
    last_secs: u32,
    window_start_secs: u32,
    count: u32,
    cooldown_start_secs: u32,
}

impl ChatPace {
    pub fn admits(&self, now: u32) -> Result<(), Retcode> {
        if self.last_secs != 0 && now < self.last_secs.saturating_add(CHAT_INTERVAL_SECS) {
            return Err(Retcode::CHAT_FREQUENTLY);
        }

        let cooldown_end = self.cooldown_start_secs.saturating_add(CHAT_COOLDOWN_SECS);
        if self.cooldown_start_secs != 0 && now < cooldown_end {
            return Err(Retcode::CHAT_CD);
        }

        Ok(())
    }

    /// Counts a line sent at `now`.
    ///
    /// `Some` is the end of the cooldown it starts.
    pub fn record(&mut self, now: u32) -> Option<u32> {
        self.last_secs = now;
        self.count += 1;

        if self.window_start_secs == 0 {
            self.window_start_secs = now;
        }

        if now
            > self
                .window_start_secs
                .saturating_add(CHAT_CHECK_WINDOW_SECS)
        {
            self.count = 1;
            self.window_start_secs = now;
            return None;
        }

        if self.count <= CHAT_CHECK_COUNT {
            return None;
        }

        self.cooldown_start_secs = now;
        self.count = 0;
        self.window_start_secs = 0;

        Some(now.saturating_add(CHAT_COOLDOWN_SECS))
    }

    /// Follows a backward admin `time shift`, so no stamp is left in the future.
    pub fn rewind(&mut self, back_secs: u32) {
        for stamp in [
            &mut self.last_secs,
            &mut self.window_start_secs,
            &mut self.cooldown_start_secs,
        ] {
            *stamp = stamp.saturating_sub(back_secs);
        }
    }
}

/// `BriefStat` kind of the showcase's avatar details: 1 shown, 0 hidden.
pub const SHOW_AVATAR_DETAILS: u32 = 1;

/// `BriefStat` kinds of the latest Stygian Onslaught season's record a friend's profile shows.
pub const LEY_LINE_DIFFICULTY: u32 = 2;
pub const LEY_LINE_BEST_TIME_S: u32 = 3;
pub const LEY_LINE_SCHEDULE_ID: u32 = 4;

/// `BriefStat` kind of the showcase's constellation counts: 1 shown, 0 hidden.
pub const SHOW_CONSTELLATIONS: u32 = 5;

/// `BriefStat` kinds of the lifetime and Spiral Abyss figures a friend's profile shows.
pub const FINISHED_ACHIEVEMENTS: u32 = 6;
pub const TOWER_FLOOR: u32 = 7;
pub const TOWER_LEVEL: u32 = 8;
pub const TOWER_STARS: u32 = 9;
pub const MAX_FRIENDSHIP_AVATARS: u32 = 10;

/// The figure of a kind, 0 when the brief carries none.
pub fn brief_stat(brief: &proto::PlayerBrief, kind: u32) -> u32 {
    let found = brief.stats.iter().find(|stat| stat.kind == kind);

    found.map_or(0, |stat| stat.value)
}

pub fn shows_avatar_details(brief: &proto::PlayerBrief) -> bool {
    brief_stat(brief, SHOW_AVATAR_DETAILS) != 0
}

impl From<Vec3> for proto::VecBin {
    fn from(value: Vec3) -> Self {
        Self {
            x: value.x,
            y: value.y,
            z: value.z,
            ..Self::default()
        }
    }
}

impl From<proto::VecBin> for Vec3 {
    fn from(value: proto::VecBin) -> Self {
        Self::new(value.x, value.y, value.z)
    }
}

impl From<ItemCount> for proto::ItemCount {
    fn from(value: ItemCount) -> Self {
        Self {
            item: value.item.into(),
            count: value.count,
            ..Self::default()
        }
    }
}

impl From<proto::ItemCount> for ItemCount {
    fn from(value: proto::ItemCount) -> Self {
        Self { item: value.item.into(), count: value.count }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_protobuf::Message;
    use open_shen_types::ItemId;

    use super::*;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, proto::SCHEMA_LOCK);
    }

    #[test]
    fn a_chat_line_counts_characters_up_to_the_cap() {
        let longest = "é".repeat(CHAT_TEXT_MAX_CHARS);
        let over = "a".repeat(CHAT_TEXT_MAX_CHARS + 1);

        assert_eq!(check_chat_text(&longest), Ok(()));
        assert_eq!(check_chat_text("hi \u{7f} 你好"), Ok(()));
        assert_eq!(
            check_chat_text(&over),
            Err(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG)
        );
        assert_eq!(
            check_chat_text(""),
            Err(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE)
        );
    }

    #[test]
    fn control_and_four_byte_characters_are_not_supported() {
        let unsupported = Err(Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED);

        assert_eq!(check_chat_text("a\nb"), unsupported);
        assert_eq!(check_chat_text("\u{1f}"), unsupported);
        assert_eq!(check_chat_text("smile \u{1f600}"), unsupported);
    }

    #[test]
    fn utf8_len_refuses_whichever_comes_first() {
        let too_long = Err(Utf8Refusal::TooLong);
        let unsupported = Err(Utf8Refusal::Unsupported);

        assert_eq!(check_utf8_len("abc", 3), Ok(()));
        assert_eq!(check_utf8_len("abcd\u{1f600}", 3), too_long);
        assert_eq!(check_utf8_len("a\u{1f600}bcd", 3), unsupported);
        assert_eq!(check_utf8_len("a\tb", 3), unsupported);
    }

    #[test]
    fn the_count_restarts_once_the_window_has_passed() {
        let mut pace = ChatPace::default();

        for second in 1000..1008 {
            assert_eq!(pace.record(second), None);
        }

        assert_eq!(pace.record(1009), None);
        for second in 1010..1017 {
            assert_eq!(pace.record(second), None);
        }

        assert_eq!(pace.record(1017), Some(1077));
        assert_eq!(pace.admits(1076), Err(Retcode::CHAT_CD));
        assert_eq!(pace.admits(1077), Ok(()));
    }

    #[test]
    fn a_rewind_moves_the_interval_and_the_cooldown_back_with_the_clock() {
        let mut cooled = ChatPace::default();
        for second in 10_000..10_009 {
            cooled.record(second);
        }

        let mut spoken = ChatPace::default();
        spoken.record(10_000);

        cooled.rewind(3600);
        spoken.rewind(3600);

        assert_eq!(cooled.admits(6467), Err(Retcode::CHAT_CD));
        assert_eq!(cooled.admits(6468), Ok(()));
        assert_eq!(spoken.admits(6400), Err(Retcode::CHAT_FREQUENTLY));
        assert_eq!(spoken.admits(6401), Ok(()));
    }

    #[test]
    fn vec_bin_converts_to_and_from_vec3() {
        let position = Vec3::new(1.5, -200.25, 3.0);
        let bin = proto::VecBin::from(position);
        assert_eq!((bin.x, bin.y, bin.z), (1.5, -200.25, 3.0));
        assert_eq!(Vec3::from(bin), position);
    }

    #[test]
    fn vec_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x0d, 0x00, 0x00, 0x80, 0x3f, 0x15, 0x00, 0x00, 0x00, 0x40, 0x1d, 0x00, 0x00, 0x40,
            0xc0,
        ];
        let bin = proto::VecBin::decode(&bytes).unwrap();
        assert_eq!(Vec3::from(bin.clone()), Vec3::new(1.0, 2.0, -3.0));
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn count_bin_encoding_matches_the_golden_bytes() {
        let bytes = [0x08, 0xe9, 0x07, 0x10, 0x05];
        let bin = proto::CountBin::decode(&bytes).unwrap();
        assert_eq!((bin.key, bin.value), (1001, 5));
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn item_count_converts_to_and_from_the_types_item_count() {
        let stack = ItemCount { item: ItemId(104_003), count: 7 };
        let bin = proto::ItemCount::from(stack);
        assert_eq!((bin.item, bin.count), (104_003, 7));
        assert_eq!(ItemCount::from(bin), stack);
    }

    #[test]
    fn item_count_encoding_matches_the_golden_bytes() {
        let bytes = [0x08, 0xe9, 0x07, 0x10, 0x05];
        let bin = proto::ItemCount::decode(&bytes).unwrap();
        let stack = ItemCount { item: ItemId(1001), count: 5 };
        assert_eq!(ItemCount::from(bin.clone()), stack);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn mail_body_encoding_matches_the_golden_bytes() {
        let tail = [
            0x1a, 0x0b, 0x0a, 0x05, 0x08, 0xc9, 0x01, 0x10, 0x05, 0x10, 0x01, 0x18, 0x02, 0x20,
            0x07, 0x28, 0x02,
        ];
        let template = proto::MailTemplate {
            config_id: 1001,
            arguments: vec!["a".into()],
            ..proto::MailTemplate::default()
        };

        let text = proto::MailText {
            title: "t".into(),
            content: "c".into(),
            sender: "s".into(),
            ..proto::MailText::default()
        };

        let cases = [
            (
                vec![0x0a, 0x06, 0x08, 0xe9, 0x07, 0x12, 0x01, 0x61],
                proto::mail_body::Content::Template(template),
            ),
            (
                vec![
                    0x12, 0x09, 0x0a, 0x01, 0x74, 0x12, 0x01, 0x63, 0x1a, 0x01, 0x73,
                ],
                proto::mail_body::Content::Text(text),
            ),
        ];

        for (head, content) in cases {
            let bytes = [head, tail.to_vec()].concat();
            let item = proto::ItemCount { item: 201, count: 5, ..proto::ItemCount::default() };
            let attachment = proto::MailAttachment {
                item: Some(item),
                level: 1,
                promote_level: 2,
                ..proto::MailAttachment::default()
            };

            let expected = proto::MailBody {
                content: Some(content),
                items: vec![attachment],
                expire_days: 7,
                importance: proto::MailImportance::STARRED,
                ..proto::MailBody::default()
            };

            let bin = proto::MailBody::decode(&bytes).unwrap();
            assert_eq!(bin, expected);
            assert_eq!(bin.encode_to_vec(), bytes);
        }
    }

    #[test]
    fn mail_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x03, 0x12, 0x07, 0x12, 0x03, 0x0a, 0x01, 0x74, 0x28, 0x02, 0x18, 0xe8, 0x07,
            0x20, 0xd0, 0x0f, 0x28, 0x01, 0x30, 0x02, 0x39, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x40, 0x01, 0x48, 0x02, 0x50, 0x07,
        ];
        let text = proto::MailText { title: "t".into(), ..proto::MailText::default() };
        let body = proto::MailBody {
            content: Some(proto::mail_body::Content::Text(text)),
            importance: proto::MailImportance::STARRED,
            ..proto::MailBody::default()
        };

        let expected = proto::MailBin {
            id: 3,
            body: Some(body),
            sent_at_ms: 1000,
            expire_at_ms: 2000,
            read: true,
            attachment: proto::MailAttachmentState::CLAIMING,
            claim_request: 9,
            collect_state: 1,
            source: proto::MailSource::GLOBAL,
            global_id: 7,
            ..proto::MailBin::default()
        };

        let bin = proto::MailBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn calendar_entry_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x01, 0x10, 0x02, 0x18, 0x03, 0x20, 0xe8, 0x07, 0x28, 0xd0, 0x0f, 0x32, 0x06,
            0x08, 0x04, 0x12, 0x02, 0x05, 0x06, 0x3a, 0x01, 0xaa, 0x40, 0x02,
        ];
        let condition = proto::EntryConditionBin {
            kind: 4,
            params: vec![5, 6],
            ..proto::EntryConditionBin::default()
        };

        let expected = proto::CalendarEntryBin {
            kind: 1,
            id: 2,
            ref_id: 3,
            begin_ms: 1000,
            end_ms: 2000,
            conditions: vec![condition],
            payload: vec![0xaa],
            origin: 2,
            ..proto::CalendarEntryBin::default()
        };

        let bin = proto::CalendarEntryBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn blueprint_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x07, 0x10, 0x03, 0x18, 0xd1, 0x0f, 0x22, 0x02, 0x01, 0x02, 0x28, 0xe8, 0x07,
            0x30, 0x02, 0x38, 0x01,
        ];
        let expected = proto::BlueprintBin {
            owner_uid: 7,
            module_id: 3,
            scene_id: 2001,
            arrangement: vec![0x01, 0x02],
            published_at_ms: 1000,
            block_id: 2,
            deny_copy: true,
            ..proto::BlueprintBin::default()
        };

        let bin = proto::BlueprintBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn player_brief_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x07, 0x12, 0x01, 0x61, 0x18, 0x3c, 0x20, 0x08, 0x2a, 0x01, 0x73, 0x30, 0x02,
            0x38, 0x03, 0x40, 0x04, 0x4a, 0x06, 0x08, 0x01, 0x10, 0x5a, 0x18, 0x05, 0x52, 0x01,
            0x06, 0x58, 0x05, 0x60, 0x09, 0x68, 0xe8, 0x07, 0x70, 0x02, 0x7a, 0x04, 0x08, 0x01,
            0x10, 0x1e, 0x80, 0x01, 0x01,
        ];
        let avatar = proto::ShowAvatar {
            avatar_id: 1,
            level: 90,
            costume_id: 5,
            ..proto::ShowAvatar::default()
        };

        let stat = proto::BriefStat { kind: 1, value: 30, ..proto::BriefStat::default() };
        let expected = proto::PlayerBrief {
            uid: 7,
            nickname: "a".into(),
            level: 60,
            world_level: 8,
            signature: "s".into(),
            name_card_id: 2,
            head_avatar_id: 3,
            head_costume_id: 4,
            show_avatars: vec![avatar],
            show_name_cards: vec![6],
            birthday_month: 5,
            birthday_day: 9,
            last_active_ms: 1000,
            mp_setting: 2,
            stats: vec![stat],
            mp_available: true,
            ..proto::PlayerBrief::default()
        };

        let bin = proto::PlayerBrief::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn friend_and_ask_bin_encodings_match_the_golden_bytes() {
        let friend_bytes = [0x08, 0x09, 0x10, 0xe8, 0x07, 0x1a, 0x01, 0x72];
        let friend = proto::FriendBin {
            uid: 9,
            since_ms: 1000,
            remark: "r".into(),
            ..proto::FriendBin::default()
        };

        assert_eq!(proto::FriendBin::decode(&friend_bytes).unwrap(), friend);
        assert_eq!(friend.encode_to_vec(), friend_bytes);

        let ask_bytes = [0x08, 0x09, 0x10, 0xe8, 0x07];
        let ask = proto::FriendAskBin {
            uid: 9,
            at_ms: 1000,
            ..proto::FriendAskBin::default()
        };

        assert_eq!(proto::FriendAskBin::decode(&ask_bytes).unwrap(), ask);
        assert_eq!(ask.encode_to_vec(), ask_bytes);
    }

    #[test]
    fn chat_message_bin_encoding_matches_the_golden_bytes() {
        let text_bytes = [
            0x08, 0x03, 0x10, 0x07, 0x18, 0xe8, 0x07, 0x22, 0x02, 0x68, 0x69,
        ];
        let icon_bytes = [0x08, 0x04, 0x10, 0x09, 0x18, 0xd0, 0x0f, 0x28, 0x06];
        let text = proto::ChatMessageBin {
            seq: 3,
            from: 7,
            at_ms: 1000,
            body: Some(proto::chat_message_bin::Body::Text("hi".into())),
            ..proto::ChatMessageBin::default()
        };

        let icon = proto::ChatMessageBin {
            seq: 4,
            from: 9,
            at_ms: 2000,
            body: Some(proto::chat_message_bin::Body::Icon(6)),
            ..proto::ChatMessageBin::default()
        };

        for (bytes, expected) in [(&text_bytes[..], text), (&icon_bytes[..], icon)] {
            let bin = proto::ChatMessageBin::decode(bytes).unwrap();
            assert_eq!(bin, expected);
            assert_eq!(bin.encode_to_vec(), bytes);
        }
    }
}
