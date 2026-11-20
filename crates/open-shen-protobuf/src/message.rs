use crate::decode::Reader;
use crate::error::DecodeError;
use crate::json;
use crate::reflect::{DescriptorSet, DynamicMessage};

/// A message with one canonical numbering: internal, shared client and base client messages.
pub trait Message: Default {
    fn encode(&self, out: &mut Vec<u8>);
    fn encoded_len(&self) -> usize;
    fn merge(&mut self, reader: &mut Reader<'_>) -> Result<(), DecodeError>;
    /// The canonical numbering's descriptor set and this message's index in it.
    fn descriptor() -> (&'static DescriptorSet, u32);
    fn to_dynamic(&self) -> DynamicMessage;
    /// Values of the wrong kind for a field are skipped; generated decoders never produce them.
    fn from_dynamic(dynamic: DynamicMessage) -> Self;

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut message = Self::default();
        message.merge(&mut Reader::new(bytes))?;
        Ok(message)
    }

    fn encode_to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.encode(&mut out);
        out
    }

    fn to_json(&self) -> String {
        let (set, index) = Self::descriptor();
        let mut out = String::new();
        json::write_json(set, index, &self.to_dynamic(), &mut out);
        out
    }
}

/// A client packet's command id under one client version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CmdId(pub u16);

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use crate::encode::{put_varint, varint_len};
    use crate::reflect::{FieldDescriptor, FieldKind, FieldRule, MessageDescriptor, Value};
    use crate::unknown::UnknownFields;

    static PING_FIELDS: [FieldDescriptor; 1] = [FieldDescriptor {
        name: Cow::Borrowed("seq"),
        alts: Cow::Borrowed(&[]),
        number: 1,
        kind: FieldKind::UInt32,
        rule: FieldRule::Implicit,
        oneof: None,
        mask: None,
        entity_id: false,
        payload: None,
    }];
    static PING_MESSAGES: [MessageDescriptor; 1] = [MessageDescriptor {
        name: Cow::Borrowed("Ping"),
        command: None,
        shared: false,
        fields: Cow::Borrowed(&PING_FIELDS),
    }];
    static SET: DescriptorSet = DescriptorSet {
        messages: Cow::Borrowed(&PING_MESSAGES),
        enums: Cow::Borrowed(&[]),
    };

    #[derive(Debug, Default, PartialEq)]
    struct Ping {
        seq: u32,
        unknown_fields: UnknownFields,
    }

    impl Message for Ping {
        fn encode(&self, out: &mut Vec<u8>) {
            if self.seq != 0 {
                out.push(0x08);
                put_varint(out, u64::from(self.seq));
            }
            self.unknown_fields.encode(out);
        }

        fn encoded_len(&self) -> usize {
            let seq = if self.seq != 0 {
                1 + varint_len(u64::from(self.seq))
            } else {
                0
            };
            seq + self.unknown_fields.encoded_len()
        }

        fn merge(&mut self, reader: &mut Reader<'_>) -> Result<(), DecodeError> {
            while !reader.is_empty() {
                match reader.read_tag()? {
                    0x08 => self.seq = reader.read_varint()? as u32,
                    tag => reader.read_unknown(tag, &mut self.unknown_fields)?,
                }
            }
            Ok(())
        }

        fn descriptor() -> (&'static DescriptorSet, u32) {
            (&SET, 0)
        }

        fn to_dynamic(&self) -> DynamicMessage {
            DynamicMessage {
                fields: vec![Some(Value::U32(self.seq))],
                unknown_fields: self.unknown_fields.clone(),
            }
        }

        fn from_dynamic(dynamic: DynamicMessage) -> Self {
            let seq = match dynamic.fields.first() {
                Some(Some(Value::U32(seq))) => *seq,
                _ => 0,
            };
            Self {
                seq,
                unknown_fields: dynamic.unknown_fields,
            }
        }
    }

    #[test]
    fn decoding_an_empty_buffer_yields_the_default_message() {
        assert_eq!(Ping::decode(&[]), Ok(Ping::default()));
        assert_eq!(Ping::default().encode_to_vec(), []);
        assert_eq!(Ping::default().to_json(), "{}");
        let ping = Ping {
            seq: 150,
            unknown_fields: UnknownFields::default(),
        };
        assert_eq!(Ping::decode(&ping.encode_to_vec()), Ok(ping));
    }
}
