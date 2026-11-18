use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, Guid, SkillDepotId, SkillId, UnixMillis};

use super::{AvatarCore, AvatarDepots, ChooseAvatar, DepotState, ProudSkillId};
use crate::proto::{AvatarBin, AvatarCompBin, DepotBin};

/// The client's `EQUIP_WEAPON`, the weapon's `LinkSlot` index.
const WEAPON_SLOT: u32 = 6;

pub const AVATARS: PersistEntry = PersistEntry {
    tag: "player-core/avatars",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_objects::<AvatarCore>(cx)
        || changed_on_objects::<AvatarDepots>(cx)
        || changed_on_objects::<Equipment>(cx)
        || changed_on_root::<ChooseAvatar>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let avatars = cx
        .objects()
        .filter_map(|(guid, object)| avatar_to_bin(cx, guid, object))
        .collect();
    let choose = cx
        .root()
        .get::<ChooseAvatar>()
        .map_or(0, |choose| choose.0.0);
    AvatarCompBin {
        avatars,
        choose_avatar_guid: choose,
        ..Default::default()
    }
    .encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = AvatarCompBin::decode(bytes)?;
    for avatar in bin.avatars {
        // Official `PlayerAvatarComp::init` fails the login on an avatar that will not init.
        if avatar.avatar_id == 0 || avatar.depot_id == 0 {
            return Err(PartError::Invalid("avatar or depot id 0"));
        }
        let guid = Guid(avatar.guid);
        let entity = cx.claim(guid)?;
        if avatar.weapon_guid != 0 {
            let slot = LinkSlot {
                owner: Some(guid),
                index: WEAPON_SLOT,
            };
            if let Some(weapon) = cx.link(slot, Guid(avatar.weapon_guid))? {
                let equipment = Equipment {
                    weapon: Some(weapon),
                    ..Default::default()
                };
                cx.world().entity_mut(entity).insert(equipment);
                cx.world().entity_mut(weapon).insert(EquippedBy(entity));
            }
        }
        cx.world().entity_mut(entity).insert((
            Avatar {
                avatar_id: AvatarId(avatar.avatar_id),
            },
            AvatarCore {
                level: avatar.level,
                exp: avatar.exp,
                promote_level: avatar.promote_level,
                born: UnixMillis(avatar.born_ms),
            },
            AvatarDepots {
                current: SkillDepotId(avatar.depot_id),
                depots: avatar.depots.into_iter().map(depot_from_bin).collect(),
            },
        ));
    }
    if bin.choose_avatar_guid != 0 {
        let root = cx.root();
        let choose = ChooseAvatar(Guid(bin.choose_avatar_guid));
        cx.world().entity_mut(root).insert(choose);
    }
    Ok(())
}

fn avatar_to_bin(cx: &SaveCx, guid: Guid, object: EntityRef) -> Option<AvatarBin> {
    let avatar = object.get::<Avatar>()?;
    let core = object.get::<AvatarCore>()?;
    let depots = object.get::<AvatarDepots>();
    let weapon = object
        .get::<Equipment>()
        .and_then(|equipment| equipment.weapon);
    Some(AvatarBin {
        guid: guid.0,
        avatar_id: avatar.avatar_id.0,
        level: core.level,
        exp: core.exp,
        promote_level: core.promote_level,
        born_ms: core.born.0,
        depot_id: depots.map_or(0, |depots| depots.current.0),
        depots: depots
            .into_iter()
            .flat_map(|depots| &depots.depots)
            .map(|(id, state)| depot_to_bin(*id, state))
            .collect(),
        weapon_guid: weapon
            .and_then(|weapon| cx.guid_of(weapon).ok())
            .map_or(0, |weapon| weapon.0),
        ..Default::default()
    })
}

fn depot_to_bin(id: SkillDepotId, state: &DepotState) -> DepotBin {
    DepotBin {
        depot_id: id.0,
        skill_levels: state
            .skill_levels
            .iter()
            .map(|(skill, level)| (skill.0, *level))
            .collect(),
        inherent_proud: state.inherent_proud.iter().map(|proud| proud.0).collect(),
        ..Default::default()
    }
}

fn depot_from_bin(bin: DepotBin) -> (SkillDepotId, DepotState) {
    let state = DepotState {
        skill_levels: bin
            .skill_levels
            .into_iter()
            .map(|(skill, level)| (SkillId(skill), level))
            .collect(),
        inherent_proud: bin.inherent_proud.into_iter().map(ProudSkillId).collect(),
    };
    (SkillDepotId(bin.depot_id), state)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use open_shen_types::SkillId;

    use super::*;
    use crate::avatar::{AddNotify, by_id, obtain};
    use crate::basic::testing::{AETHER, DULL_BLADE, Harness, NOW, OTHER_AVATAR, UID};
    use crate::item::Weapon;

    #[test]
    fn avatar_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x0a\x2e".as_slice(),
            b"\x09\x01\x00\x00\x00\x11\x27\x00\x00",
            b"\x10\x85\xad\xe2\x04",
            b"\x18\x01",
            b"\x38\xa9\x46",
            b"\x42\x10\x08\xa9\x46\x12\x06\x08\x9b\xbf\x05\x10\x01\x22\x03\xbd\x8f\x37",
            b"\x49\x02\x00\x00\x00\x11\x27\x00\x00",
        ]
        .concat();
        let bin = AvatarCompBin::decode(&bytes).unwrap();
        let expected = AvatarCompBin {
            avatars: vec![AvatarBin {
                guid: Guid::new(UID, 1).0,
                avatar_id: AETHER.0,
                level: 1,
                depot_id: 9001,
                depots: vec![DepotBin {
                    depot_id: 9001,
                    skill_levels: [(90011, 1)].into_iter().collect(),
                    inherent_proud: vec![903_101],
                    ..Default::default()
                }],
                weapon_guid: Guid::new(UID, 2).0,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn the_roster_round_trips_and_is_rebuilt_on_spawn() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [AETHER, OTHER_AVATAR] {
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let core = AvatarCore {
            level: 20,
            exp: 300,
            promote_level: 1,
            born: NOW,
        };
        harness.world.entity_mut(aether).insert(core);
        let mut saved_depots = harness.world.get::<AvatarDepots>(aether).unwrap().clone();
        let skill = saved_depots.depots.get_mut(&SkillDepotId(9001)).unwrap();
        skill.skill_levels.insert(SkillId(90011), 4);
        harness
            .world
            .entity_mut(aether)
            .insert(saved_depots.clone());
        let choose = ChooseAvatar(Guid::new(UID, 1));
        harness.world.entity_mut(player).insert(choose);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let aether = by_id(world, restored.player, AETHER).unwrap();
        assert_eq!(world.get::<AvatarCore>(aether), Some(&core));
        assert_eq!(
            world.get::<ObjectGuid>(aether),
            Some(&ObjectGuid(Guid::new(UID, 1)))
        );
        let depots = world.get::<AvatarDepots>(aether).unwrap();
        assert_eq!(depots, &saved_depots);
        let scene = &world.get::<AvatarSceneInfo>(aether).unwrap().0;
        assert_eq!(scene.avatar_id, AETHER.0);
        let scene_weapon = scene.weapon.as_ref().unwrap();
        let shown = (scene_weapon.item_id, scene_weapon.guid);
        assert_eq!(shown, (DULL_BLADE.0, Guid::new(UID, 2).0));
        assert_eq!(scene.equip_id_list, [DULL_BLADE.0]);
        let weapon = world.get::<Equipment>(aether).unwrap().weapon.unwrap();
        assert_eq!(world.get::<EquippedBy>(weapon), Some(&EquippedBy(aether)));
        assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
        assert_eq!(
            world.get::<ObjectGuid>(weapon),
            Some(&ObjectGuid(Guid::new(UID, 2)))
        );
        let other = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(
            world.get::<ObjectGuid>(other),
            Some(&ObjectGuid(Guid::new(UID, 3)))
        );
        let choose = world.get::<ChooseAvatar>(restored.player);
        assert_eq!(choose, Some(&ChooseAvatar(Guid::new(UID, 1))));
    }

    #[test]
    fn an_avatar_or_depot_id_of_zero_refuses_the_load() {
        for (avatar_id, depot_id) in [(0, 9001), (AETHER.0, 0)] {
            let mut harness = Harness::empty(NOW);
            let bin = AvatarCompBin {
                avatars: vec![AvatarBin {
                    guid: Guid::new(UID, 1).0,
                    avatar_id,
                    level: 1,
                    depot_id,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut envelope = SaveEnvelope::default();
            let blob = StoredBlob {
                schema: SchemaVersion(1),
                data: bin.encode_to_vec().into(),
            };
            envelope.components.insert(AVATARS.tag.to_owned(), blob);
            let restored = harness.registry.restore_player(
                &mut harness.world,
                UID,
                &envelope,
                WorldRole::Owner,
            );
            assert!(restored.is_err(), "{avatar_id} {depot_id}");
        }
    }
}
