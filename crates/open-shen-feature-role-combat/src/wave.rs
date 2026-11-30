use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatActMonster, RoleCombatActRow};
use open_shen_types::{ConfigId, GroupId};
use tracing::warn;

use crate::fight::act_row;
use crate::run::{Fight, RoleCombat};

/// An act's monster waves in wave order; each wave lets the next in once its monsters are gone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActWaves {
    /// The waves still to come, the next one last.
    waiting: Vec<Vec<RoleCombatActMonster>>,
    alive: BTreeMap<(GroupId, ConfigId), RoleCombatActMonster>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextWave {
    Fighting,
    AllCleared,
}

impl ActWaves {
    /// `None` without a monster to spawn; a group 0 entry was a summon and never spawns.
    pub fn of(act: &RoleCombatActRow) -> Option<Self> {
        let mut waves: Vec<_> = act.waves.iter().collect();
        waves.sort_by_key(|wave| wave.wave);

        let waiting: Vec<Vec<_>> = waves
            .into_iter()
            .rev()
            .map(|wave| {
                wave.monsters
                    .iter()
                    .filter(|monster| monster.group_id.0 != 0)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .filter(|monsters| !monsters.is_empty())
            .collect();

        (!waiting.is_empty()).then(|| Self {
            waiting,
            alive: BTreeMap::new(),
        })
    }

    /// Spawns the next wave via `spawn`; a wave none of whose monsters spawn counts as cleared.
    pub fn next_wave(&mut self, mut spawn: impl FnMut(&RoleCombatActMonster) -> bool) -> NextWave {
        while let Some(wave) = self.waiting.pop() {
            self.alive = wave
                .into_iter()
                .filter(|monster| spawn(monster))
                .map(|monster| ((monster.group_id, monster.config_id), monster))
                .collect();
            if !self.alive.is_empty() {
                return NextWave::Fighting;
            }

            warn!("a Theater act wave spawned nothing, so it counts as cleared");
        }

        NextWave::AllCleared
    }

    /// True when it was the current wave's last monster; any other monster changes nothing.
    pub fn gone(&mut self, group: GroupId, config: ConfigId) -> bool {
        self.alive.remove(&(group, config)).is_some() && self.alive.is_empty()
    }

    /// The current wave's monsters of `group` not gone yet, for a group that loaded again.
    pub fn alive_in(&self, group: GroupId) -> Vec<RoleCombatActMonster> {
        self.alive
            .values()
            .filter(|monster| monster.group_id == group)
            .cloned()
            .collect()
    }
}

/// For the game's seam on arriving in an act: its row's waves, while the fight is under way.
pub fn act_waves(world: &World, player: Entity) -> Option<ActWaves> {
    let run = world.get::<RoleCombat>(player)?.run.as_ref()?;
    if run.fight != Fight::UnderWay {
        return None;
    }

    let data = &world.resource::<GameData>().0;
    act_row(&data.role_combat().acts, run, run.act).and_then(ActWaves::of)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::RoleCombatActWave;
    use open_shen_types::MonsterId;

    use super::*;
    use crate::testing::*;

    const GROUP: GroupId = GroupId(248_001_001);
    const OTHER_GROUP: GroupId = GroupId(248_002_001);

    fn monster(config: u32) -> RoleCombatActMonster {
        RoleCombatActMonster {
            group_id: GROUP,
            config_id: ConfigId(config),
            monster_id: MonsterId(26_250_201),
            level: 85,
            affix_ids: vec![1521, 9009],
        }
    }

    fn summon() -> RoleCombatActMonster {
        RoleCombatActMonster {
            group_id: GroupId(0),
            config_id: ConfigId(0),
            ..monster(0)
        }
    }

    fn wave(wave: u32, monsters: Vec<RoleCombatActMonster>) -> RoleCombatActWave {
        RoleCombatActWave { wave, monsters }
    }

    fn act(waves: Vec<RoleCombatActWave>) -> RoleCombatActRow {
        RoleCombatActRow {
            waves,
            ..RoleCombatActRow::default()
        }
    }

    fn configs(monsters: &[RoleCombatActMonster]) -> Vec<u32> {
        monsters.iter().map(|monster| monster.config_id.0).collect()
    }

    /// Each wave's configs as `next_wave` asks to spawn them, every one spawning.
    fn spawned_waves(waves: &mut ActWaves) -> Vec<Vec<u32>> {
        let mut spawned = Vec::new();
        loop {
            let mut wave = Vec::new();
            let next = waves.next_wave(|monster| {
                wave.push(monster.config_id.0);
                true
            });
            if next == NextWave::AllCleared {
                return spawned;
            }
            spawned.push(wave);
        }
    }

    #[test]
    fn waves_come_in_wave_order_whatever_the_row_order() {
        let row = act(vec![
            wave(2, vec![monster(1006)]),
            wave(1, vec![monster(1001), monster(1002)]),
        ]);

        let mut waves = ActWaves::of(&row).unwrap();

        assert_eq!(spawned_waves(&mut waves), [vec![1001, 1002], vec![1006]]);
    }

    #[test]
    fn a_row_without_a_spawnable_monster_has_no_waves() {
        let rows = [
            act(Vec::new()),
            act(vec![wave(1, Vec::new())]),
            act(vec![wave(1, vec![summon()])]),
        ];

        let waves: Vec<_> = rows.iter().map(ActWaves::of).collect();

        assert_eq!(waves, vec![None, None, None]);
    }

    #[test]
    fn summons_and_empty_waves_are_left_out() {
        let row = act(vec![
            wave(1, vec![monster(1001), summon()]),
            wave(2, vec![summon()]),
            wave(3, vec![monster(1003)]),
        ]);

        let mut waves = ActWaves::of(&row).unwrap();

        assert_eq!(spawned_waves(&mut waves), [vec![1001], vec![1003]]);
    }

    #[test]
    fn only_the_last_monster_of_a_wave_to_go_clears_it() {
        let row = act(vec![wave(1, vec![monster(1001), monster(1002)])]);
        let mut waves = ActWaves::of(&row).unwrap();
        waves.next_wave(|_| true);

        let gone = [
            waves.gone(GROUP, ConfigId(1001)),
            waves.gone(GROUP, ConfigId(1001)),
            waves.gone(GROUP, ConfigId(1002)),
        ];

        assert_eq!(gone, [false, false, true]);
    }

    #[test]
    fn a_monster_outside_the_wave_clears_nothing() {
        let row = act(vec![wave(1, vec![monster(1001)])]);
        let mut waves = ActWaves::of(&row).unwrap();
        waves.next_wave(|_| true);

        let other_config = waves.gone(GROUP, ConfigId(1099));
        let other_group = waves.gone(OTHER_GROUP, ConfigId(1001));

        assert!(!other_config && !other_group);
    }

    #[test]
    fn only_the_spawned_monsters_of_a_wave_are_waited_on() {
        let row = act(vec![wave(1, vec![monster(1001), monster(1002)])]);
        let mut waves = ActWaves::of(&row).unwrap();

        let next = waves.next_wave(|monster| monster.config_id == ConfigId(1002));

        assert_eq!(next, NextWave::Fighting);
        assert!(waves.gone(GROUP, ConfigId(1002)));
    }

    #[test]
    fn a_wave_none_of_whose_monsters_spawn_gives_way_to_the_next() {
        let row = act(vec![
            wave(1, vec![monster(1001)]),
            wave(2, vec![monster(1006)]),
        ]);
        let mut waves = ActWaves::of(&row).unwrap();

        let next = waves.next_wave(|monster| monster.config_id != ConfigId(1001));

        assert_eq!(next, NextWave::Fighting);
        assert!(waves.gone(GROUP, ConfigId(1006)));
    }

    #[test]
    fn waves_that_spawn_nothing_leave_nothing_to_fight() {
        let row = act(vec![
            wave(1, vec![monster(1001)]),
            wave(2, vec![monster(1006)]),
        ]);
        let mut waves = ActWaves::of(&row).unwrap();

        let next = waves.next_wave(|_| false);

        assert_eq!(next, NextWave::AllCleared);
        assert!(!waves.gone(GROUP, ConfigId(1001)));
    }

    #[test]
    fn a_monster_gone_before_any_wave_fights_clears_nothing() {
        let row = act(vec![wave(1, vec![monster(1001)])]);
        let mut waves = ActWaves::of(&row).unwrap();

        assert!(!waves.gone(GROUP, ConfigId(1001)));
    }

    #[test]
    fn a_group_loading_again_gets_back_only_its_monsters_still_up() {
        let other = RoleCombatActMonster {
            group_id: OTHER_GROUP,
            ..monster(1003)
        };
        let row = act(vec![wave(1, vec![monster(1001), monster(1002), other])]);
        let mut waves = ActWaves::of(&row).unwrap();
        waves.next_wave(|_| true);
        waves.gone(GROUP, ConfigId(1001));

        let again = waves.alive_in(GROUP);

        assert_eq!(configs(&again), [1002]);
    }

    #[test]
    fn the_fight_under_way_takes_its_act_row_s_waves() {
        let harness = in_act();

        let mut waves = act_waves(&harness.world, harness.player).unwrap();
        let mut first = Vec::new();
        waves.next_wave(|monster| {
            first.push((monster.group_id, monster.config_id));
            true
        });

        assert_eq!(first, [ACT_WAVE_MONSTER]);
    }

    #[test]
    fn no_waves_once_the_fight_ended_or_without_a_run() {
        let mut harness = in_act();
        crate::leave_act(&mut harness.world, harness.player);

        let left = act_waves(&harness.world, harness.player);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<RoleCombat>();
        let without_run = act_waves(&harness.world, harness.player);

        assert_eq!((left, without_run), (None, None));
    }
}
