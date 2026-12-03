//! Official `Reunion` and `PlayerReunionComp`'s record, and their steps free of the world.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{
    DailyRules, boundaries_crossed, last_boundary, next_boundary,
};
use open_shen_player_watcher::{WatcherKind, WatcherProgressed, WatcherStatus};
use open_shen_resources::{
    ReunionScheduleRow, ReunionTables, ReunionV2GiftWatcherRow, ReunionWatcherRow,
};
use open_shen_types::{Retcode, RewardId, UnixMillis};
use tracing::warn;

use crate::config::{
    GiftRules, PrivilegeKind, Rules, gift_completions, gift_finish_code, gift_reward_group,
    gift_watcher_set,
};

/// Official sends its own version string; the one 7.2 expects is unrecovered.
pub(crate) const GAME_VERSION: &str = "7.2";

const DAY: Duration = Duration::from_secs(86_400);

/// Official `PlayerReunionComp`: the last activation and the reunion, if one is activated.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Reunion {
    /// Official `last_activate_reunion_time_`; 0 before the first activation.
    pub last_activate: UnixMillis,
    /// When a reunion last unlocked the Reunion Gifts; 0 before the first.
    pub last_gift_activate: UnixMillis,
    pub active: Option<Active>,
}

/// Official `Reunion` while `is_activated_`; it stays until a login, reset or timer settles it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Active {
    pub schedule_id: u32,
    pub finish: UnixMillis,
    pub version: String,
    pub first_gift_reward_id: u32,
    pub first_gift_taken: bool,
    pub sign_in: SignIn,
    pub mission: Mission,
    pub privilege: Privilege,
    /// The Reunion Gifts unlocked with this reunion.
    pub gifts: bool,
    /// V2 watchers whose finish the gift tasks counted.
    pub v2_finished: BTreeSet<u32>,
    pub gift_claims: GiftClaims,
}

/// The Reunion Gifts' claims, kept as 3.4 keeps a mission's watcher and breakpoint claims.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GiftClaims {
    /// Completions whose EXP is claimed, by task.
    pub completions: BTreeMap<u32, u32>,
    pub score: u32,
    /// `ReunionV2WPReward` row ids.
    pub taken_rewards: BTreeSet<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignIn {
    pub config_id: u32,
    pub count: u32,
    pub last: UnixMillis,
    /// Claimed days, in claim order.
    pub reward_days: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mission {
    pub mission_id: u32,
    pub watchers: BTreeSet<u32>,
    pub finished: BTreeSet<u32>,
    pub taken: BTreeSet<u32>,
    pub score: u32,
    /// By breakpoint index; a missing entry is not taken.
    pub taken_rewards: Vec<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Privilege {
    pub privilege_id: u32,
    pub cur_day_count: u32,
    pub total_count: u32,
    pub last_refresh: UnixMillis,
}

/// What `eligible` reads off the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Absence {
    pub level: u32,
    /// Stands in for official's last logout; 0 on a first login.
    pub last_login: UnixMillis,
    pub now: UnixMillis,
}

/// Official `isCanActivateReunion` without the feature switch.
pub(crate) fn eligible(
    record: &Reunion,
    absence: Absence,
    schedule: &ReunionScheduleRow,
    rules: Rules,
    daily: DailyRules,
) -> bool {
    if absence.last_login == UnixMillis(0) || absence.level < schedule.activate_level {
        return false;
    }
    if absence.last_login > absence.now {
        return false;
    }
    if boundaries_crossed(absence.last_login, absence.now, daily) < rules.lost_days {
        return false;
    }

    let activate_day = last_boundary(record.last_activate, daily);
    if activate_day > last_boundary(absence.now, daily) {
        warn!("a reunion was activated on a later day than now; none activates until then");
        return false;
    }

    boundaries_crossed(record.last_activate, absence.now, daily) >= rules.cd_days
}

/// The Reunion Gifts' unlock, read as official `isCanActivateReunion` with the gifts' own params.
pub(crate) fn gifts_eligible(
    record: &Reunion,
    absence: Absence,
    rules: GiftRules,
    daily: DailyRules,
) -> bool {
    if absence.last_login == UnixMillis(0) || absence.level < rules.level {
        return false;
    }
    if absence.last_login > absence.now {
        return false;
    }
    if boundaries_crossed(absence.last_login, absence.now, daily) < rules.lost_days {
        return false;
    }

    let gift_day = last_boundary(record.last_gift_activate, daily);
    if gift_day > last_boundary(absence.now, daily) {
        warn!("the Reunion Gifts unlocked on a later day than now; none unlock until then");
        return false;
    }

    boundaries_crossed(record.last_gift_activate, absence.now, daily) >= rules.cd_days
}

/// A task row of the schedule's gift group; a row of another group is not offered.
fn gift_task(tables: &ReunionTables, id: u32) -> Option<&ReunionV2GiftWatcherRow> {
    if !gift_watcher_set(tables).contains(&id) {
        return None;
    }
    tables.v2_gift_watchers.get(id)
}

/// Official `getBeginTimeByOpenDay`: the reset that starts the `day`th day after activation's.
pub(crate) fn open_day_start(last_activate: UnixMillis, day: u32, daily: DailyRules) -> UnixMillis {
    let first = last_boundary(last_activate, daily);
    (0..day).fold(first, |at, _| next_boundary(at, daily))
}

impl Active {
    /// Official `activate`; the caller runs `postActivate`'s sign-in, watchers and privilege.
    pub(crate) fn start(schedule: &ReunionScheduleRow, now: UnixMillis, rules: Rules) -> Self {
        Self {
            schedule_id: schedule.id,
            finish: now.saturating_add(DAY * rules.last_days),
            version: GAME_VERSION.to_owned(),
            first_gift_reward_id: schedule.first_gift_reward_id,
            first_gift_taken: false,
            sign_in: SignIn {
                config_id: schedule.daily_sign_in_id,
                ..SignIn::default()
            },
            mission: Mission {
                mission_id: schedule.reunion_mission_id,
                ..Mission::default()
            },
            privilege: Privilege {
                privilege_id: schedule.reunion_privilege_id,
                ..Privilege::default()
            },
            gifts: false,
            v2_finished: BTreeSet::new(),
            gift_claims: GiftClaims::default(),
        }
    }

    /// Official `isFinished`.
    pub(crate) fn is_finished(&self, now: UnixMillis) -> bool {
        self.finish == UnixMillis(0) || now >= self.finish
    }

    /// Official `tryAutoSignIn`: once a reset day, while the group has the next day.
    pub(crate) fn auto_sign_in(
        &mut self,
        tables: &ReunionTables,
        now: UnixMillis,
        daily: DailyRules,
    ) -> bool {
        if boundaries_crossed(self.sign_in.last, now, daily) == 0 {
            return false;
        }
        let next = self.sign_in.count + 1;
        if tables
            .sign_ins
            .get((self.sign_in.config_id, next))
            .is_none()
        {
            return false;
        }

        self.sign_in.last = now;
        self.sign_in.count = next;
        true
    }

    /// Official `tryRefreshPrivilegeCount`: the day's count back to 0 on a new reset day.
    pub(crate) fn refresh_privilege(&mut self, now: UnixMillis, daily: DailyRules) {
        if boundaries_crossed(self.privilege.last_refresh, now, daily) == 0 {
            return;
        }

        self.privilege.cur_day_count = 0;
        self.privilege.last_refresh = now;
    }

    /// Official `getCurDayPrivilegeRemainNum`: the lower of today's and the whole event's.
    pub(crate) fn remaining_privilege(&self, tables: &ReunionTables) -> u32 {
        let Some(row) = tables.privileges.get(self.privilege.privilege_id) else {
            warn!(
                "reunion privilege {} has no row",
                self.privilege.privilege_id
            );
            return 0;
        };
        let total = row.total_num.saturating_sub(self.privilege.total_count);
        let today = row.daily_num.saturating_sub(self.privilege.cur_day_count);

        total.min(today)
    }

    /// Official `isPrivilegeMatch`.
    pub(crate) fn privilege_matches(
        &self,
        tables: &ReunionTables,
        kind: PrivilegeKind,
        sub_type: &str,
    ) -> bool {
        let Some(row) = tables.privileges.get(self.privilege.privilege_id) else {
            return false;
        };

        row.privilege_type
            .iter()
            .filter(|entry| entry.kind == kind.table_name())
            .any(|entry| {
                entry
                    .sub_type
                    .split(';')
                    .any(|name| name.trim() == sub_type)
            })
    }

    /// Official `addPrivilegeCount`.
    pub(crate) fn use_privilege(&mut self) {
        self.privilege.cur_day_count += 1;
        self.privilege.total_count += 1;
    }

    /// Official `takeSignInReward`'s checks: the day's reward ids.
    pub(crate) fn sign_in_rewards(
        &self,
        tables: &ReunionTables,
        day: u32,
    ) -> Result<Vec<RewardId>, Retcode> {
        let Some(row) = tables.sign_ins.get((self.sign_in.config_id, day)) else {
            return Err(Retcode::FAIL);
        };
        if self.sign_in.count < day {
            return Err(Retcode::FAIL);
        }
        if self.sign_in.reward_days.contains(&day) {
            return Err(Retcode::REUNION_SIGN_IN_REWARDED);
        }

        Ok(row.reward_id.clone())
    }

    /// Every day's rewards at once; one refused day refuses them all.
    pub(crate) fn sign_in_rewards_all(
        &self,
        tables: &ReunionTables,
        days: &[u32],
    ) -> Result<Vec<RewardId>, Retcode> {
        if days.is_empty() {
            return Err(Retcode::FAIL);
        }

        let mut seen = BTreeSet::new();
        let mut rewards = Vec::new();
        for &day in days {
            if !seen.insert(day) {
                return Err(Retcode::REUNION_SIGN_IN_REWARDED);
            }
            rewards.extend(self.sign_in_rewards(tables, day)?);
        }

        Ok(rewards)
    }

    /// Official `takeMissionWatcherReward`'s checks, in its order: the watcher's row.
    pub(crate) fn watcher_claim<'a>(
        &self,
        tables: &'a ReunionTables,
        watcher_id: u32,
        unlocked: impl Fn(u32) -> bool,
    ) -> Result<&'a ReunionWatcherRow, Retcode> {
        let mission = &self.mission;
        if !mission.watchers.contains(&watcher_id) {
            return Err(Retcode::NOT_FOUND_CONFIG);
        }
        if mission.taken.contains(&watcher_id) {
            return Err(Retcode::REUNION_WATCHER_REWARDED);
        }
        if !mission.finished.contains(&watcher_id) {
            return Err(Retcode::REUNION_WATCHER_NOT_FINISH);
        }
        let row = tables
            .watchers
            .get(watcher_id)
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;
        if !unlocked(row.reward_unlock_day) {
            return Err(Retcode::REUNION_WATCHER_REWARD_NOT_UNLOCKED);
        }

        Ok(row)
    }

    /// Marks the watcher's reward taken and adds its score, as official after the grant.
    pub(crate) fn take_watcher(&mut self, row: &ReunionWatcherRow) {
        self.mission.taken.insert(row.id);
        self.mission.score = self.mission.score.saturating_add(row.score);
    }

    /// Official `takeMissionReward`'s checks: the breakpoint's reward, 0 for none.
    pub(crate) fn mission_reward(
        &self,
        tables: &ReunionTables,
        index: u32,
    ) -> Result<RewardId, Retcode> {
        let Some(row) = tables.missions.get(self.mission.mission_id) else {
            return Err(Retcode::FAIL);
        };
        let slot = index as usize;
        let (Some(&need), Some(&reward)) = (
            row.target_score_list.get(slot),
            row.finish_reward_id_list.get(slot),
        ) else {
            return Err(Retcode::FAIL);
        };
        if self.mission.score < need {
            return Err(Retcode::REUNION_MISSION_NOT_FINISH);
        }
        if self
            .mission
            .taken_rewards
            .get(slot)
            .copied()
            .unwrap_or(false)
        {
            return Err(Retcode::REUNION_MISSION_REWARDED);
        }

        Ok(reward)
    }

    pub(crate) fn take_mission_reward(&mut self, index: u32) {
        let slot = index as usize;
        let taken = &mut self.mission.taken_rewards;
        if taken.len() <= slot {
            taken.resize(slot + 1, false);
        }
        taken[slot] = true;
    }

    /// A gift task's claim: its completions since the last claim, at `cur`, join the EXP.
    pub(crate) fn claim_gift_task(
        &mut self,
        tables: &ReunionTables,
        task_id: u32,
        cur: u32,
    ) -> Result<(), Retcode> {
        if !self.gifts {
            return Err(Retcode::REUNION_NOT_ACTIVATED);
        }
        let row = gift_task(tables, task_id)
            .filter(|row| row.progress > 0)
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;
        let claimed = self
            .gift_claims
            .completions
            .get(&task_id)
            .copied()
            .unwrap_or(0);
        if claimed >= row.max_count {
            return Err(Retcode::REUNION_WATCHER_REWARDED);
        }
        let reached = gift_completions(row, cur);
        if reached <= claimed {
            return Err(Retcode::REUNION_WATCHER_NOT_FINISH);
        }

        let earned = (reached - claimed).saturating_mul(row.score);
        let claims = &mut self.gift_claims;
        claims.completions.insert(task_id, reached);
        claims.score = claims.score.saturating_add(earned);

        Ok(())
    }

    /// The breakpoints' rewards, checked as official `takeMissionReward` checks one.
    pub(crate) fn gift_rewards(
        &self,
        tables: &ReunionTables,
        ids: &[u32],
    ) -> Result<Vec<RewardId>, Retcode> {
        if !self.gifts {
            return Err(Retcode::REUNION_NOT_ACTIVATED);
        }
        if ids.is_empty() {
            return Err(Retcode::FAIL);
        }

        let group = gift_reward_group(tables);
        let mut seen = BTreeSet::new();
        let mut rewards = Vec::new();
        for &id in ids {
            let row = tables
                .v2_gift_rewards
                .get(id)
                .filter(|row| Some(row.reward_group_id) == group)
                .ok_or(Retcode::NOT_FOUND_CONFIG)?;
            if self.gift_claims.taken_rewards.contains(&id) || !seen.insert(id) {
                return Err(Retcode::REUNION_MISSION_REWARDED);
            }
            if self.gift_claims.score < row.score {
                return Err(Retcode::REUNION_MISSION_NOT_FINISH);
            }
            rewards.push(row.reward_id);
        }

        Ok(rewards)
    }

    pub(crate) fn take_gift_rewards(&mut self, ids: &[u32]) {
        self.gift_claims.taken_rewards.extend(ids);
    }

    /// Official `hasSignInReward`.
    pub(crate) fn has_sign_in_reward(&self) -> bool {
        self.sign_in.reward_days.len() < self.sign_in.count as usize
    }

    /// Official `hasMissionReward`: an unlocked watcher reward or a reached breakpoint untaken.
    pub(crate) fn has_mission_reward(
        &self,
        tables: &ReunionTables,
        unlocked: impl Fn(u32) -> bool,
    ) -> bool {
        let mission = &self.mission;
        let unclaimed = mission.finished.difference(&mission.taken);
        let watcher_ready = unclaimed
            .filter_map(|id| tables.watchers.get(*id))
            .any(|row| unlocked(row.reward_unlock_day));
        if watcher_ready {
            return true;
        }

        let Some(row) = tables.missions.get(mission.mission_id) else {
            return false;
        };
        let taken = |slot: usize| mission.taken_rewards.get(slot).copied().unwrap_or(false);

        row.target_score_list
            .iter()
            .enumerate()
            .any(|(slot, &need)| mission.score >= need && !taken(slot))
    }

    /// The gift tasks' `REUNION_FINISH_WATCHER` param for a V2 watcher's first finish, once.
    pub(crate) fn v2_finish_report(
        &mut self,
        tables: &ReunionTables,
        now: UnixMillis,
        event: &WatcherProgressed,
    ) -> Option<u32> {
        let finished = event.watcher_id.kind == WatcherKind::ReunionV2
            && event.status == WatcherStatus::Finished;
        if !finished || self.is_finished(now) {
            return None;
        }

        let id = event.watcher_id.id;
        let code = gift_finish_code(tables, id)?;
        self.v2_finished.insert(id).then_some(code)
    }

    /// Official `onWatcherProgressUpdate`'s check: true the first time a live watcher finishes.
    pub(crate) fn watcher_finished(&mut self, tables: &ReunionTables, watcher_id: u32) -> bool {
        if tables
            .watchers
            .get(watcher_id)
            .is_some_and(|row| row.is_disuse)
        {
            return false;
        }
        if !self.mission.watchers.contains(&watcher_id) {
            return false;
        }

        self.mission.finished.insert(watcher_id)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::WatcherId;
    use open_shen_resources::{
        ReunionMissionRow, ReunionPrivilegeKindRow, ReunionPrivilegeRow, ReunionSignInRow,
        ReunionV2GiftRewardRow, ReunionV2PageRow, ReunionV2ScheduleRow, ReunionV2WatcherRow, Table,
    };
    use open_shen_types::Uid;

    use super::*;

    /// 2026-11-18 12:00 UTC; the reset is 04:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_795_521_600_000);
    const HOUR: Duration = Duration::from_secs(3600);

    fn rules() -> Rules {
        Rules {
            cd_days: 45,
            lost_days: 14,
            last_days: 14,
        }
    }

    fn schedule() -> ReunionScheduleRow {
        ReunionScheduleRow {
            id: 1005,
            activate_level: 10,
            first_gift_reward_id: 3_006_300,
            daily_sign_in_id: 5,
            reunion_mission_id: 3,
            reunion_privilege_id: 1,
        }
    }

    fn days_before(at: UnixMillis, days: u32) -> UnixMillis {
        at.saturating_sub(DAY * days)
    }

    fn away(days: u32) -> Absence {
        Absence {
            level: 30,
            last_login: days_before(NOW, days),
            now: NOW,
        }
    }

    fn tables() -> ReunionTables {
        let sign_ins = (1..=7).map(|day| ReunionSignInRow {
            id: 5,
            day_index: day,
            reward_id: vec![RewardId(3_006_400 + day)],
        });
        let watcher = |id, score, unlock_day, disused| ReunionWatcherRow {
            id,
            watcher_group_id: 1003,
            reward_id: RewardId(3_006_000 + id),
            score,
            reward_unlock_day: unlock_day,
            progress: 1,
            is_disuse: disused,
            ..ReunionWatcherRow::default()
        };
        let privilege = ReunionPrivilegeRow {
            id: 1,
            privilege_type: vec![
                ReunionPrivilegeKindRow {
                    kind: "REUNION_PRIVILEGE_TYPE_DUNGEON".to_owned(),
                    sub_type: "DUNGEON_DAILY_FIGHT".to_owned(),
                },
                ReunionPrivilegeKindRow {
                    kind: "REUNION_PRIVILEGE_TYPE_BLOSSOM".to_owned(),
                    sub_type: "BLOSSOM_REFRESH_SCOIN;BLOSSOM_REFRESH_EXP".to_owned(),
                },
            ],
            total_num: 21,
            daily_num: 3,
        };
        let mission = ReunionMissionRow {
            id: 3,
            watcher_group_id: 1003,
            target_score_list: vec![100, 200, 400],
            finish_reward_id_list: vec![RewardId(3_006_260), RewardId(0), RewardId(3_006_262)],
        };

        ReunionTables {
            schedules: Table::from_rows("schedules", vec![schedule()]).unwrap(),
            sign_ins: Table::from_rows("sign_ins", sign_ins.collect()).unwrap(),
            missions: Table::from_rows("missions", vec![mission]).unwrap(),
            watchers: Table::from_rows(
                "watchers",
                vec![
                    watcher(52001, 10, 0, false),
                    watcher(52002, 40, 3, false),
                    watcher(52003, 10, 0, true),
                ],
            )
            .unwrap(),
            privileges: Table::from_rows("privileges", vec![privilege]).unwrap(),
            ..ReunionTables::default()
        }
    }

    fn started() -> Active {
        let mut active = Active::start(&schedule(), NOW, rules());
        active.mission.watchers = BTreeSet::from([52001, 52002]);
        active
    }

    #[test]
    fn a_player_away_long_enough_at_level_is_eligible() {
        let daily = DailyRules::default();

        assert!(eligible(
            &Reunion::default(),
            away(14),
            &schedule(),
            rules(),
            daily
        ));
        assert!(!eligible(
            &Reunion::default(),
            away(13),
            &schedule(),
            rules(),
            daily
        ));
    }

    #[test]
    fn a_new_player_or_one_under_the_level_is_not_eligible() {
        let daily = DailyRules::default();
        let new = Absence {
            last_login: UnixMillis(0),
            ..away(30)
        };
        let low = Absence {
            level: 9,
            ..away(30)
        };

        assert!(!eligible(
            &Reunion::default(),
            new,
            &schedule(),
            rules(),
            daily
        ));
        assert!(!eligible(
            &Reunion::default(),
            low,
            &schedule(),
            rules(),
            daily
        ));
    }

    #[test]
    fn the_cooldown_counts_from_the_last_activation_day() {
        let daily = DailyRules::default();
        let record = |days| Reunion {
            last_activate: days_before(NOW, days),
            ..Reunion::default()
        };
        let later = Reunion {
            last_activate: NOW.saturating_add(DAY),
            ..Reunion::default()
        };

        assert!(!eligible(
            &record(44),
            away(30),
            &schedule(),
            rules(),
            daily
        ));
        assert!(eligible(&record(45), away(30), &schedule(), rules(), daily));
        assert!(!eligible(&later, away(30), &schedule(), rules(), daily));
    }

    fn gift_rules() -> GiftRules {
        GiftRules {
            level: 30,
            lost_days: 45,
            cd_days: 60,
        }
    }

    #[test]
    fn the_gifts_unlock_at_their_level_after_their_absence() {
        let daily = DailyRules::default();
        let low = Absence {
            level: 29,
            ..away(45)
        };
        let new = Absence {
            last_login: UnixMillis(0),
            ..away(45)
        };
        let record = Reunion::default();

        assert!(gifts_eligible(&record, away(45), gift_rules(), daily));
        assert!(!gifts_eligible(&record, away(44), gift_rules(), daily));
        assert!(!gifts_eligible(&record, low, gift_rules(), daily));
        assert!(!gifts_eligible(&record, new, gift_rules(), daily));
    }

    #[test]
    fn the_gifts_cooldown_counts_from_their_last_unlock_not_the_reunions() {
        let daily = DailyRules::default();
        let record = |days| Reunion {
            last_activate: days_before(NOW, 50),
            last_gift_activate: days_before(NOW, days),
            ..Reunion::default()
        };
        let later = Reunion {
            last_gift_activate: NOW.saturating_add(DAY),
            ..Reunion::default()
        };

        assert!(!gifts_eligible(&record(59), away(50), gift_rules(), daily));
        assert!(gifts_eligible(&record(60), away(50), gift_rules(), daily));
        assert!(!gifts_eligible(&later, away(50), gift_rules(), daily));
    }

    fn v2_tables() -> ReunionTables {
        let watcher = |id, kind: &str| ReunionV2WatcherRow {
            id,
            watcher_group_id: 10002,
            watcher_type: kind.to_owned(),
            ..ReunionV2WatcherRow::default()
        };
        let watchers = vec![
            watcher(53047, "REUNION_V2_WATCHER_TYPE_AREA"),
            watcher(53048, "REUNION_V2_WATCHER_TYPE_AREA"),
            watcher(53234, "REUNION_V2_WATCHER_TYPE_QUEST"),
            watcher(53300, "REUNION_V2_WATCHER_TYPE_NONE"),
        ];
        let schedule = ReunionV2ScheduleRow {
            id: 1,
            watcher_group_id: 10002,
            area_ids: vec![15],
            ..ReunionV2ScheduleRow::default()
        };
        let area = ReunionV2PageRow {
            id: 15,
            watcher_list: vec![53047],
        };

        ReunionTables {
            v2_schedules: Table::from_rows("v2 schedules", vec![schedule]).unwrap(),
            v2_watchers: Table::from_rows("v2 watchers", watchers).unwrap(),
            v2_areas: Table::from_rows("v2 areas", vec![area]).unwrap(),
            ..ReunionTables::default()
        }
    }

    fn gift_tables() -> ReunionTables {
        let task = |id, group, score, max_count, progress| ReunionV2GiftWatcherRow {
            id,
            watcher_group_id: group,
            score,
            max_count,
            progress,
            ..ReunionV2GiftWatcherRow::default()
        };
        let breakpoint = |id, group, score| ReunionV2GiftRewardRow {
            id,
            reward_group_id: group,
            score,
            reward_id: RewardId(3_100_000 + id),
        };
        let schedule = ReunionV2ScheduleRow {
            id: 1,
            gift_watcher_group_id: 1,
            gift_reward_group_id: 1,
            ..ReunionV2ScheduleRow::default()
        };
        let tasks = vec![
            task(53101, 1, 40, 14, 100),
            task(53103, 1, 30, 18, 1),
            task(53105, 1, 40, 3, 0),
            task(53199, 2, 40, 1, 1),
        ];
        let breakpoints = vec![
            breakpoint(1, 1, 250),
            breakpoint(2, 1, 500),
            breakpoint(9, 2, 0),
        ];

        ReunionTables {
            v2_schedules: Table::from_rows("v2 schedules", vec![schedule]).unwrap(),
            v2_gift_watchers: Table::from_rows("gift tasks", tasks).unwrap(),
            v2_gift_rewards: Table::from_rows("gift breakpoints", breakpoints).unwrap(),
            ..ReunionTables::default()
        }
    }

    #[test]
    fn a_gift_task_claim_pays_the_completions_since_the_last_claim() {
        let tables = gift_tables();
        let mut active = started();

        assert_eq!(
            active.claim_gift_task(&tables, 53101, 250),
            Err(Retcode::REUNION_NOT_ACTIVATED)
        );

        active.gifts = true;
        assert_eq!(active.claim_gift_task(&tables, 53101, 250), Ok(()));
        assert_eq!(active.gift_claims.score, 80);
        assert_eq!(
            active.claim_gift_task(&tables, 53101, 299),
            Err(Retcode::REUNION_WATCHER_NOT_FINISH)
        );
        assert_eq!(active.claim_gift_task(&tables, 53101, 1600), Ok(()));
        assert_eq!(active.gift_claims.score, 560);
        assert_eq!(active.gift_claims.completions[&53101], 14);
        assert_eq!(
            active.claim_gift_task(&tables, 53101, 1600),
            Err(Retcode::REUNION_WATCHER_REWARDED)
        );

        for unpaid in [53199, 9, 53105] {
            assert_eq!(
                active.claim_gift_task(&tables, unpaid, 1),
                Err(Retcode::NOT_FOUND_CONFIG)
            );
        }
        assert_eq!(active.claim_gift_task(&tables, 53103, 3), Ok(()));
        assert_eq!(active.gift_claims.score, 650);
    }

    #[test]
    fn a_gift_breakpoint_claim_pays_every_row_or_none() {
        let tables = gift_tables();
        let mut active = started();
        active.gift_claims.score = 250;

        assert_eq!(
            active.gift_rewards(&tables, &[1]),
            Err(Retcode::REUNION_NOT_ACTIVATED)
        );

        active.gifts = true;
        assert_eq!(
            active.gift_rewards(&tables, &[1]),
            Ok(vec![RewardId(3_100_001)])
        );
        assert_eq!(
            active.gift_rewards(&tables, &[1, 2]),
            Err(Retcode::REUNION_MISSION_NOT_FINISH)
        );
        assert_eq!(active.gift_rewards(&tables, &[]), Err(Retcode::FAIL));
        assert_eq!(
            active.gift_rewards(&tables, &[1, 1]),
            Err(Retcode::REUNION_MISSION_REWARDED)
        );
        for foreign in [9, 7] {
            assert_eq!(
                active.gift_rewards(&tables, &[foreign]),
                Err(Retcode::NOT_FOUND_CONFIG)
            );
        }

        active.take_gift_rewards(&[1]);
        assert_eq!(
            active.gift_rewards(&tables, &[1]),
            Err(Retcode::REUNION_MISSION_REWARDED)
        );
        active.gift_claims.score = 500;
        assert_eq!(
            active.gift_rewards(&tables, &[2]),
            Ok(vec![RewardId(3_100_002)])
        );
    }

    fn progressed(kind: WatcherKind, id: u32, status: WatcherStatus) -> WatcherProgressed {
        WatcherProgressed {
            uid: Uid(1),
            watcher_id: WatcherId::new(kind, id),
            cur: 1,
            total: 1,
            status,
        }
    }

    fn finished(id: u32) -> WatcherProgressed {
        progressed(WatcherKind::ReunionV2, id, WatcherStatus::Finished)
    }

    #[test]
    fn a_v2_watchers_first_finish_reports_its_type_once() {
        let tables = v2_tables();
        let mut active = started();
        let mut report = |id| active.v2_finish_report(&tables, NOW, &finished(id));

        assert_eq!(report(53047), Some(1));
        assert_eq!(report(53047), None);
        assert_eq!(report(53234), Some(2));
    }

    #[test]
    fn only_a_running_reunions_finished_counted_v2_watcher_reports() {
        let tables = v2_tables();
        let mut active = started();
        let later = active.finish;
        let moving = progressed(WatcherKind::ReunionV2, 53047, WatcherStatus::InProgress);
        let mission = progressed(WatcherKind::Reunion, 53047, WatcherStatus::Finished);
        let ignored = [
            moving,
            mission,
            finished(9),
            finished(53300),
            finished(53048),
        ];

        for event in ignored {
            let report = active.v2_finish_report(&tables, NOW, &event);
            assert_eq!(report, None, "{event:?}");
        }
        assert_eq!(
            active.v2_finish_report(&tables, later, &finished(53047)),
            None
        );
        assert_eq!(
            active.v2_finish_report(&tables, NOW, &finished(53047)),
            Some(1)
        );
    }

    #[test]
    fn a_start_lasts_its_days_and_copies_the_schedule() {
        let active = Active::start(&schedule(), NOW, rules());

        assert_eq!(active.finish, NOW.saturating_add(DAY * 14));
        assert_eq!(active.sign_in.config_id, 5);
        assert_eq!(active.mission.mission_id, 3);
        assert_eq!(active.privilege.privilege_id, 1);
        assert_eq!(active.first_gift_reward_id, 3_006_300);
        assert_eq!(active.version, GAME_VERSION);
        assert!(!active.is_finished(NOW.saturating_add(DAY * 14 - HOUR)));
        assert!(active.is_finished(NOW.saturating_add(DAY * 14)));
        assert!(Active::default().is_finished(NOW));
    }

    #[test]
    fn a_sign_in_counts_once_a_reset_day_up_to_the_last_day_row() {
        let daily = DailyRules::default();
        let tables = tables();
        let mut active = started();

        assert!(active.auto_sign_in(&tables, NOW, daily));
        assert!(!active.auto_sign_in(&tables, NOW.saturating_add(HOUR * 10), daily));
        assert!(active.auto_sign_in(&tables, NOW.saturating_add(HOUR * 17), daily));
        assert_eq!(active.sign_in.count, 2);

        active.sign_in.count = 7;
        assert!(!active.auto_sign_in(&tables, NOW.saturating_add(DAY * 3), daily));
    }

    #[test]
    fn a_signed_day_is_claimed_once() {
        let tables = tables();
        let mut active = started();
        active.sign_in.count = 2;

        assert_eq!(
            active.sign_in_rewards(&tables, 2),
            Ok(vec![RewardId(3_006_402)])
        );
        assert_eq!(active.sign_in_rewards(&tables, 3), Err(Retcode::FAIL));
        assert_eq!(active.sign_in_rewards(&tables, 9), Err(Retcode::FAIL));

        active.sign_in.reward_days.push(2);
        assert_eq!(
            active.sign_in_rewards(&tables, 2),
            Err(Retcode::REUNION_SIGN_IN_REWARDED)
        );
        assert!(active.has_sign_in_reward());
        active.sign_in.reward_days.push(1);
        assert!(!active.has_sign_in_reward());
    }

    #[test]
    fn every_signed_day_is_claimed_at_once_or_none() {
        let tables = tables();
        let mut active = started();
        active.sign_in.count = 3;

        assert_eq!(
            active.sign_in_rewards_all(&tables, &[1, 2]),
            Ok(vec![RewardId(3_006_401), RewardId(3_006_402)])
        );
        assert_eq!(
            active.sign_in_rewards_all(&tables, &[1, 4]),
            Err(Retcode::FAIL)
        );
        assert_eq!(active.sign_in_rewards_all(&tables, &[]), Err(Retcode::FAIL));
        assert_eq!(
            active.sign_in_rewards_all(&tables, &[2, 2]),
            Err(Retcode::REUNION_SIGN_IN_REWARDED)
        );

        active.sign_in.reward_days.push(1);
        assert_eq!(
            active.sign_in_rewards_all(&tables, &[1, 3]),
            Err(Retcode::REUNION_SIGN_IN_REWARDED)
        );
    }

    #[test]
    fn a_watcher_claim_needs_it_held_finished_unlocked_and_untaken() {
        let tables = tables();
        let mut active = started();
        let open = |_| true;
        let shut = |day| day == 0;

        assert_eq!(
            active.watcher_claim(&tables, 52009, open).err(),
            Some(Retcode::NOT_FOUND_CONFIG)
        );
        assert_eq!(
            active.watcher_claim(&tables, 52001, open).err(),
            Some(Retcode::REUNION_WATCHER_NOT_FINISH)
        );

        active.mission.finished.extend([52001, 52002]);
        assert_eq!(
            active.watcher_claim(&tables, 52002, shut).err(),
            Some(Retcode::REUNION_WATCHER_REWARD_NOT_UNLOCKED)
        );
        let row = active.watcher_claim(&tables, 52001, open).unwrap().clone();
        active.take_watcher(&row);
        assert_eq!(active.mission.score, 10);
        assert_eq!(
            active.watcher_claim(&tables, 52001, open).err(),
            Some(Retcode::REUNION_WATCHER_REWARDED)
        );
    }

    #[test]
    fn a_breakpoint_pays_once_its_score_is_reached() {
        let tables = tables();
        let mut active = started();
        active.mission.score = 200;

        assert_eq!(active.mission_reward(&tables, 0), Ok(RewardId(3_006_260)));
        assert_eq!(active.mission_reward(&tables, 1), Ok(RewardId(0)));
        assert_eq!(
            active.mission_reward(&tables, 2),
            Err(Retcode::REUNION_MISSION_NOT_FINISH)
        );
        assert_eq!(active.mission_reward(&tables, 3), Err(Retcode::FAIL));

        active.take_mission_reward(1);
        assert_eq!(active.mission.taken_rewards, vec![false, true]);
        assert_eq!(
            active.mission_reward(&tables, 1),
            Err(Retcode::REUNION_MISSION_REWARDED)
        );
    }

    #[test]
    fn a_mission_has_a_reward_for_an_unlocked_watcher_or_a_reached_breakpoint() {
        let tables = tables();
        let mut active = started();
        let open = |_| true;
        let shut = |day| day == 0;

        assert!(!active.has_mission_reward(&tables, open));
        active.mission.finished.insert(52002);
        assert!(!active.has_mission_reward(&tables, shut));
        assert!(active.has_mission_reward(&tables, open));

        active.mission.taken.insert(52002);
        active.mission.score = 100;
        assert!(active.has_mission_reward(&tables, shut));
        active.take_mission_reward(0);
        assert!(!active.has_mission_reward(&tables, shut));
    }

    #[test]
    fn a_held_watcher_finishes_once_and_a_disused_or_foreign_one_never() {
        let tables = tables();
        let mut active = started();
        active.mission.watchers.insert(52003);

        assert!(active.watcher_finished(&tables, 52001));
        assert!(!active.watcher_finished(&tables, 52001));
        assert!(!active.watcher_finished(&tables, 52003));
        assert!(!active.watcher_finished(&tables, 52009));
    }

    #[test]
    fn the_privilege_allows_the_lower_of_the_day_and_the_event_counts() {
        let daily = DailyRules::default();
        let tables = tables();
        let mut active = started();
        active.refresh_privilege(NOW, daily);

        assert_eq!(active.remaining_privilege(&tables), 3);
        active.use_privilege();
        active.use_privilege();
        assert_eq!(active.remaining_privilege(&tables), 1);
        active.privilege.total_count = 20;
        assert_eq!(active.remaining_privilege(&tables), 1);
        active.use_privilege();
        assert_eq!(active.remaining_privilege(&tables), 0);

        active.privilege.total_count = 5;
        active.refresh_privilege(NOW.saturating_add(HOUR * 10), daily);
        assert_eq!(active.remaining_privilege(&tables), 0);
        active.refresh_privilege(NOW.saturating_add(HOUR * 17), daily);
        assert_eq!(active.remaining_privilege(&tables), 3);
    }

    #[test]
    fn the_privilege_matches_its_kinds_sub_types() {
        let tables = tables();
        let active = started();

        assert!(active.privilege_matches(&tables, PrivilegeKind::Dungeon, "DUNGEON_DAILY_FIGHT"));
        assert!(active.privilege_matches(&tables, PrivilegeKind::Blossom, "BLOSSOM_REFRESH_EXP"));
        assert!(!active.privilege_matches(&tables, PrivilegeKind::Dungeon, "BLOSSOM_REFRESH_EXP"));
        assert!(!active.privilege_matches(&tables, PrivilegeKind::Blossom, "DUNGEON_DAILY_FIGHT"));
    }

    #[test]
    fn day_zero_opens_at_the_activation_days_reset_and_day_three_three_resets_later() {
        let daily = DailyRules::default();
        let reset = last_boundary(NOW, daily);

        assert_eq!(open_day_start(NOW, 0, daily), reset);
        assert_eq!(open_day_start(NOW, 3, daily), reset.saturating_add(DAY * 3));
    }
}
