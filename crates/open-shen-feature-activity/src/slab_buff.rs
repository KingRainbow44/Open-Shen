//! Official `ChannellerSlabActivity`'s buff schemes: wearing, energy, assists and ability groups.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_proto::game::{
    ChannelerSlabAssistInfo, ChannelerSlabBuffInfo, ChannelerSlabBuffSchemeInfo,
    ChannellerSlabAssistInfo, ChannellerSlabLoopDungeonChallengeInfoNotify,
    ChannellerSlabSaveAssistInfoReq, ChannellerSlabSaveAssistInfoRsp, ChannellerSlabTakeoffBuffReq,
    ChannellerSlabTakeoffBuffRsp, ChannellerSlabWearBuffReq, ChannellerSlabWearBuffRsp,
};
use open_shen_resources::{NewActivityType, QualityType, SlabTables};
use open_shen_types::{Retcode, Uid};
use tracing::debug;

use crate::assist::{AssistAsk, FetchFriendBriefs, FriendBrief};
use crate::dungeon_context::{ActivityDungeon, opening_of_type};
use crate::info::send_info;
use crate::proto::{ChannellerSlabDetailBin, SlabAssistBin};
use crate::record::{read_detail, write_detail};
use crate::slab_loop::loop_score;

const SINGLE_ENERGY_LIMIT: &str = "CONST_VALUE_CHANNELLER_SLAB_SINGLE_BUFF_ENERGY_LIMIT";
const MP_ENERGY_LIMIT: &str = "CONST_VALUE_CHANNELLER_SLAB_MP_BUFF_ENERGY_LIMIT";
/// Official keeps the purple buff to this slot and every other quality out of it.
const PURPLE_SLOT: u32 = 1;
const LAST_SLOT: u32 = 11;
/// Not official, which has no cap: a team's size, so a crafted list cannot fan out brief calls.
const MAX_ASSIST_FRIENDS: usize = 4;

/// Official `is_mp`: which of the two buff schemes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemeMode {
    Single,
    Mp,
}

impl SchemeMode {
    /// Official `isMpDungeonMode` of the loop dungeon picks the scheme.
    pub fn of_dungeon(multi_player: bool) -> Self {
        if multi_player { Self::Mp } else { Self::Single }
    }
}

fn slots(saved: &ChannellerSlabDetailBin, mode: SchemeMode) -> &BTreeMap<u32, u32> {
    match mode {
        SchemeMode::Single => &saved.single_slots,
        SchemeMode::Mp => &saved.mp_slots,
    }
}

fn slots_mut(saved: &mut ChannellerSlabDetailBin, mode: SchemeMode) -> &mut BTreeMap<u32, u32> {
    match mode {
        SchemeMode::Single => &mut saved.single_slots,
        SchemeMode::Mp => &mut saved.mp_slots,
    }
}

/// Official `getSelfBuffEnergy`: each formal avatar's band of its level.
pub(crate) fn self_energy(world: &World, player: Entity, mode: SchemeMode) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let mut energy = 0u32;
    for avatar_id in avatar::ids(world, player) {
        let entity = avatar::by_id(world, player, avatar_id);
        let level = entity.and_then(|entity| world.get::<AvatarCore>(entity));
        let Some(band) = level.and_then(|core| slab.buff_energy(core.level)) else {
            continue;
        };
        energy = energy.saturating_add(band_energy(band.single_energy, band.mp_energy, mode));
    }

    energy
}

fn band_energy(single: u32, mp: u32, mode: SchemeMode) -> u32 {
    match mode {
        SchemeMode::Single => single,
        SchemeMode::Mp => mp,
    }
}

/// Official `getAssistBuffEnergy`: the single band of each assist's saved level, in either mode.
fn assist_energy(slab: &SlabTables, saved: &ChannellerSlabDetailBin) -> u32 {
    let bands = saved
        .assists
        .iter()
        .filter_map(|assist| slab.buff_energy(assist.avatar_level));

    bands.fold(0, |total, band| total.saturating_add(band.single_energy))
}

/// Official `getTotalBuffEnergy`: own and assist energy, capped by the mode's const.
fn total_energy(
    world: &World,
    player: Entity,
    saved: &ChannellerSlabDetailBin,
    mode: SchemeMode,
) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let consts = &data.item().const_values;
    let limit = match mode {
        SchemeMode::Single => consts.u32(SINGLE_ENERGY_LIMIT),
        SchemeMode::Mp => consts.u32(MP_ENERGY_LIMIT),
    };
    let own = self_energy(world, player, mode);
    let total = own.saturating_add(assist_energy(&data.activity().slab, saved));

    total.min(limit.unwrap_or(0))
}

/// Official `getTotalBuffEnergyCost`.
fn worn_cost(slab: &SlabTables, slots: &BTreeMap<u32, u32>) -> u32 {
    let costs = slots.values().map(|buff_id| slab.buff_cost(*buff_id));

    costs.fold(0, u32::saturating_add)
}

/// Official `wearBuff` behind its handler's opening check.
pub(crate) fn on_wear(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabWearBuffReq,
) -> ChannellerSlabWearBuffRsp {
    let mode = if req.is_mp {
        SchemeMode::Mp
    } else {
        SchemeMode::Single
    };
    let worn = wear(world, ctx.player, mode, req.slot_id, req.buff_id);
    if let Err(retcode) = worn {
        debug!(
            "{} cannot wear slab buff {}: {retcode:?}",
            ctx.uid, req.buff_id
        );
    }

    ChannellerSlabWearBuffRsp {
        buff_id: req.buff_id,
        retcode: worn.err().unwrap_or(Retcode::SUCC).0,
        is_mp: req.is_mp,
        slot_id: req.slot_id,
        ..ChannellerSlabWearBuffRsp::default()
    }
}

/// Official `wearBuff`; every refusal is `FAIL` and the purple slot swaps without an energy check.
pub(crate) fn wear(
    world: &mut World,
    player: Entity,
    mode: SchemeMode,
    slot_id: u32,
    buff_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let buff = slab.buffs.get(buff_id).ok_or(Retcode::FAIL)?;
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    if saved.buff_ids.binary_search(&buff_id).is_err() {
        return Err(Retcode::FAIL);
    }
    let worn = slots(&saved, mode);
    if worn.values().any(|held| *held == buff_id) {
        return Err(Retcode::FAIL);
    }
    let purple = buff.quality == QualityType::Purple;
    if !(PURPLE_SLOT..=LAST_SLOT).contains(&slot_id) || purple != (slot_id == PURPLE_SLOT) {
        return Err(Retcode::FAIL);
    }
    let replacing = worn.contains_key(&slot_id);
    if replacing && slot_id != PURPLE_SLOT {
        return Err(Retcode::FAIL);
    }
    if !replacing {
        let cost = slab.buff_cost(buff_id);
        if cost == 0 {
            return Err(Retcode::FAIL);
        }
        let needed = cost.saturating_add(worn_cost(slab, worn));
        if total_energy(world, player, &saved, mode) < needed {
            return Err(Retcode::FAIL);
        }
    }

    slots_mut(&mut saved, mode).insert(slot_id, buff_id);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);

    Ok(())
}

/// Official `takeoffBuff` behind its handler's opening check.
pub(crate) fn on_takeoff(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabTakeoffBuffReq,
) -> ChannellerSlabTakeoffBuffRsp {
    let mode = if req.is_mp {
        SchemeMode::Mp
    } else {
        SchemeMode::Single
    };
    let taken = take_off(world, ctx.player, mode, req.slot_id, req.buff_id);
    if let Err(retcode) = taken {
        debug!(
            "{} cannot take off slab buff {}: {retcode:?}",
            ctx.uid, req.buff_id
        );
    }

    ChannellerSlabTakeoffBuffRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        is_mp: req.is_mp,
        buff_id: req.buff_id,
        slot_id: req.slot_id,
        ..ChannellerSlabTakeoffBuffRsp::default()
    }
}

/// Official `takeoffBuff`: the slot must hold that held buff.
pub(crate) fn take_off(
    world: &mut World,
    player: Entity,
    mode: SchemeMode,
    slot_id: u32,
    buff_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let held = saved.buff_ids.binary_search(&buff_id).is_ok();
    if !held || slots(&saved, mode).get(&slot_id) != Some(&buff_id) {
        return Err(Retcode::FAIL);
    }

    slots_mut(&mut saved, mode).remove(&slot_id);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);

    Ok(())
}

/// Official `doAdjustBuffScheme`: past the energy, the cheapest worn buffs go first.
fn adjust(world: &World, player: Entity, saved: &mut ChannellerSlabDetailBin, mode: SchemeMode) {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let cost = worn_cost(slab, slots(saved, mode));
    let energy = total_energy(world, player, saved, mode);
    if cost <= energy {
        return;
    }

    let mut worn: Vec<(u32, u32)> = slots(saved, mode)
        .iter()
        .map(|(&slot, &buff)| (slot, buff))
        .collect();
    worn.sort_by_key(|&(_, buff_id)| slab.buff_cost(buff_id));
    let over = cost - energy;
    let mut freed = 0u32;
    let slots = slots_mut(saved, mode);
    for (slot_id, buff_id) in worn {
        if freed >= over {
            break;
        }
        freed = freed.saturating_add(slab.buff_cost(buff_id));
        slots.remove(&slot_id);
    }
}

/// Official `fillSchemeBuffIdSet` of the opening slab; empty without one.
pub fn scheme_buffs(world: &World, player: Entity, mode: SchemeMode) -> Vec<u32> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let saved = opening.and_then(|(activity, _)| read_detail(world, player, activity));
    let worn: BTreeSet<u32> = saved.map_or_else(BTreeSet::new, |saved: ChannellerSlabDetailBin| {
        slots(&saved, mode).values().copied().collect()
    });

    worn.into_iter().collect()
}

/// Official `fillSchemeAbilityGroupVec`: each worn buff row's ability group, by slot.
pub fn scheme_ability_groups(world: &World, player: Entity, mode: SchemeMode) -> Vec<String> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let saved = opening.and_then(|(activity, _)| read_detail(world, player, activity));
    let Some(saved) = saved else {
        return Vec::new();
    };
    let saved: ChannellerSlabDetailBin = saved;
    let data = world.resource::<GameData>().0.clone();
    let buffs = &data.activity().slab.buffs;
    let rows = slots(&saved, mode)
        .values()
        .filter_map(|buff_id| buffs.get(*buff_id));

    rows.map(|row| row.ability_name.clone()).collect()
}

/// Official `LoopDungeonContext`'s scheme, on the loop dungeon's scene.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SlabLoopScheme {
    pub buffs: Vec<u32>,
    pub ability_groups: Vec<String>,
    /// Who got the groups; official adds them once per player and dungeon.
    pub granted: BTreeSet<Uid>,
}

/// Official `enterLoopDungeon`: the entering player's scheme of the dungeon's mode.
pub fn loop_scheme(world: &World, player: Entity, multi_player: bool) -> SlabLoopScheme {
    let mode = SchemeMode::of_dungeon(multi_player);

    SlabLoopScheme {
        buffs: scheme_buffs(world, player, mode),
        ability_groups: scheme_ability_groups(world, player, mode),
        granted: BTreeSet::new(),
    }
}

/// Official `onPostEnterSceneEvent` in a loop dungeon; the groups to add, the first time only.
pub fn on_loop_scene_entered(world: &mut World, player: Entity, scene: Entity) -> Vec<String> {
    if opening_of_type(world, player, NewActivityType::ChannelerSlab).is_none() {
        return Vec::new();
    }
    let Some(ActivityDungeon::SlabLoop {
        dungeon_index,
        difficulty,
        conditions,
    }) = world.get::<ActivityDungeon>(scene).cloned()
    else {
        return Vec::new();
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Vec::new();
    };
    let Some(mut scheme) = world.get_mut::<SlabLoopScheme>(scene) else {
        return Vec::new();
    };
    let groups = if scheme.granted.insert(uid) {
        scheme.ability_groups.clone()
    } else {
        Vec::new()
    };
    let buffs = scheme.buffs.clone();

    let data = world.resource::<GameData>().0.clone();
    let score = loop_score(
        &data.activity().slab,
        dungeon_index,
        difficulty,
        &conditions,
    );
    let notify = ChannellerSlabLoopDungeonChallengeInfoNotify {
        scheme_buff_id_list: buffs,
        condition_id_list: conditions,
        dungeon_index,
        difficulty_id: difficulty,
        challenge_score: score,
        ..ChannellerSlabLoopDungeonChallengeInfoNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    groups
}

/// Official `toClient`'s buff part.
pub(crate) fn buff_info(
    world: &World,
    player: Entity,
    saved: &ChannellerSlabDetailBin,
) -> ChannelerSlabBuffInfo {
    let scheme = |mode| ChannelerSlabBuffSchemeInfo {
        slot_map: slots(saved, mode).clone().into_iter().collect(),
        total_energy: total_energy(world, player, saved, mode),
        self_energy: self_energy(world, player, mode),
        ..ChannelerSlabBuffSchemeInfo::default()
    };
    let assists = saved.assists.iter().map(|assist| ChannelerSlabAssistInfo {
        uid: assist.uid,
        avatar_id: assist.avatar_id,
        avatar_level: assist.avatar_level,
        ..ChannelerSlabAssistInfo::default()
    });

    ChannelerSlabBuffInfo {
        single_buff_scheme_info: Some(scheme(SchemeMode::Single)),
        mp_buff_scheme_info: Some(scheme(SchemeMode::Mp)),
        buff_id_list: saved.buff_ids.clone(),
        assist_info_list: assists.collect(),
        ..ChannelerSlabBuffInfo::default()
    }
}

/// Official `saveAssistInfo`; the friends' briefs come from multi, so the reply waits on them.
pub(crate) fn on_save_assist(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabSaveAssistInfoReq,
) {
    let infos = req.assist_info_list;
    if opening_of_type(world, ctx.player, NewActivityType::ChannelerSlab).is_none() {
        let rsp = save_assist_rsp(infos, Retcode::ACTIVITY_CLOSE);
        world.resource_mut::<Outbox>().respond(ctx, rsp);
        return;
    }
    let uids: BTreeSet<Uid> = infos.iter().map(|info| Uid(info.uid)).collect();
    if uids.len() > MAX_ASSIST_FRIENDS {
        let rsp = save_assist_rsp(infos, Retcode::FAIL);
        world.resource_mut::<Outbox>().respond(ctx, rsp);
        return;
    }

    let fetch = FetchFriendBriefs {
        ctx: *ctx,
        uids: uids.into_iter().collect(),
        ask: AssistAsk::SlabSave(infos),
    };
    request(world, fetch);
}

fn save_assist_rsp(
    assist_info_list: Vec<ChannellerSlabAssistInfo>,
    retcode: Retcode,
) -> ChannellerSlabSaveAssistInfoRsp {
    ChannellerSlabSaveAssistInfoRsp {
        assist_info_list,
        retcode: retcode.0,
        ..ChannellerSlabSaveAssistInfoRsp::default()
    }
}

/// The save once the briefs are in; the reply echoes the request's list.
pub(crate) fn save_assist_briefed(
    world: &mut World,
    ctx: &HandlerCtx,
    infos: Vec<ChannellerSlabAssistInfo>,
    briefs: Result<Vec<FriendBrief>, Retcode>,
) {
    let saved = briefs.and_then(|briefs| save_assists(world, ctx.player, &infos, &briefs));
    if let Err(retcode) = saved {
        debug!("{} cannot save slab assists: {retcode:?}", ctx.uid);
    }

    let rsp = save_assist_rsp(infos, saved.err().unwrap_or(Retcode::SUCC));
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// Official `saveAssistInfo`: each a friend's shown avatar, named once; the schemes then refit.
fn save_assists(
    world: &mut World,
    player: Entity,
    infos: &[ChannellerSlabAssistInfo],
    briefs: &[FriendBrief],
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut assists = Vec::with_capacity(infos.len());
    let mut named = BTreeSet::new();
    for info in infos {
        let brief = briefs.iter().find(|brief| brief.uid.0 == info.uid);
        let shown = brief.and_then(|brief| brief.shown(info.avatar_id));
        let shown = shown.ok_or(Retcode::FAIL)?;
        if !named.insert((info.uid, info.avatar_id)) {
            return Err(Retcode::FAIL);
        }
        assists.push(SlabAssistBin {
            uid: info.uid,
            avatar_id: info.avatar_id,
            avatar_level: shown.level,
            ..SlabAssistBin::default()
        });
    }

    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    saved.assists = assists;
    adjust(world, player, &mut saved, SchemeMode::Mp);
    adjust(world, player, &mut saved, SchemeMode::Single);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);

    Ok(())
}

/// Official `onObtainAvatarEvent` and `onAvatarLevelUpEvent`: the energy shown moved.
pub(crate) fn on_avatars_changed(world: &mut World, player: Entity) {
    if let Some((activity, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) {
        send_info(world, player, activity);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;

    use open_shen_player_core::event::{PlayerEventKind, emit_player};

    use super::*;
    use crate::assist::{ShownAvatar, on_friend_briefs};
    use crate::ids::ActivityId;
    use crate::testing::*;

    fn saved(harness: &Harness) -> ChannellerSlabDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(SLAB));
        detail.unwrap_or_default()
    }

    /// `SLAB` open, holding every test buff, with the expedition avatars at `levels`.
    fn holding(levels: &[u32]) -> Harness {
        let mut harness = Harness::open(SLAB);
        for (avatar_id, level) in EXPEDITION_AVATARS.into_iter().zip(levels) {
            harness.obtain_avatar(avatar_id, *level);
        }
        let player = harness.player;
        let detail = ChannellerSlabDetailBin {
            buff_ids: vec![
                SLAB_BUFF,
                SLAB_PURPLE_BUFF,
                SLAB_BLUE_BUFF,
                SLAB_GREEN_BUFF,
                SLAB_GREEN_BUFF_TWO,
            ],
            ..ChannellerSlabDetailBin::default()
        };
        write_detail(&mut harness.world, player, ActivityId(SLAB), &detail);
        harness
    }

    fn wear_in(harness: &mut Harness, mode: SchemeMode, slot: u32, buff: u32) -> i32 {
        let req = ChannellerSlabWearBuffReq {
            buff_id: buff,
            is_mp: mode == SchemeMode::Mp,
            slot_id: slot,
            ..ChannellerSlabWearBuffReq::default()
        };
        let rsp: ChannellerSlabWearBuffRsp = harness.request(req.into());
        assert_eq!((rsp.buff_id, rsp.slot_id), (buff, slot));
        rsp.retcode
    }

    fn take_off_in(harness: &mut Harness, mode: SchemeMode, slot: u32, buff: u32) -> i32 {
        let req = ChannellerSlabTakeoffBuffReq {
            buff_id: buff,
            is_mp: mode == SchemeMode::Mp,
            slot_id: slot,
            ..ChannellerSlabTakeoffBuffReq::default()
        };
        let rsp: ChannellerSlabTakeoffBuffRsp = harness.request(req.into());
        rsp.retcode
    }

    fn last_buff_info(harness: &mut Harness) -> ChannelerSlabBuffInfo {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let mut newest_first = infos.into_iter().rev();

        let info = newest_first.find_map(|notify| match notify.activity_info?.detail? {
            Detail::ChannelerSlabInfo(detail) => detail.buff_info,
            _ => None,
        });
        info.expect("a slab info")
    }

    fn brief(uid: u32, avatars: &[(u32, u32)]) -> FriendBrief {
        let shown = avatars.iter().map(|&(avatar_id, level)| ShownAvatar {
            avatar_id,
            level,
            costume_id: 0,
        });
        FriendBrief {
            uid: Uid(uid),
            nickname: format!("friend {uid}"),
            avatars: shown.collect(),
        }
    }

    fn save(harness: &mut Harness, assists: &[(u32, u32)], briefs: Vec<FriendBrief>) -> i32 {
        let infos = assists
            .iter()
            .map(|&(uid, avatar_id)| ChannellerSlabAssistInfo {
                uid,
                avatar_id,
                ..ChannellerSlabAssistInfo::default()
            });
        let req = ChannellerSlabSaveAssistInfoReq {
            assist_info_list: infos.collect(),
            ..ChannellerSlabSaveAssistInfoReq::default()
        };
        harness.deliver(req.into());
        let fetch = harness.world.resource_mut::<Caught>().friend_briefs.pop();
        on_friend_briefs(
            &mut harness.world,
            fetch.expect("a brief fetch"),
            Ok(briefs),
        );
        harness.settle();
        let rsp = harness.sent_of::<ChannellerSlabSaveAssistInfoRsp>();
        rsp.last().expect("the save's reply").retcode
    }

    #[test]
    fn self_energy_sums_each_avatars_level_band_in_either_mode() {
        let harness = holding(&[20, 40, 90]);
        let player = harness.player;

        assert_eq!(self_energy(&harness.world, player, SchemeMode::Single), 180);
        assert_eq!(self_energy(&harness.world, player, SchemeMode::Mp), 210);
    }

    #[test]
    fn wearing_takes_the_energy_and_the_purple_buff_keeps_slot_one() {
        let mut harness = holding(&[90, 90, 90]);
        let fail = Retcode::FAIL.0;

        let purple = wear_in(&mut harness, SchemeMode::Single, 1, SLAB_BUFF);
        let blue = wear_in(&mut harness, SchemeMode::Single, 2, SLAB_BLUE_BUFF);
        let purple_elsewhere = wear_in(&mut harness, SchemeMode::Single, 3, SLAB_PURPLE_BUFF);
        let blue_in_one = wear_in(&mut harness, SchemeMode::Mp, 1, SLAB_BLUE_BUFF);
        let swapped = wear_in(&mut harness, SchemeMode::Single, 1, SLAB_PURPLE_BUFF);

        assert_eq!([purple, blue, swapped], [0, 0, 0]);
        assert_eq!([purple_elsewhere, blue_in_one], [fail, fail]);
        let worn = saved(&harness).single_slots;
        assert_eq!(
            worn,
            BTreeMap::from([(1, SLAB_PURPLE_BUFF), (2, SLAB_BLUE_BUFF)])
        );
        assert!(saved(&harness).mp_slots.is_empty());
        let info = last_buff_info(&mut harness);
        let single = info.single_buff_scheme_info.unwrap();
        assert_eq!((single.total_energy, single.self_energy), (300, 300));
        assert_eq!(single.slot_map.len(), 2);
    }

    #[test]
    fn a_wear_is_refused_past_the_energy_or_for_a_buff_not_held_or_worn() {
        let mut harness = holding(&[20, 20, 20]);
        let fail = Retcode::FAIL.0;

        let green = wear_in(&mut harness, SchemeMode::Single, 2, SLAB_GREEN_BUFF);
        let again = wear_in(&mut harness, SchemeMode::Single, 3, SLAB_GREEN_BUFF);
        let past_energy = wear_in(&mut harness, SchemeMode::Single, 3, SLAB_BLUE_BUFF);
        let taken_slot = wear_in(&mut harness, SchemeMode::Mp, 2, SLAB_GREEN_BUFF);
        let busy_slot = wear_in(&mut harness, SchemeMode::Mp, 2, SLAB_BLUE_BUFF);
        let no_row = wear_in(&mut harness, SchemeMode::Single, 4, 404);
        let slot_twelve = wear_in(&mut harness, SchemeMode::Single, 12, SLAB_BLUE_BUFF);
        let mut closed = Harness::new();
        let no_slab = wear_in(&mut closed, SchemeMode::Single, 2, SLAB_GREEN_BUFF);

        assert_eq!([green, taken_slot], [0, 0]);
        assert_eq!(
            [again, past_energy, busy_slot, no_row, slot_twelve],
            [fail; 5]
        );
        assert_eq!(no_slab, Retcode::ACTIVITY_CLOSE.0);
    }

    #[test]
    fn taking_off_needs_the_slot_to_hold_that_buff() {
        let mut harness = holding(&[90]);
        wear_in(&mut harness, SchemeMode::Mp, 2, SLAB_GREEN_BUFF);

        let wrong = take_off_in(&mut harness, SchemeMode::Mp, 2, SLAB_BLUE_BUFF);
        let other_mode = take_off_in(&mut harness, SchemeMode::Single, 2, SLAB_GREEN_BUFF);
        let taken = take_off_in(&mut harness, SchemeMode::Mp, 2, SLAB_GREEN_BUFF);

        assert_eq!(
            [wrong, other_mode, taken],
            [Retcode::FAIL.0, Retcode::FAIL.0, 0]
        );
        assert!(saved(&harness).mp_slots.is_empty());
    }

    #[test]
    fn the_total_energy_adds_the_assists_single_band_and_caps_at_the_const() {
        let mut harness = holding(&[90]);
        let assist = brief(20002, &[(10000002, 90), (10000003, 20)]);

        let saved_once = save(
            &mut harness,
            &[(20002, 10000002), (20002, 10000003)],
            vec![assist],
        );

        assert_eq!(saved_once, 0);
        let info = buff_info(&harness.world, harness.player, &saved(&harness));
        let single = info.single_buff_scheme_info.unwrap();
        assert_eq!((single.self_energy, single.total_energy), (100, 230));
        let mp = info.mp_buff_scheme_info.unwrap();
        assert_eq!(
            (mp.self_energy, mp.total_energy),
            (110, SLAB_MP_ENERGY_LIMIT)
        );
        let levels: Vec<u32> = info
            .assist_info_list
            .iter()
            .map(|info| info.avatar_level)
            .collect();
        assert_eq!(levels, [90, 20]);
    }

    #[test]
    fn a_save_naming_more_friends_than_a_team_fails_without_a_fetch() {
        let mut harness = holding(&[90]);
        let infos = (20002..20007).map(|uid| ChannellerSlabAssistInfo {
            uid,
            avatar_id: 10000002,
            ..ChannellerSlabAssistInfo::default()
        });
        let req = ChannellerSlabSaveAssistInfoReq {
            assist_info_list: infos.collect(),
            ..ChannellerSlabSaveAssistInfoReq::default()
        };

        harness.deliver(req.into());

        assert!(harness.caught().friend_briefs.is_empty());
        let rsp = harness.sent_of::<ChannellerSlabSaveAssistInfoRsp>();
        assert_eq!(rsp.last().map(|rsp| rsp.retcode), Some(Retcode::FAIL.0));
    }

    #[test]
    fn an_assist_needs_a_friends_shown_avatar_named_once() {
        let mut harness = holding(&[90]);
        let fail = Retcode::FAIL.0;
        let friend = || vec![brief(20002, &[(10000002, 90)])];

        let not_shown = save(&mut harness, &[(20002, 10000005)], friend());
        let no_friend = save(&mut harness, &[(20003, 10000002)], friend());
        let twice = save(
            &mut harness,
            &[(20002, 10000002), (20002, 10000002)],
            friend(),
        );

        assert_eq!([not_shown, no_friend, twice], [fail; 3]);
        assert!(saved(&harness).assists.is_empty());
    }

    #[test]
    fn fewer_assists_take_off_the_cheapest_buffs_past_the_energy() {
        let mut harness = holding(&[40]);
        let assist = vec![brief(20002, &[(10000002, 90)])];
        save(&mut harness, &[(20002, 10000002)], assist);
        let green = wear_in(&mut harness, SchemeMode::Single, 2, SLAB_GREEN_BUFF);
        let green_two = wear_in(&mut harness, SchemeMode::Single, 3, SLAB_GREEN_BUFF_TWO);

        let emptied = save(&mut harness, &[], Vec::new());

        assert_eq!([green, green_two, emptied], [0, 0, 0]);
        let worn = saved(&harness).single_slots;
        assert_eq!(worn, BTreeMap::from([(3, SLAB_GREEN_BUFF_TWO)]));
    }

    #[test]
    fn the_scheme_lists_its_worn_buffs_and_their_ability_groups() {
        let mut harness = holding(&[90, 90]);
        wear_in(&mut harness, SchemeMode::Mp, 1, SLAB_BUFF);
        wear_in(&mut harness, SchemeMode::Mp, 2, SLAB_GREEN_BUFF);
        let player = harness.player;

        let buffs = scheme_buffs(&harness.world, player, SchemeMode::Mp);
        let groups = scheme_ability_groups(&harness.world, player, SchemeMode::Mp);
        let single = scheme_buffs(&harness.world, player, SchemeMode::Single);

        assert_eq!(buffs, [SLAB_BUFF, SLAB_GREEN_BUFF]);
        assert_eq!(groups, [SLAB_BUFF_ABILITY, SLAB_GREEN_BUFF_ABILITY]);
        assert!(single.is_empty());
    }

    #[test]
    fn a_loop_dungeon_takes_the_scheme_of_its_mode() {
        let mut harness = holding(&[90, 90]);
        wear_in(&mut harness, SchemeMode::Mp, 1, SLAB_BUFF);
        wear_in(&mut harness, SchemeMode::Single, 2, SLAB_GREEN_BUFF);
        let player = harness.player;

        let co_op = loop_scheme(&harness.world, player, true);
        let alone = loop_scheme(&harness.world, player, false);

        assert_eq!(
            (co_op.buffs, co_op.ability_groups),
            (vec![SLAB_BUFF], vec![SLAB_BUFF_ABILITY.to_owned()])
        );
        assert_eq!(alone.buffs, [SLAB_GREEN_BUFF]);
    }

    #[test]
    fn entering_the_loop_scene_grants_the_groups_once_and_always_tells_the_scheme() {
        let mut harness = holding(&[90]);
        let scene = harness.world.spawn((
            ActivityDungeon::SlabLoop {
                dungeon_index: LOOP_INDEX,
                difficulty: NORMAL,
                conditions: vec![SLAB_LIMIT, SLAB_CONFIG_A],
            },
            SlabLoopScheme {
                buffs: vec![SLAB_BUFF],
                ability_groups: vec![SLAB_BUFF_ABILITY.to_owned()],
                granted: BTreeSet::new(),
            },
        ));
        let scene = scene.id();
        let player = harness.player;
        harness.sent();

        let first = on_loop_scene_entered(&mut harness.world, player, scene);
        let again = on_loop_scene_entered(&mut harness.world, player, scene);

        assert_eq!(first, [SLAB_BUFF_ABILITY]);
        assert!(again.is_empty());
        let told = harness.sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>();
        assert_eq!(told.len(), 2);
        assert_eq!(told[0].scheme_buff_id_list, [SLAB_BUFF]);
        assert_eq!(
            (told[0].dungeon_index, told[0].challenge_score),
            (LOOP_INDEX, 1238)
        );
    }

    #[test]
    fn an_avatar_level_up_resends_the_energy() {
        let mut harness = holding(&[20]);
        let player = harness.player;
        let before = self_energy(&harness.world, player, SchemeMode::Single);
        harness.sent();

        let avatar = avatar::by_id(&harness.world, player, EXPEDITION_AVATARS[0]).unwrap();
        harness.world.get_mut::<AvatarCore>(avatar).unwrap().level = 90;
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let kind = PlayerEventKind::AvatarLevelUp {
            guid,
            old_level: 20,
            new_level: 90,
        };
        emit_player(&mut harness.world, player, kind);
        harness.settle();

        let after = self_energy(&harness.world, player, SchemeMode::Single);
        assert!(after > before, "{before} -> {after}");
        assert!(!harness.sent_of::<ActivityInfoNotify>().is_empty());
    }
}
