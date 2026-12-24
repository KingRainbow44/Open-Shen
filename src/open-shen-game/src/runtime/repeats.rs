//! Repeats a client sends every frame, taken out before they fill a world's inbox.

use std::collections::{HashMap, HashSet};

use open_shen_proto::game::{AbilityInvocationsNotify, AbilityInvokeEntry};
use open_shen_proto::{MessageKind, Packet};
use open_shen_resources::AbilityKey;
use open_shen_transport::tunnel::SessionKey;
use open_shen_world_ability::server_value_write;

/// Several scenes full of gadgets. A session past it starts over, its flood still counts.
const MAX_VALUES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ValueKey {
    entity_id: u32,
    key: AbilityKey,
}

/// The last value each session wrote to a server value, as the float's bits.
///
/// The client retries a write every frame until the server gives the value. The world ignores it.
#[derive(Debug, Default)]
pub(super) struct ServerValueWrites {
    last: HashMap<SessionKey, HashMap<ValueKey, u32>>,
}

impl ServerValueWrites {
    /// Does the message only write what its server values were last written to?
    pub fn is_repeat(
        &mut self,
        session: SessionKey,
        kind: MessageKind,
        body: &[u8],
        server_keys: &HashSet<AbilityKey>,
    ) -> bool {
        if kind != MessageKind::AbilityInvocationsNotify {
            return false;
        }

        let Some(invokes) = invokes_of(kind, body) else {
            return false;
        };

        let writes: Vec<(ValueKey, u32)> = invokes
            .iter()
            .filter_map(|invoke| {
                let (key, value) = server_value_write(invoke, server_keys)?;
                let at = ValueKey { entity_id: invoke.entity_id, key };

                Some((at, value.to_bits()))
            })
            .collect();
        if writes.is_empty() {
            return false;
        }

        let last = self.last.entry(session).or_default();
        let is_held = writes.iter().all(|(at, bits)| last.get(at) == Some(bits));
        if is_held && writes.len() == invokes.len() {
            return true;
        }

        if last.len() + writes.len() > MAX_VALUES {
            last.clear();
        }
        last.extend(writes);

        false
    }

    pub fn forget(&mut self, session: SessionKey) {
        self.last.remove(&session);
    }

    pub fn forget_all(&mut self) {
        self.last.clear();
    }
}

fn invokes_of(kind: MessageKind, body: &[u8]) -> Option<Vec<AbilityInvokeEntry>> {
    let packet = Packet::decode_base(kind, body).ok()?;
    let notify = AbilityInvocationsNotify::try_from(packet).ok()?;

    Some(notify.invokes)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityScalarValueEntry, AbilityString, ability_scalar_value_entry, ability_string,
    };
    use open_shen_resources::key_hash;
    use open_shen_transport::ServerId;
    use open_shen_transport::tunnel::SessionId;

    use super::*;

    const HAT: &str = "SGV_JackFrost_Pendant_Hat";
    const KIND: MessageKind = MessageKind::AbilityInvocationsNotify;

    fn session(id: u32) -> SessionKey {
        SessionKey {
            gate: ServerId::new(1).unwrap(),
            session: SessionId::new(id).unwrap(),
        }
    }

    fn write(entity_id: u32, name: &str, value: f32) -> Vec<u8> {
        body(vec![invoke(entity_id, name, value)])
    }

    fn invoke(entity_id: u32, name: &str, value: f32) -> AbilityInvokeEntry {
        let key = AbilityString {
            r#type: Some(ability_string::Type::Hash(key_hash(name).0.0)),
            ..AbilityString::default()
        };
        let entry = AbilityScalarValueEntry {
            key: Some(key),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        };

        AbilityInvokeEntry {
            entity_id,
            ability_data: AbilityData::AbilityMetaGlobalFloatValue(entry),
            ..AbilityInvokeEntry::default()
        }
    }

    fn body(invokes: Vec<AbilityInvokeEntry>) -> Vec<u8> {
        let notify = AbilityInvocationsNotify { invokes, ..AbilityInvocationsNotify::default() };
        let mut body = Vec::new();
        Packet::from(notify).encode_base(&mut body);

        body
    }

    #[test]
    fn only_a_repeated_write_of_a_server_value_is_taken_out() {
        let keys = HashSet::from([key_hash(HAT)]);
        let mut writes = ServerValueWrites::default();
        let mut repeat = |id, body: &[u8]| writes.is_repeat(session(id), KIND, body, &keys);

        assert!(!repeat(1, &write(7, HAT, 0.0)), "the first");
        assert!(repeat(1, &write(7, HAT, 0.0)), "the same again");
        assert!(!repeat(1, &write(8, HAT, 0.0)), "another entity");
        assert!(!repeat(1, &write(7, HAT, 1.0)), "another value");
        assert!(!repeat(1, &write(7, HAT, 0.0)), "back to the first");
        assert!(!repeat(2, &write(7, HAT, 0.0)), "another session");

        let own = write(7, "GV_Own", 0.0);
        assert!(!repeat(1, &own));
        assert!(
            !repeat(1, &own),
            "a value of the client's own always counts"
        );
    }

    #[test]
    fn a_write_beside_another_invoke_goes_through_and_counts_as_the_last() {
        let keys = HashSet::from([key_hash(HAT)]);
        let mut writes = ServerValueWrites::default();
        let mut repeat = |body: &[u8]| writes.is_repeat(session(1), KIND, body, &keys);
        let mixed = body(vec![invoke(7, HAT, 1.0), invoke(7, "GV_Own", 0.0)]);

        assert!(!repeat(&write(7, HAT, 0.0)));
        assert!(!repeat(&mixed));
        assert!(!repeat(&mixed), "the other invoke still counts");
        assert!(!repeat(&write(7, HAT, 0.0)), "back to the first");
    }

    #[test]
    fn a_flood_of_new_writes_is_never_taken_for_repeats_and_holds_no_more_than_the_cap() {
        let keys = HashSet::from([key_hash(HAT)]);
        let mut writes = ServerValueWrites::default();
        let flood = u32::try_from(MAX_VALUES).unwrap() * 2 + 1;

        for entity_id in 0..flood {
            assert!(!writes.is_repeat(session(1), KIND, &write(entity_id, HAT, 0.0), &keys));
        }

        assert!(writes.last[&session(1)].len() <= MAX_VALUES);
    }
}
