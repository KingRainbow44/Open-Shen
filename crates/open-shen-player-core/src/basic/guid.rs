use open_shen_ecs::prelude::*;
use open_shen_types::Guid;
use tracing::{error, warn};

use crate::item::ItemStacks;

/// The last sequence handed out; the next guid takes the one after it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuidSeq(pub(crate) u32);

/// `(uid << 32) | seq` from seq 1, the official `genGuid`; `None` once every seq is used.
pub fn next_guid(world: &mut World, player: Entity) -> Option<Guid> {
    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .unwrap_or_default();
    let mut entity = world.entity_mut(player);
    let mut seq = entity.entry::<GuidSeq>().or_default().into_mut();
    let Some(next) = seq.0.checked_add(1) else {
        error!("player {uid} ran out of guids");
        return None;
    };
    seq.0 = next;
    Some(Guid::new(uid, next))
}

/// On `Spawned`: a saved seq below a loaded object's or stack's would hand that guid out again.
pub(crate) fn raise_past_objects(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let objects = world
        .get::<Children>(player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter_map(|child| world.get::<ObjectGuid>(*child))
        .map(|guid| guid.0);
    let stacks = world
        .get::<ItemStacks>(player)
        .into_iter()
        .flat_map(|stacks| stacks.iter())
        .map(|(_, stack)| stack.guid);
    let highest = objects
        .chain(stacks)
        .filter(|guid| guid.owner() == uid)
        .map(Guid::seq)
        .max();
    let Some(highest) = highest else {
        return;
    };
    let mut entity = world.entity_mut(player);
    let mut seq = entity.entry::<GuidSeq>().or_default().into_mut();
    if seq.0 < highest {
        warn!(
            "player {uid} saved guid seq {} below object seq {highest}",
            seq.0
        );
        seq.0 = highest;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ItemId, Uid};

    use super::*;
    use crate::item::Stack;

    #[test]
    fn guids_carry_the_uid_in_the_high_word_and_increase() {
        let mut world = World::new();
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        world.entity_mut(player).insert(GuidSeq::default());

        let first = next_guid(&mut world, player);
        let second = next_guid(&mut world, player);
        assert_eq!(first, Some(Guid(0x0000_2711_0000_0001)));
        assert_eq!(second, Some(Guid::new(Uid(10001), 2)));
    }

    #[test]
    fn a_saved_seq_below_a_stack_guid_is_raised_past_it() {
        let mut world = World::new();
        let uid = Uid(10001);
        let player = spawn_player(&mut world, uid).unwrap();
        let mut stacks = ItemStacks::default();
        let stack = Stack {
            guid: Guid::new(uid, 9),
            count: 1,
        };
        stacks.set(ItemId(202), stack);
        world.entity_mut(player).insert((GuidSeq(3), stacks));

        raise_past_objects(&mut world, player);
        assert_eq!(world.get::<GuidSeq>(player), Some(&GuidSeq(9)));
    }

    #[test]
    fn the_last_seq_is_handed_out_once_and_then_none() {
        let mut world = World::new();
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        world.entity_mut(player).insert(GuidSeq(u32::MAX - 1));

        let last = next_guid(&mut world, player);
        assert_eq!(last, Some(Guid::new(Uid(10001), u32::MAX)));
        assert_eq!(next_guid(&mut world, player), None);
        assert_eq!(world.get::<GuidSeq>(player), Some(&GuidSeq(u32::MAX)));
    }
}
