//! Friendship: its exp and level, the entry list it opens and the level rewards.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarFetterDataNotify, AvatarFetterInfo, AvatarFetterLevelRewardReq,
    AvatarFetterLevelRewardRsp, FetterData, Retcode,
};
use open_shen_resources::{AvatarIdentityType, FetterCond, FetterCondType, FetterRow, reward};
use open_shen_types::{
    AvatarId, Guid, ItemLimitType, MainQuestId, PointId, QuestId, RewardId, SceneId,
};

use super::{AvatarCore, PhotographPoseId, Wardrobe, avatars, by_guid, is_formal};
use crate::basic::cond::{self, CondKey, CondKind};
use crate::basic::profile::birthday::LoginOnBirthday;
use crate::event::{PlayerEvent, PlayerEventKind, emit_player};
use crate::item::{ActionReason, check_and_record_reward, check_grant, grant};
use crate::team::team_product_avatars;

/// Formal avatars only: nothing else holds a `FetterComp`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AvatarFetter {
    pub level: u32,
    pub exp: u32,
    pub rewarded: BTreeSet<u32>,
}

impl Default for AvatarFetter {
    /// Level 0 is raised to 1.
    fn default() -> Self {
        Self { level: 1, exp: 0, rewarded: BTreeSet::new() }
    }
}

/// Avatar entity, runtime only: the entries the client last got.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct ShownFetters(Vec<FetterData>);

/// A fact entries wait on: a finished quest or parent quest, an unlocked point, a pose
/// unlock (7.2) or basic's first `LoginOnBirthday` mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetterFact {
    Quest(QuestId),
    ParentQuest(MainQuestId),
    Point(PointId),
    Pose(PhotographPoseId),
    PlayerBirthday,
}

/// The client's `FetterState`.
///
/// `CONCEAL` has no 7.2 row to set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum FetterState {
    NotOpen = 1,
    Open = 2,
    Finish = 3,
}

/// `need` is a level's `needExp`.
///
/// The exp is dropped at the top level.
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

/// True when the level or exp moved.
///
/// Sends nothing, the caller batches the notify.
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

    let leveled = level != fetter.level;
    let mut fetter = world.get_mut::<AvatarFetter>(avatar).expect("read above");
    fetter.level = level;
    fetter.exp = exp;
    if leveled {
        tell_level_up(world, avatar, level);
    }

    true
}

/// How many of the player's avatars reached the top friendship level.
pub fn max_level_count(world: &World, player: Entity) -> u32 {
    let levels = &world.resource::<GameData>().0.avatar().fetter_levels;
    let Some(max_level) = levels.iter().map(|row| row.fetter_level).max() else {
        return 0;
    };

    let maxed = |avatar: &Entity| {
        world
            .get::<AvatarFetter>(*avatar)
            .is_some_and(|fetter| fetter.level == max_level)
    };

    avatars(world, player)
        .iter()
        .filter(|avatar| maxed(avatar))
        .count() as u32
}

/// Raised after the walk, so once however many levels the add passed.
fn tell_level_up(world: &mut World, avatar: Entity, level: u32) {
    let guid = world.get::<ObjectGuid>(avatar).map(|guid| guid.0);
    let player = owner_of(world, avatar).map(|(player, _)| player);
    if let (Some(guid), Some(player)) = (guid, player) {
        emit_player(
            world,
            player,
            PlayerEventKind::FetterLevelUp { guid, level },
        );
    }
}

/// The team product avatars but the travelers.
pub fn add_team_exp(world: &mut World, player: Entity, exp: u32) {
    let data = world.resource::<GameData>().0.clone();
    let mut changed = Vec::new();
    for avatar in team_product_avatars(world, player) {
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

/// Each listed avatar gets the full `exp`, one notify.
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

/// Each formal avatar with an entry naming `fact` rechecks.
pub fn refresh_related(world: &mut World, player: Entity, fact: FetterFact) {
    for avatar in super::avatars(world, player) {
        if names_fact(world, avatar, fact) {
            refresh(world, player, avatar);
        }
    }
}

/// `ITEM_USE_UNLOCK_PHOTOGRAPH_POSE`.
///
/// The pose's own entry finishes, true when it was new.
pub fn unlock_photograph_pose(world: &mut World, player: Entity, pose: PhotographPoseId) -> bool {
    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    if !wardrobe.photograph_poses.insert(pose) {
        return false;
    }

    refresh_related(world, player, FetterFact::Pose(pose));

    true
}

/// Rechecks the waiting entries when an avatar levels or promotes, or a point unlocks.
pub(super) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let player = event.player;
    match event.kind {
        PlayerEventKind::AvatarLevelUp { guid, .. }
        | PlayerEventKind::AvatarPromoted { guid, .. } => {
            if let Some(avatar) = by_guid(world, player, guid) {
                refresh(world, player, avatar);
            }
        }
        PlayerEventKind::PointUnlocked { point_id, .. } => {
            refresh_related(world, player, FetterFact::Point(point_id));
        }
        _ => {}
    }
}

/// What the login burst shows is what later rechecks compare to.
pub(super) fn remember_shown(world: &mut World, player: Entity) {
    for avatar in super::avatars(world, player) {
        if let Some(info) = fetter_info(world, avatar) {
            world
                .entity_mut(avatar)
                .insert(ShownFetters(info.fetter_list));
        }
    }
}

/// A notify only once an entry moved.
fn refresh(world: &mut World, player: Entity, avatar: Entity) {
    let Some(info) = fetter_info(world, avatar) else {
        return;
    };

    let shown = world.get::<ShownFetters>(avatar).map(|shown| &shown.0);
    if shown != Some(&info.fetter_list) {
        send_fetter_data(world, player, &[avatar]);
    }
}

/// Whether one of the avatar's entries waits on `fact`.
fn names_fact(world: &World, avatar: Entity, fact: FetterFact) -> bool {
    let Some(avatar_id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id) else {
        return false;
    };
    let data = &world.resource::<GameData>().0;

    data.avatar()
        .fetters
        .get(avatar_id)
        .iter()
        .flat_map(|row| row.open_conds.iter().chain(&row.finish_conds))
        .any(|cond| cond_names(cond, fact))
}

/// A point entry is `[scene, point]`, indexed by the point alone.
fn cond_names(cond: &FetterCond, fact: FetterFact) -> bool {
    match (fact, cond.cond_type, cond.param_list.as_slice()) {
        (FetterFact::Quest(quest), FetterCondType::FinishQuest, [id, ..]) => *id == quest.0,
        (FetterFact::ParentQuest(main), FetterCondType::FinishParentQuest, [id, ..]) => {
            *id == main.0
        }
        (FetterFact::Point(point), FetterCondType::UnlockTransPoint, [_, id, ..]) => *id == point.0,
        (FetterFact::Pose(pose), FetterCondType::UnlockPhotographPose, [id, ..]) => *id == pose.0,
        (FetterFact::PlayerBirthday, FetterCondType::PlayerBirthday, _) => true,
        _ => false,
    }
}

/// One `AvatarFetterDataNotify` keyed by guid, nothing when `avatars` is empty.
fn send_fetter_data(world: &mut World, player: Entity, avatars: &[Entity]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let mut notify = AvatarFetterDataNotify::default();
    for &avatar in avatars {
        let guid = world.get::<ObjectGuid>(avatar).map(|guid| guid.0);
        if let (Some(guid), Some(info)) = (guid, fetter_info(world, avatar)) {
            let shown = ShownFetters(info.fetter_list.clone());
            world.entity_mut(avatar).insert(shown);
            notify.fetter_info_map.insert(guid.0, info);
        }
    }

    if !notify.fetter_info_map.is_empty() {
        send(world, Recipient::Player(uid), notify);
    }
}

/// `AvatarInfo.fetter_info`.
///
/// `None` for an avatar with no friendship.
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

/// The indices are 1-based, of the conds that pass.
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

/// A cond short of params is false, the avatar birthday unbuilt.
fn cond_holds(world: &World, avatar: Entity, fetter: &AvatarFetter, cond: &FetterCond) -> bool {
    let Some(player) = owner_of(world, avatar).map(|(player, _)| player) else {
        return false;
    };

    let core = world.get::<AvatarCore>(avatar);
    let quest = |kind| {
        let key = CondKey { kind, params: [cond.param_list[0], 0] };
        cond::eval(world, player, key)
    };

    match (cond.cond_type, cond.param_list.as_slice()) {
        (FetterCondType::PlayerBirthday, _) => world.get::<LoginOnBirthday>(player).is_some(),
        (_, []) => false,
        (FetterCondType::FetterLevel, [level, ..]) => *level <= fetter.level,
        (FetterCondType::AvatarLevel, [level, ..]) => core.is_some_and(|core| *level <= core.level),
        (FetterCondType::AvatarPromoteLevel, [level, ..]) => {
            core.is_some_and(|core| *level <= core.promote_level)
        }
        (FetterCondType::FinishQuest, _) => quest(CondKind::QuestFinished),
        (FetterCondType::FinishParentQuest, _) => quest(CondKind::MainQuestFinished),
        (FetterCondType::UnlockPhotographPose, [pose, ..]) => world
            .get::<Wardrobe>(player)
            .is_some_and(|wardrobe| wardrobe.photograph_poses.contains(&PhotographPoseId(*pose))),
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

/// The reward id is known once the card row is found.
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

    let reason = ActionReason::limited(
        ActionReasonType::FETTER_LEVEL_REWARD,
        ItemLimitType::FETTER_LEVEL_REWARD,
    );
    if let Err(retcode) = check_grant(world, player, &items, reason) {
        return (Some(reward_id), retcode);
    }

    if check_and_record_reward(world, player, reward_id, reason.item_limit) {
        grant(world, player, &items, reason);
    }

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
    // The 7.2 client's reward display reads only the list, never `reward_id`.
    let granted = reward_id.filter(|_| retcode == Retcode::SUCC);

    AvatarFetterLevelRewardRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        fetter_level,
        reward_id: reward_id.map_or(0, |reward| reward.0),
        reward_id_list: granted.map(|reward| reward.0).into_iter().collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{Birthday, SetPlayerBirthdayReq};

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_info, by_id, obtain};
    use crate::basic::profile::{Profile, on_set_birthday};
    use crate::basic::testing::{
        AETHER, BIRTHDAY_FETTER, FETTER_EXP_7_2, FETTER_QUEST, FETTER_REWARD, Harness,
        LEVEL_2_FETTER, NAME_CARD_ITEM, NOW, OPEN_FETTER, OTHER_AVATAR, POINT_FETTER, POSE_FETTER,
        POSE_ITEM, PROMOTE_FETTER, QUEST_FETTER, UNFINISHED_FETTER,
    };
    use crate::event::emit_player;
    use crate::item::count;
    use crate::scene_progress::tests::{TEYVAT, WAYPOINT};
    use crate::scene_progress::unlock_point;
    use crate::team::facts::{FieldAvatars, WorldFacts};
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
    fn an_exp_add_that_moves_the_level_tells_the_watchers_once() {
        let (mut harness, avatar, guid) = with_avatar();

        add_exp(&mut harness.world, avatar, 999);
        add_exp(&mut harness.world, avatar, 1 + 1550 + 10);
        harness.settle();

        let level_ups: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|kind| matches!(kind, PlayerEventKind::FetterLevelUp { .. }))
            .collect();
        assert_eq!(
            level_ups,
            [PlayerEventKind::FetterLevelUp { guid, level: 3 }]
        );
    }

    #[test]
    fn only_avatars_at_the_top_friendship_level_count_as_maxed() {
        let (mut harness, avatar, _) = with_avatar();
        let player = harness.player;
        let to_ten: u32 = FETTER_EXP_7_2[..9].iter().sum();

        add_exp(&mut harness.world, avatar, to_ten - 1);
        assert_eq!(max_level_count(&harness.world, player), 0);

        add_exp(&mut harness.world, avatar, 1);
        assert_eq!(max_level_count(&harness.world, player), 1);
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
                (QUEST_FETTER, FetterState::NotOpen as u32, vec![]),
                (POINT_FETTER, FetterState::NotOpen as u32, vec![]),
                (PROMOTE_FETTER, FetterState::NotOpen as u32, vec![]),
                (POSE_FETTER, FetterState::NotOpen as u32, vec![]),
                (BIRTHDAY_FETTER, FetterState::NotOpen as u32, vec![]),
            ]
        );
    }

    /// `with_avatar` after a login, so the shown entries are the burst's.
    fn shown_avatar() -> (Harness, Entity, Guid) {
        let (mut harness, avatar, guid) = with_avatar();
        harness.login();
        harness.sent();

        (harness, avatar, guid)
    }

    type Entries = Vec<(u32, u32, Vec<u32>)>;

    /// The fetter notifies sent: per notify, each guid's entry states.
    fn fetter_notifies(harness: &mut Harness) -> Vec<Vec<(u64, Entries)>> {
        let mut notifies = Vec::new();
        for packet in harness.sent() {
            let Ok(notify) = AvatarFetterDataNotify::try_from(packet) else {
                continue;
            };
            let infos = notify
                .fetter_info_map
                .iter()
                .map(|(guid, info)| (*guid, states(info)))
                .collect();
            notifies.push(infos);
        }

        notifies
    }

    fn state_of(entries: &Entries, fetter_id: u32) -> u32 {
        let entry = entries.iter().find(|(id, ..)| *id == fetter_id).unwrap();
        entry.1
    }

    #[test]
    fn setting_the_birthday_on_the_day_opens_the_birthday_entry() {
        let (mut harness, _, guid) = shown_avatar();
        let ctx = harness.ctx();
        let birthday = |month, day| SetPlayerBirthdayReq {
            birthday: Some(Birthday { month, day, ..Birthday::default() }),
            ..SetPlayerBirthdayReq::default()
        };

        on_set_birthday(&mut harness.world, &ctx, birthday(11, 18));

        let notifies = fetter_notifies(&mut harness);
        let [(sent_guid, entries)] = notifies[0].as_slice() else {
            panic!("one avatar per notify: {notifies:?}");
        };

        assert_eq!(*sent_guid, guid.0);
        assert_eq!(
            state_of(entries, BIRTHDAY_FETTER),
            FetterState::Finish as u32
        );
    }

    #[test]
    fn a_finished_quest_refreshes_only_the_avatars_whose_entries_name_it() {
        let (mut harness, _, guid) = shown_avatar();
        let player = harness.player;
        let quest = FetterFact::Quest(QuestId(FETTER_QUEST));

        refresh_related(&mut harness.world, player, quest);
        assert!(fetter_notifies(&mut harness).is_empty());

        harness.finish_quest(FETTER_QUEST);
        let other = FetterFact::Quest(QuestId(FETTER_QUEST + 1));
        refresh_related(&mut harness.world, player, other);
        assert!(fetter_notifies(&mut harness).is_empty());

        refresh_related(&mut harness.world, player, quest);
        let notifies = fetter_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        let [(sent_guid, entries)] = notifies[0].as_slice() else {
            panic!("one avatar per notify: {notifies:?}");
        };

        assert_eq!(*sent_guid, guid.0);
        let finished = state_of(entries, QUEST_FETTER);
        assert_eq!(finished, FetterState::Finish as u32);

        refresh_related(&mut harness.world, player, quest);
        assert!(fetter_notifies(&mut harness).is_empty());
    }

    #[test]
    fn a_promotion_refreshes_the_avatar_s_entries_and_a_level_up_only_when_one_moved() {
        let (mut harness, avatar, guid) = shown_avatar();
        let player = harness.player;
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 1, new_level: 2 };

        emit_player(&mut harness.world, player, level_up);
        harness.settle();
        assert!(fetter_notifies(&mut harness).is_empty());

        harness
            .world
            .get_mut::<AvatarCore>(avatar)
            .unwrap()
            .promote_level = 1;
        let promoted = PlayerEventKind::AvatarPromoted { guid, promote_level: 1 };
        emit_player(&mut harness.world, player, promoted);
        harness.settle();

        let notifies = fetter_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        let entries = &notifies[0][0].1;
        let opened = state_of(entries, PROMOTE_FETTER);
        assert_eq!(opened, FetterState::Finish as u32);
    }

    #[test]
    fn a_pose_item_unlocks_its_pose_and_finishes_its_entry_once() {
        let (mut harness, _, guid) = shown_avatar();
        let player = harness.player;
        let gain = [open_shen_types::ItemCount { item: POSE_ITEM, count: 1 }];
        let reason = ActionReasonType::GADGET_INTERACT.into();

        crate::item::grant(&mut harness.world, player, &gain, reason);

        let wardrobe = harness.world.get::<Wardrobe>(player).unwrap();
        assert!(
            wardrobe
                .photograph_poses
                .contains(&PhotographPoseId(POSE_FETTER))
        );
        assert_eq!(count(&harness.world, player, POSE_ITEM), 0);
        let notifies = fetter_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        let (sent_guid, entries) = &notifies[0][0];
        assert_eq!(*sent_guid, guid.0);
        assert_eq!(state_of(entries, POSE_FETTER), FetterState::Finish as u32);

        let pose = PhotographPoseId(POSE_FETTER);
        assert!(!unlock_photograph_pose(&mut harness.world, player, pose));
        assert!(fetter_notifies(&mut harness).is_empty());
    }

    #[test]
    fn unlocking_a_named_point_refreshes_its_entries() {
        let (mut harness, _, guid) = shown_avatar();
        let player = harness.player;

        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        harness.settle();

        let notifies = fetter_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        let (sent_guid, entries) = &notifies[0][0];
        assert_eq!(*sent_guid, guid.0);
        let unlocked = state_of(entries, POINT_FETTER);
        assert_eq!(unlocked, FetterState::Finish as u32);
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
    fn co_op_team_exp_reaches_only_the_players_own_field_avatars() {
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
        let traveler = by_id(&harness.world, player, AETHER).unwrap();
        let in_co_op = WorldFacts { players: 2, ..WorldFacts::default() };
        harness.world.entity_mut(player).insert(in_co_op);

        harness.world.insert_resource(FieldAvatars(vec![traveler]));
        add_team_exp(&mut harness.world, player, 1200);
        let fetter = harness.world.get::<AvatarFetter>(avatar).unwrap();
        assert_eq!((fetter.level, fetter.exp), (1, 0));

        harness.world.insert_resource(FieldAvatars(vec![avatar]));
        add_team_exp(&mut harness.world, player, 1200);
        let fetter = harness.world.get::<AvatarFetter>(avatar).unwrap();
        assert_eq!((fetter.level, fetter.exp), (2, 200));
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
            crate::avatar::TrialGrant::Quest { main: MainQuestId(306), quest: QuestId(30602) },
            crate::avatar::GrantMode::Force,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        harness.sent();
        let avatar = crate::avatar::by_guid_with_trials(&harness.world, player, trial).unwrap();
        harness.world.insert_resource(FieldAvatars(vec![avatar]));
        assert!(team_product_avatars(&harness.world, player).contains(&avatar));

        add_team_exp(&mut harness.world, player, 5000);

        assert!(harness.world.get::<AvatarFetter>(avatar).is_none());
        assert!(!add_exp(&mut harness.world, avatar, 5000));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_mirror_on_the_field_gains_no_fetter_exp() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        let kind = crate::avatar::mirror::SnapshotKind::ROGUE_ACTIVITY;
        let copy = crate::avatar::mirror::snapshot(&mut harness.world, player, guid, kind).unwrap();
        let mirror = harness.world.resource::<GuidIndex>().get(copy).unwrap();
        harness.world.insert_resource(FieldAvatars(vec![mirror]));
        assert!(team_product_avatars(&harness.world, player).contains(&mirror));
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
        let req = AvatarFetterLevelRewardReq { avatar_guid: guid.0, ..Default::default() };

        let rsp = on_avatar_fetter_level_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.fetter_level, rsp.reward_id), (10, FETTER_REWARD.0));
    }

    #[test]
    fn the_reward_list_names_the_reward_only_once_it_is_granted() {
        let (mut harness, avatar, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarFetterLevelRewardReq {
            avatar_guid: guid.0,
            fetter_level: 10,
            ..Default::default()
        };

        let refused = on_avatar_fetter_level_reward(&mut harness.world, &ctx, req.clone());
        harness.world.get_mut::<AvatarFetter>(avatar).unwrap().level = 10;
        let granted = on_avatar_fetter_level_reward(&mut harness.world, &ctx, req);

        assert!(refused.reward_id_list.is_empty());
        assert_eq!(granted.reward_id_list, [FETTER_REWARD.0]);
    }

    #[test]
    fn friendship_round_trips() {
        let (mut harness, avatar, _) = with_avatar();
        let fetter = AvatarFetter { level: 4, exp: 120, rewarded: [10].into() };
        harness.world.entity_mut(avatar).insert(fetter.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(restored.world.get::<AvatarFetter>(avatar), Some(&fetter));
    }
}
