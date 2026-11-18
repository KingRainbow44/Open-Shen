use open_shen_ecs::prelude::*;
use open_shen_types::{Guid, ItemId};
use tracing::{error, warn};

use super::equipment::{EquipInit, ItemError, spawn_equipment};
use super::notify::send_store_change;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct GrantReport {
    pub obtained: Vec<ObtainedItem>,
    pub unknown: Vec<ItemId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObtainedItem {
    pub item_id: ItemId,
    pub count: u32,
    /// `None` for a stack that has none yet.
    pub guid: Option<Guid>,
}

/// Past every bag limit, as official `forceAddEquipByAddAvatar`; its store change goes out at once.
pub fn grant_equipment(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
    init: EquipInit,
) -> GrantReport {
    let mut report = GrantReport::default();
    match spawn_equipment(world, player, item_id, init) {
        Ok(entity) => {
            send_store_change(world, player, entity);
            let guid = world.get::<ObjectGuid>(entity).map(|guid| guid.0);
            report.obtained.push(ObtainedItem {
                item_id,
                count: 1,
                guid,
            });
        }
        Err(ItemError::Unknown(item_id)) => {
            warn!("item {item_id} is not a weapon the pack knows; nothing granted");
            report.unknown.push(item_id);
        }
        Err(error) => error!("equipment {item_id} not granted: {error}"),
    }
    report
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{StoreItemChangeNotify, StoreType};

    use super::*;
    use crate::basic::guid::GuidSeq;
    use crate::basic::testing::{DULL_BLADE, Harness, UID};

    #[test]
    fn granting_a_weapon_sends_one_store_change_with_it() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let report = grant_equipment(&mut harness.world, player, DULL_BLADE, init);
        let guid = Guid::new(UID, 1);
        let obtained = ObtainedItem {
            item_id: DULL_BLADE,
            count: 1,
            guid: Some(guid),
        };
        assert_eq!(report.obtained, [obtained]);
        assert!(report.unknown.is_empty());

        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let change = StoreItemChangeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(change.store_type, StoreType::PACK);
        let items: Vec<_> = change
            .item_list
            .iter()
            .map(|item| (item.item_id, item.guid))
            .collect();
        assert_eq!(items, [(DULL_BLADE.0, guid.0)]);
    }

    #[test]
    fn an_unknown_item_id_is_reported_and_nothing_else_changes() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let report = grant_equipment(&mut harness.world, player, ItemId(42), init);
        assert!(report.obtained.is_empty());
        assert_eq!(report.unknown, [ItemId(42)]);
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(0)));
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(!kinds.contains(&MessageKind::StoreItemChangeNotify));
    }
}
