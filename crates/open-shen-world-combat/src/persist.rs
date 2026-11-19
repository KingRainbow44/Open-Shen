use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{Guid, LifeState, PlayerDieType};

use crate::kill::LastDeath;
use crate::life::Life;
use crate::props::FightProps;
use crate::props::init::SavedCombat;
use crate::proto::{AvatarCombatBin, AvatarCombatStateCompBin, StaminaCompBin};

pub const AVATAR_COMBAT_STATE: PersistEntry = PersistEntry {
    tag: "world-combat/avatar-combat-state",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: avatars_changed,
    save: save_avatars,
    load: load_avatars,
};

pub const STAMINA: PersistEntry = PersistEntry {
    tag: "world-combat/stamina",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<Stamina>,
    save: save_stamina,
    load: load_stamina,
};

fn avatars_changed(cx: &DirtyCx) -> bool {
    let props = changed_on_objects::<FightProps>(cx);
    let life = changed_on_objects::<Life>(cx);
    let saved = changed_on_objects::<SavedCombat>(cx);
    let last_death = changed_on_root::<LastDeath>(cx);
    props | life | saved | last_death
}

fn save_avatars(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    AvatarCombatStateCompBin {
        avatars: cx
            .objects()
            .filter_map(|(guid, object)| avatar_bin(guid, object))
            .collect(),
        die_type: cx
            .root()
            .get::<LastDeath>()
            .map_or(0, |last| last.die_type.code()),
        ..AvatarCombatStateCompBin::default()
    }
    .encode(out);
    Ok(())
}

/// A state loaded but not yet applied is saved as loaded, so an early save loses nothing.
fn avatar_bin(guid: Guid, object: EntityRef) -> Option<AvatarCombatBin> {
    object.get::<Avatar>()?;
    let saved = match object.get::<SavedCombat>() {
        Some(saved) => *saved,
        None => {
            let props = object.get::<FightProps>()?;
            // Never summed: a row of 0 HP would bring the avatar back alive at 0.
            if props.max_hp() <= 0.0 {
                return None;
            }
            SavedCombat {
                cur_hp: props.cur_hp(),
                energy: props.energy().map_or(0.0, |(_, cur, _)| cur),
                life: object
                    .get::<Life>()
                    .map_or(LifeState::Alive, |life| life.state),
            }
        }
    };
    Some(AvatarCombatBin {
        guid: guid.0,
        cur_hp: saved.cur_hp,
        cur_energy: saved.energy,
        life_state: saved.life.code(),
        ..AvatarCombatBin::default()
    })
}

/// A guid no other tag claims is despawned after load, so its row goes with it.
fn load_avatars(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = AvatarCombatStateCompBin::decode(bytes)?;
    for avatar in bin.avatars {
        let entity = cx.object(Guid(avatar.guid))?;
        let life = match LifeState::from_code(avatar.life_state) {
            Some(LifeState::Dead) => LifeState::Dead,
            _ => LifeState::Alive,
        };
        let saved = SavedCombat {
            cur_hp: avatar.cur_hp,
            energy: avatar.cur_energy,
            life,
        };
        cx.world().entity_mut(entity).insert(saved);
    }
    if let Some(die_type) =
        PlayerDieType::from_code(bin.die_type).filter(|die| *die != PlayerDieType::None)
    {
        let root = cx.root();
        let last = LastDeath {
            die_type,
            murderer: None,
        };
        cx.world().entity_mut(root).insert(last);
    }
    Ok(())
}

fn save_stamina(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(stamina) = cx.root().get::<Stamina>() else {
        return Ok(());
    };
    StaminaCompBin {
        cur_persist: stamina.cur_persist.0,
        cur_temporary: stamina.cur_temporary.0,
        ..StaminaCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_stamina(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = StaminaCompBin::decode(bytes)?;
    let root = cx.root();
    cx.world().entity_mut(root).insert(Stamina {
        cur_persist: StaminaValue(bin.cur_persist),
        cur_temporary: StaminaValue(bin.cur_temporary),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use open_shen_types::{AvatarId, FightProp, PlayerDieType, Uid};

    use super::*;
    use crate::props::testing::with_base;

    const UID: Uid = Uid(10001);

    /// Claims every avatar so 021 keeps it; player-core does this in the game.
    const ROSTER: PersistEntry = PersistEntry {
        tag: "test/roster",
        scope: PersistScope::Player,
        schema: SchemaVersion(1),
        steps: &[],
        changed: changed_on_objects::<Avatar>,
        save: save_roster,
        load: load_roster,
    };

    fn save_roster(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
        for (guid, object) in cx.objects() {
            if object.get::<Avatar>().is_some() {
                out.extend(guid.0.to_le_bytes());
            }
        }
        Ok(())
    }

    fn load_roster(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
        for raw in bytes.as_chunks::<8>().0 {
            let guid = Guid(u64::from_le_bytes(*raw));
            let avatar = cx.claim(guid)?;
            let id = AvatarId(10000002);
            cx.world()
                .entity_mut(avatar)
                .insert(Avatar { avatar_id: id });
        }
        Ok(())
    }

    fn registry() -> Arc<Registry> {
        let mut registrar = Registrar::new();
        registrar.persist(ROSTER);
        registrar.persist(AVATAR_COMBAT_STATE);
        registrar.persist(STAMINA);
        Arc::new(registrar.finish().unwrap())
    }

    fn fresh() -> World {
        let mut world = crate::testing::world();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<GuidIndex>();
        world
    }

    /// A player with one avatar per `(seq, props, life)`, saved then restored into a new world.
    fn round_trip(avatars: &[(u32, FightProps, LifeState)], stamina: Option<Stamina>) -> World {
        let registry = registry();
        let mut world = fresh();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        if let Some(stamina) = stamina {
            world.entity_mut(player).insert(stamina);
        }
        for (seq, props, life) in avatars {
            let avatar = spawn_object(&mut world, player, Guid::new(UID, *seq)).unwrap();
            let life = Life {
                state: *life,
                ..Life::ALIVE
            };
            let id = AvatarId(10000002);
            world
                .entity_mut(avatar)
                .insert((Avatar { avatar_id: id }, props.clone(), life));
        }
        let envelope = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;

        let mut world = fresh();
        registry
            .restore_player(&mut world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        world
    }

    fn saved(world: &World, seq: u32) -> Option<SavedCombat> {
        let avatar = world.resource::<GuidIndex>().get(Guid::new(UID, seq))?;
        world.get::<SavedCombat>(avatar).copied()
    }

    fn damaged(hp: f32, energy: f32) -> FightProps {
        let mut props = with_base(&[
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxWaterEnergy, 80.0),
        ]);
        props.set_cur(FightProp::CurHp, hp);
        props.set_cur(FightProp::CurWaterEnergy, energy);
        props
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, crate::proto::SCHEMA_LOCK);
    }

    #[test]
    fn avatar_combat_state_round_trips_hp_energy_and_life() {
        let world = round_trip(
            &[
                (1, damaged(412.5, 33.0), LifeState::Alive),
                (2, damaged(0.0, 0.0), LifeState::Dead),
            ],
            None,
        );

        let alive = SavedCombat {
            cur_hp: 412.5,
            energy: 33.0,
            life: LifeState::Alive,
        };
        let dead = SavedCombat {
            cur_hp: 0.0,
            energy: 0.0,
            life: LifeState::Dead,
        };
        assert_eq!(saved(&world, 1), Some(alive));
        assert_eq!(saved(&world, 2), Some(dead));
    }

    #[test]
    fn an_avatar_never_summed_is_not_saved() {
        let world = round_trip(
            &[
                (1, FightProps::default(), LifeState::Alive),
                (2, damaged(412.5, 0.0), LifeState::Alive),
            ],
            None,
        );

        assert_eq!(saved(&world, 1), None);
        assert_eq!(saved(&world, 2).map(|saved| saved.cur_hp), Some(412.5));
    }

    #[test]
    fn avatars_are_saved_in_ascending_guid_order() {
        let mut world = fresh();
        let registry = registry();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        for seq in [9, 3, 5] {
            let avatar = spawn_object(&mut world, player, Guid::new(UID, seq)).unwrap();
            let id = AvatarId(10000002);
            world.entity_mut(avatar).insert((
                Avatar { avatar_id: id },
                damaged(1.0, 0.0),
                Life::ALIVE,
            ));
        }
        let envelope = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;
        let blob = &envelope.components[AVATAR_COMBAT_STATE.tag];
        let bin = AvatarCombatStateCompBin::decode(&blob.data).unwrap();
        let guids: Vec<u64> = bin.avatars.iter().map(|avatar| avatar.guid).collect();
        let expected: Vec<u64> = [3, 5, 9].map(|seq| Guid::new(UID, seq).0).to_vec();
        assert_eq!(guids, expected);
    }

    #[test]
    fn stamina_round_trips_both_values() {
        let stamina = Stamina {
            cur_persist: StaminaValue(8_150),
            cur_temporary: StaminaValue(1_200),
        };

        let world = round_trip(&[], Some(stamina));

        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        assert_eq!(world.get::<Stamina>(player), Some(&stamina));
    }

    #[test]
    fn the_last_die_type_round_trips_on_the_player() {
        let registry = registry();
        let mut world = fresh();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        let last = LastDeath {
            die_type: PlayerDieType::Fall,
            murderer: Some(player),
        };
        world.entity_mut(player).insert(last);
        let envelope = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;

        let mut world = fresh();
        registry
            .restore_player(&mut world, UID, &envelope, WorldRole::Owner)
            .unwrap();

        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let restored = LastDeath {
            die_type: PlayerDieType::Fall,
            murderer: None,
        };
        assert_eq!(world.get::<LastDeath>(player), Some(&restored));
    }
}
