//! Official `ChallengeType` and how `buildConditionAndParams` turns one into conditions.

/// Official `data::ChallengeType`; the excel names it with the `CHALLENGE_` prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChallengeType {
    KillCount = 1,
    KillCountInTime = 2,
    Survive = 3,
    TimeFly = 4,
    KillCountFast = 5,
    KillCountFrozenLess = 6,
    KillMonsterInTime = 7,
    TriggerInTime = 8,
    GuardHp = 9,
    KillCountGuardHp = 10,
    TriggerInTimeFly = 11,
    Trigger2AvoidTrigger1 = 12,
    FatherSuccInTime = 13,
    MonsterDamageCount = 14,
    ElementReactionCount = 15,
    FreezeEnemyInTime = 16,
    CrystalElementReactionCount = 17,
    SheildAbsorbDamageCount = 18,
    ElementTrial = 19,
    SwirlElementReactionCount = 20,
    DieLessInTime = 21,
    SurviveInTime = 22,
    TriggerCount = 23,
    LuaCount = 24,
    LuaInTime = 25,
}

impl ChallengeType {
    pub const ALL: [Self; 25] = [
        Self::KillCount,
        Self::KillCountInTime,
        Self::Survive,
        Self::TimeFly,
        Self::KillCountFast,
        Self::KillCountFrozenLess,
        Self::KillMonsterInTime,
        Self::TriggerInTime,
        Self::GuardHp,
        Self::KillCountGuardHp,
        Self::TriggerInTimeFly,
        Self::Trigger2AvoidTrigger1,
        Self::FatherSuccInTime,
        Self::MonsterDamageCount,
        Self::ElementReactionCount,
        Self::FreezeEnemyInTime,
        Self::CrystalElementReactionCount,
        Self::SheildAbsorbDamageCount,
        Self::ElementTrial,
        Self::SwirlElementReactionCount,
        Self::DieLessInTime,
        Self::SurviveInTime,
        Self::TriggerCount,
        Self::LuaCount,
        Self::LuaInTime,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::KillCount => "CHALLENGE_KILL_COUNT",
            Self::KillCountInTime => "CHALLENGE_KILL_COUNT_IN_TIME",
            Self::Survive => "CHALLENGE_SURVIVE",
            Self::TimeFly => "CHALLENGE_TIME_FLY",
            Self::KillCountFast => "CHALLENGE_KILL_COUNT_FAST",
            Self::KillCountFrozenLess => "CHALLENGE_KILL_COUNT_FROZEN_LESS",
            Self::KillMonsterInTime => "CHALLENGE_KILL_MONSTER_IN_TIME",
            Self::TriggerInTime => "CHALLENGE_TRIGGER_IN_TIME",
            Self::GuardHp => "CHALLENGE_GUARD_HP",
            Self::KillCountGuardHp => "CHALLENGE_KILL_COUNT_GUARD_HP",
            Self::TriggerInTimeFly => "CHALLENGE_TRIGGER_IN_TIME_FLY",
            Self::Trigger2AvoidTrigger1 => "CHALLENGE_TRIGGER2_AVOID_TRIGGER1",
            Self::FatherSuccInTime => "CHALLENGE_FATHER_SUCC_IN_TIME",
            Self::MonsterDamageCount => "CHALLENGE_MONSTER_DAMAGE_COUNT",
            Self::ElementReactionCount => "CHALLENGE_ELEMENT_REACTION_COUNT",
            Self::FreezeEnemyInTime => "CHALLENGE_FREEZE_ENEMY_IN_TIME",
            Self::CrystalElementReactionCount => "CHALLENGE_CRYSTAL_ELEMENT_REACTION_COUNT",
            Self::SheildAbsorbDamageCount => "CHALLENGE_SHEILD_ABSORB_DAMAGE_COUNT",
            Self::ElementTrial => "CHALLENGE_ELEMENT_TRIAL",
            Self::SwirlElementReactionCount => "CHALLENGE_SWIRL_ELEMENT_REACTION_COUNT",
            Self::DieLessInTime => "CHALLENGE_DIE_LESS_IN_TIME",
            Self::SurviveInTime => "CHALLENGE_SURVIVE_IN_TIME",
            Self::TriggerCount => "CHALLENGE_TRIGGER_COUNT",
            Self::LuaCount => "CHALLENGE_LUA_COUNT",
            Self::LuaInTime => "CHALLENGE_LUA_IN_TIME",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Official `data::ChallengeCondType`, the kinds this crate can feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondKind {
    InTime = 1,
    AllTime = 2,
    KillCount = 3,
    Survive = 4,
    TimeInc = 5,
    KillFast = 6,
    DownLess = 7,
    BeatenLess = 8,
    UnnaturalCount = 9,
    FrozenLess = 10,
    KillMonster = 11,
    Trigger = 12,
    GuardHp = 13,
    TimeDec = 14,
    ChildSucc = 15,
    ChildFail = 16,
    MonsterDamageCount = 18,
    ElementReactionCount = 19,
    FreezeEnemyInTime = 20,
    CrystalElementReactionCount = 21,
    SheildAbsorbDamageCount = 22,
    SwirlElementReactionCount = 23,
    DieLess = 24,
    Lua = 25,
}

/// One condition: its kind, the `ChallengeDataNotify` slot (0 sends none) and its own params.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CondSpec {
    pub kind: CondKind,
    pub param_index: u32,
    pub params: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composition {
    /// The script params after the type's padding.
    pub params: Vec<u32>,
    pub conds: Vec<CondSpec>,
    /// `DungeonChallengeBeginNotify.param_list`.
    pub display: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeError {
    /// Official -1: `FatherSuccInTime`, `ElementTrial`, or the shield count 043 cannot feed.
    Unsupported,
    /// Official -2: a condition reads past the padded params.
    MissingParams,
}

/// A condition's kind, `param_index` and the script param indices it reads.
type Slot = (CondKind, u32, &'static [usize]);

/// Official `ChallengeComp::buildConditionAndParams` for one challenge.
pub fn compose(
    kind: ChallengeType,
    params: &[u32],
    group_id: u32,
) -> Result<Composition, ComposeError> {
    use CondKind as C;

    let mut params = params.to_vec();
    let pad = |params: &mut Vec<u32>, steps: &[(usize, u32)]| {
        for &(max_len, value) in steps {
            if params.len() <= max_len {
                params.push(value);
            }
        }
    };
    match kind {
        ChallengeType::TriggerInTime => pad(&mut params, &[(4, 1), (5, 0), (6, 0)]),
        ChallengeType::TriggerInTimeFly => pad(&mut params, &[(4, 1), (5, group_id), (6, 1)]),
        ChallengeType::Trigger2AvoidTrigger1 => pad(&mut params, &[(6, 0), (7, 1)]),
        ChallengeType::TriggerCount => pad(&mut params, &[(3, 1), (4, 0), (5, 0)]),
        ChallengeType::LuaCount => pad(&mut params, &[(1, 1), (2, 0), (3, 0)]),
        ChallengeType::LuaInTime => pad(&mut params, &[(2, 1), (3, 0), (4, 0)]),
        _ => {}
    }
    let guard_hp_short = params.len() <= 4;
    let (conds, display): (&[Slot], &[usize]) = match kind {
        ChallengeType::KillCount => (&[(C::KillCount, 1, &[0, 1])], &[1]),
        ChallengeType::KillCountInTime => {
            (&[(C::InTime, 2, &[0]), (C::KillCount, 1, &[1, 2])], &[2, 0])
        }
        ChallengeType::Survive => (
            &[
                (C::AllTime, 1, &[0]),
                (C::Survive, 0, &[]),
                (C::TimeDec, 0, &[1]),
            ],
            &[0, 1],
        ),
        ChallengeType::TimeFly => (
            &[
                (C::InTime, 2, &[2]),
                (C::KillCount, 1, &[0, 1]),
                (C::TimeInc, 0, &[0, 3]),
            ],
            &[1, 2],
        ),
        ChallengeType::KillCountFast => (
            &[(C::KillFast, 2, &[1, 0]), (C::KillCount, 1, &[1, 2])],
            &[2, 0],
        ),
        ChallengeType::KillCountFrozenLess => (
            &[(C::KillCount, 1, &[0, 1]), (C::FrozenLess, 2, &[2])],
            &[1, 2],
        ),
        ChallengeType::KillMonsterInTime => {
            (&[(C::InTime, 1, &[0]), (C::KillMonster, 0, &[1, 2])], &[0])
        }
        ChallengeType::TriggerInTime => (
            &[(C::InTime, 1, &[0]), (C::Trigger, 2, &[1, 2, 3, 4, 6])],
            &[0, 3, 5],
        ),
        ChallengeType::GuardHp if guard_hp_short => (
            &[(C::AllTime, 2, &[0]), (C::GuardHp, 1, &[1, 2, 3])],
            &[3, 0],
        ),
        ChallengeType::GuardHp => (
            &[
                (C::AllTime, 2, &[0]),
                (C::GuardHp, 1, &[1, 2, 3]),
                (C::TimeDec, 0, &[4]),
            ],
            &[3, 0, 4],
        ),
        ChallengeType::KillCountGuardHp => (
            &[(C::KillCount, 1, &[0, 1]), (C::GuardHp, 2, &[0, 2, 3])],
            &[1, 3],
        ),
        ChallengeType::TriggerInTimeFly => (
            &[
                (C::InTime, 2, &[0]),
                (C::Trigger, 0, &[1, 2, 4, 6]),
                (C::TimeInc, 1, &[5, 3]),
            ],
            &[0],
        ),
        ChallengeType::Trigger2AvoidTrigger1 => (
            &[
                (C::Trigger, 1, &[0, 1, 2, 6]),
                (C::Trigger, 0, &[3, 4, 5, 7]),
            ],
            &[2],
        ),
        ChallengeType::DieLessInTime => (&[(C::AllTime, 1, &[0]), (C::DieLess, 2, &[1])], &[0, 1]),
        ChallengeType::SurviveInTime => (&[(C::InTime, 1, &[0]), (C::Survive, 0, &[])], &[0]),
        ChallengeType::TriggerCount => (&[(C::Trigger, 1, &[0, 1, 2, 3, 4])], &[2, 4, 5]),
        ChallengeType::LuaCount => (&[(C::Lua, 1, &[0, 1, 2])], &[0, 2, 3]),
        ChallengeType::LuaInTime => (&[(C::InTime, 1, &[0]), (C::Lua, 2, &[1, 2, 3])], &[0, 1, 4]),
        ChallengeType::MonsterDamageCount => (&[(C::MonsterDamageCount, 1, &[0])], &[0]),
        ChallengeType::ElementReactionCount => (&[(C::ElementReactionCount, 1, &[0, 1])], &[1]),
        ChallengeType::FreezeEnemyInTime => (&[(C::FreezeEnemyInTime, 1, &[0, 1])], &[]),
        ChallengeType::CrystalElementReactionCount => (
            &[(C::CrystalElementReactionCount, 1, &[0, 1, 2, 3, 4])],
            &[4],
        ),
        ChallengeType::SwirlElementReactionCount => {
            (&[(C::SwirlElementReactionCount, 1, &[0, 1, 2, 3, 4])], &[4])
        }
        ChallengeType::SheildAbsorbDamageCount => (&[(C::SheildAbsorbDamageCount, 1, &[0])], &[0]),
        ChallengeType::FatherSuccInTime | ChallengeType::ElementTrial => {
            return Err(ComposeError::Unsupported);
        }
    };
    let at = |index: usize| params.get(index).copied().unwrap_or(0);
    let needed = conds
        .iter()
        .flat_map(|(_, _, indices)| indices.iter())
        .map(|index| index + 1)
        .max()
        .unwrap_or(0);
    if needed > params.len() {
        return Err(ComposeError::MissingParams);
    }
    let conds = conds
        .iter()
        .map(|(kind, param_index, indices)| CondSpec {
            kind: *kind,
            param_index: *param_index,
            params: indices.iter().map(|index| at(*index)).collect(),
        })
        .collect();
    let display = display.iter().map(|index| at(*index)).collect();
    Ok(Composition {
        params,
        conds,
        display,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: CondKind, param_index: u32, params: &[u32]) -> CondSpec {
        CondSpec {
            kind,
            param_index,
            params: params.to_vec(),
        }
    }

    #[test]
    fn kill_count_in_time_splits_time_group_and_count() {
        let built = compose(ChallengeType::KillCountInTime, &[60, 133, 8, 0], 133).unwrap();
        assert_eq!(
            built.conds,
            [
                spec(CondKind::InTime, 2, &[60]),
                spec(CondKind::KillCount, 1, &[133, 8]),
            ]
        );
        assert_eq!(built.display, [8, 60]);
    }

    #[test]
    fn param_index_matches_the_official_table_for_every_type() {
        let params = [1, 2, 3, 4, 5, 6, 7, 8];
        let expected: &[(ChallengeType, &[(CondKind, u32)])] = &[
            (ChallengeType::KillCount, &[(CondKind::KillCount, 1)]),
            (
                ChallengeType::Survive,
                &[
                    (CondKind::AllTime, 1),
                    (CondKind::Survive, 0),
                    (CondKind::TimeDec, 0),
                ],
            ),
            (
                ChallengeType::TimeFly,
                &[
                    (CondKind::InTime, 2),
                    (CondKind::KillCount, 1),
                    (CondKind::TimeInc, 0),
                ],
            ),
            (
                ChallengeType::KillCountFast,
                &[(CondKind::KillFast, 2), (CondKind::KillCount, 1)],
            ),
            (
                ChallengeType::KillCountFrozenLess,
                &[(CondKind::KillCount, 1), (CondKind::FrozenLess, 2)],
            ),
            (
                ChallengeType::KillMonsterInTime,
                &[(CondKind::InTime, 1), (CondKind::KillMonster, 0)],
            ),
            (
                ChallengeType::TriggerInTime,
                &[(CondKind::InTime, 1), (CondKind::Trigger, 2)],
            ),
            (
                ChallengeType::GuardHp,
                &[
                    (CondKind::AllTime, 2),
                    (CondKind::GuardHp, 1),
                    (CondKind::TimeDec, 0),
                ],
            ),
            (
                ChallengeType::KillCountGuardHp,
                &[(CondKind::KillCount, 1), (CondKind::GuardHp, 2)],
            ),
            (
                ChallengeType::TriggerInTimeFly,
                &[
                    (CondKind::InTime, 2),
                    (CondKind::Trigger, 0),
                    (CondKind::TimeInc, 1),
                ],
            ),
            (
                ChallengeType::Trigger2AvoidTrigger1,
                &[(CondKind::Trigger, 1), (CondKind::Trigger, 0)],
            ),
            (
                ChallengeType::DieLessInTime,
                &[(CondKind::AllTime, 1), (CondKind::DieLess, 2)],
            ),
            (
                ChallengeType::SurviveInTime,
                &[(CondKind::InTime, 1), (CondKind::Survive, 0)],
            ),
            (ChallengeType::TriggerCount, &[(CondKind::Trigger, 1)]),
            (ChallengeType::LuaCount, &[(CondKind::Lua, 1)]),
            (
                ChallengeType::LuaInTime,
                &[(CondKind::InTime, 1), (CondKind::Lua, 2)],
            ),
            (
                ChallengeType::MonsterDamageCount,
                &[(CondKind::MonsterDamageCount, 1)],
            ),
            (
                ChallengeType::ElementReactionCount,
                &[(CondKind::ElementReactionCount, 1)],
            ),
            (
                ChallengeType::FreezeEnemyInTime,
                &[(CondKind::FreezeEnemyInTime, 1)],
            ),
            (
                ChallengeType::CrystalElementReactionCount,
                &[(CondKind::CrystalElementReactionCount, 1)],
            ),
            (
                ChallengeType::SwirlElementReactionCount,
                &[(CondKind::SwirlElementReactionCount, 1)],
            ),
            (
                ChallengeType::SheildAbsorbDamageCount,
                &[(CondKind::SheildAbsorbDamageCount, 1)],
            ),
        ];
        for (kind, conds) in expected {
            let built = compose(*kind, &params, 9).unwrap();
            let got: Vec<(CondKind, u32)> = built
                .conds
                .iter()
                .map(|cond| (cond.kind, cond.param_index))
                .collect();
            assert_eq!(got, *conds, "{kind:?}");
        }
    }

    #[test]
    fn every_challenge_type_in_the_7_2_table_composes_or_is_refused_by_name() {
        let refused = [ChallengeType::FatherSuccInTime, ChallengeType::ElementTrial];
        for kind in ChallengeType::ALL {
            assert_eq!(ChallengeType::from_name(kind.name()), Some(kind));
            let built = compose(kind, &[1, 2, 3, 4, 5, 6, 7, 8], 9);
            if refused.contains(&kind) {
                assert_eq!(built, Err(ComposeError::Unsupported), "{kind:?}");
            } else {
                assert!(built.is_ok(), "{kind:?}");
            }
        }
    }

    #[test]
    fn trigger_in_time_pads_missing_params_with_defaults() {
        let built = compose(ChallengeType::TriggerInTime, &[30, 1, 7, 3], 9).unwrap();
        assert_eq!(built.params, [30, 1, 7, 3, 1, 0, 0]);
        assert_eq!(built.conds[1], spec(CondKind::Trigger, 2, &[1, 7, 3, 1, 0]));
        assert_eq!(built.display, [30, 3, 0]);
    }

    #[test]
    fn trigger_in_time_fly_pads_its_time_group_with_the_own_group() {
        let built = compose(ChallengeType::TriggerInTimeFly, &[30, 1, 7, 5], 133).unwrap();
        assert_eq!(built.params, [30, 1, 7, 5, 1, 133, 1]);
        assert_eq!(built.conds[2], spec(CondKind::TimeInc, 1, &[133, 5]));
    }

    #[test]
    fn guard_hp_adds_its_time_dec_only_past_four_params() {
        let short = compose(ChallengeType::GuardHp, &[60, 133, 2, 50], 133).unwrap();
        assert_eq!(short.conds.len(), 2);
        assert_eq!(short.display, [50, 60]);
        let long = compose(ChallengeType::GuardHp, &[60, 133, 2, 50, 5], 133).unwrap();
        assert_eq!(long.conds[2], spec(CondKind::TimeDec, 0, &[5]));
        assert_eq!(long.display, [50, 60, 5]);
    }

    #[test]
    fn a_condition_reading_past_the_params_is_refused() {
        let built = compose(ChallengeType::KillCountInTime, &[60, 133], 133);
        assert_eq!(built, Err(ComposeError::MissingParams));
    }

    #[test]
    fn monster_damage_count_reads_and_shows_its_target() {
        let built = compose(ChallengeType::MonsterDamageCount, &[5000], 133).unwrap();
        assert_eq!(
            built.conds,
            [spec(CondKind::MonsterDamageCount, 1, &[5000])]
        );
        assert_eq!(built.display, [5000]);
        let empty = compose(ChallengeType::MonsterDamageCount, &[], 133);
        assert_eq!(empty, Err(ComposeError::MissingParams));
    }

    #[test]
    fn shield_absorb_damage_count_reads_and_shows_its_target() {
        let built = compose(ChallengeType::SheildAbsorbDamageCount, &[3000], 9).unwrap();
        let kind = CondKind::SheildAbsorbDamageCount;
        assert_eq!(built.conds, [spec(kind, 1, &[3000])]);
        assert_eq!(built.display, [3000]);
        let empty = compose(ChallengeType::SheildAbsorbDamageCount, &[], 9);
        assert_eq!(empty, Err(ComposeError::MissingParams));
    }

    #[test]
    fn the_reaction_types_read_their_params_and_show_their_count() {
        let count = compose(ChallengeType::ElementReactionCount, &[8, 20], 9).unwrap();
        assert_eq!(
            count.conds,
            [spec(CondKind::ElementReactionCount, 1, &[8, 20])]
        );
        assert_eq!(count.display, [20]);

        let freeze = compose(ChallengeType::FreezeEnemyInTime, &[2, 4, 0, 0], 9).unwrap();
        assert_eq!(
            freeze.conds,
            [spec(CondKind::FreezeEnemyInTime, 1, &[2, 4])]
        );
        assert!(freeze.display.is_empty());

        let crystal = [1, 0, 0, 0, 8];
        let built = compose(ChallengeType::CrystalElementReactionCount, &crystal, 9).unwrap();
        let kind = CondKind::CrystalElementReactionCount;
        assert_eq!(built.conds, [spec(kind, 1, &crystal)]);
        assert_eq!(built.display, [8]);

        let swirl = [1, 0, 0, 1, 30];
        let built = compose(ChallengeType::SwirlElementReactionCount, &swirl, 9).unwrap();
        let kind = CondKind::SwirlElementReactionCount;
        assert_eq!(built.conds, [spec(kind, 1, &swirl)]);
        assert_eq!(built.display, [30]);

        let short = compose(ChallengeType::SwirlElementReactionCount, &[1, 0, 0, 1], 9);
        assert_eq!(short, Err(ComposeError::MissingParams));
    }

    #[test]
    fn element_trial_is_unsupported() {
        let built = compose(ChallengeType::ElementTrial, &[1, 2, 3, 4], 9);
        assert_eq!(built, Err(ComposeError::Unsupported));
    }
}
