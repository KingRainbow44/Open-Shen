//! The `feature-reunion/reunion` save part: the `Reunion` record.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::UnixMillis;

use crate::proto::{ActiveBin, GiftClaimsBin, MissionBin, PrivilegeBin, ReunionCompBin, SignInBin};
use crate::record::{Active, GiftClaims, Mission, Privilege, Reunion, SignIn};

pub(crate) const REUNION: PersistEntry = PersistEntry {
    tag: "feature-reunion/reunion",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<Reunion>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let reunion = cx.root().get::<Reunion>().cloned().unwrap_or_default();
    to_bin(&reunion).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = ReunionCompBin::decode(bytes)?;
    cx.world().entity_mut(root).insert(from_bin(bin));

    Ok(())
}

fn to_bin(reunion: &Reunion) -> ReunionCompBin {
    ReunionCompBin {
        last_activate_ms: reunion.last_activate.0,
        last_gift_activate_ms: reunion.last_gift_activate.0,
        active: reunion.active.as_ref().map(active_to_bin),
        ..ReunionCompBin::default()
    }
}

fn from_bin(bin: ReunionCompBin) -> Reunion {
    Reunion {
        last_activate: UnixMillis(bin.last_activate_ms),
        last_gift_activate: UnixMillis(bin.last_gift_activate_ms),
        active: bin.active.map(active_from_bin),
    }
}

fn active_to_bin(active: &Active) -> ActiveBin {
    let sign_in = &active.sign_in;
    let mission = &active.mission;
    let privilege = &active.privilege;

    ActiveBin {
        schedule_id: active.schedule_id,
        finish_ms: active.finish.0,
        version: active.version.clone(),
        first_gift_reward_id: active.first_gift_reward_id,
        first_gift_taken: active.first_gift_taken,
        sign_in: Some(SignInBin {
            config_id: sign_in.config_id,
            count: sign_in.count,
            last_ms: sign_in.last.0,
            reward_days: sign_in.reward_days.clone(),
            ..SignInBin::default()
        }),
        mission: Some(MissionBin {
            mission_id: mission.mission_id,
            watchers: mission.watchers.iter().copied().collect(),
            finished: mission.finished.iter().copied().collect(),
            taken: mission.taken.iter().copied().collect(),
            score: mission.score,
            taken_rewards: mission.taken_rewards.clone(),
            ..MissionBin::default()
        }),
        privilege: Some(PrivilegeBin {
            privilege_id: privilege.privilege_id,
            cur_day_count: privilege.cur_day_count,
            total_count: privilege.total_count,
            last_refresh_ms: privilege.last_refresh.0,
            ..PrivilegeBin::default()
        }),
        gifts: active.gifts,
        v2_finished: active.v2_finished.iter().copied().collect(),
        gift_claims: Some(GiftClaimsBin {
            completions: active
                .gift_claims
                .completions
                .iter()
                .map(|(&id, &count)| (id, count))
                .collect(),
            score: active.gift_claims.score,
            taken_rewards: active.gift_claims.taken_rewards.iter().copied().collect(),
            ..GiftClaimsBin::default()
        }),
        ..ActiveBin::default()
    }
}

fn active_from_bin(bin: ActiveBin) -> Active {
    let sign_in = bin.sign_in.unwrap_or_default();
    let mission = bin.mission.unwrap_or_default();
    let privilege = bin.privilege.unwrap_or_default();
    let gift_claims = bin.gift_claims.unwrap_or_default();

    Active {
        schedule_id: bin.schedule_id,
        finish: UnixMillis(bin.finish_ms),
        version: bin.version,
        first_gift_reward_id: bin.first_gift_reward_id,
        first_gift_taken: bin.first_gift_taken,
        sign_in: SignIn {
            config_id: sign_in.config_id,
            count: sign_in.count,
            last: UnixMillis(sign_in.last_ms),
            reward_days: sign_in.reward_days,
        },
        mission: Mission {
            mission_id: mission.mission_id,
            watchers: mission.watchers.into_iter().collect(),
            finished: mission.finished.into_iter().collect(),
            taken: mission.taken.into_iter().collect(),
            score: mission.score,
            taken_rewards: mission.taken_rewards,
        },
        privilege: Privilege {
            privilege_id: privilege.privilege_id,
            cur_day_count: privilege.cur_day_count,
            total_count: privilege.total_count,
            last_refresh: UnixMillis(privilege.last_refresh_ms),
        },
        gifts: bin.gifts,
        v2_finished: bin.v2_finished.into_iter().collect(),
        gift_claims: GiftClaims {
            completions: gift_claims.completions.into_iter().collect(),
            score: gift_claims.score,
            taken_rewards: gift_claims.taken_rewards.into_iter().collect(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    #[test]
    fn a_running_reunion_survives_its_save_part() {
        let reunion = Reunion {
            last_activate: UnixMillis(1_795_521_600_000),
            last_gift_activate: UnixMillis(1_795_521_600_000),
            active: Some(Active {
                schedule_id: 1005,
                finish: UnixMillis(1_796_731_200_000),
                version: "7.2".to_owned(),
                first_gift_reward_id: 3_006_300,
                first_gift_taken: true,
                sign_in: SignIn {
                    config_id: 5,
                    count: 3,
                    last: UnixMillis(1_795_700_000_000),
                    reward_days: vec![2, 1],
                },
                mission: Mission {
                    mission_id: 3,
                    watchers: BTreeSet::from([52001, 52002, 52003]),
                    finished: BTreeSet::from([52001, 52003]),
                    taken: BTreeSet::from([52003]),
                    score: 40,
                    taken_rewards: vec![false, true],
                },
                privilege: Privilege {
                    privilege_id: 1,
                    cur_day_count: 2,
                    total_count: 5,
                    last_refresh: UnixMillis(1_795_700_000_000),
                },
                gifts: true,
                v2_finished: BTreeSet::from([53047]),
                gift_claims: GiftClaims {
                    completions: BTreeMap::from([(53101, 2), (53103, 5)]),
                    score: 230,
                    taken_rewards: BTreeSet::from([1]),
                },
            }),
        };

        let mut bytes = Vec::new();
        to_bin(&reunion).encode(&mut bytes);

        assert_eq!(from_bin(ReunionCompBin::decode(&bytes).unwrap()), reunion);
    }

    #[test]
    fn a_save_with_no_reunion_loads_none_activated() {
        let mut bytes = Vec::new();
        to_bin(&Reunion::default()).encode(&mut bytes);
        assert_eq!(
            from_bin(ReunionCompBin::decode(&bytes).unwrap()),
            Reunion::default()
        );
    }
}
