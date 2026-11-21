//! Friendship: its exp and level, the entry list it opens and the level rewards.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarFetterDataNotify, AvatarFetterInfo, AvatarFetterLevelRewardReq,
    AvatarFetterLevelRewardRsp, FetterData, Retcode,
};
use open_shen_resources::{AvatarIdentityType, FetterCond, FetterCondType, FetterRow, reward};
use open_shen_types::{AvatarId, Guid, PointId, RewardId, SceneId};

use super::{AvatarCore, by_guid, is_formal};
use crate::basic::cond::{self, CondKey, CondKind};
use crate::item::{ActionReason, check_grant, grant};
use crate::team::active_avatars;

/// Formal avatars only, as official `FormalAvatar` alone holds a `FetterComp`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AvatarFetter {
    pub level: u32,
    pub exp: u32,
    pub rewarded: BTreeSet<u32>,
}

impl Default for AvatarFetter {
    /// Official `FetterComp::init` raises level 0 to 1.
    fn default() -> Self {
        Self {
            level: 1,
            exp: 0,
            rewarded: BTreeSet::new(),
        }
    }
}

/// The client's `FetterState`; official `CONCEAL` has no 7.2 row to set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum FetterState {
    NotOpen = 1,
    Open = 2,
    Finish = 3,
}

/// Official `addExpNumber`: `need` is a level's `needExp`; the exp is dropped at the top level.
pub fn walk_exp(
    need: &dyn Fn(u32) -> Option<u32>,
    max_level: u32,
    level: u32,
    exp: u32,
    gain: u32,
) -> (u32, u32) {
    let mut level = level;
    let mut exp = exp.saturating_add(gain);
    while level < max_level {
        let Some(needed) = need(level) else {
            break;
        };
        if exp < needed {
            break;
        }
        exp -= needed;
        level += 1;
    }
    if level >= max_level {
        exp = 0;
    }

    (level, exp)
}

/// True when the level or exp moved; sends nothing, the caller batches the notify.
pub fn add_exp(world: &mut World, avatar: Entity, exp: u32) -> bool {
    // A mirror carries its source's friendship for display; it stays frozen.
    if !is_formal(world, avatar) {
        return false;
    }
    let Some(fetter) = world.get::<AvatarFetter>(avatar).cloned() else {
        return false;
    };
    if exp == 0 {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let levels = &data.avatar().fetter_levels;
    let max_level = levels.iter().map(|row| row.fetter_level).max().unwrap_or(0);
    let need = |level| levels.get(level).map(|row| row.need_exp);

    let (level, exp) = walk_exp(&need, max_level, fetter.level, fetter.exp, exp);
    if (level, exp) == (fetter.level, fetter.exp) {
        return false;
    }
    let mut fetter = world.get_mut::<AvatarFetter>(avatar).expect("read above");
    fetter.level = level;
    fetter.exp = exp;

    true
}

/// Official `addMyAvatarFetterExpForTeam` outside co-op: the active team but the travelers.
pub fn add_team_exp(world: &mut World, player: Entity, exp: u32) {
    let data = world.resource::<GameData>().0.clone();
    let mut changed = Vec::new();
    for avatar in active_avatars(world, player) {
        let master = world
            .get::<Avatar>(avatar)
            .and_then(|avatar| data.avatar().avatars.get(avatar.avatar_id))
            .is_none_or(|row| row.avatar_identity_type == AvatarIdentityType::Master);
        if !master && add_exp(world, avatar, exp) {
            changed.push(avatar);
        }
    }
    send_fetter_data(world, player, &changed);
}

/// Official `addMyAvatarFetterExpForIds`: each listed avatar gets the full `exp`, one notify.
pub fn add_exp_for(world: &mut World, player: Entity, avatars: &[AvatarId], exp: u32) {
    let mut changed = Vec::new();
    for &avatar_id in avatars {
        if let Some(avatar) = super::by_id(world, player, avatar_id)
            && add_exp(world, avatar, exp)
        {
            changed.push(avatar);
        }
    }
    send_fetter_data(world, player, &changed);
}

/// One `AvatarFetterDataNotify` keyed by guid; nothing when `avatars` is empty.
fn send_fetter_data(world: &mut World, player: Entity, avatars: &[Entity]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let mut notify = AvatarFetterDataNotify::default();
    for &avatar in avatars {
        let guid = world.get::<ObjectGuid>(avatar).map(|guid| guid.0);
        if let (Some(guid), Some(info)) = (guid, fetter_info(world, avatar)) {
            notify.fetter_info_map.insert(guid.0, info);
        }
    }
    if !notify.fetter_info_map.is_empty() {
        send(world, Recipient::Player(uid), notify);
    }
}

/// `AvatarInfo.fetter_info`; `None` for an avatar with no friendship.
pub(super) fn fetter_info(world: &World, avatar: Entity) -> Option<AvatarFetterInfo> {
    let fetter = world.get::<AvatarFetter>(avatar)?;
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let data = &world.resource::<GameData>().0;
    let mut rows: Vec<&FetterRow> = data.avatar().fetters.get(avatar_id).iter().collect();
    rows.sort_unstable_by_key(|row| row.fetter_id);
    let fetter_list = rows
        .into_iter()
        .map(|row| fetter_data(world, avatar, fetter, row))
        .collect();

    Some(AvatarFetterInfo {
        exp_number: fetter.exp,
        exp_level: fetter.level,
        rewarded_fetter_level_list: fetter.rewarded.iter().copied().collect(),
        fetter_list,
        ..Default::default()
    })
}

/// Official `checkRefreshFettersInVec`; the indices are 1-based, of the conds that pass.
fn fetter_data(
    world: &World,
    avatar: Entity,
    fetter: &AvatarFetter,
    row: &FetterRow,
) -> FetterData {
    let held = |conds: &[FetterCond]| -> (bool, Vec<u32>) {
        let mut passed = Vec::new();
        for (index, cond) in (1..).zip(conds) {
            if cond_holds(world, avatar, fetter, cond) {
                passed.push(index);
            }
        }
        (passed.len() == conds.len(), passed)
    };

    let (opened, open_passed) = held(&row.open_conds);
    let (finished, finish_passed) = held(&row.finish_conds);
    let (state, cond_index_list) = match (opened, finished) {
        (false, _) => (FetterState::NotOpen, open_passed),
        (true, false) => (FetterState::Open, finish_passed),
        (true, true) => (FetterState::Finish, Vec::new()),
    };

    FetterData {
        fetter_id: row.fetter_id,
        fetter_state: state as u32,
        cond_index_list,
        ..Default::default()
    }
}

/// Official `checkFetterCondition`; a cond short of params is false, birthdays are not built.
fn cond_holds(world: &World, avatar: Entity, fetter: &AvatarFetter, cond: &FetterCond) -> bool {
    let Some(player) = owner_of(world, avatar).map(|(player, _)| player) else {
        return false;
    };
    let core = world.get::<AvatarCore>(avatar);
    let quest = |kind| {
        let key = CondKey {
            kind,
            params: [cond.param_list[0], 0],
        };
        cond::eval(world, player, key)
    };

    match (cond.cond_type, cond.param_list.as_slice()) {
        (_, []) => false,
        (FetterCondType::FetterLevel, [level, ..]) => *level <= fetter.level,
        (FetterCondType::AvatarLevel, [level, ..]) => core.is_some_and(|core| *level <= core.level),
        (FetterCondType::AvatarPromoteLevel, [level, ..]) => {
            core.is_some_and(|core| *level <= core.promote_level)
        }
        (FetterCondType::FinishQuest, _) => quest(CondKind::QuestFinished),
        (FetterCondType::FinishParentQuest, _) => quest(CondKind::MainQuestFinished),
        (FetterCondType::UnlockTransPoint, [scene, point, ..]) => {
            crate::scene_progress::is_point_unlocked(
                world,
                player,
                SceneId(*scene),
                PointId(*point),
            )
        }
        _ => false,
    }
}

/// Official `getFetterLevelReward`: the reward id is known once the card row is found.
pub fn take_level_reward(
    world: &mut World,
    player: Entity,
    guid: Guid,
    fetter_level: u32,
) -> (Option<RewardId>, Retcode) {
    let Some(avatar) = by_guid(world, player, guid).filter(|avatar| is_formal(world, *avatar))
    else {
        return (None, Retcode::CAN_NOT_FIND_AVATAR);
    };
    let (Some(avatar_id), Some(fetter)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarFetter>(avatar).cloned(),
    ) else {
        return (None, Retcode::CAN_NOT_FIND_AVATAR);
    };
    let data = world.resource::<GameData>().0.clone();
    let card = data
        .avatar()
        .fetter_cards
        .get(avatar_id)
        .iter()
        .find(|card| card.fetter_level == fetter_level);
    let Some(reward_id) = card.map(|card| card.reward_id) else {
        return (None, Retcode::NOT_FOUND_CONFIG);
    };
    if fetter.rewarded.contains(&fetter_level) {
        return (Some(reward_id), Retcode::FETTER_REWARD_ALREADY_GOT);
    }
    if fetter.level < fetter_level {
        return (Some(reward_id), Retcode::FETTER_REWARD_LEVEL_NOT_ENOUGH);
    }

    let Ok(items) = reward::items(&data, reward_id) else {
        return (Some(reward_id), Retcode::FAIL);
    };
    let reason = ActionReason::new(ActionReasonType::FETTER_LEVEL_REWARD);
    if let Err(retcode) = check_grant(world, player, &items, reason) {
        return (Some(reward_id), retcode);
    }
    grant(world, player, &items, reason);
    let mut fetter = world.get_mut::<AvatarFetter>(avatar).expect("read above");
    fetter.rewarded.insert(fetter_level);
    send_fetter_data(world, player, &[avatar]);

    (Some(reward_id), Retcode::SUCC)
}

/// The 7.2 client's claim names no level, so it takes the lowest reached card not yet rewarded.
fn untaken_level(world: &World, player: Entity, guid: Guid) -> Option<u32> {
    let avatar = by_guid(world, player, guid)?;
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let fetter = world.get::<AvatarFetter>(avatar)?;
    let data = &world.resource::<GameData>().0;
    data.avatar()
        .fetter_cards
        .get(avatar_id)
        .iter()
        .map(|card| card.fetter_level)
        .filter(|level| *level <= fetter.level && !fetter.rewarded.contains(level))
        .min()
}

pub(crate) fn on_avatar_fetter_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarFetterLevelRewardReq,
) -> AvatarFetterLevelRewardRsp {
    let guid = Guid(req.avatar_guid);
    let fetter_level = match req.fetter_level {
        0 => untaken_level(world, ctx.player, guid).unwrap_or(0),
        level => level,
    };
    let (reward_id, retcode) = take_level_reward(world, ctx.player, guid, fetter_level);
    AvatarFetterLevelRewardRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        fetter_level,
        reward_id: reward_id.map_or(0, |reward| reward.0),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_info, by_id, obtain};
    use crate::basic::profile::Profile;
    use crate::basic::testing::{
        AETHER, FETTER_EXP_7_2, FETTER_REWARD, Harness, LEVEL_2_FETTER, NAME_CARD_ITEM, NOW,
        OPEN_FETTER, OTHER_AVATAR, UNFINISHED_FETTER,
    };
    use crate::item::count;
    use crate::team::tests::born;

    fn need(level: u32) -> Option<u32> {
        FETTER_EXP_7_2.get(level as usize - 1).copied()
    }

    fn with_avatar() -> (Harness, Entity, Guid) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        harness.sent();
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        (harness, avatar, guid)
    }

    fn states(info: &AvatarFetterInfo) -> Vec<(u32, u32, Vec<u32>)> {
        info.fetter_list
            .iter()
            .map(|data| {
                let conds = data.cond_index_list.clone();
                (data.fetter_id, data.fetter_state, conds)
            })
            .collect()
    }

    #[test]
    fn fetter_exp_crosses_each_level_of_the_7_2_table() {
        assert_eq!(walk_exp(&need, 10, 1, 0, 999), (1, 999));
        assert_eq!(walk_exp(&need, 10, 1, 999, 1), (2, 0));
        assert_eq!(walk_exp(&need, 10, 1, 0, 1000 + 1550 + 10), (3, 10));
        let to_ten: u32 = FETTER_EXP_7_2[..9].iter().sum();
        assert_eq!(walk_exp(&need, 10, 1, 0, to_ten - 1), (9, 5649));
        assert_eq!(walk_exp(&need, 10, 1, 0, to_ten + 500), (10, 0));
        assert_eq!(walk_exp(&need, 10, 10, 0, 500), (10, 0));
    }

    #[test]
    fn a_new_avatar_starts_at_friendship_one_and_lists_its_entries_by_state() {
        let (harness, avatar, _) = with_avatar();

        let info = avatar_info(&harness.world, avatar)
            .unwrap()
            .fetter_info
            .unwrap();

        assert_eq!((info.exp_level, info.exp_number), (1, 0));
        assert_eq!(
            states(&info),
            [
                (OPEN_FETTER, FetterState::Finish as u32, vec![]),
                (LEVEL_2_FETTER, FetterState::NotOpen as u32, vec![1]),
                (UNFINISHED_FETTER, FetterState::Open as u32, vec![1]),
            ]
        );
    }

    #[test]
    fn team_exp_levels_the_team_but_the_traveler_and_notifies_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        born(&mut harness);
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        crate::team::append_to_current(&mut harness.world, player, guid);
        harness.settle();
        harness.sent();

        add_team_exp(&mut harness.world, player, 1200);

        let fetter = harness.world.get::<AvatarFetter>(avatar).unwrap();
        assert_eq!((fetter.level, fetter.exp), (2, 200));
        let traveler = by_id(&harness.world, player, AETHER).unwrap();
        let traveler = harness.world.get::<AvatarFetter>(traveler).unwrap();
        assert_eq!((traveler.level, traveler.exp), (1, 0));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarFetterDataNotify]);
        let notify = AvatarFetterDataNotify::try_from(sent[0].clone()).unwrap();
        let info = &notify.fetter_info_map[&guid.0];
        assert_eq!((info.exp_level, info.exp_number), (2, 200));
        assert_eq!(states(info)[1].1, FetterState::Finish as u32);
    }

    #[test]
    fn trial_avatars_gain_no_fetter_exp() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        born(&mut harness);
        let trial = crate::avatar::trial::grant(
            &mut harness.world,
            player,
            crate::basic::testing::TRIAL,
            crate::avatar::TrialGrant::Quest {
                main: open_shen_types::MainQuestId(306),
                quest: open_shen_types::QuestId(30602),
            },
            crate::avatar::GrantMode::Force,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        harness.sent();

        add_team_exp(&mut harness.world, player, 5000);

        let avatar = crate::avatar::by_guid_with_trials(&harness.world, player, trial).unwrap();
        assert!(harness.world.get::<AvatarFetter>(avatar).is_none());
        assert!(!add_exp(&mut harness.world, avatar, 5000));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_mirror_in_the_active_team_gains_no_fetter_exp() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        let kind = crate::avatar::mirror::SnapshotKind::ROGUE_ACTIVITY;
        let copy = crate::avatar::mirror::snapshot(&mut harness.world, player, guid, kind).unwrap();
        let mirror = harness.world.resource::<GuidIndex>().get(copy).unwrap();
        let team = ActiveTeam {
            avatars: vec![mirror],
            current: mirror,
        };
        harness.world.entity_mut(player).insert(team);
        harness.sent();

        add_team_exp(&mut harness.world, player, 5000);

        let fetter = harness.world.get::<AvatarFetter>(mirror).unwrap();
        assert_eq!((fetter.level, fetter.exp), (1, 0));
        assert!(!add_exp(&mut harness.world, mirror, 5000));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_level_ten_reward_is_granted_once() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;

        let early = take_level_reward(&mut harness.world, player, guid, 10);
        assert_eq!(
            early,
            (Some(FETTER_REWARD), Retcode::FETTER_REWARD_LEVEL_NOT_ENOUGH)
        );
        let unknown = take_level_reward(&mut harness.world, player, guid, 9);
        assert_eq!(unknown, (None, Retcode::NOT_FOUND_CONFIG));
        let stranger = take_level_reward(&mut harness.world, player, Guid(9), 10);
        assert_eq!(stranger, (None, Retcode::CAN_NOT_FIND_AVATAR));

        harness.world.get_mut::<AvatarFetter>(avatar).unwrap().level = 10;
        harness.sent();
        let taken = take_level_reward(&mut harness.world, player, guid, 10);
        assert_eq!(taken, (Some(FETTER_REWARD), Retcode::SUCC));
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.name_cards.contains(&NAME_CARD_ITEM));
        assert_eq!(count(&harness.world, player, NAME_CARD_ITEM), 0);
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds.last(), Some(&MessageKind::AvatarFetterDataNotify));
        let again = take_level_reward(&mut harness.world, player, guid, 10);
        assert_eq!(
            again,
            (Some(FETTER_REWARD), Retcode::FETTER_REWARD_ALREADY_GOT)
        );
        let info = avatar_info(&harness.world, avatar)
            .unwrap()
            .fetter_info
            .unwrap();
        assert_eq!(info.rewarded_fetter_level_list, [10]);
    }

    #[test]
    fn the_reward_handler_echoes_the_request_and_names_a_found_reward() {
        let (mut harness, _, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarFetterLevelRewardReq {
            avatar_guid: guid.0,
            fetter_level: 10,
            ..Default::default()
        };

        let rsp = on_avatar_fetter_level_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FETTER_REWARD_LEVEL_NOT_ENOUGH.0);
        assert_eq!((rsp.avatar_guid, rsp.fetter_level), (guid.0, 10));
        assert_eq!(rsp.reward_id, FETTER_REWARD.0);
    }

    #[test]
    fn a_reward_request_without_a_level_takes_the_reached_card() {
        let (mut harness, avatar, guid) = with_avatar();
        harness.world.get_mut::<AvatarFetter>(avatar).unwrap().level = 10;
        let ctx = harness.ctx();
        let req = AvatarFetterLevelRewardReq {
            avatar_guid: guid.0,
            ..Default::default()
        };

        let rsp = on_avatar_fetter_level_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.fetter_level, rsp.reward_id), (10, FETTER_REWARD.0));
    }

    #[test]
    fn friendship_round_trips() {
        let (mut harness, avatar, _) = with_avatar();
        let fetter = AvatarFetter {
            level: 4,
            exp: 120,
            rewarded: [10].into(),
        };
        harness.world.entity_mut(avatar).insert(fetter.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(restored.world.get::<AvatarFetter>(avatar), Some(&fetter));
    }
}
