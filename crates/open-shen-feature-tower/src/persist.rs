//! The `feature-tower/tower` save part: `TowerRecords`, `TowerProgress` and `OverworldAvatars`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, Guid, UnixMillis};

use crate::mirror::{AvatarState, OverworldAvatars};
use crate::progress::{RunState, TowerProgress};
use crate::proto::{
    AvatarStateBin, FightPairBin, FightStatisticBin, FightSummaryBin, FloorRecordBin,
    MonthlySummaryBin, TeamBin, TowerBuffListBin, TowerCompBin, TowerProgressBin,
};
use crate::record::{
    DailyOffers, FightPair, FightStatistic, FightSummary, FloorRecord, MonthlySummary, TowerRecords,
};
use crate::{StarMask, TowerBuffId, TowerFloorId, TowerScheduleId};

pub const TOWER: PersistEntry = PersistEntry {
    tag: "feature-tower/tower",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<TowerRecords>(cx)
        || changed_on_root::<TowerProgress>(cx)
        || changed_on_root::<OverworldAvatars>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let records = root.get::<TowerRecords>().cloned().unwrap_or_default();
    let run = root.get::<TowerProgress>().cloned().unwrap_or_default();
    let overworld = root.get::<OverworldAvatars>().cloned().unwrap_or_default();
    to_bin(&records, &run, &overworld).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let loaded = from_bin(TowerCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(loaded);
    Ok(())
}

fn to_bin(
    records: &TowerRecords,
    run: &TowerProgress,
    overworld: &OverworldAvatars,
) -> TowerCompBin {
    let floors = records
        .floors
        .iter()
        .map(|(floor, record)| FloorRecordBin {
            floor_id: floor.0,
            level_stars: record
                .levels
                .iter()
                .map(|(&index, stars)| (index, u32::from(stars.0)))
                .collect(),
            star_reward_progress: record.star_reward_progress,
            ..FloorRecordBin::default()
        })
        .collect();
    let summaries = records
        .summaries
        .iter()
        .map(|(id, summary)| MonthlySummaryBin {
            schedule_id: id.0,
            best_floor_index: summary.best_floor_index,
            best_level_index: summary.best_level_index,
            total_stars: summary.total_stars,
            combat: Some(fight_to_bin(&summary.combat)),
            interacted: summary.interacted,
            full_star_floor_index: summary.full_star_floor_index,
            skip_to_floor_index: summary.skip_to_floor_index,
            ..MonthlySummaryBin::default()
        })
        .collect();
    let daily_offers = records
        .daily_offers
        .levels
        .iter()
        .map(|(&level_id, offers)| {
            let bin = TowerBuffListBin {
                buffs: offers.iter().map(|buff| buff.0).collect(),
                ..TowerBuffListBin::default()
            };
            (level_id, bin)
        });

    TowerCompBin {
        schedule_id: records.schedule.map_or(0, |id| id.0),
        floors,
        summaries,
        first_interact_done: records.first_interact_done,
        progress: Some(progress_to_bin(run)),
        fight: Some(statistic_to_bin(&records.fight)),
        daily_offers: daily_offers.collect(),
        daily_offers_cleared_ms: records.daily_offers.cleared.0,
        overworld_avatars: avatars_to_bin(&overworld.0),
        ..TowerCompBin::default()
    }
}

fn statistic_to_bin(fight: &FightStatistic) -> FightStatisticBin {
    let hit = fight.highest_hit;
    FightStatisticBin {
        reveals: counts_to_bin(&fight.reveals),
        kills: counts_to_bin(&fight.kills),
        highest_hit: Some(FightPairBin {
            avatar_id: hit.avatar.0,
            value: hit.value,
            ..FightPairBin::default()
        }),
        damage_taken: counts_to_bin(&fight.damage_taken),
        normal_skills: counts_to_bin(&fight.normal_skills),
        bursts: counts_to_bin(&fight.bursts),
        ..FightStatisticBin::default()
    }
}

fn counts_to_bin<C: FromIterator<(u32, u32)>>(counts: &BTreeMap<AvatarId, u32>) -> C {
    counts
        .iter()
        .map(|(avatar, &count)| (avatar.0, count))
        .collect()
}

fn counts_from_bin(counts: impl IntoIterator<Item = (u32, u32)>) -> BTreeMap<AvatarId, u32> {
    let counts = counts.into_iter();
    counts
        .map(|(avatar, count)| (AvatarId(avatar), count))
        .collect()
}

fn statistic_from_bin(bin: FightStatisticBin) -> FightStatistic {
    let hit = bin.highest_hit.unwrap_or_default();
    FightStatistic {
        reveals: counts_from_bin(bin.reveals),
        kills: counts_from_bin(bin.kills),
        highest_hit: FightPair {
            avatar: AvatarId(hit.avatar_id),
            value: hit.value,
        },
        damage_taken: counts_from_bin(bin.damage_taken),
        normal_skills: counts_from_bin(bin.normal_skills),
        bursts: counts_from_bin(bin.bursts),
    }
}

fn progress_to_bin(run: &TowerProgress) -> TowerProgressBin {
    // Official resets a finished floor's run at login, so the save holds none.
    if run.state == RunState::FloorFinished {
        return TowerProgressBin::default();
    }
    let teams = run.teams.iter().map(|team| TeamBin {
        avatar_guids: team.iter().map(|guid| guid.0).collect(),
        ..TeamBin::default()
    });
    let state = match run.state {
        RunState::Idle | RunState::FloorFinished => 0,
        RunState::TeamsChosen => 1,
        RunState::InLevel => 2,
    };

    TowerProgressBin {
        floor_id: run.floor.map_or(0, |floor| floor.0),
        level_index: run.level_index,
        teams: teams.collect(),
        buffs: run.buffs.iter().map(|buff| buff.0).collect(),
        state,
        reset_pending: run.reset_pending,
        mirror_avatars: avatars_to_bin(&run.mirror),
        ..TowerProgressBin::default()
    }
}

fn avatars_to_bin(avatars: &BTreeMap<Guid, AvatarState>) -> Vec<AvatarStateBin> {
    let bin = |(guid, state): (&Guid, &AvatarState)| AvatarStateBin {
        guid: guid.0,
        hp_ratio: state.hp,
        energy_ratio: state.energy,
        ..AvatarStateBin::default()
    };
    avatars.iter().map(bin).collect()
}

fn avatars_from_bin(bins: Vec<AvatarStateBin>) -> BTreeMap<Guid, AvatarState> {
    let state = |bin: AvatarStateBin| {
        let state = AvatarState {
            hp: bin.hp_ratio,
            energy: bin.energy_ratio,
        };
        (Guid(bin.guid), state)
    };
    bins.into_iter().map(state).collect()
}

fn fight_to_bin(combat: &FightSummary) -> FightSummaryBin {
    let pair = |pair: FightPair| FightPairBin {
        avatar_id: pair.avatar.0,
        value: pair.value,
        ..FightPairBin::default()
    };
    FightSummaryBin {
        most_revealed: combat.most_revealed.iter().copied().map(pair).collect(),
        most_kills: Some(pair(combat.most_kills)),
        highest_hit: Some(pair(combat.highest_hit)),
        most_damage_taken: Some(pair(combat.most_damage_taken)),
        most_normal_skills: Some(pair(combat.most_normal_skills)),
        most_bursts: Some(pair(combat.most_bursts)),
        ..FightSummaryBin::default()
    }
}

fn fight_from_bin(bin: FightSummaryBin) -> FightSummary {
    let pair = |pair: Option<FightPairBin>| {
        let pair = pair.unwrap_or_default();
        FightPair {
            avatar: AvatarId(pair.avatar_id),
            value: pair.value,
        }
    };
    FightSummary {
        most_revealed: bin
            .most_revealed
            .into_iter()
            .map(|one| pair(Some(one)))
            .collect(),
        most_kills: pair(bin.most_kills),
        highest_hit: pair(bin.highest_hit),
        most_damage_taken: pair(bin.most_damage_taken),
        most_normal_skills: pair(bin.most_normal_skills),
        most_bursts: pair(bin.most_bursts),
    }
}

/// A run saved inside a level loads with its teams chosen: logging out abandons the level.
fn from_bin(bin: TowerCompBin) -> (TowerRecords, TowerProgress, OverworldAvatars) {
    let floors = bin
        .floors
        .into_iter()
        .map(|floor| {
            let levels = floor.level_stars.into_iter();
            let record = FloorRecord {
                levels: levels
                    .map(|(index, stars)| (index, StarMask(stars as u8)))
                    .collect(),
                star_reward_progress: floor.star_reward_progress,
            };
            (TowerFloorId(floor.floor_id), record)
        })
        .collect();
    let summaries = bin
        .summaries
        .into_iter()
        .map(|summary| {
            let loaded = MonthlySummary {
                best_floor_index: summary.best_floor_index,
                best_level_index: summary.best_level_index,
                total_stars: summary.total_stars,
                combat: fight_from_bin(summary.combat.unwrap_or_default()),
                interacted: summary.interacted,
                full_star_floor_index: summary.full_star_floor_index,
                skip_to_floor_index: summary.skip_to_floor_index,
            };
            (TowerScheduleId(summary.schedule_id), loaded)
        })
        .collect();
    let levels = bin.daily_offers.into_iter().map(|(level_id, offers)| {
        let buffs = offers.buffs.into_iter().map(TowerBuffId);
        (level_id, buffs.collect())
    });
    let daily_offers = DailyOffers {
        levels: levels.collect(),
        cleared: UnixMillis(bin.daily_offers_cleared_ms),
    };
    let records = TowerRecords {
        schedule: (bin.schedule_id != 0).then_some(TowerScheduleId(bin.schedule_id)),
        floors,
        summaries,
        first_interact_done: bin.first_interact_done,
        fight: statistic_from_bin(bin.fight.unwrap_or_default()),
        daily_offers,
    };

    let progress = bin.progress.unwrap_or_default();
    let state = match progress.state {
        1 | 2 => RunState::TeamsChosen,
        _ => RunState::Idle,
    };
    let teams = progress.teams.into_iter().map(|team| {
        let guids = team.avatar_guids.into_iter();
        guids.map(Guid).collect()
    });
    let run = TowerProgress {
        floor: (progress.floor_id != 0).then_some(TowerFloorId(progress.floor_id)),
        level_index: progress.level_index,
        teams: teams.collect(),
        buffs: progress.buffs.into_iter().map(TowerBuffId).collect(),
        state,
        reset_pending: progress.reset_pending,
        mirror: avatars_from_bin(progress.mirror_avatars),
        ..TowerProgress::default()
    };
    let overworld = OverworldAvatars(avatars_from_bin(bin.overworld_avatars));

    (records, run, overworld)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn pair(avatar: u32, value: u32) -> FightPair {
        FightPair {
            avatar: AvatarId(avatar),
            value,
        }
    }

    fn round_trip(records: &TowerRecords, run: &TowerProgress) -> (TowerRecords, TowerProgress) {
        let (records, run, _) = round_trip_all(records, run, &OverworldAvatars::default());
        (records, run)
    }

    fn round_trip_all(
        records: &TowerRecords,
        run: &TowerProgress,
        overworld: &OverworldAvatars,
    ) -> (TowerRecords, TowerProgress, OverworldAvatars) {
        let mut bytes = Vec::new();
        to_bin(records, run, overworld).encode(&mut bytes);
        from_bin(TowerCompBin::decode(&bytes[..]).unwrap())
    }

    #[test]
    fn tower_records_round_trip() {
        let floor = FloorRecord {
            levels: BTreeMap::from([(1, StarMask(0b111)), (2, StarMask(0b010))]),
            star_reward_progress: 3,
        };
        let combat = FightSummary {
            most_revealed: vec![pair(10000002, 4), pair(10000003, 2)],
            most_kills: pair(10000002, 90),
            highest_hit: pair(10000003, 51_234),
            most_damage_taken: pair(10000004, 8_000),
            most_normal_skills: pair(10000002, 40),
            most_bursts: pair(10000003, 12),
        };
        let summary = MonthlySummary {
            best_floor_index: 11,
            best_level_index: 2,
            total_stars: 29,
            combat,
            interacted: true,
            full_star_floor_index: 11,
            skip_to_floor_index: 10,
        };
        let records = TowerRecords {
            schedule: Some(TowerScheduleId(125)),
            floors: BTreeMap::from([
                (TowerFloorId(1001), floor.clone()),
                (TowerFloorId(1134), floor),
            ]),
            summaries: BTreeMap::from([(TowerScheduleId(125), summary)]),
            first_interact_done: true,
            fight: FightStatistic {
                reveals: BTreeMap::from([(AvatarId(10000002), 4), (AvatarId(10000003), 2)]),
                kills: BTreeMap::from([(AvatarId(10000002), 90)]),
                highest_hit: pair(10000003, 51_234),
                damage_taken: BTreeMap::from([(AvatarId(10000004), 8_000)]),
                normal_skills: BTreeMap::from([(AvatarId(10000002), 40)]),
                bursts: BTreeMap::from([(AvatarId(10000003), 12)]),
            },
            daily_offers: DailyOffers {
                levels: BTreeMap::from([
                    (13401, vec![TowerBuffId(4), TowerBuffId(23)]),
                    (13402, Vec::new()),
                ]),
                cleared: UnixMillis(1_795_003_200_000),
            },
        };
        let run = TowerProgress {
            floor: Some(TowerFloorId(1134)),
            level_index: 2,
            teams: vec![vec![Guid(7), Guid(8)], vec![Guid(9)]],
            buffs: vec![TowerBuffId(4)],
            state: RunState::TeamsChosen,
            mirror: BTreeMap::from([(Guid(8), HURT)]),
            ..TowerProgress::default()
        };

        assert_eq!(round_trip(&records, &run), (records, run));
    }

    const HURT: AvatarState = AvatarState {
        hp: 0.25,
        energy: 0.5,
    };

    #[test]
    fn the_kept_overworld_values_round_trip() {
        let overworld = OverworldAvatars(BTreeMap::from([
            (Guid(7), HURT),
            (Guid(9), AvatarState::FULL),
        ]));

        let (_, _, loaded) = round_trip_all(
            &TowerRecords::default(),
            &TowerProgress::default(),
            &overworld,
        );

        assert_eq!(loaded, overworld);
    }

    #[test]
    fn an_empty_tower_round_trips_without_a_schedule() {
        let loaded = round_trip(&TowerRecords::default(), &TowerProgress::default());

        assert_eq!(loaded, (TowerRecords::default(), TowerProgress::default()));
    }

    #[test]
    fn a_saved_in_level_run_loads_as_teams_chosen() {
        let run = TowerProgress {
            floor: Some(TowerFloorId(1134)),
            level_index: 3,
            teams: vec![vec![Guid(7)], vec![Guid(9)]],
            state: RunState::InLevel,
            reset_pending: true,
            ..TowerProgress::default()
        };

        let (_, loaded) = round_trip(&TowerRecords::default(), &run);

        assert_eq!(loaded.state, RunState::TeamsChosen);
        assert_eq!((loaded.floor, loaded.level_index), (run.floor, 3));
        assert!(loaded.reset_pending);
    }

    #[test]
    fn a_finished_floor_run_loads_as_no_run() {
        let run = TowerProgress {
            floor: Some(TowerFloorId(1134)),
            level_index: 3,
            teams: vec![vec![Guid(7)], vec![Guid(9)]],
            state: RunState::FloorFinished,
            ..TowerProgress::default()
        };

        let (_, loaded) = round_trip(&TowerRecords::default(), &run);

        assert_eq!(loaded, TowerProgress::default());
    }
}
