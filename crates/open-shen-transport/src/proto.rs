include!(concat!(env!("OUT_DIR"), "/open_shen.transport.rs"));

#[cfg(test)]
mod tests {
    use open_shen_common::proto::{
        ItemCount, MailAttachment, MailBody, MailImportance, MailText, mail_body,
    };
    use open_shen_protobuf::Message;

    use super::*;

    #[test]
    fn a_send_mail_op_encoding_matches_the_golden_bytes() {
        let item = ItemCount {
            item: 201,
            count: 2,
            ..ItemCount::default()
        };
        let attachment = MailAttachment {
            item: Some(item),
            ..MailAttachment::default()
        };
        let text = MailText {
            title: "Hi".to_owned(),
            ..MailText::default()
        };
        let mail = MailBody {
            content: Some(mail_body::Content::Text(text)),
            items: vec![attachment],
            expire_days: 7,
            importance: MailImportance::STARRED,
            ..MailBody::default()
        };
        let send = SendMail {
            mail: Some(mail),
            ..SendMail::default()
        };
        let op = OfflineOp {
            op: Some(offline_op::Op::SendMail(send)),
            ..OfflineOp::default()
        };
        let golden = [
            0x22, 0x15, 0x0A, 0x13, 0x12, 0x04, 0x0A, 0x02, b'H', b'i', 0x1A, 0x07, 0x0A, 0x05,
            0x08, 0xC9, 0x01, 0x10, 0x02, 0x20, 0x07, 0x28, 0x02,
        ];

        assert_eq!(op.encode_to_vec(), golden);
        assert_eq!(OfflineOp::decode(&golden[..]).unwrap(), op);
    }

    fn mp_status_version() -> MpStatusVersion {
        MpStatusVersion {
            login_epoch: 7,
            sequence: 2,
            ..MpStatusVersion::default()
        }
    }

    #[test]
    fn an_mp_status_version_encoding_matches_the_golden_bytes() {
        let golden = [
            0x09, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x02,
        ];

        assert_eq!(mp_status_version().encode_to_vec(), golden);
        assert_eq!(
            MpStatusVersion::decode(&golden[..]).unwrap(),
            mp_status_version()
        );
    }

    #[test]
    fn a_versioned_mp_status_update_encoding_matches_the_golden_bytes() {
        let listing = MpListingBin {
            uid: 5,
            ..MpListingBin::default()
        };
        let update = UpdateMpStatusNotify {
            listing: Some(listing),
            version: Some(mp_status_version()),
            ..UpdateMpStatusNotify::default()
        };
        let golden = [
            0x0A, 0x02, 0x08, 0x05, 0x12, 0x0B, 0x09, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x10, 0x02,
        ];

        assert_eq!(update.encode_to_vec(), golden);
        assert_eq!(UpdateMpStatusNotify::decode(&golden[..]).unwrap(), update);
    }

    #[test]
    fn a_versioned_mp_status_remove_encoding_matches_the_golden_bytes() {
        let remove = RemoveMpStatusNotify {
            uid: 5,
            version: Some(mp_status_version()),
            ..RemoveMpStatusNotify::default()
        };
        let golden = [
            0x08, 0x05, 0x12, 0x0B, 0x09, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
            0x02,
        ];

        assert_eq!(remove.encode_to_vec(), golden);
        assert_eq!(RemoveMpStatusNotify::decode(&golden[..]).unwrap(), remove);
    }

    fn payload(kind: u32, body: &[u8]) -> GamePayload {
        GamePayload {
            kind,
            body: body.to_vec(),
            ..GamePayload::default()
        }
    }

    #[test]
    fn a_gcg_push_encoding_matches_the_golden_bytes() {
        let answer = GcgOperationAnswer {
            op_seq: 2,
            ..GcgOperationAnswer::default()
        };
        let push = GcgPushNotify {
            uid: 7,
            duel_id: 3,
            packets: vec![payload(596, &[0x10, 0x01])],
            answer: Some(answer),
            ..GcgPushNotify::default()
        };
        let golden = [
            0x08, 0x07, 0x10, 0x03, 0x1A, 0x07, 0x08, 0xD4, 0x04, 0x12, 0x02, 0x10, 0x01, 0x22,
            0x02, 0x08, 0x02,
        ];

        assert_eq!(push.encode_to_vec(), golden);
        assert_eq!(GcgPushNotify::decode(&golden[..]).unwrap(), push);
    }

    #[test]
    fn gcg_operate_ask_and_create_encodings_match_their_golden_bytes() {
        let operate = GcgOperateNotify {
            duel_id: 1,
            verify_code: 9,
            uid: 7,
            request: Some(payload(597, &[])),
            ..GcgOperateNotify::default()
        };
        let ask = GcgAskDuelRsp {
            duel: Some(payload(561, &[])),
            ..GcgAskDuelRsp::default()
        };
        let create = CreateGcgDuelRsp {
            duel_id: 1,
            verify_code: 9,
            brief: Some(payload(581, &[0x10, 0x01])),
            ..CreateGcgDuelRsp::default()
        };
        let operate_golden = [
            0x08, 0x01, 0x10, 0x09, 0x18, 0x07, 0x22, 0x03, 0x08, 0xD5, 0x04,
        ];
        let ask_golden = [0x12, 0x03, 0x08, 0xB1, 0x04];
        let create_golden = [
            0x10, 0x01, 0x18, 0x09, 0x22, 0x07, 0x08, 0xC5, 0x04, 0x12, 0x02, 0x10, 0x01,
        ];

        assert_eq!(operate.encode_to_vec(), operate_golden);
        assert_eq!(
            GcgOperateNotify::decode(&operate_golden[..]).unwrap(),
            operate
        );
        assert_eq!(ask.encode_to_vec(), ask_golden);
        assert_eq!(GcgAskDuelRsp::decode(&ask_golden[..]).unwrap(), ask);
        assert_eq!(create.encode_to_vec(), create_golden);
        assert_eq!(
            CreateGcgDuelRsp::decode(&create_golden[..]).unwrap(),
            create
        );
    }

    #[test]
    fn gcg_pick_call_and_ended_push_encodings_match_their_golden_bytes() {
        let call = GcgPickCallReq {
            draft_id: 3,
            uid: 7,
            action: GcgPickAction::CONFIRM,
            list: vec![11, 12],
            ..GcgPickCallReq::default()
        };
        let reply = GcgPickCallRsp {
            list: vec![11],
            ..GcgPickCallRsp::default()
        };
        let ended = GcgPushNotify {
            uid: 7,
            pick_ended: true,
            ..GcgPushNotify::default()
        };
        let call_golden = [0x08, 0x03, 0x10, 0x07, 0x18, 0x02, 0x22, 0x02, 0x0B, 0x0C];
        let reply_golden = [0x12, 0x01, 0x0B];
        let ended_golden = [0x08, 0x07, 0x28, 0x01];

        assert_eq!(call.encode_to_vec(), call_golden);
        assert_eq!(GcgPickCallReq::decode(&call_golden[..]).unwrap(), call);
        assert_eq!(reply.encode_to_vec(), reply_golden);
        assert_eq!(GcgPickCallRsp::decode(&reply_golden[..]).unwrap(), reply);
        assert_eq!(ended.encode_to_vec(), ended_golden);
        assert_eq!(GcgPushNotify::decode(&ended_golden[..]).unwrap(), ended);
    }

    #[test]
    fn a_gcg_settle_op_encoding_matches_the_golden_bytes() {
        let stats = GcgDuelStats {
            damage_taken: 3,
            ..GcgDuelStats::default()
        };
        let settle = GcgSettle {
            duel_id: 1,
            is_win: true,
            end_reason: 1,
            stats: Some(stats),
            ..GcgSettle::default()
        };
        let op = OfflineOp {
            op: Some(offline_op::Op::GcgSettle(settle)),
            ..OfflineOp::default()
        };
        let golden = [
            0x12, 0x0A, 0x08, 0x01, 0x28, 0x01, 0x30, 0x01, 0x4A, 0x02, 0x18, 0x03,
        ];

        assert_eq!(op.encode_to_vec(), golden);
        assert_eq!(OfflineOp::decode(&golden[..]).unwrap(), op);
    }
}
