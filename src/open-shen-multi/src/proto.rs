include!(concat!(env!("OUT_DIR"), "/open_shen.multi.rs"));

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_common::proto::{
        CalendarEntryBin, ChatMessageBin, EntryConditionBin, FriendAskBin, FriendBin, ItemCount,
        MailAttachment, MailBin, MailBody, MailImportance, MailTemplate, PlayerBrief,
        ShowAvatarBlobs, chat_message_bin, mail_body,
    };
    use open_shen_protobuf::Message;

    use super::*;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }

    #[test]
    fn mailbox_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x04, 0x10, 0x09, 0x1a, 0x02, 0x0c, 0x0f, 0x20, 0x03, 0x2a, 0x02, 0x08, 0x04,
        ];
        let mail = MailBin {
            id: 4,
            ..MailBin::default()
        };
        let expected = MailboxBin {
            last_id: 4,
            global_cursor: 9,
            globals_above_cursor: vec![12, 15],
            applied_op_seq: 3,
            mails: vec![mail],
            ..MailboxBin::default()
        };

        let bin = MailboxBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn global_mail_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x07, 0x12, 0x15, 0x0a, 0x06, 0x08, 0xe9, 0x07, 0x12, 0x01, 0x61, 0x1a, 0x09,
            0x0a, 0x05, 0x08, 0xc9, 0x01, 0x10, 0x05, 0x10, 0x01, 0x28, 0x02, 0x18, 0xe8, 0x07,
            0x20, 0xd0, 0x0f, 0x28, 0xf4, 0x03, 0x30, 0x01,
        ];
        let template = MailTemplate {
            config_id: 1001,
            arguments: vec!["a".into()],
            ..MailTemplate::default()
        };
        let item = ItemCount {
            item: 201,
            count: 5,
            ..ItemCount::default()
        };
        let attachment = MailAttachment {
            item: Some(item),
            level: 1,
            ..MailAttachment::default()
        };
        let mail = MailBody {
            content: Some(mail_body::Content::Template(template)),
            items: vec![attachment],
            importance: MailImportance::STARRED,
            ..MailBody::default()
        };
        let expected = GlobalMailBin {
            id: 7,
            mail: Some(mail),
            begin_at_ms: 1000,
            end_at_ms: 2000,
            created_before_ms: 500,
            revoked: true,
            ..GlobalMailBin::default()
        };

        let bin = GlobalMailBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn calendar_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x03, 0x12, 0x17, 0x08, 0x01, 0x10, 0x02, 0x20, 0xe8, 0x07, 0x28, 0xd0, 0x0f,
            0x32, 0x06, 0x08, 0x04, 0x12, 0x02, 0x05, 0x06, 0x3a, 0x01, 0xaa, 0x40, 0x02,
        ];
        let condition = EntryConditionBin {
            kind: 4,
            params: vec![5, 6],
            ..EntryConditionBin::default()
        };
        let entry = CalendarEntryBin {
            kind: 1,
            id: 2,
            begin_ms: 1000,
            end_ms: 2000,
            conditions: vec![condition],
            payload: vec![0xaa],
            origin: 2,
            ..CalendarEntryBin::default()
        };
        let expected = CalendarBin {
            revision: 3,
            entries: vec![entry],
            ..CalendarBin::default()
        };

        let bin = CalendarBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn social_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x0a, 0x08, 0x08, 0x09, 0x10, 0xe8, 0x07, 0x1a, 0x01, 0x72, 0x12, 0x05, 0x08, 0x09,
            0x10, 0xe8, 0x07, 0x1a, 0x02, 0x0b, 0x0c, 0x22, 0x01, 0x09,
        ];
        let friend = FriendBin {
            uid: 9,
            since_ms: 1000,
            remark: "r".into(),
            ..FriendBin::default()
        };
        let ask = FriendAskBin {
            uid: 9,
            at_ms: 1000,
            ..FriendAskBin::default()
        };
        let expected = SocialBin {
            friends: vec![friend],
            asks_in: vec![ask],
            blacklist: vec![11, 12],
            chat_peers: vec![9],
            ..SocialBin::default()
        };

        let bin = SocialBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn brief_bin_encoding_matches_the_golden_bytes() {
        let bytes = [0x0a, 0x02, 0x08, 0x07, 0x12, 0x04, 0x0a, 0x02, 0x01, 0x02];
        let brief = PlayerBrief {
            uid: 7,
            ..PlayerBrief::default()
        };
        let show_avatars = ShowAvatarBlobs {
            avatars: vec![vec![1, 2]],
            ..ShowAvatarBlobs::default()
        };
        let expected = BriefBin {
            brief: Some(brief),
            show_avatars: Some(show_avatars),
            ..BriefBin::default()
        };

        let bin = BriefBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn a_brief_bin_from_before_the_show_avatars_decodes_without_them() {
        let bytes = [0x0a, 0x02, 0x08, 0x07];

        let bin = BriefBin::decode(&bytes[..]).unwrap();
        assert_eq!(bin.brief.unwrap().uid, 7);
        assert_eq!(bin.show_avatars, None);
    }

    #[test]
    fn chat_bin_encoding_matches_the_golden_bytes() {
        let bytes = [
            0x08, 0x04, 0x12, 0x0b, 0x08, 0x03, 0x10, 0x07, 0x18, 0xe8, 0x07, 0x22, 0x02, 0x68,
            0x69, 0x18, 0x02, 0x20, 0x03,
        ];
        let message = ChatMessageBin {
            seq: 3,
            from: 7,
            at_ms: 1000,
            body: Some(chat_message_bin::Body::Text("hi".into())),
            ..ChatMessageBin::default()
        };
        let expected = ChatBin {
            last_seq: 4,
            messages: vec![message],
            read_low: 2,
            read_high: 3,
            ..ChatBin::default()
        };

        let bin = ChatBin::decode(&bytes).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn room_bin_encoding_matches_the_golden_bytes() {
        let bin = RoomBin {
            duel_id: 3,
            seed: 1,
            seats: vec![SeatBin {
                uid: 1,
                game: 4,
                ..SeatBin::default()
            }],
            ops: vec![OpBin {
                controller: 1,
                op: vec![0x3A, 0x00],
                ..OpBin::default()
            }],
            server_seq: vec![2, 0],
            rules_fingerprint: 5,
            ..RoomBin::default()
        };
        let golden = [
            0x08, 0x03, 0x38, 0x01, 0x42, 0x04, 0x08, 0x01, 0x10, 0x04, 0x4A, 0x06, 0x08, 0x01,
            0x12, 0x02, 0x3A, 0x00, 0x52, 0x02, 0x02, 0x00, 0x60, 0x05,
        ];

        assert_eq!(bin.encode_to_vec(), golden);
        assert_eq!(RoomBin::decode(&golden[..]).unwrap(), bin);
    }
}
