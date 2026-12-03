use open_shen_proto::game::PacketHead;
use open_shen_proto::{CmdId, Message};
use open_shen_protobuf::encode::{put_bytes, put_varint, varint_len};
use open_shen_protobuf::wire::{WireType, tag};

use crate::session::frame::{FRAME_OVERHEAD, write_frame};

/// The 7.2 client's chunk class (`PFAJAKFPHGJ`) holds the part as `bytes` at 1.
const CHUNK_BYTES_TAG: u32 = tag(1, WireType::LengthDelimited);

/// The plain frames for one message: itself when it fits `max_message_bytes`, else its chunks.
pub(crate) fn plain_frames(
    cmd_id: CmdId,
    head: &PacketHead,
    body: &[u8],
    max_message_bytes: usize,
) -> Vec<Vec<u8>> {
    let mut inner = Vec::new();
    write_frame(cmd_id, &head.encode_to_vec(), body, &mut inner);
    if inner.len() <= max_message_bytes {
        return vec![inner];
    }

    let part_len = part_len(head, inner.len(), max_message_bytes);
    let parts = inner.chunks(part_len);
    let count = u32::try_from(parts.len()).expect("parts are fewer than the frame's bytes");

    let mut frames = Vec::with_capacity(parts.len());
    for (chunk_id, part) in (0..).zip(parts) {
        let chunk_head = PacketHead {
            chunk_id,
            total_chunks_count: count,
            ..head.clone()
        };
        let mut chunk_body = Vec::new();
        put_varint(&mut chunk_body, u64::from(CHUNK_BYTES_TAG));
        put_bytes(&mut chunk_body, part);

        let mut frame = Vec::new();
        write_frame(cmd_id, &chunk_head.encode_to_vec(), &chunk_body, &mut frame);
        frames.push(frame);
    }

    frames
}

/// Room for a part once the largest head and chunk body prefix a part could need are counted.
fn part_len(head: &PacketHead, inner_len: usize, max_message_bytes: usize) -> usize {
    let most_parts = u32::try_from(inner_len).unwrap_or(u32::MAX);
    let largest_head = PacketHead {
        chunk_id: most_parts,
        total_chunks_count: most_parts,
        ..head.clone()
    };
    let body_prefix = varint_len(u64::from(CHUNK_BYTES_TAG)) + varint_len(max_message_bytes as u64);
    let overhead = FRAME_OVERHEAD + largest_head.encoded_len() + body_prefix;

    max_message_bytes.saturating_sub(overhead).max(1)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Message;
    use open_shen_protobuf::Reader;
    use open_shen_protobuf::wire::{WireType, tag};

    use super::*;
    use crate::config::LimitsConfig;
    use crate::session::frame::{Frame, write_frame};

    const CMD: CmdId = CmdId(26605);

    fn head() -> PacketHead {
        PacketHead {
            client_sequence_id: 7,
            sent_ms: 1_700_000_000_000,
            ..Default::default()
        }
    }

    fn inner_frame(head: &PacketHead, body: &[u8]) -> Vec<u8> {
        let mut frame = Vec::new();
        write_frame(CMD, &head.encode_to_vec(), body, &mut frame);
        frame
    }

    struct Part {
        cmd_id: CmdId,
        head: PacketHead,
        bytes: Vec<u8>,
    }

    fn parse_part(message: &[u8]) -> Part {
        let frame = Frame::parse(message, &LimitsConfig::default()).unwrap();
        let head = PacketHead::decode(frame.head).unwrap();

        let mut reader = Reader::new(frame.body);
        let field = reader.read_tag().unwrap();
        assert_eq!(field, tag(1, WireType::LengthDelimited));
        let bytes = reader.read_bytes().unwrap().to_vec();
        assert!(reader.is_empty(), "the chunk class has one field");

        Part {
            cmd_id: frame.cmd_id,
            head,
            bytes,
        }
    }

    #[test]
    fn a_frame_that_fits_goes_out_whole_and_unchanged() {
        let body = [0x08, 0x01];
        let inner = inner_frame(&head(), &body);

        let frames = plain_frames(CMD, &head(), &body, inner.len());

        assert_eq!(frames, [inner]);
    }

    #[test]
    fn a_frame_past_the_limit_splits_into_two_or_more_chunk_frames_within_it() {
        let body = vec![0xAB; 5_000];
        let max = 1_200;

        let frames = plain_frames(CMD, &head(), &body, max);

        assert!(frames.len() >= 2);
        assert!(frames.iter().all(|frame| frame.len() <= max));
    }

    #[test]
    fn one_byte_past_the_limit_still_gives_two_parts() {
        let body = vec![0xAB; 300];
        let max = inner_frame(&head(), &body).len() - 1;

        let frames = plain_frames(CMD, &head(), &body, max);

        assert_eq!(frames.len(), 2);
        assert!(frames.iter().all(|frame| frame.len() <= max));
    }

    #[test]
    fn chunk_ids_run_from_zero_and_every_part_carries_the_count_and_cmd_id() {
        let body = vec![0xAB; 5_000];

        let parts: Vec<Part> = plain_frames(CMD, &head(), &body, 1_200)
            .iter()
            .map(|frame| parse_part(frame))
            .collect();

        let count = u32::try_from(parts.len()).unwrap();
        for (index, part) in (0..).zip(&parts) {
            assert_eq!(part.cmd_id, CMD);
            assert_eq!(part.head.chunk_id, index);
            assert_eq!(part.head.total_chunks_count, count);
            assert_eq!(part.head.decompressed_len, 0);
        }
    }

    #[test]
    fn the_parts_rejoin_into_the_plain_inner_frame() {
        let body: Vec<u8> = (0..=255).cycle().take(5_000).collect();
        let inner = inner_frame(&head(), &body);

        let joined: Vec<u8> = plain_frames(CMD, &head(), &body, 1_200)
            .iter()
            .flat_map(|frame| parse_part(frame).bytes)
            .collect();

        assert_eq!(joined, inner);
        let frame = Frame::parse(&joined, &LimitsConfig::default()).unwrap();
        assert_eq!((frame.cmd_id, frame.body), (CMD, &body[..]));
        assert_eq!(PacketHead::decode(frame.head).unwrap(), head());
    }

    #[test]
    fn a_small_split_matches_its_golden_bytes() {
        // Inner frame: 32 bytes, cmd 26605, no head, body 20 x 0xAA.
        // Part size: 31 - 12 (frame) - 4 (head 0x48 32 0x50 32) - 2 (tag 0x0a, length) = 13.
        let body = [0xAA; 20];

        let frames = plain_frames(CMD, &PacketHead::default(), &body, 31);

        #[rustfmt::skip]
        let first = [
            0x45, 0x67, 0x67, 0xed, 0x00, 0x02, 0x00, 0x00, 0x00, 0x0f,
            0x50, 0x03,
            0x0a, 0x0d,
            0x45, 0x67, 0x67, 0xed, 0x00, 0x00, 0x00, 0x00, 0x00, 0x14, 0xaa, 0xaa, 0xaa,
            0x89, 0xab,
        ];
        #[rustfmt::skip]
        let second = [
            0x45, 0x67, 0x67, 0xed, 0x00, 0x04, 0x00, 0x00, 0x00, 0x0f,
            0x48, 0x01, 0x50, 0x03,
            0x0a, 0x0d,
            0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa,
            0x89, 0xab,
        ];
        #[rustfmt::skip]
        let third = [
            0x45, 0x67, 0x67, 0xed, 0x00, 0x04, 0x00, 0x00, 0x00, 0x08,
            0x48, 0x02, 0x50, 0x03,
            0x0a, 0x06,
            0xaa, 0xaa, 0xaa, 0xaa, 0x89, 0xab,
            0x89, 0xab,
        ];
        assert_eq!(frames, [&first[..], &second[..], &third[..]]);
    }
}
