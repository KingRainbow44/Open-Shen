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
}
