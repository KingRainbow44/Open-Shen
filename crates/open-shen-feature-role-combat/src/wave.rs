use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatActMonster, RoleCombatActRow};
use open_shen_types::{ConfigId, GroupId};

use crate::fight::act_row;
use crate::run::{Fight, RoleCombat};

/// An act's monster waves in wave order; each wave lets the next in once its monsters all died.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActWaves {
    /// The waves still to come, the next one last.
    waiting: Vec<Vec<RoleCombatActMonster>>,
    alive: BTreeSet<(GroupId, ConfigId)>,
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
            alive: BTreeSet::new(),
        })
    }

    /// The next wave's monsters; `None` once every wave came.
    pub fn next_wave(&mut self) -> Option<Vec<RoleCombatActMonster>> {
        self.alive.clear();
        self.waiting.pop()
    }

    /// The monsters of the wave that did spawn; a wave none of them did is already clear.
    pub fn fighting(&mut self, spawned: impl IntoIterator<Item = (GroupId, ConfigId)>) {
        self.alive.extend(spawned);
    }

    /// True when the death was the current wave's last; any other monster changes nothing.
    pub fn died(&mut self, group: GroupId, config: ConfigId) -> bool {
        self.alive.remove(&(group, config)) && self.alive.is_empty()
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

    fn keys(monsters: &[RoleCombatActMonster]) -> Vec<(GroupId, ConfigId)> {
        monsters
            .iter()
            .map(|monster| (monster.group_id, monster.config_id))
            .collect()
    }

    #[test]
    fn waves_come_in_wave_order_whatever_the_row_order() {
        let row = act(vec![
            wave(2, vec![monster(1006)]),
            wave(1, vec![monster(1001), monster(1002)]),
        ]);

        let mut waves = ActWaves::of(&row).unwrap();

        assert_eq!(configs(&waves.next_wave().unwrap()), [1001, 1002]);
        assert_eq!(configs(&waves.next_wave().unwrap()), [1006]);
        assert_eq!(waves.next_wave(), None);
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

        assert_eq!(configs(&waves.next_wave().unwrap()), [1001]);
        assert_eq!(configs(&waves.next_wave().unwrap()), [1003]);
        assert_eq!(waves.next_wave(), None);
    }

    #[test]
    fn only_the_last_death_of_a_wave_clears_it() {
        let row = act(vec![wave(1, vec![monster(1001), monster(1002)])]);
        let mut waves = ActWaves::of(&row).unwrap();
        let first = waves.next_wave().unwrap();
        waves.fighting(keys(&first));

        let deaths = [
            waves.died(GROUP, ConfigId(1001)),
            waves.died(GROUP, ConfigId(1001)),
            waves.died(GROUP, ConfigId(1002)),
        ];

        assert_eq!(deaths, [false, false, true]);
    }

    #[test]
    fn a_monster_outside_the_wave_clears_nothing() {
        let row = act(vec![wave(1, vec![monster(1001)])]);
        let mut waves = ActWaves::of(&row).unwrap();
        let first = waves.next_wave().unwrap();
        waves.fighting(keys(&first));

        let other_config = waves.died(GROUP, ConfigId(1099));
        let other_group = waves.died(GroupId(248_002_001), ConfigId(1001));

        assert!(!other_config && !other_group);
    }

    #[test]
    fn only_the_spawned_monsters_of_a_wave_are_waited_on() {
        let row = act(vec![wave(1, vec![monster(1001), monster(1002)])]);
        let mut waves = ActWaves::of(&row).unwrap();
        waves.next_wave().unwrap();
        waves.fighting([(GROUP, ConfigId(1002))]);

        assert!(waves.died(GROUP, ConfigId(1002)));
    }

    #[test]
    fn a_death_before_any_wave_fights_clears_nothing() {
        let row = act(vec![wave(1, vec![monster(1001)])]);
        let mut waves = ActWaves::of(&row).unwrap();

        assert!(!waves.died(GROUP, ConfigId(1001)));
    }

    #[test]
    fn the_fight_under_way_takes_its_act_row_s_waves() {
        let harness = in_act();

        let mut waves = act_waves(&harness.world, harness.player).unwrap();

        assert_eq!(keys(&waves.next_wave().unwrap()), [ACT_WAVE_MONSTER]);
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
