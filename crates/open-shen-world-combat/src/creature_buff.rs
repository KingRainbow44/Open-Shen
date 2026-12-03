//! Server buffs on monsters and gadgets, official `CreatureBuffComp`.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneEntityInfo, ServerBuff};
use open_shen_resources::BuffStackType;
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::buff::{BuffId, BuffTime, Rule, ServerBuffUid, extended, type_code};
use crate::config::CombatConfig;
use crate::error::CombatError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub group: u32,
    /// On the wall clock, as official `getNow`; never paused.
    pub time: BuffTime,
    /// The smallest id no other buff of this creature holds.
    pub modifier_id: u32,
}

/// On a monster or gadget: its buffs in add order and its own uid counter.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct CreatureBuffs {
    last_uid: u32,
    buffs: Vec<CreatureBuff>,
}

impl CreatureBuffs {
    pub fn iter(&self) -> impl Iterator<Item = &CreatureBuff> {
        self.buffs.iter()
    }

    /// Official `addBuff(id, time)` past the row lookup; returns when the new or extended one ends.
    pub(crate) fn add(
        &mut self,
        buff: BuffId,
        rule: Rule,
        duration_ms: u32,
        now_ms: u64,
    ) -> BuffTime {
        let time = rule.start(duration_ms, now_ms);

        match rule.stack {
            BuffStackType::Refresh => self.remove(buff),
            BuffStackType::Extend => {
                if let Some(held) = self.buffs.iter_mut().find(|held| held.id == buff) {
                    if let Some(longer) = extended(held.time, time, now_ms) {
                        held.time = longer;
                    }
                    return held.time;
                }
            }
            BuffStackType::Stack => {}
        }
        if rule.group != 0 {
            self.buffs
                .retain(|held| held.id == buff || held.group != rule.group);
        }

        self.last_uid += 1;
        let modifier_id = (1..)
            .find(|id| self.buffs.iter().all(|held| held.modifier_id != *id))
            .expect("a creature holds fewer than u32::MAX buffs");
        self.buffs.push(CreatureBuff {
            uid: ServerBuffUid(self.last_uid),
            id: buff,
            group: rule.group,
            time,
            modifier_id,
        });

        self.sweep(now_ms);
        time
    }

    /// Official `delBuff`: every entry of the id.
    pub(crate) fn remove(&mut self, buff: BuffId) {
        self.buffs.retain(|held| held.id != buff);
    }

    /// Official `onMsTimer`.
    pub(crate) fn sweep(&mut self, now_ms: u64) {
        self.buffs.retain(|held| !held.time.is_expired(now_ms));
    }

    /// A timer due at the rewind may have fired first and found nothing, so this sweeps too.
    fn rewind(&mut self, back_ms: u64, now_ms: u64) {
        for held in &mut self.buffs {
            if let BuffTime::Until(at) = &mut held.time {
                *at = at.saturating_sub(back_ms);
            }
        }
        self.sweep(now_ms);
    }
}

/// A lowered admin offset: each buff keeps the time it had left, as its timer did.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = u64::try_from(rewound.back.as_millis()).unwrap_or(u64::MAX);
    let now = world.resource::<WallClock>().now().0;

    let mut holders = world.query::<&mut CreatureBuffs>();
    for mut buffs in holders.iter_mut(world) {
        buffs.rewind(back, now);
    }
}

/// Official `CreatureBuffComp::addBuff`; `duration_ms` 0 takes the row's `time`.
pub fn add_creature_buff(
    world: &mut World,
    creature: Entity,
    buff: BuffId,
    duration_ms: u32,
) -> Result<(), CombatError> {
    if !world.resource::<CombatConfig>().creature_buffs {
        return Err(CombatError::CreatureBuffsOff);
    }
    if world.get::<InScene>(creature).is_none() {
        debug!("{creature} is in no scene, so buff {} is not added", buff.0);
        return Ok(());
    }

    let data = &world.resource::<GameData>().0;
    let row = data.item().buffs.get(buff.0);
    let rule = Rule::of(row.ok_or(CombatError::UnknownBuff(buff))?);
    let now = world.resource::<WallClock>().now().0;

    let mut entity = world.entity_mut(creature);
    let mut buffs = entity.entry::<CreatureBuffs>().or_default().into_mut();
    let time = buffs.add(buff, rule, duration_ms, now);

    schedule_expiry(world, creature, time, now);
    Ok(())
}

/// Official `CreatureBuffComp::delBuff`.
pub fn del_creature_buff(world: &mut World, creature: Entity, buff: BuffId) {
    if let Some(mut buffs) = world.get_mut::<CreatureBuffs>(creature) {
        buffs.remove(buff);
    }
}

/// A wall clock timer at the expiry; an extended or deleted buff leaves a timer that finds nothing.
fn schedule_expiry(world: &mut World, creature: Entity, time: BuffTime, now: u64) {
    let BuffTime::Until(at) = time else {
        return;
    };
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(at.saturating_sub(now)),
        repeat: Repeat::Once,
        owner: creature,
        callback: on_expiry,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        debug!("{creature}'s buff expiry was not scheduled: {error}");
    }
}

fn on_expiry(world: &mut World, fired: Fired) {
    let now = world.resource::<WallClock>().now().0;
    if let Some(mut buffs) = world.get_mut::<CreatureBuffs>(fired.owner) {
        buffs.sweep(now);
    }
}

/// Official `CreatureBuffComp::toClient`, the appear info's own `server_buff_list`.
pub(crate) fn fill_entity_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(buffs) = world.get::<CreatureBuffs>(entity) else {
        return;
    };
    let mut list: Vec<ServerBuff> = buffs
        .iter()
        .map(|buff| ServerBuff {
            server_buff_uid: buff.uid.0,
            server_buff_id: buff.id.0,
            server_buff_type: type_code(world, buff.id),
            instanced_modifier_id: buff.modifier_id,
            ..ServerBuff::default()
        })
        .collect();
    // Official walks a multimap by buff id; the sort is stable, so one id keeps its add order.
    list.sort_by_key(|buff| buff.server_buff_id);

    info.server_buff_list = list;
}

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityCategory, UnixMillis};
    use open_shen_world_scene::entity::EntityKind;

    use super::*;
    use crate::buff::testing::{
        EXTENDED, FOREVER, HEAL, HEAL_2, SHIELD, STACKED, insert_buff_data,
    };
    use crate::testing::{START, Scene};

    const NOW: u64 = 1_000_000;

    fn rule(time_s: f32, group: u32, stack: BuffStackType) -> Rule {
        Rule {
            time_s,
            group,
            stack,
        }
    }

    fn held(buffs: &CreatureBuffs) -> Vec<(u32, BuffId, BuffTime, u32)> {
        buffs
            .iter()
            .map(|buff| (buff.uid.0, buff.id, buff.time, buff.modifier_id))
            .collect()
    }

    #[test]
    fn an_added_buff_takes_the_next_uid_and_the_smallest_free_modifier_id() {
        let mut buffs = CreatureBuffs::default();

        let first = buffs.add(HEAL, rule(31.0, 0, BuffStackType::Refresh), 0, NOW);
        buffs.add(SHIELD, rule(-1.0, 0, BuffStackType::Refresh), 5_000, NOW);
        buffs.remove(HEAL);
        buffs.add(HEAL_2, rule(10.0, 0, BuffStackType::Refresh), 2_000, NOW);

        assert_eq!(first, BuffTime::Until(NOW + 31_000));
        assert_eq!(
            held(&buffs),
            [
                (2, SHIELD, BuffTime::Permanent, 2),
                (3, HEAL_2, BuffTime::Until(NOW + 2_000), 1),
            ]
        );
    }

    #[test]
    fn a_refreshed_buff_replaces_the_held_one_and_a_group_mate_goes() {
        let mut buffs = CreatureBuffs::default();
        buffs.add(HEAL, rule(31.0, 10, BuffStackType::Refresh), 0, NOW);

        buffs.add(HEAL, rule(31.0, 10, BuffStackType::Refresh), 0, NOW + 1_000);
        buffs.add(
            HEAL_2,
            rule(31.0, 10, BuffStackType::Refresh),
            0,
            NOW + 2_000,
        );

        assert_eq!(
            held(&buffs),
            [(3, HEAL_2, BuffTime::Until(NOW + 33_000), 1)]
        );
    }

    #[test]
    fn an_extended_buff_keeps_its_uid_and_a_stacked_one_is_held_twice() {
        let mut buffs = CreatureBuffs::default();
        buffs.add(EXTENDED, rule(10.0, 0, BuffStackType::Extend), 0, NOW);
        buffs.add(STACKED, rule(10.0, 0, BuffStackType::Stack), 0, NOW);

        let extended = buffs.add(
            EXTENDED,
            rule(10.0, 0, BuffStackType::Extend),
            0,
            NOW + 4_000,
        );
        buffs.add(STACKED, rule(10.0, 0, BuffStackType::Stack), 0, NOW);

        assert_eq!(extended, BuffTime::Until(NOW + 20_000));
        let ids: Vec<_> = held(&buffs)
            .iter()
            .map(|(uid, id, _, _)| (*uid, *id))
            .collect();
        assert_eq!(ids, [(1, EXTENDED), (2, STACKED), (3, STACKED)]);
    }

    #[test]
    fn a_sweep_drops_only_the_expired_buffs() {
        let mut buffs = CreatureBuffs::default();
        buffs.add(HEAL, rule(1.0, 0, BuffStackType::Refresh), 0, NOW);
        buffs.add(FOREVER, rule(-1.0, 0, BuffStackType::Refresh), 0, NOW);

        buffs.sweep(NOW + 999);
        assert_eq!(buffs.iter().count(), 2);
        buffs.sweep(NOW + 1_000);

        let ids: Vec<_> = buffs.iter().map(|buff| buff.id).collect();
        assert_eq!(ids, [FOREVER]);
    }

    fn stage(creature_buffs: bool) -> (Scene, Entity) {
        let mut scene = Scene::new();
        insert_buff_data(&mut scene.world);
        scene.world.resource_mut::<CombatConfig>().creature_buffs = creature_buffs;
        let gadget = scene.gadget();
        (scene, gadget)
    }

    fn ids(scene: &Scene, creature: Entity) -> Vec<BuffId> {
        let buffs = scene.world.get::<CreatureBuffs>(creature);
        buffs
            .into_iter()
            .flat_map(|buffs| buffs.iter().map(|buff| buff.id))
            .collect()
    }

    fn pass(scene: &mut Scene, ms: u64) {
        let now = scene.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + ms);
        scene.world.resource_mut::<WallClock>().set(later);
        fire_due(&mut scene.world, &mut |_| {});
    }

    #[test]
    fn a_creature_buff_expires_on_the_wall_clock() {
        let (mut scene, gadget) = stage(true);

        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();
        add_creature_buff(&mut scene.world, gadget, FOREVER, 0).unwrap();
        pass(&mut scene, 30_999);
        assert_eq!(ids(&scene, gadget), [HEAL, FOREVER]);
        pass(&mut scene, 1);

        assert_eq!(ids(&scene, gadget), [FOREVER]);
    }

    #[test]
    fn creature_buffs_take_any_row_type_and_refuse_an_unknown_one() {
        let (mut scene, gadget) = stage(true);

        add_creature_buff(&mut scene.world, gadget, SHIELD, 0).unwrap();
        let unknown = add_creature_buff(&mut scene.world, gadget, BuffId(1), 0);

        assert!(matches!(unknown, Err(CombatError::UnknownBuff(_))));
        assert_eq!(ids(&scene, gadget), [SHIELD]);
    }

    #[test]
    fn creature_buffs_are_off_by_default_as_official() {
        let (mut scene, gadget) = stage(CombatConfig::default().creature_buffs);

        let added = add_creature_buff(&mut scene.world, gadget, HEAL, 0);

        assert!(matches!(added, Err(CombatError::CreatureBuffsOff)));
        assert_eq!(ids(&scene, gadget), []);
    }

    #[test]
    fn a_deleted_creature_buff_leaves_the_others() {
        let (mut scene, gadget) = stage(true);
        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();
        add_creature_buff(&mut scene.world, gadget, SHIELD, 0).unwrap();

        del_creature_buff(&mut scene.world, gadget, HEAL);

        assert_eq!(ids(&scene, gadget), [SHIELD]);
    }

    #[test]
    fn the_appear_info_lists_the_creatures_buffs_without_a_notify() {
        let (mut scene, gadget) = stage(true);
        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();

        let mut info = SceneEntityInfo::default();
        fill_entity_info(&scene.world, gadget, &mut info);

        let buff = ServerBuff {
            server_buff_uid: 1,
            server_buff_id: HEAL.0,
            server_buff_type: 1,
            instanced_modifier_id: 1,
            ..ServerBuff::default()
        };
        assert_eq!(info.server_buff_list, [buff]);
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn the_appear_info_lists_the_buffs_by_ascending_id() {
        let (mut scene, gadget) = stage(true);
        add_creature_buff(&mut scene.world, gadget, SHIELD, 0).unwrap();
        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();

        let mut info = SceneEntityInfo::default();
        fill_entity_info(&scene.world, gadget, &mut info);

        let listed: Vec<_> = info
            .server_buff_list
            .iter()
            .map(|buff| (buff.server_buff_uid, buff.server_buff_id))
            .collect();
        assert_eq!(listed, [(2, HEAL.0), (1, SHIELD.0)]);
    }

    #[test]
    fn a_creature_out_of_any_scene_takes_no_buff() {
        let (mut scene, _) = stage(true);
        let gadget = scene.world.spawn(EntityKind(EntityCategory::Gadget)).id();

        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();

        assert_eq!(ids(&scene, gadget), []);
    }

    fn rewind(scene: &mut Scene, to: UnixMillis) {
        let back = rewind_wall_clock(&mut scene.world, to);
        on_clock_rewound(&mut scene.world, &WallClockRewound { back });
    }

    #[test]
    fn a_creature_buff_keeps_the_time_it_had_left_across_a_rewind() {
        let (mut scene, gadget) = stage(true);
        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();
        pass(&mut scene, 10_000);

        rewind(&mut scene, START);
        pass(&mut scene, 20_999);
        assert_eq!(ids(&scene, gadget), [HEAL]);
        pass(&mut scene, 1);

        assert_eq!(ids(&scene, gadget), []);
    }

    #[test]
    fn a_creature_buff_due_at_a_rewind_still_goes() {
        let (mut scene, gadget) = stage(true);
        add_creature_buff(&mut scene.world, gadget, HEAL, 0).unwrap();
        let due = UnixMillis(START.0 + 31_000);
        scene.world.resource_mut::<WallClock>().set(due);

        let back = rewind_wall_clock(&mut scene.world, UnixMillis(START.0 + 21_000));
        fire_due(&mut scene.world, &mut |_| {});
        on_clock_rewound(&mut scene.world, &WallClockRewound { back });

        assert_eq!(ids(&scene, gadget), []);
    }
}
