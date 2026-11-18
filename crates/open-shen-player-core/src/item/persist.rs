use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{Guid, ItemId};
use tracing::error;

use super::equipment::{EquipLock, Weapon};
use crate::proto::{ItemCompBin, WeaponBin};

pub const ITEMS: PersistEntry = PersistEntry {
    tag: "player-core/items",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_objects::<Weapon>(cx) || changed_on_objects::<EquipLock>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let weapons = cx
        .objects()
        .filter_map(|(guid, object)| weapon_to_bin(guid, object))
        .collect();
    ItemCompBin {
        weapons,
        ..Default::default()
    }
    .encode(out);
    Ok(())
}

/// A guid listed twice keeps its first weapon.
fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = ItemCompBin::decode(bytes)?;
    let mut seen = BTreeSet::new();
    for weapon in bin.weapons {
        let guid = Guid(weapon.guid);
        if !seen.insert(guid) {
            error!("weapon guid {guid} is saved twice; keeping the first");
            continue;
        }
        let entity = cx.claim(guid)?;
        let lock = if weapon.locked {
            EquipLock::Locked
        } else {
            EquipLock::Unlocked
        };
        cx.world().entity_mut(entity).insert((
            Weapon {
                item_id: ItemId(weapon.item_id),
                level: weapon.level,
                exp: weapon.exp,
                promote_level: weapon.promote_level,
                refinement: weapon.refinement,
            },
            lock,
        ));
    }
    Ok(())
}

fn weapon_to_bin(guid: Guid, object: EntityRef) -> Option<WeaponBin> {
    let weapon = object.get::<Weapon>()?;
    let locked = object.get::<EquipLock>() == Some(&EquipLock::Locked);
    Some(WeaponBin {
        guid: guid.0,
        item_id: weapon.item_id.0,
        level: weapon.level,
        exp: weapon.exp,
        promote_level: weapon.promote_level,
        refinement: weapon.refinement,
        locked,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness, NOW, UID};
    use crate::item::{EquipInit, grant_equipment, item_proto};

    fn weapon_bin(guid: Guid, item_id: ItemId) -> WeaponBin {
        WeaponBin {
            guid: guid.0,
            item_id: item_id.0,
            level: 1,
            ..Default::default()
        }
    }

    fn restored(bin: &ItemCompBin) -> Harness {
        let mut envelope = SaveEnvelope::default();
        let blob = StoredBlob {
            schema: SchemaVersion(1),
            data: bin.encode_to_vec().into(),
        };
        envelope.components.insert(ITEMS.tag.to_owned(), blob);
        Harness::restored(&envelope, NOW, false)
    }

    fn weapons(harness: &mut Harness) -> Vec<(Guid, Weapon)> {
        let mut weapons: Vec<_> = harness
            .world
            .query::<(&ObjectGuid, &Weapon)>()
            .iter(&harness.world)
            .map(|(guid, weapon)| (guid.0, *weapon))
            .collect();
        weapons.sort_unstable_by_key(|(guid, _)| *guid);
        weapons
    }

    #[test]
    fn item_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x12\x12".as_slice(),
            b"\x09\x02\x00\x00\x00\x11\x27\x00\x00",
            b"\x10\xdd\x56",
            b"\x18\x01",
            b"\x30\x02",
            b"\x38\x01",
        ]
        .concat();
        let bin = ItemCompBin::decode(&bytes).unwrap();
        let expected = ItemCompBin {
            weapons: vec![WeaponBin {
                refinement: 2,
                locked: true,
                ..weapon_bin(Guid::new(UID, 2), DULL_BLADE)
            }],
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn weapons_round_trip_with_their_lock() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        for item_id in [DULL_BLADE, AQUILA_FAVONIA] {
            grant_equipment(&mut harness.world, player, item_id, EquipInit::NEW_WEAPON);
        }
        let saved = weapons(&mut harness);
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(weapons(&mut restored), saved);
        let world = &restored.world;
        let aquila = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 2))
            .unwrap();
        assert_eq!(world.get::<EquipLock>(aquila), Some(&EquipLock::Locked));
        assert!(world.get::<EquipSummary>(aquila).is_some());
    }

    #[test]
    fn a_weapon_missing_from_the_pack_survives_a_load_and_save_unchanged() {
        let bin = ItemCompBin {
            weapons: vec![weapon_bin(Guid::new(UID, 1), ItemId(42))],
            ..Default::default()
        };
        let mut harness = restored(&bin);
        let world = &harness.world;
        let entity = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        assert_eq!(item_proto(world, entity), None);

        let resaved = harness.snapshot();
        let blob = &resaved.components[ITEMS.tag];
        assert_eq!(ItemCompBin::decode(&blob.data).unwrap(), bin);
    }

    #[test]
    fn a_guid_listed_twice_keeps_its_first_weapon() {
        let guid = Guid::new(UID, 1);
        let bin = ItemCompBin {
            weapons: vec![
                weapon_bin(guid, DULL_BLADE),
                weapon_bin(guid, AQUILA_FAVONIA),
            ],
            ..Default::default()
        };
        let mut harness = restored(&bin);
        let kept: Vec<_> = weapons(&mut harness)
            .into_iter()
            .map(|(guid, weapon)| (guid, weapon.item_id))
            .collect();
        assert_eq!(kept, [(guid, DULL_BLADE)]);
    }
}
