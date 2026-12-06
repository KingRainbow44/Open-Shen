use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{FightProp, Guid, LifeState, PlayerDieType};

use crate::buff::{
    AvatarBuff, BuffId, BuffSource, BuffTime, ServerBuffUid, ServerBuffs, TeamBuff, TeamBuffs,
};
use crate::guard::GmInvincible;
use crate::kill::LastDeath;
use crate::life::Life;
use crate::props::init::{SavedCombat, SavedHpDebts};
use crate::props::{FightProps, Layer};
use crate::proto::{
    AvatarCombatBin, AvatarCombatStateCompBin, GmInvincibleCompBin, ServerBuffBin, ShareCdCompBin,
    ShareChargeBin, StaminaCompBin,
};
use crate::satiation::{self, Satiation, SatiationParams};
use crate::share_cd::{ShareCdId, ShareCharge, ShareCooldowns};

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

pub const SHARE_CD: PersistEntry = PersistEntry {
    tag: "world-combat/share-cd",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<ShareCooldowns>,
    save: save_share_cds,
    load: load_share_cds,
};

/// Godmode is ours, not official's, and follows the player across a relog and a world join.
pub const GM_INVINCIBLE: PersistEntry = PersistEntry {
    tag: "world-combat/gm-invincible",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<GmInvincible>,
    save: save_gm_invincible,
    load: load_gm_invincible,
};

fn avatars_changed(cx: &DirtyCx) -> bool {
    let props = changed_on_objects::<FightProps>(cx);
    let life = changed_on_objects::<Life>(cx);
    let saved = changed_on_objects::<SavedCombat>(cx);
    let last_death = changed_on_root::<LastDeath>(cx);
    let buffs = changed_on_objects::<ServerBuffs>(cx) | changed_on_root::<TeamBuffs>(cx);
    let satiation = changed_on_objects::<Satiation>(cx);
    props | life | saved | last_death | buffs | satiation | time_running(cx)
}

/// Saved left times and satiation are taken at encode time, so a running one is never cached.
fn time_running(cx: &DirtyCx) -> bool {
    let save = cx.save_cx();
    let team = save.root().get::<TeamBuffs>().is_some_and(|team| {
        team.iter()
            .any(|buff| matches!(buff.time, BuffTime::Until(_)))
    });
    let avatars = save.objects().any(|(_, object)| {
        let buffs = object.get::<ServerBuffs>().is_some_and(|buffs| {
            buffs
                .iter()
                .any(|buff| matches!(buff.source, BuffSource::Own(BuffTime::Until(_))))
        });
        // A loaded one waits for the spawn hooks; a started one is written back once decayed.
        let satiation = object.get::<Satiation>().is_some_and(|satiation| {
            satiation.last_refresh_s.is_some()
                && (satiation.value > 0.0 || satiation.penalty_s > 0.0)
        });
        buffs || satiation
    });

    team || avatars
}

fn save_avatars(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let saving = CombatSave::new(cx);
    let team_buffs = cx.root().get::<TeamBuffs>().map_or_else(Vec::new, |team| {
        team.iter()
            .filter_map(|buff| saving.bin(buff.id, buff.time, sorted_guids(&buff.pending)))
            .collect()
    });
    AvatarCombatStateCompBin {
        avatars: cx
            .objects()
            .filter_map(|(guid, object)| avatar_bin(guid, object, &saving))
            .collect(),
        team_buffs,
        die_type: cx
            .root()
            .get::<LastDeath>()
            .map_or(0, |last| last.die_type.code()),
        ..AvatarCombatStateCompBin::default()
    }
    .encode(out);
    Ok(())
}

/// The player's clock, the buff rows and the satiation params, for official `toBin`.
struct CombatSave<'w> {
    now_ms: u64,
    data: Option<&'w GameData>,
    satiation: SatiationParams,
}

impl<'w> CombatSave<'w> {
    fn new(cx: &SaveCx<'w>) -> Self {
        Self {
            now_ms: cx
                .root()
                .get::<PausableClock>()
                .map_or(0, PausableClock::now_ms),
            data: cx.world().get_resource::<GameData>(),
            satiation: cx
                .world()
                .get_resource::<SatiationParams>()
                .copied()
                .unwrap_or_default(),
        }
    }

    /// Only a persistent buff with time left is saved.
    fn bin(&self, id: BuffId, time: BuffTime, pending: Vec<u64>) -> Option<ServerBuffBin> {
        let row = self.data?.0.item().buffs.get(id.0)?;
        if !row.is_persistent {
            return None;
        }
        let left_ms = time.left_ms(self.now_ms)?;
        Some(ServerBuffBin {
            buff_id: id.0,
            left_ms: u32::try_from(left_ms).unwrap_or(u32::MAX),
            pending_avatar_guids: pending,
            ..ServerBuffBin::default()
        })
    }
}

/// Ascending, as official `toBin` walks its `std::set`.
fn sorted_guids(guids: &[Guid]) -> Vec<u64> {
    let mut sorted: Vec<u64> = guids.iter().map(|guid| guid.0).collect();
    sorted.sort_unstable();
    sorted
}

/// A state loaded but not yet applied is saved as loaded, so an early save loses nothing.
fn avatar_bin(guid: Guid, object: EntityRef, saving: &CombatSave) -> Option<AvatarCombatBin> {
    object.get::<Avatar>()?;
    let (saved, hp_debts) = match object.get::<SavedCombat>() {
        Some(saved) => {
            let debts = object.get::<SavedHpDebts>().map_or(0.0, |debts| debts.0);
            (*saved, debts)
        }
        None => {
            let props = object.get::<FightProps>()?;
            // Never summed: a row of 0 HP would bring the avatar back alive at 0.
            if props.max_hp() <= 0.0 {
                return None;
            }
            let saved = SavedCombat {
                cur_hp: props.cur_hp(),
                energy: props
                    .burst_pool()
                    .map_or(0.0, |(_, cur)| props.get(cur, Layer::Base)),
                life: object
                    .get::<Life>()
                    .map_or(LifeState::Alive, |life| life.state),
            };
            (saved, props.get(FightProp::CurHpDebts, Layer::Base))
        }
    };
    let mut satiation = object.get::<Satiation>().copied().unwrap_or_default();
    let now_s = saving.now_ms as f64 / 1000.0;
    satiation::refresh(&mut satiation, now_s, &saving.satiation);
    let buffs = object.get::<ServerBuffs>().map_or_else(Vec::new, |buffs| {
        buffs
            .iter()
            .filter_map(|buff| match buff.source {
                BuffSource::Own(time) => {
                    let pending = (!buff.modifier_added).then_some(guid.0);
                    saving.bin(buff.id, time, pending.into_iter().collect())
                }
                BuffSource::Team => None,
            })
            .collect()
    });
    Some(AvatarCombatBin {
        guid: guid.0,
        cur_hp: saved.cur_hp,
        cur_energy: saved.energy,
        life_state: saved.life.code(),
        satiation: satiation.value,
        satiation_penalty_s: satiation.penalty_s,
        buffs,
        cur_hp_debts: hp_debts,
        ..AvatarCombatBin::default()
    })
}

/// Loaded buffs wait paused for the scene entry.
fn loaded_time(bin: &ServerBuffBin) -> BuffTime {
    match bin.left_ms {
        0 => BuffTime::Permanent,
        left => BuffTime::Paused(left.into()),
    }
}

/// A guid no other tag claims is despawned after load, so its row goes with it.
fn load_avatars(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = AvatarCombatStateCompBin::decode(bytes)?;
    let mut last_uid = 0;
    let mut next_uid = || {
        last_uid += 1;
        ServerBuffUid(last_uid)
    };
    for avatar in bin.avatars {
        let entity = cx.object(Guid(avatar.guid))?;
        let buffs = (1..)
            .zip(&avatar.buffs)
            .map(|(modifier_id, buff)| AvatarBuff {
                uid: next_uid(),
                id: BuffId(buff.buff_id),
                source: BuffSource::Own(loaded_time(buff)),
                modifier_id,
                modifier_added: !buff.pending_avatar_guids.contains(&avatar.guid),
            })
            .collect::<Vec<_>>();
        if !buffs.is_empty() {
            cx.world().entity_mut(entity).insert(ServerBuffs(buffs));
        }
        if avatar.satiation != 0.0 || avatar.satiation_penalty_s != 0.0 {
            let satiation = Satiation {
                value: avatar.satiation,
                penalty_s: avatar.satiation_penalty_s,
                last_refresh_s: None,
            };
            cx.world().entity_mut(entity).insert(satiation);
        }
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
        if avatar.cur_hp_debts > 0.0 {
            let debts = SavedHpDebts(avatar.cur_hp_debts);
            cx.world().entity_mut(entity).insert(debts);
        }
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
    let buffs = bin
        .team_buffs
        .iter()
        .map(|buff| TeamBuff {
            uid: next_uid(),
            id: BuffId(buff.buff_id),
            time: loaded_time(buff),
            pending: buff
                .pending_avatar_guids
                .iter()
                .copied()
                .map(Guid)
                .collect(),
        })
        .collect();
    let root = cx.root();
    let team = TeamBuffs { last_uid, buffs };
    cx.world().entity_mut(root).insert(team);
    Ok(())
}

fn save_share_cds(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(cooldowns) = cx.root().get::<ShareCooldowns>() else {
        return Ok(());
    };
    let mut charges = Vec::new();
    for (id, used) in &cooldowns.0 {
        for charge in used {
            charges.push(ShareChargeBin {
                share_cd_id: id.0,
                index: charge.index,
                start_ms: charge.start_ms,
                ..ShareChargeBin::default()
            });
        }
    }
    ShareCdCompBin {
        charges,
        ..ShareCdCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_share_cds(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = ShareCdCompBin::decode(bytes)?;
    let mut cooldowns = ShareCooldowns::default();
    for charge in bin.charges {
        let used = cooldowns
            .0
            .entry(ShareCdId(charge.share_cd_id))
            .or_default();
        used.push(ShareCharge {
            index: charge.index,
            start_ms: charge.start_ms,
        });
    }
    let root = cx.root();
    cx.world().entity_mut(root).insert(cooldowns);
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

fn save_gm_invincible(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    if cx.root().get::<GmInvincible>().is_some() {
        GmInvincibleCompBin {
            invincible: true,
            ..GmInvincibleCompBin::default()
        }
        .encode(out);
    }
    Ok(())
}

fn load_gm_invincible(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    if !GmInvincibleCompBin::decode(bytes)?.invincible {
        return Ok(());
    }
    let root = cx.root();
    cx.world().entity_mut(root).insert(GmInvincible);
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
        registrar.persist(SHARE_CD);
        registrar.persist(GM_INVINCIBLE);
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
    fn a_special_gauge_is_saved_as_the_avatar_energy() {
        let mut gauge = with_base(&[
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxSpecialEnergy, 200.0),
        ]);
        gauge.set_cur(FightProp::CurSpecialEnergy, 120.0);

        let world = round_trip(&[(1, gauge, LifeState::Alive)], None);

        let energy = saved(&world, 1).map(|saved| saved.energy);
        assert_eq!(energy, Some(120.0));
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

    #[test]
    fn godmode_round_trips_on_the_player_and_stays_off_when_off() {
        let registry = registry();
        let mut world = fresh();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        let off = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;
        world.entity_mut(player).insert(GmInvincible);
        let on = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;

        for (envelope, expected) in [(on, true), (off, false)] {
            let mut world = fresh();
            registry
                .restore_player(&mut world, UID, &envelope, WorldRole::Guest)
                .unwrap();
            let player = world.resource::<PlayerIndex>().get(UID).unwrap();
            assert_eq!(world.get::<GmInvincible>(player).is_some(), expected);
        }
    }

    #[test]
    fn share_cooldowns_round_trip() {
        let registry = registry();
        let mut world = fresh();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        let charge = |index, start_ms| ShareCharge { index, start_ms };
        let cooldowns = ShareCooldowns(
            [
                (ShareCdId(20050), vec![charge(0, 9_000), charge(1, 9_500)]),
                (ShareCdId(1), vec![charge(1, 12_000)]),
            ]
            .into(),
        );
        world.entity_mut(player).insert(cooldowns.clone());
        let envelope = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;

        let mut world = fresh();
        registry
            .restore_player(&mut world, UID, &envelope, WorldRole::Owner)
            .unwrap();

        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        assert_eq!(world.get::<ShareCooldowns>(player), Some(&cooldowns));
    }

    #[test]
    fn cur_hp_debts_round_trips_in_the_avatar_combat_state() {
        let mut props = damaged(412.5, 0.0);
        props.set_cur(FightProp::CurHpDebts, 750.0);

        let world = round_trip(&[(1, props, LifeState::Alive)], None);

        let avatar = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        assert_eq!(
            world.get::<SavedHpDebts>(avatar),
            Some(&SavedHpDebts(750.0))
        );
    }

    /// One avatar of `UID` with 1000 max HP, the player's clock at 1000 s.
    fn fed_player(registry: &Registry) -> (World, Entity, Entity) {
        let mut world = fresh();
        crate::buff::testing::insert_buff_data(&mut world);
        world.init_resource::<crate::satiation::SatiationParams>();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        world
            .entity_mut(player)
            .insert(PausableClock::new(1_000_000, crate::testing::START));
        let avatar = spawn_object(&mut world, player, Guid::new(UID, 1)).unwrap();
        let id = AvatarId(10000002);
        world.entity_mut(avatar).insert((
            Avatar { avatar_id: id },
            damaged(1000.0, 0.0),
            Life::ALIVE,
        ));
        (world, player, avatar)
    }

    fn restored(registry: &Registry, world: &mut World, player: Entity) -> World {
        let envelope = registry.snapshot_player(world, player).unwrap().envelope;
        let mut world = fresh();
        crate::buff::testing::insert_buff_data(&mut world);
        registry
            .restore_player(&mut world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        world
    }

    #[test]
    fn persistent_buffs_save_their_remaining_time_and_resume_on_entry() {
        use crate::buff::testing::{FOREVER, HEAL, LEAVES, SHIELD};
        use crate::buff::{BuffSource, BuffTime, add_avatar_buff, add_team_buff};

        let registry = registry();
        let (mut world, player, avatar) = fed_player(&registry);
        add_avatar_buff(&mut world, avatar, HEAL, 0).unwrap();
        add_avatar_buff(&mut world, avatar, FOREVER, 0).unwrap();
        add_team_buff(&mut world, player, SHIELD, 0).unwrap();
        add_team_buff(&mut world, player, LEAVES, 0).unwrap();
        world
            .get_mut::<PausableClock>(player)
            .unwrap()
            .resume(crate::testing::START.saturating_add(std::time::Duration::from_secs(1)));

        let mut world = restored(&registry, &mut world, player);

        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let avatar = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        let buffs: Vec<_> = world
            .get::<ServerBuffs>(avatar)
            .unwrap()
            .iter()
            .map(|buff| {
                (
                    buff.uid.0,
                    buff.id,
                    buff.source,
                    buff.modifier_id,
                    buff.modifier_added,
                )
            })
            .collect();
        assert_eq!(
            buffs,
            [
                (1, HEAL, BuffSource::Own(BuffTime::Paused(30_000)), 1, false),
                (2, FOREVER, BuffSource::Own(BuffTime::Permanent), 2, false),
            ]
        );
        let team: Vec<_> = world
            .get::<TeamBuffs>(player)
            .unwrap()
            .iter()
            .map(|buff| (buff.uid.0, buff.id, buff.time))
            .collect();
        assert_eq!(team, [(3, SHIELD, BuffTime::Paused(299_000))]);

        world
            .entity_mut(player)
            .insert(PausableClock::new(5_000, crate::testing::START));
        crate::buff::recover_on_entry(&mut world, player);
        let healed = world
            .get::<ServerBuffs>(avatar)
            .unwrap()
            .iter()
            .next()
            .copied();
        assert_eq!(
            healed.map(|buff| buff.source),
            Some(BuffSource::Own(BuffTime::Until(35_000)))
        );
    }

    #[test]
    fn the_pending_modifier_set_survives_a_relog() {
        use crate::buff::testing::{FOREVER, HEAL, SHIELD};
        use crate::buff::{add_avatar_buff, add_team_buff, record_modifier_added};
        use open_shen_types::{EntityCategory, EntityId};
        use open_shen_world_scene::team::OnField;

        let on_field = |world: &mut World, avatar: Entity, slot: u8| {
            let weapon_id = EntityId::new(EntityCategory::Weapon, 1000 + u32::from(slot)).unwrap();
            world.entity_mut(avatar).insert(OnField { slot, weapon_id });
        };
        let registry = registry();
        let (mut world, player, first) = fed_player(&registry);
        let second = spawn_object(&mut world, player, Guid::new(UID, 2)).unwrap();
        world.entity_mut(second).insert((
            Avatar {
                avatar_id: AvatarId(10000002),
            },
            damaged(1000.0, 0.0),
            Life::ALIVE,
        ));
        on_field(&mut world, first, 0);
        on_field(&mut world, second, 1);
        add_avatar_buff(&mut world, first, HEAL, 0).unwrap();
        add_avatar_buff(&mut world, first, FOREVER, 0).unwrap();
        add_team_buff(&mut world, player, SHIELD, 0).unwrap();
        record_modifier_added(&mut world, first, ServerBuffUid(2));
        record_modifier_added(&mut world, second, ServerBuffUid(3));
        world.entity_mut(first).remove::<OnField>();
        let changed = open_shen_world_scene::events::SceneTeamChanged { uid: UID };
        crate::buff::on_team_changed(&mut world, &changed);

        let mut world = restored(&registry, &mut world, player);

        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let index = world.resource::<GuidIndex>();
        let (first, second) = (
            index.get(Guid::new(UID, 1)).unwrap(),
            index.get(Guid::new(UID, 2)).unwrap(),
        );
        on_field(&mut world, first, 0);
        on_field(&mut world, second, 1);
        world
            .entity_mut(player)
            .insert(PausableClock::new(5_000, crate::testing::START));
        crate::buff::recover_on_entry(&mut world, player);
        let added = |world: &World, avatar: Entity| -> Vec<(u32, bool)> {
            crate::buff::server_buff_list(world, avatar)
                .iter()
                .map(|buff| (buff.server_buff_id, buff.is_modifier_added))
                .collect()
        };
        assert_eq!(
            added(&world, first),
            [(HEAL.0, false), (FOREVER.0, true), (SHIELD.0, false)]
        );
        assert_eq!(added(&world, second), [(SHIELD.0, true)]);
    }

    #[test]
    fn a_running_buff_time_is_encoded_again_on_every_snapshot() {
        use crate::buff::add_avatar_buff;
        use crate::buff::testing::HEAL;

        let registry = registry();
        let (mut world, player, avatar) = fed_player(&registry);
        add_avatar_buff(&mut world, avatar, HEAL, 0).unwrap();
        let fed = Satiation {
            value: 50.0,
            penalty_s: 0.0,
            last_refresh_s: Some(1000.0),
        };
        world.entity_mut(avatar).insert(fed);
        registry.snapshot_player(&mut world, player).unwrap();
        world
            .get_mut::<PausableClock>(player)
            .unwrap()
            .resume(crate::testing::START.saturating_add(std::time::Duration::from_secs(10)));

        let envelope = registry
            .snapshot_player(&mut world, player)
            .unwrap()
            .envelope;

        let blob = &envelope.components[AVATAR_COMBAT_STATE.tag];
        let bin = AvatarCombatStateCompBin::decode(&blob.data).unwrap();
        assert_eq!(bin.avatars[0].buffs[0].left_ms, 21_000);
        assert!(bin.avatars[0].satiation < 50.0);
    }

    #[test]
    fn a_decayed_satiation_is_written_back_and_no_longer_encoded() {
        use open_shen_types::UnixMillis;

        use crate::satiation::add_satiation;

        let registry = registry();
        let (mut world, player, avatar) = fed_player(&registry);
        add_satiation(&mut world, player, &[avatar], 30.0, 0.0, 1);
        registry.snapshot_player(&mut world, player).unwrap();

        let later = UnixMillis(crate::testing::START.0 + 102_000);
        world.resource_mut::<WallClock>().set(later);
        advance_clocks(&mut world);
        fire_due(&mut world, &mut |_| {});
        let settled = registry.snapshot_player(&mut world, player).unwrap();
        let again = registry.snapshot_player(&mut world, player).unwrap();

        let blob = &settled.envelope.components[AVATAR_COMBAT_STATE.tag];
        let bin = AvatarCombatStateCompBin::decode(&blob.data).unwrap();
        assert_eq!(bin.avatars[0].satiation, 0.0);
        assert_eq!(again.encoded, 0);
    }

    #[test]
    fn satiation_is_saved_refreshed_to_the_save_time() {
        let registry = registry();
        let (mut world, player, avatar) = fed_player(&registry);
        let fed = Satiation {
            value: 120.0,
            penalty_s: 30.0,
            last_refresh_s: Some(990.0),
        };
        world.entity_mut(avatar).insert(fed);

        let world = restored(&registry, &mut world, player);

        let avatar = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        let loaded = Satiation {
            value: 120.0,
            penalty_s: 20.0,
            last_refresh_s: None,
        };
        assert_eq!(world.get::<Satiation>(avatar), Some(&loaded));
    }

    #[test]
    fn a_loaded_full_avatar_decays_from_the_load_as_the_burst_says() {
        use crate::satiation::{
            SatiationParams, avatar_satiation_data, satiation_full, start_decay_on_load,
        };

        let registry = registry();
        let (mut world, player, avatar) = fed_player(&registry);
        let full = Satiation {
            value: 120.0,
            penalty_s: 20.0,
            last_refresh_s: Some(1000.0),
        };
        world.entity_mut(avatar).insert(full);
        let mut world = restored(&registry, &mut world, player);
        world.init_resource::<SatiationParams>();
        let player = world.resource::<PlayerIndex>().get(UID).unwrap();
        let avatar = world
            .resource::<GuidIndex>()
            .get(Guid::new(UID, 1))
            .unwrap();
        let at = |world: &mut World, seconds: u64| {
            let clock = PausableClock::new(seconds * 1000, crate::testing::START);
            world.entity_mut(player).insert(clock);
        };
        let times = |world: &World| {
            let data = avatar_satiation_data(world, avatar).unwrap();
            (data.finish_time, data.penalty_finish_time)
        };

        at(&mut world, 5_000);
        start_decay_on_load(&mut world, player);
        assert_eq!(times(&world), (5_420.0, 5_020.0));
        at(&mut world, 5_010);
        assert_eq!(times(&world), (5_420.0, 5_020.0));
        at(&mut world, 5_080);
        assert!(satiation_full(&world, avatar));
        at(&mut world, 5_090);
        assert!(!satiation_full(&world, avatar));
    }
}
