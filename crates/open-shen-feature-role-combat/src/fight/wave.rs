use std::collections::{BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatFightMonster, RoleCombatLevelFightRow};
use open_shen_types::{ConfigId, GroupId};

use crate::fight::level::monster_level;
use crate::run::{Fight, RoleCombat};

/// Above every member the act groups' scripts name.
const FIRST_CONFIG: u32 = 10_000;

/// What wins an act and what loses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActRule {
    /// Every opponent, within the limit when there is one.
    Clear,
    /// Every opponent or the end of the limit.
    Timed,
    /// The monolith stands until the countdown ends.
    Guard,
    /// The team stands until the countdown ends.
    Survive,
}

impl ActRule {
    const GUARD_TYPES: [u32; 4] = [3, 4, 7, 8];
    const TIMED_TYPES: [u32; 2] = [9, 10];
    const SURVIVE_TYPE: u32 = 14;

    /// By `RoleCombatLevelDescExcelConfigData` id.
    fn of(level_type: u32) -> Self {
        if Self::GUARD_TYPES.contains(&level_type) {
            Self::Guard
        } else if Self::TIMED_TYPES.contains(&level_type) {
            Self::Timed
        } else if level_type == Self::SURVIVE_TYPE {
            Self::Survive
        } else {
            Self::Clear
        }
    }

    /// Do opponents keep coming until the countdown ends?
    fn is_endless(self) -> bool {
        matches!(self, Self::Guard | Self::Survive)
    }
}

/// The act under way as the game's seam stages it.
#[derive(Clone, Debug, PartialEq)]
pub struct ActFight {
    pub group: GroupId,
    pub rule: ActRule,
    /// In seconds, 0 for none.
    pub time_limit: u32,
    /// The seconds each kill takes off the countdown.
    pub kill_time: u32,
    pub monster_level: u32,
    pub waves: ActWaves,
}

/// One opponent to bring in.
#[derive(Clone, Debug, PartialEq)]
pub struct ActMonster {
    pub config_id: ConfigId,
    pub monster: RoleCombatFightMonster,
}

/// An act's opponents: whole waves in order, or a stream keeping a few up at once.
#[derive(Clone, Debug, PartialEq)]
pub struct ActWaves {
    waiting: VecDeque<Vec<RoleCombatFightMonster>>,
    stream: Option<Stream>,
    alive: BTreeSet<ConfigId>,
    brought: u32,
    total: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
struct Stream {
    monsters: Vec<RoleCombatFightMonster>,
    at_once: usize,
    next: usize,
    is_endless: bool,
}

impl Stream {
    fn next(&mut self) -> Option<RoleCombatFightMonster> {
        if self.is_endless {
            self.next %= self.monsters.len().max(1);
        }

        let monster = self.monsters.get(self.next).cloned();
        self.next += 1;

        monster
    }
}

impl ActWaves {
    fn new(row: &RoleCombatLevelFightRow, rule: ActRule, affix_ids: &[u32]) -> Self {
        let strengthened = |monster: &RoleCombatFightMonster| {
            let mut monster = monster.clone();
            monster.affix_ids.extend(affix_ids);

            monster
        };
        let mut waiting: VecDeque<Vec<_>> = row
            .waves
            .iter()
            .map(|wave| wave.iter().map(strengthened).collect())
            .collect();

        let count: usize = waiting.iter().map(Vec::len).sum();
        let total = u32::try_from(count).ok().filter(|_| !rule.is_endless());

        let at_once = usize::try_from(row.at_once).unwrap_or(usize::MAX);
        let stream = (at_once > 0).then(|| Stream {
            monsters: waiting.drain(..).flatten().collect(),
            at_once,
            next: 0,
            is_endless: rule.is_endless(),
        });

        Self {
            waiting,
            stream,
            alive: BTreeSet::new(),
            brought: 0,
            total,
        }
    }

    /// Every opponent of the act, those already brought in too, `None` when they never run out.
    pub fn total(&self) -> Option<u32> {
        self.total
    }

    /// The opponents the act opens with.
    pub fn open(&mut self) -> Vec<ActMonster> {
        let monsters = match &mut self.stream {
            Some(stream) => (0..stream.at_once).map_while(|_| stream.next()).collect(),
            None => self.waiting.pop_front().unwrap_or_default(),
        };

        self.bring(monsters)
    }

    /// The opponents that follow one that is gone, none for a monster of no wave.
    pub fn gone(&mut self, config_id: ConfigId) -> Vec<ActMonster> {
        if !self.alive.remove(&config_id) {
            return Vec::new();
        }

        let monsters = match &mut self.stream {
            Some(stream) => stream.next().into_iter().collect(),
            None if self.alive.is_empty() => self.waiting.pop_front().unwrap_or_default(),
            None => Vec::new(),
        };

        self.bring(monsters)
    }

    pub fn is_alive(&self, config_id: ConfigId) -> bool {
        self.alive.contains(&config_id)
    }

    /// Each opponent gets a config of its own, so a stream never reuses a living one's.
    fn bring(&mut self, monsters: Vec<RoleCombatFightMonster>) -> Vec<ActMonster> {
        monsters
            .into_iter()
            .map(|monster| {
                let config_id = ConfigId(FIRST_CONFIG + self.brought);
                self.brought += 1;
                self.alive.insert(config_id);

                ActMonster { config_id, monster }
            })
            .collect()
    }
}

/// For the game's seam on arriving in an act: its fight, while it is under way.
pub fn act_fight(world: &World, player: Entity) -> Option<ActFight> {
    let run = world.get::<RoleCombat>(player)?.run.as_ref()?;
    if run.fight != Fight::UnderWay {
        return None;
    }

    let data = &world.resource::<GameData>().0;
    let tables = data.role_combat();
    let (difficulty, act) = (run.difficulty.0, run.act);
    let level = tables.levels.get(act.level)?;
    let row = tables.fights.get((level.preview_id, level.level_type))?;
    let round = tables.rounds.get(act_round_key(difficulty, act))?;
    let rule = ActRule::of(level.level_type);

    Some(ActFight {
        group: round.group_id,
        rule,
        time_limit: row.time_limit,
        kill_time: row.kill_time,
        monster_level: monster_level(tables, difficulty, act)?,
        waves: ActWaves::new(row, rule, &round.affix_ids),
    })
}

/// `Server/RoleCombatRound.json`'s key of an act.
pub(crate) fn act_round_key(difficulty: u32, act: crate::fight::level::Act) -> (u32, u32, u32) {
    let round = if act.is_tarot() { 0 } else { act.round };

    (difficulty, round, act.tarot)
}

#[cfg(test)]
mod tests {
    use open_shen_types::MonsterId;

    use super::*;
    use crate::testing::*;

    fn monster(id: u32) -> RoleCombatFightMonster {
        RoleCombatFightMonster {
            monster_id: MonsterId(id),
            affix_ids: vec![1031],
            ..RoleCombatFightMonster::default()
        }
    }

    fn waves(ids: &[&[u32]], at_once: u32, rule: ActRule) -> ActWaves {
        let row = RoleCombatLevelFightRow {
            at_once,
            waves: ids
                .iter()
                .map(|wave| wave.iter().copied().map(monster).collect())
                .collect(),
            ..RoleCombatLevelFightRow::default()
        };

        ActWaves::new(&row, rule, &[1540, 9009])
    }

    fn ids(brought: &[ActMonster]) -> Vec<u32> {
        brought.iter().map(|one| one.monster.monster_id.0).collect()
    }

    #[test]
    fn a_wave_comes_only_once_the_last_one_is_gone() {
        let mut waves = waves(&[&[1, 2], &[3]], 0, ActRule::Clear);

        let first = waves.open();
        let after_one = waves.gone(first[0].config_id);
        let after_both = waves.gone(first[1].config_id);
        let after_all = waves.gone(after_both[0].config_id);

        assert_eq!((ids(&first), ids(&after_one)), (vec![1, 2], vec![]));
        assert_eq!((ids(&after_both), ids(&after_all)), (vec![3], vec![]));
    }

    #[test]
    fn a_stream_brings_one_opponent_for_each_one_gone_until_it_runs_out() {
        let mut waves = waves(&[&[1, 2, 3]], 2, ActRule::Timed);

        let first = waves.open();
        let third = waves.gone(first[0].config_id);
        let none = waves.gone(first[1].config_id);

        assert_eq!((ids(&first), ids(&third)), (vec![1, 2], vec![3]));
        assert!(none.is_empty());
    }

    #[test]
    fn an_endless_stream_starts_over_with_new_configs() {
        let mut waves = waves(&[&[1, 2]], 2, ActRule::Survive);

        let first = waves.open();
        let again = waves.gone(first[0].config_id);

        assert_eq!(ids(&again), [1]);
        assert_ne!(again[0].config_id, first[0].config_id);
        assert_eq!(waves.total(), None);
    }

    #[test]
    fn a_monster_of_no_wave_brings_nothing() {
        let mut waves = waves(&[&[1], &[2]], 0, ActRule::Clear);
        waves.open();

        assert!(waves.gone(ConfigId(1005)).is_empty());
    }

    #[test]
    fn every_opponent_counts_and_carries_the_round_s_affixes() {
        let mut waves = waves(&[&[1, 2], &[3]], 0, ActRule::Clear);

        let opening = waves.open();

        assert_eq!(opening[0].monster.affix_ids, [1031, 1540, 9009]);
        assert_eq!(waves.total(), Some(3));
    }

    #[test]
    fn a_level_type_names_its_rule() {
        let cases = [
            (1, ActRule::Clear),
            (5, ActRule::Clear),
            (7, ActRule::Guard),
            (9, ActRule::Timed),
            (13, ActRule::Clear),
            (14, ActRule::Survive),
        ];

        for (level_type, rule) in cases {
            assert_eq!(ActRule::of(level_type), rule, "{level_type}");
        }
    }

    #[test]
    fn the_fight_under_way_is_staged_from_its_level_and_round() {
        let harness = in_act();

        let fight = act_fight(&harness.world, harness.player).unwrap();

        assert_eq!((fight.group, fight.rule), (ACT_GROUP, ActRule::Clear));
        assert_eq!(fight.monster_level, ROUND_MONSTER_LEVEL + 1);
        assert_eq!(fight.waves.total(), Some(1));
    }

    #[test]
    fn no_fight_once_the_act_is_left_or_without_a_run() {
        let mut harness = in_act();
        crate::leave_act(&mut harness.world, harness.player);

        let left = act_fight(&harness.world, harness.player);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<RoleCombat>();
        let without_run = act_fight(&harness.world, harness.player);

        assert_eq!((left, without_run), (None, None));
    }
}
