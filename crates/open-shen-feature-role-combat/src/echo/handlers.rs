//! The Envisaged Echoes page: its data notify, key claims, unlocks and seen marks.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{self, TrialGrant};
use open_shen_player_core::basic;
use open_shen_proto::game::{
    ActionReasonType, CharMasterDataNotify, CharMasterKeyInfo, CharMasterLevelInfo,
    CharMasterPreviewReq, CharMasterPreviewRsp, CharMasterTakeKeyReq, CharMasterTakeKeyRsp,
    CharMasterUnlockLevelReq, CharMasterUnlockLevelRsp, CharMasterViewLevelReq,
    CharMasterViewLevelRsp, CharMasterViewMarkReq, CharMasterViewMarkRsp, ItemAddHintNotify,
    ItemHint,
};
use open_shen_resources::{CharMasterOverallRow, CharMasterTables};
use open_shen_types::{ItemId, Retcode};
use tracing::{debug, warn};

use crate::ScheduleId;
use crate::echo::{ECHO_OPEN_STATE, EchoKeyId, EchoLevelId, Echoes};
use crate::handlers::current_season;

/// The virtual item whose icon the 7.3 client draws for a Key of Echoes.
const KEY_ITEM: ItemId = ItemId(175);

/// At login and after every change: the client rebuilds its whole page from it.
pub(crate) fn notify_data(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = data(world, player);
    send(world, Recipient::Player(uid), notify);
}

fn data(world: &World, player: Entity) -> CharMasterDataNotify {
    let tables = &world.resource::<GameData>().0.role_combat().echoes;
    let echoes = world.get::<Echoes>(player).cloned().unwrap_or_default();
    let schedule = current_season(world).map(|season| season.schedule);

    CharMasterDataNotify {
        level_info_list: level_infos(tables, &echoes),
        key_info_list: key_infos(tables, &echoes, schedule),
        key_num: echoes.keys,
        view_mark: echoes.view_mark,
        ..CharMasterDataNotify::default()
    }
}

/// Every stage, a locked one too, so its page can mark it new.
fn level_infos(tables: &CharMasterTables, echoes: &Echoes) -> Vec<CharMasterLevelInfo> {
    let info = |level_id| {
        let id = EchoLevelId(level_id);
        let unlocked = echoes.levels.get(&id).copied();
        let level = unlocked.unwrap_or_default();

        CharMasterLevelInfo {
            level_id,
            is_unlocked: unlocked.is_some(),
            is_finished: level.finished,
            // The settle pays the echo, so nothing is ever left to claim.
            is_reward_taken: level.finished,
            can_continue: level.can_continue(),
            is_new: !echoes.viewed.contains(&id),
            ..CharMasterLevelInfo::default()
        }
    };

    tables.levels.iter().map(|row| info(row.level_id)).collect()
}

/// Off season no key is finished.
fn key_infos(
    tables: &CharMasterTables,
    echoes: &Echoes,
    schedule: Option<ScheduleId>,
) -> Vec<CharMasterKeyInfo> {
    let season = schedule.and_then(|schedule| echoes.season_of(schedule));

    tables
        .keys
        .iter()
        .map(|row| CharMasterKeyInfo {
            key_id: row.id,
            is_finished: season.is_some_and(|season| season.has_finished(row)),
            is_taken: season.is_some_and(|season| season.taken.contains(&EchoKeyId(row.id))),
            ..CharMasterKeyInfo::default()
        })
        .collect()
}

/// An ended run's cleared acts count for its own season only.
pub(crate) fn on_run_ended(
    world: &mut World,
    player: Entity,
    schedule: ScheduleId,
    cleared_acts: u32,
) {
    let mut entity = world.entity_mut(player);
    let mut echoes = entity.entry::<Echoes>().or_default().into_mut();
    echoes.record_run(schedule, cleared_acts);

    notify_data(world, player);
}

pub(crate) fn on_take_key(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterTakeKeyReq,
) -> CharMasterTakeKeyRsp {
    let taken = take_key(world, ctx.player, EchoKeyId(req.key_id));
    let retcode = match taken {
        Ok(gained) => {
            hint_keys(world, ctx, gained);
            notify_data(world, ctx.player);
            Retcode::SUCC
        }
        Err(retcode) => {
            debug!("{} cannot take echo key {}: {retcode}", ctx.uid, req.key_id);
            retcode
        }
    };

    CharMasterTakeKeyRsp {
        retcode: retcode.0,
        ..CharMasterTakeKeyRsp::default()
    }
}

fn take_key(world: &mut World, player: Entity, key: EchoKeyId) -> Result<u32, Retcode> {
    let rules = open_rules(world, player)?;
    let season = current_season(world).ok_or(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.role_combat().echoes.keys.get(key.0);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let mut echoes = world.get_mut::<Echoes>(player).ok_or(Retcode::FAIL)?;
    echoes.take_key(season.schedule, row, &rules)
}

fn hint_keys(world: &mut World, ctx: &HandlerCtx, gained: u32) {
    let hint = ItemHint {
        item_id: KEY_ITEM.0,
        count: gained,
        ..ItemHint::default()
    };

    let notify = ItemAddHintNotify {
        item_list: vec![hint],
        reason: ActionReasonType::CHAR_MASTER_KEY_REWARD.0 as u32,
        ..ItemAddHintNotify::default()
    };

    send(world, Recipient::Player(ctx.uid), notify);
}

pub(crate) fn on_unlock_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterUnlockLevelReq,
) -> CharMasterUnlockLevelRsp {
    let unlocked = unlock_level(world, ctx.player, EchoLevelId(req.level_id));
    match unlocked {
        Ok(()) => notify_data(world, ctx.player),
        Err(retcode) => {
            debug!("{} cannot unlock echo {}: {retcode}", ctx.uid, req.level_id);
        }
    }

    CharMasterUnlockLevelRsp {
        retcode: unlocked.err().unwrap_or(Retcode::SUCC).0,
        ..CharMasterUnlockLevelRsp::default()
    }
}

fn unlock_level(world: &mut World, player: Entity, level: EchoLevelId) -> Result<(), Retcode> {
    let rules = open_rules(world, player)?;
    let levels = &world.resource::<GameData>().0.role_combat().echoes.levels;
    if !levels.contains(level.0) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let mut echoes = world
        .get_mut::<Echoes>(player)
        .ok_or(Retcode::CHAR_MASTER_KEY_NOT_ENOUGH)?;
    echoes.unlock(level, &rules)
}

/// The page's buttons need its open state and the rules row.
pub(super) fn open_rules(world: &World, player: Entity) -> Result<CharMasterOverallRow, Retcode> {
    if !basic::is_open(world, player, ECHO_OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let echoes = &world.resource::<GameData>().0.role_combat().echoes;
    echoes.rules().cloned().ok_or(Retcode::NOT_FOUND_CONFIG)
}

pub(crate) fn on_view_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterViewLevelReq,
) -> CharMasterViewLevelRsp {
    let levels = &world.resource::<GameData>().0.role_combat().echoes.levels;
    let retcode = if levels.contains(req.level_id) {
        let mut entity = world.entity_mut(ctx.player);
        let mut echoes = entity.entry::<Echoes>().or_default().into_mut();
        echoes.viewed.insert(EchoLevelId(req.level_id));
        notify_data(world, ctx.player);
        Retcode::SUCC
    } else {
        Retcode::NOT_FOUND_CONFIG
    };

    CharMasterViewLevelRsp {
        retcode: retcode.0,
        ..CharMasterViewLevelRsp::default()
    }
}

/// The client ors the echoed bits into its own.
pub(crate) fn on_view_mark(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterViewMarkReq,
) -> CharMasterViewMarkRsp {
    let mut entity = world.entity_mut(ctx.player);
    let mut echoes = entity.entry::<Echoes>().or_default().into_mut();
    echoes.view_mark |= req.view_mark;

    CharMasterViewMarkRsp {
        retcode: Retcode::SUCC.0,
        view_mark: req.view_mark,
        ..CharMasterViewMarkRsp::default()
    }
}

/// The companions a stage lends, for the challenge page's Character Preview.
pub(crate) fn on_preview(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterPreviewReq,
) -> CharMasterPreviewRsp {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.role_combat().echoes.levels.get(req.level_id) else {
        return CharMasterPreviewRsp {
            retcode: Retcode::NOT_FOUND_CONFIG.0,
            ..CharMasterPreviewRsp::default()
        };
    };

    let mut avatar_info_list = Vec::with_capacity(row.trial_avatar_id_list.len());
    for id in &row.trial_avatar_id_list {
        match trial::preview(world, ctx.player, TrialId(*id), TrialGrant::CharMaster) {
            Some(info) => avatar_info_list.push(info),
            None => warn!("echo {}'s companion {id} cannot be previewed", req.level_id),
        }
    }

    CharMasterPreviewRsp {
        retcode: Retcode::SUCC.0,
        level_id: req.level_id,
        avatar_info_list,
        ..CharMasterPreviewRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    /// Furina's run ended with act 1 won, which opens key 1.
    fn after_one_act() -> Harness {
        let mut harness = Harness::new();
        on_run_ended(&mut harness.world, harness.player, FIRST_RUN, 1);
        harness.sent();

        harness
    }

    fn hold_keys(harness: &mut Harness, keys: u32) {
        let echoes = Echoes { keys, ..Echoes::default() };
        harness.world.entity_mut(harness.player).insert(echoes);
    }

    fn take_key(harness: &mut Harness, key_id: u32) -> i32 {
        let req = CharMasterTakeKeyReq { key_id, ..CharMasterTakeKeyReq::default() };
        let rsp: CharMasterTakeKeyRsp = harness.request(req);

        rsp.retcode
    }

    fn unlock(harness: &mut Harness, level_id: u32) -> i32 {
        let req = CharMasterUnlockLevelReq { level_id, ..CharMasterUnlockLevelReq::default() };
        let rsp: CharMasterUnlockLevelRsp = harness.request(req);

        rsp.retcode
    }

    fn last_data(harness: &mut Harness) -> CharMasterDataNotify {
        let mut sent = harness.sent_of::<CharMasterDataNotify>();
        sent.pop().expect("a data notify went out")
    }

    #[test]
    fn a_new_player_sees_every_stage_locked_and_new_and_every_key_unfinished() {
        let mut harness = Harness::new();

        notify_data(&mut harness.world, harness.player);

        let data = last_data(&mut harness);
        let levels = data.level_info_list.iter();
        let states: Vec<_> = levels
            .map(|level| (level.level_id, level.is_unlocked, level.is_new))
            .collect();
        assert_eq!(states, [(ECHO, false, true), (SOLO_ECHO, false, true)]);
        assert!(data.key_info_list.iter().all(|key| !key.is_finished));
        assert_eq!((data.key_info_list.len(), data.key_num), (2, 0));
    }

    #[test]
    fn a_surrendered_run_opens_the_keys_its_acts_reach() {
        let mut harness = in_act();
        let player = harness.player;
        let report = crate::ActReport {
            outcome: crate::ActOutcome::Success,
            use_time: 95,
            guard_hp: 0,
        };
        crate::on_act_settled(&mut harness.world, player, report);
        harness.sent();

        crate::surrender(&mut harness.world, player);

        let data = last_data(&mut harness);
        let finished: Vec<_> = data
            .key_info_list
            .iter()
            .map(|key| (key.key_id, key.is_finished, key.is_taken))
            .collect();
        assert_eq!(finished, [(1, true, false), (2, false, false)]);
    }

    #[test]
    fn a_claimed_key_is_held_hinted_and_marked_taken() {
        let mut harness = after_one_act();

        let retcode = take_key(&mut harness, 1);

        assert_eq!(retcode, Retcode::SUCC.0);
        let sent = harness.sent();
        let hint = sent
            .iter()
            .find_map(|packet| ItemAddHintNotify::try_from(packet.clone()).ok())
            .expect("the key is hinted");
        assert_eq!(
            (hint.item_list[0].item_id, hint.item_list[0].count),
            (175, 1)
        );
        let data = sent
            .into_iter()
            .find_map(|packet| CharMasterDataNotify::try_from(packet).ok())
            .expect("the page is refreshed");
        assert_eq!(data.key_num, 1);
        assert!(data.key_info_list[0].is_taken);
    }

    #[test]
    fn keys_cannot_be_claimed_off_season() {
        let mut harness = after_one_act();
        harness.set_now(at(OFF_SEASON));

        let retcode = take_key(&mut harness, 1);

        assert_eq!(retcode, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET.0);
    }

    #[test]
    fn a_stage_unlocks_for_its_keys_and_an_unknown_one_takes_none() {
        let mut harness = Harness::new();
        hold_keys(&mut harness, 3);

        let unknown = unlock(&mut harness, 404);
        let unlocked = unlock(&mut harness, ECHO);
        let short = unlock(&mut harness, SOLO_ECHO);

        assert_eq!(unknown, Retcode::NOT_FOUND_CONFIG.0);
        assert_eq!(unlocked, Retcode::SUCC.0);
        assert_eq!(short, Retcode::CHAR_MASTER_KEY_NOT_ENOUGH.0);
        let data = last_data(&mut harness);
        assert_eq!(data.key_num, 1);
        assert!(data.level_info_list[0].is_unlocked);
    }

    #[test]
    fn a_viewed_stage_is_no_longer_new() {
        let mut harness = Harness::new();
        let req = CharMasterViewLevelReq {
            level_id: ECHO,
            ..CharMasterViewLevelReq::default()
        };

        let rsp: CharMasterViewLevelRsp = harness.request(req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let data = last_data(&mut harness);
        let new: Vec<_> = data
            .level_info_list
            .iter()
            .map(|level| level.is_new)
            .collect();
        assert_eq!(new, [false, true]);
    }

    #[test]
    fn seen_marks_add_up_and_each_reply_echoes_its_own() {
        let mut harness = Harness::new();

        for mark in [0b01, 0b10] {
            let req = CharMasterViewMarkReq {
                view_mark: mark,
                ..CharMasterViewMarkReq::default()
            };
            let rsp: CharMasterViewMarkRsp = harness.request(req);
            assert_eq!((rsp.retcode, rsp.view_mark), (Retcode::SUCC.0, mark));
        }

        notify_data(&mut harness.world, harness.player);
        assert_eq!(last_data(&mut harness).view_mark, 0b11);
    }

    #[test]
    fn the_preview_lends_the_stage_s_companions() {
        let mut harness = Harness::new();
        let mut preview = |level_id| {
            let req = CharMasterPreviewReq { level_id, ..CharMasterPreviewReq::default() };
            let rsp: CharMasterPreviewRsp = harness.request(req);
            rsp
        };

        let echo = preview(ECHO);
        let solo = preview(SOLO_ECHO);

        assert_eq!((echo.retcode, echo.level_id), (Retcode::SUCC.0, ECHO));
        assert_eq!(echo.avatar_info_list.len(), 1);
        assert_eq!(echo.avatar_info_list[0].avatar_id, GUEST_AVATAR.0);
        assert!(solo.avatar_info_list.is_empty());
    }
}
