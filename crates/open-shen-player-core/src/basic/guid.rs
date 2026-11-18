use open_shen_ecs::prelude::*;
use open_shen_types::Guid;
use tracing::error;

/// The last sequence handed out; the next guid takes the one after it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuidSeq(pub(crate) u32);

/// `(uid << 32) | seq` from seq 1, the official `genGuid`; never wraps back onto a used seq.
pub fn next_guid(world: &mut World, player: Entity) -> Guid {
    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .unwrap_or_default();
    let mut entity = world.entity_mut(player);
    let mut seq = entity.entry::<GuidSeq>().or_default().into_mut();
    match seq.0.checked_add(1) {
        Some(next) => seq.0 = next,
        None => error!(
            "player {uid} ran out of guids; seq {} is handed out again",
            seq.0
        ),
    }
    Guid::new(uid, seq.0)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;

    #[test]
    fn guids_carry_the_uid_in_the_high_word_and_increase() {
        let mut world = World::new();
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        world.entity_mut(player).insert(GuidSeq::default());

        let first = next_guid(&mut world, player);
        let second = next_guid(&mut world, player);
        assert_eq!(first, Guid(0x0000_2711_0000_0001));
        assert_eq!(second, Guid::new(Uid(10001), 2));

        world.entity_mut(player).insert(GuidSeq(u32::MAX));
        assert_eq!(next_guid(&mut world, player).seq(), u32::MAX);
    }
}
