//! Home blueprints: layouts saved in slots and shared by code through multi's index.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    HomeBlueprintInfoNotify, HomeBlueprintSearchInfo, HomeBlueprintSlotInfo,
    HomeCreateBlueprintReq, HomeCreateBlueprintRsp, HomeDeleteBlueprintReq, HomeDeleteBlueprintRsp,
    HomeGetBlueprintSlotInfoReq, HomeGetBlueprintSlotInfoRsp, HomePreviewBlueprintReq,
    HomePreviewBlueprintRsp, HomeSaveBlueprintToSlotReq, HomeSaveBlueprintToSlotRsp,
    HomeSceneArrangementInfo, HomeSearchBlueprintReq, HomeSearchBlueprintRsp,
    HomeSetBlueprintFriendOptionReq, HomeSetBlueprintFriendOptionRsp,
    HomeSetBlueprintSlotOptionReq, HomeSetBlueprintSlotOptionRsp, PlayerApplyCreateBlueprintNotify,
    PlayerApplyCreateBlueprintResultNotify, PlayerApplyCreateBlueprintResultReq,
    PlayerApplyCreateBlueprintResultRsp, Retcode,
};
use open_shen_protobuf::Message;
use open_shen_types::{ItemId, SceneId, Uid};
use tracing::warn;

use crate::now_secs;
use crate::unlock::HomeModuleId;

/// Official `checkBlueprintArrangementInfo` refuses these special furniture types.
const NPC: &str = "NPC";
const PAIMON: &str = "Paimon";

/// The 7.2 create page stops waiting on its own after this long.
const APPLY_WAIT: Duration = Duration::from_secs(10);

/// Which slot each blueprint request reads is server data (079 "Home blueprint cooldown slots").
const CD_LIMIT: &str = "CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlueprintSlotId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Blueprints {
    /// Filled slots only; the empty ones are the rest of the slot table.
    pub slots: BTreeMap<BlueprintSlotId, BlueprintSlot>,
    pub friend_copy: FriendCopyOption,
}

/// Official `is_allow_friend_copy_`, off by default; 3.4 has no owner confirmation, 7.2 does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FriendCopyOption {
    pub allow_copy: bool,
    pub owner_confirms: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlueprintSlot {
    pub share_code: String,
    pub placement: Placement,
    pub created_secs: u32,
    pub copy: CopyOption,
    pub origin: SlotOrigin,
}

/// A saved slot keeps the author's code, so only the author's own deletes reach multi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlotOrigin {
    #[default]
    Published,
    SavedFromOther,
}

impl SlotOrigin {
    pub fn from_saved(saved: bool) -> Self {
        if saved {
            Self::SavedFromOther
        } else {
            Self::Published
        }
    }
}

/// Where a layout goes: the realm, its scene, and the exterior block, 0 for a room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub block: u32,
}

/// A new slot allows copies, as official.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopyOption {
    #[default]
    Allowed,
    Denied,
}

impl CopyOption {
    pub fn from_allowed(allowed: bool) -> Self {
        if allowed { Self::Allowed } else { Self::Denied }
    }

    pub fn allowed(self) -> bool {
        self == Self::Allowed
    }
}

/// The game executes it through multi's share code index and answers with `on_blueprint_reply`.
#[derive(Clone, Debug)]
pub struct BlueprintCall {
    pub uid: Uid,
    pub ctx: HandlerCtx,
    pub request: BlueprintRequest,
}

impl Intent for BlueprintCall {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintRequest {
    /// `arrangement` is the client's `HomeSceneArrangementInfo` in base encoding.
    Publish {
        slot: BlueprintSlotId,
        placement: Placement,
        arrangement: Vec<u8>,
    },
    Lookup {
        share_code: String,
        purpose: LookupPurpose,
    },
    SetCopy {
        slot: BlueprintSlotId,
        share_code: String,
        copy: CopyOption,
    },
    Delete {
        slot: BlueprintSlotId,
        share_code: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupPurpose {
    Search,
    Preview,
    Save { slot: BlueprintSlotId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintReply {
    Published { share_code: String },
    Found(Found),
    Done,
}

/// A published layout as the index answers a lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub owner: Uid,
    pub placement: Placement,
    pub copy: CopyOption,
    pub arrangement: Vec<u8>,
}

/// What a preview checks that only the home world knows; the game's seam reads it from 052.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewHome {
    pub editing: bool,
    /// The scene the requester stands in.
    pub scene: SceneId,
    pub module: Option<HomeModuleId>,
    /// The current realm's unlocked exterior blocks.
    pub exterior_unlocked: BTreeSet<u32>,
}

/// What a create reads off the home itself; the game's seam fills it from 052's root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateHome {
    pub module: Option<HomeModuleId>,
    pub room: SceneId,
}

/// Runtime only, in a home world: the owner's friend option, there while the owner is away.
#[derive(Resource, Clone, Copy, Debug, Default)]
struct HomeFriendCopy(FriendCopyOption);

/// The game reaches an owner outside its home on this server, which the home cannot.
#[derive(Clone, Debug)]
pub struct AwayOwnerCall {
    pub owner: Uid,
    pub requester: Uid,
    /// To the owner's world; `owner_unreachable` when no world here holds the owner.
    pub ask: PlayerApplyCreateBlueprintNotify,
}

impl Intent for AwayOwnerCall {}

/// Runtime only: slots a create or a save waits on multi for, which nothing else may take.
#[derive(Component, Default)]
struct HeldSlots(BTreeSet<BlueprintSlotId>);

/// Whose word a create waits on before it publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Approval {
    Direct,
    AskOwner(Uid),
}

/// Runtime only, on the requester: a create in another player's realm waiting on its owner.
#[derive(Component)]
struct WaitingApply {
    owner: Uid,
    ctx: HandlerCtx,
    slot: BlueprintSlotId,
    publish: BlueprintRequest,
    timer: TimerId,
}

/// The blueprint requests official holds back for a while after one goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cooldown {
    Create,
    SetOption,
    Search,
    Preview,
}

impl Cooldown {
    const fn refusal(self) -> Retcode {
        match self {
            Self::Create => Retcode::HOME_BLUEPRINT_CREATE_CD,
            Self::SetOption => Retcode::HOME_BLUEPRINT_SET_OPTION_CD,
            Self::Search => Retcode::HOME_BLUEPRINT_SEARCH_CD,
            Self::Preview => Retcode::HOME_BLUEPRINT_PREVIEW_CD,
        }
    }
}

/// Runtime only, official `last_*_blueprint_time_`: the second each request last went on.
#[derive(Component, Default)]
struct LastGoneOn(BTreeMap<Cooldown, u32>);

/// Runtime only: the last code a search found, which a preview may then name.
#[derive(Component)]
struct LastSearch {
    share_code: String,
    placement: Placement,
}

pub fn blueprints(world: &World, player: Entity) -> Blueprints {
    world.get::<Blueprints>(player).cloned().unwrap_or_default()
}

fn blueprints_mut(world: &mut World, player: Entity) -> Mut<'_, Blueprints> {
    crate::part_mut(world, player)
}

fn is_held(world: &World, player: Entity, slot: BlueprintSlotId) -> bool {
    world
        .get::<HeldSlots>(player)
        .is_some_and(|held| held.0.contains(&slot))
}

fn hold(world: &mut World, player: Entity, slot: BlueprintSlotId) {
    if let Some(mut held) = world.get_mut::<HeldSlots>(player) {
        held.0.insert(slot);
        return;
    }
    world
        .entity_mut(player)
        .insert(HeldSlots(BTreeSet::from([slot])));
}

fn release(world: &mut World, player: Entity, slot: BlueprintSlotId) {
    if let Some(mut held) = world.get_mut::<HeldSlots>(player) {
        held.0.remove(&slot);
    }
}

/// Official `getCurHomeWorldAndHome`: any home world, a friend's included.
fn in_a_home(world: &World) -> Result<Uid, Retcode> {
    let owner = world.get_resource::<WorldOwner>();
    let home = owner.filter(|owner| owner.kind == WorldKind::Home);
    home.map(|owner| owner.uid)
        .ok_or(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD)
}

fn in_own_home(world: &World, uid: Uid) -> Result<(), Retcode> {
    if in_a_home(world)? != uid {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    Ok(())
}

fn in_slot_table(world: &World, slot: BlueprintSlotId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    data.home().blueprint_slots.get(slot.0).is_some()
}

/// Ten ASCII digits that fit a `u32`; keep in sync with multi's `ShareCode::parse`.
fn is_share_code(text: &str) -> bool {
    text.len() == 10
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u32>().is_ok()
}

fn slot_info(slot: BlueprintSlotId, filled: Option<&BlueprintSlot>) -> HomeBlueprintSlotInfo {
    let Some(filled) = filled else {
        return HomeBlueprintSlotInfo {
            slot_id: slot.0,
            ..HomeBlueprintSlotInfo::default()
        };
    };
    HomeBlueprintSlotInfo {
        slot_id: slot.0,
        share_code: filled.share_code.clone(),
        module_id: filled.placement.module.0,
        scene_id: filled.placement.scene.0,
        block_id: filled.placement.block,
        create_time: filled.created_secs,
        is_allow_copy: filled.copy.allowed(),
        ..HomeBlueprintSlotInfo::default()
    }
}

/// Official `now < last + cd`, in whole seconds.
fn off_cooldown(world: &World, player: Entity, cooldown: Cooldown) -> Result<(), Retcode> {
    let last = world.get::<LastGoneOn>(player);
    let Some(&last) = last.and_then(|last| last.0.get(&cooldown)) else {
        return Ok(());
    };

    if now_secs(world) < last.saturating_add(cooldown_secs(world)) {
        return Err(cooldown.refusal());
    }

    Ok(())
}

/// The smallest slot, never longer than the one official reads, until 079 names each request's.
fn cooldown_secs(world: &World) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let slots = data.item().const_values.get(CD_LIMIT).unwrap_or_default();

    slots
        .iter()
        .filter_map(|slot| slot.parse().ok())
        .min()
        .unwrap_or(0)
}

/// Official stamps a request only once it goes on, so a refusal never restarts the wait.
fn start_cooldown(world: &mut World, player: Entity, cooldown: Cooldown) {
    let now = now_secs(world);
    let mut entity = world.entity_mut(player);
    let mut last = entity.entry::<LastGoneOn>().or_default().into_mut();
    last.0.insert(cooldown, now);
}

/// Official stamps the create cooldown as the layout goes to multi, so a waiting apply sets none.
fn publish_create(world: &mut World, ctx: &HandlerCtx, publish: BlueprintRequest) {
    start_cooldown(world, ctx.player, Cooldown::Create);
    ask(world, ctx, publish);
}

fn ask(world: &mut World, ctx: &HandlerCtx, request: BlueprintRequest) {
    let call = BlueprintCall {
        uid: ctx.uid,
        ctx: *ctx,
        request,
    };
    open_shen_ecs::prelude::request(world, call);
}

fn respond<M: Command>(world: &mut World, ctx: &HandlerCtx, message: M) {
    world.resource_mut::<Outbox>().respond(ctx, message);
}

/// Official `fillBlueprintSlotInfo` over every row of the slot table.
pub(crate) fn on_slot_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeGetBlueprintSlotInfoReq,
) -> HomeGetBlueprintSlotInfoRsp {
    if let Err(retcode) = in_a_home(world) {
        return HomeGetBlueprintSlotInfoRsp {
            retcode: retcode.0,
            ..HomeGetBlueprintSlotInfoRsp::default()
        };
    }

    let data = world.resource::<GameData>().0.clone();
    let saved = blueprints(world, ctx.player);
    let slots = data.home().blueprint_slots.iter().map(|row| {
        let slot = BlueprintSlotId(row.slot_id);
        slot_info(slot, saved.slots.get(&slot))
    });

    HomeGetBlueprintSlotInfoRsp {
        slot_info_list: slots.collect(),
        ..HomeGetBlueprintSlotInfoRsp::default()
    }
}

/// `HomeCreateBlueprintReq`, which the game's seam registers with the home's own facts.
pub fn on_create(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeCreateBlueprintReq,
    home: &CreateHome,
) {
    let slot = BlueprintSlotId(req.slot_id);
    let layout = req.scene_arrangement_info.unwrap_or_default();
    match check_create(world, ctx, slot, &layout, home) {
        Ok((placement, approval)) => {
            hold(world, ctx.player, slot);
            let arrangement = layout.encode_to_vec();
            let publish = BlueprintRequest::Publish {
                slot,
                placement,
                arrangement,
            };
            match approval {
                Approval::Direct => publish_create(world, ctx, publish),
                Approval::AskOwner(owner) => {
                    let asked = Asked { owner, slot };
                    ask_owner(world, ctx, asked, publish);
                }
            }
        }
        Err(retcode) => {
            respond(world, ctx, create_refusal(retcode));
            // Not while an apply waits: the apply's own answer is still to come.
            if world.get::<WaitingApply>(ctx.player).is_none() {
                agreed_in_another_realm(world, ctx);
            }
        }
    }
}

/// Official `onHomeCreateBlueprintReq` then `handleCreateBlueprintReq`, in their order.
fn check_create(
    world: &World,
    ctx: &HandlerCtx,
    slot: BlueprintSlotId,
    layout: &HomeSceneArrangementInfo,
    home: &CreateHome,
) -> Result<(Placement, Approval), Retcode> {
    let approval = create_approval(world, ctx)?;
    off_cooldown(world, ctx.player, Cooldown::Create)?;

    let module = home.module.ok_or(Retcode::HOME_UNKOWN)?;
    let exterior = check_layout(world, module, home.room, layout)?;
    if !in_slot_table(world, slot) {
        return Err(Retcode::FAIL);
    }
    if blueprints(world, ctx.player).slots.contains_key(&slot) || is_held(world, ctx.player, slot) {
        return Err(Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE);
    }
    if world.get::<WaitingApply>(ctx.player).is_some() {
        return Err(Retcode::FAIL);
    }

    let block = match (exterior, layout.block_arrangement_info_list.as_slice()) {
        (false, _) => 0,
        (true, [only]) => only.block_id,
        (true, _) => return Err(Retcode::FAIL),
    };

    let placement = Placement {
        module,
        scene: SceneId(layout.scene_id),
        block,
    };

    Ok((placement, approval))
}

/// Official reads the friend option off the home, so the owner may be anywhere.
fn create_approval(world: &World, ctx: &HandlerCtx) -> Result<Approval, Retcode> {
    let owner = in_a_home(world)?;
    if owner == ctx.uid {
        return Ok(Approval::Direct);
    }
    match home_friend_copy(world) {
        FriendCopyOption {
            allow_copy: false, ..
        } => Err(Retcode::HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY),
        FriendCopyOption {
            owner_confirms: true,
            ..
        } => Ok(Approval::AskOwner(owner)),
        FriendCopyOption { .. } => Ok(Approval::Direct),
    }
}

/// The part of official `checkBlueprintArrangementInfo` this side can read; true for an exterior.
fn check_layout(
    world: &World,
    module: HomeModuleId,
    room: SceneId,
    layout: &HomeSceneArrangementInfo,
) -> Result<bool, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let scene = SceneId(layout.scene_id);
    let exterior = tables.modules.get(module.0).map(|row| row.world_scene_id);
    let is_exterior = exterior == Some(scene);
    if scene.0 == 0 || !is_exterior && scene != room {
        return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
    }

    let mut blocks = BTreeSet::new();
    for block in &layout.block_arrangement_info_list {
        if !blocks.insert(block.block_id) {
            return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
        }
        for piece in &block.deploy_furniture_list {
            let id = ItemId(piece.furniture_id);
            let row = tables.furniture.get(id);
            let special = row.map(|row| row.special_furniture_type.as_str());
            if tables.animals.get(id).is_some() || matches!(special, Some(NPC | PAIMON)) {
                return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
            }
        }
    }

    Ok(is_exterior)
}

/// Official `handleSetBlueprintSlotOptionReq` and `handleDeleteBlueprintReq`'s shared refusals.
fn filled_code(world: &World, player: Entity, slot: BlueprintSlotId) -> Result<String, Retcode> {
    in_a_home(world)?;
    if !in_slot_table(world, slot) {
        return Err(Retcode::FAIL);
    }

    let saved = blueprints(world, player);
    let filled = saved.slots.get(&slot);
    let code = filled.map(|filled| filled.share_code.clone());

    code.ok_or(Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE)
}

pub(crate) fn on_set_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeSetBlueprintSlotOptionReq,
) {
    let slot = BlueprintSlotId(req.slot_id);
    let copy = CopyOption::from_allowed(req.is_allow_copy);
    let checked = in_a_home(world)
        .and_then(|_| off_cooldown(world, ctx.player, Cooldown::SetOption))
        .and_then(|()| filled_code(world, ctx.player, slot));
    match checked {
        Ok(share_code) => {
            start_cooldown(world, ctx.player, Cooldown::SetOption);
            let set = BlueprintRequest::SetCopy {
                slot,
                share_code,
                copy,
            };
            ask(world, ctx, set);
        }
        Err(retcode) => respond(world, ctx, option_answer(slot, req.is_allow_copy, retcode)),
    }
}

fn option_answer(
    slot: BlueprintSlotId,
    allowed: bool,
    retcode: Retcode,
) -> HomeSetBlueprintSlotOptionRsp {
    HomeSetBlueprintSlotOptionRsp {
        slot_id: slot.0,
        is_allow_copy: allowed,
        retcode: retcode.0,
        ..HomeSetBlueprintSlotOptionRsp::default()
    }
}

/// A saved slot holds the author's code, so only the slot goes; multi keeps the author's record.
pub(crate) fn on_delete(world: &mut World, ctx: &HandlerCtx, req: HomeDeleteBlueprintReq) {
    let slot = BlueprintSlotId(req.slot_id);
    let saved = world
        .get::<Blueprints>(ctx.player)
        .and_then(|saved| saved.slots.get(&slot))
        .map(|filled| filled.origin);
    match filled_code(world, ctx.player, slot) {
        Ok(_) if saved == Some(SlotOrigin::SavedFromOther) => {
            blueprints_mut(world, ctx.player).slots.remove(&slot);
            respond(world, ctx, delete_answer(slot, Retcode::SUCC));
        }
        Ok(share_code) => ask(world, ctx, BlueprintRequest::Delete { slot, share_code }),
        Err(retcode) => respond(world, ctx, delete_answer(slot, retcode)),
    }
}

fn delete_answer(slot: BlueprintSlotId, retcode: Retcode) -> HomeDeleteBlueprintRsp {
    HomeDeleteBlueprintRsp {
        slot_id: slot.0,
        retcode: retcode.0,
        ..HomeDeleteBlueprintRsp::default()
    }
}

pub(crate) fn on_search(world: &mut World, ctx: &HandlerCtx, req: HomeSearchBlueprintReq) {
    let checked = in_own_home(world, ctx.uid)
        .and_then(|()| off_cooldown(world, ctx.player, Cooldown::Search))
        .and_then(|()| check_search(world, ctx, &req.share_code));
    match checked {
        Ok(()) => {
            start_cooldown(world, ctx.player, Cooldown::Search);
            let lookup = BlueprintRequest::Lookup {
                share_code: req.share_code,
                purpose: LookupPurpose::Search,
            };
            ask(world, ctx, lookup);
        }
        Err(retcode) => respond(world, ctx, search_answer(Err(retcode))),
    }
}

/// Official `onSearchBlueprintReq`; its zero `guid_idx` check never fits multi's codes.
fn check_search(world: &World, ctx: &HandlerCtx, share_code: &str) -> Result<(), Retcode> {
    in_own_home(world, ctx.uid)?;
    if !is_share_code(share_code) {
        return Err(Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID);
    }

    match slot_origin_of(world, ctx.player, share_code) {
        Some(SlotOrigin::Published) => Err(Retcode::HOME_BLUEPRINT_SEARCH_SELF),
        _ => Ok(()),
    }
}

fn slot_origin_of(world: &World, player: Entity, share_code: &str) -> Option<SlotOrigin> {
    let saved = world.get::<Blueprints>(player)?;
    let mut slots = saved.slots.values();

    slots
        .find(|slot| slot.share_code == share_code)
        .map(|slot| slot.origin)
}

/// A save's refusal for a code a slot already holds: the player's own, or saved before.
fn already_held(world: &World, player: Entity, share_code: &str) -> Result<(), Retcode> {
    match slot_origin_of(world, player, share_code) {
        Some(SlotOrigin::Published) => Err(Retcode::HOME_BLUEPRINT_SEARCH_SELF),
        Some(SlotOrigin::SavedFromOther) => Err(Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE),
        None => Ok(()),
    }
}

fn search_answer(result: Result<HomeBlueprintSearchInfo, Retcode>) -> HomeSearchBlueprintRsp {
    match result {
        Ok(info) => HomeSearchBlueprintRsp {
            search_info: Some(info),
            ..HomeSearchBlueprintRsp::default()
        },
        Err(retcode) => HomeSearchBlueprintRsp {
            retcode: retcode.0,
            ..HomeSearchBlueprintRsp::default()
        },
    }
}

/// `HomeSaveBlueprintToSlotReq`, 7.2 only; the code is looked up again, as a preview's is.
pub(crate) fn on_save(world: &mut World, ctx: &HandlerCtx, req: HomeSaveBlueprintToSlotReq) {
    match check_save(world, ctx, &req.share_code) {
        Ok(slot) => {
            hold(world, ctx.player, slot);
            let lookup = BlueprintRequest::Lookup {
                share_code: req.share_code,
                purpose: LookupPurpose::Save { slot },
            };
            ask(world, ctx, lookup);
        }
        Err(retcode) => respond(world, ctx, save_answer(Err(retcode))),
    }
}

/// A search's refusals, then the 7.2 client's own slot full check; the slot to hold.
fn check_save(
    world: &World,
    ctx: &HandlerCtx,
    share_code: &str,
) -> Result<BlueprintSlotId, Retcode> {
    check_search(world, ctx, share_code)?;
    already_held(world, ctx.player, share_code)?;

    first_empty_slot(world, ctx.player).ok_or(Retcode::HOME_BLUEPRINT_SLOT_FULL)
}

fn first_empty_slot(world: &World, player: Entity) -> Option<BlueprintSlotId> {
    let data = world.resource::<GameData>().0.clone();
    let saved = blueprints(world, player);
    let table = data.home().blueprint_slots.iter();
    let slots = table.map(|row| BlueprintSlotId(row.slot_id));

    slots
        .filter(|slot| !saved.slots.contains_key(slot) && !is_held(world, player, *slot))
        .min()
}

fn save_answer(result: Result<HomeBlueprintSlotInfo, Retcode>) -> HomeSaveBlueprintToSlotRsp {
    match result {
        Ok(info) => HomeSaveBlueprintToSlotRsp {
            slot_info: Some(info),
            ..HomeSaveBlueprintToSlotRsp::default()
        },
        Err(retcode) => HomeSaveBlueprintToSlotRsp {
            retcode: retcode.0,
            ..HomeSaveBlueprintToSlotRsp::default()
        },
    }
}

/// `HomePreviewBlueprintReq`, which the game's seam registers with 052's facts.
pub fn preview(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomePreviewBlueprintReq,
    home: &PreviewHome,
) {
    match check_preview(world, ctx, &req.share_code, home) {
        Ok(()) => {
            start_cooldown(world, ctx.player, Cooldown::Preview);
            let lookup = BlueprintRequest::Lookup {
                share_code: req.share_code,
                purpose: LookupPurpose::Preview,
            };
            ask(world, ctx, lookup);
        }
        Err(retcode) => {
            let rsp = HomePreviewBlueprintRsp {
                share_code: req.share_code,
                retcode: retcode.0,
                ..HomePreviewBlueprintRsp::default()
            };
            respond(world, ctx, rsp);
        }
    }
}

/// Official `onHomePreviewBlueprintReq` then `HomeBlueprintComp::onPreviewBlueprintReq`.
fn check_preview(
    world: &World,
    ctx: &HandlerCtx,
    share_code: &str,
    home: &PreviewHome,
) -> Result<(), Retcode> {
    in_own_home(world, ctx.uid)?;
    if !home.editing {
        return Err(Retcode::HOME_NOT_IN_EDIT_MODE);
    }
    off_cooldown(world, ctx.player, Cooldown::Preview)?;
    if share_code.is_empty() {
        return Err(Retcode::FAIL);
    }

    let placement = known_placement(world, ctx.player, share_code)
        .ok_or(Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE)?;
    if home.scene != placement.scene {
        return Err(Retcode::HOME_BLUEPRINT_PREVIEW_SCENE_NOT_MATCH);
    }
    // A room layout has no block, so official checks neither the realm nor a block.
    if placement.block == 0 {
        return Ok(());
    }
    if home.module != Some(placement.module) {
        return Err(Retcode::HOME_BLUEPRINT_PREVIEW_SCENE_NOT_MATCH);
    }
    if !home.exterior_unlocked.contains(&placement.block) {
        return Err(Retcode::HOME_BLOCK_NOT_UNLOCKED);
    }

    Ok(())
}

/// The last search's code, else one of the player's own slots.
fn known_placement(world: &World, player: Entity, share_code: &str) -> Option<Placement> {
    let searched = world.get::<LastSearch>(player);
    if let Some(searched) = searched.filter(|searched| searched.share_code == share_code) {
        return Some(searched.placement);
    }

    let saved = blueprints(world, player);
    let mut slots = saved.slots.into_values();
    let own = slots.find(|slot| slot.share_code == share_code);

    own.map(|slot| slot.placement)
}

pub fn on_blueprint_reply(
    world: &mut World,
    player: Entity,
    ctx: HandlerCtx,
    request: BlueprintRequest,
    reply: Result<BlueprintReply, Retcode>,
) {
    match request {
        BlueprintRequest::Publish {
            slot, placement, ..
        } => {
            release(world, player, slot);
            let rsp = published(world, player, slot, placement, reply);
            respond(world, &ctx, rsp);
            agreed_in_another_realm(world, &ctx);
        }
        BlueprintRequest::Lookup {
            share_code,
            purpose: LookupPurpose::Search,
        } => {
            let result = found(reply)
                .map_err(search_refusal)
                .and_then(|found| searched(world, player, share_code, found));
            respond(world, &ctx, search_answer(result));
        }
        BlueprintRequest::Lookup {
            share_code,
            purpose: LookupPurpose::Preview,
        } => respond(world, &ctx, previewed(share_code, found(reply))),
        BlueprintRequest::Lookup {
            share_code,
            purpose: LookupPurpose::Save { slot },
        } => {
            release(world, player, slot);
            let result = found(reply)
                .map_err(search_refusal)
                .and_then(|found| saved(world, player, slot, share_code, found));
            respond(world, &ctx, save_answer(result));
        }
        BlueprintRequest::SetCopy {
            slot,
            share_code,
            copy,
        } => {
            let result =
                done(reply).and_then(|()| copy_set(world, player, slot, &share_code, copy));
            let allowed = result.is_ok() && copy.allowed();
            let retcode = result.err().unwrap_or(Retcode::SUCC);
            respond(world, &ctx, option_answer(slot, allowed, retcode));
        }
        BlueprintRequest::Delete { slot, share_code } => {
            let result = done(reply).and_then(|()| cleared(world, player, slot, &share_code));
            let retcode = result.err().unwrap_or(Retcode::SUCC);
            respond(world, &ctx, delete_answer(slot, retcode));
        }
    }
}

/// Official multiserver answers a missing code with an empty list, which the game calls invalid.
fn search_refusal(retcode: Retcode) -> Retcode {
    match retcode {
        Retcode::HOME_BLUEPRINT_NOT_EXIST => Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID,
        other => other,
    }
}

fn found(reply: Result<BlueprintReply, Retcode>) -> Result<Found, Retcode> {
    match reply? {
        BlueprintReply::Found(found) => Ok(found),
        other => Err(mismatched(&other)),
    }
}

fn done(reply: Result<BlueprintReply, Retcode>) -> Result<(), Retcode> {
    match reply? {
        BlueprintReply::Done => Ok(()),
        other => Err(mismatched(&other)),
    }
}

fn mismatched(reply: &BlueprintReply) -> Retcode {
    warn!("blueprint reply {reply:?} does not answer its call");
    Retcode::FAIL
}

/// Official `onServerHomeSaveBlueprintDataRsp`: a slot filled meanwhile keeps its code.
fn published(
    world: &mut World,
    player: Entity,
    slot: BlueprintSlotId,
    placement: Placement,
    reply: Result<BlueprintReply, Retcode>,
) -> HomeCreateBlueprintRsp {
    let share_code = match reply {
        Ok(BlueprintReply::Published { share_code }) => share_code,
        Ok(other) => return create_refusal(mismatched(&other)),
        Err(retcode) => return create_refusal(retcode),
    };
    if blueprints(world, player).slots.contains_key(&slot) {
        return create_refusal(Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE);
    }

    let filled = BlueprintSlot {
        share_code,
        placement,
        created_secs: now_secs(world),
        copy: CopyOption::Allowed,
        origin: SlotOrigin::Published,
    };
    let info = slot_info(slot, Some(&filled));
    blueprints_mut(world, player).slots.insert(slot, filled);

    HomeCreateBlueprintRsp {
        slot_info: Some(info),
        ..HomeCreateBlueprintRsp::default()
    }
}

/// Follows a create's answer in another player's realm; the stock 7.2 client drops it.
fn agreed_in_another_realm(world: &mut World, ctx: &HandlerCtx) {
    let Ok(owner) = in_a_home(world) else {
        return;
    };
    if owner != ctx.uid {
        let nickname = card_nickname(world, owner);
        let agreed = agreed_result(owner, nickname);
        send(world, Recipient::Player(ctx.uid), agreed);
    }
}

fn create_refusal(retcode: Retcode) -> HomeCreateBlueprintRsp {
    HomeCreateBlueprintRsp {
        retcode: retcode.0,
        ..HomeCreateBlueprintRsp::default()
    }
}

/// Official `onServerHomeGetBlueprintBriefDataRsp`: a code that denies copies is invalid too.
fn searched(
    world: &mut World,
    player: Entity,
    share_code: String,
    found: Found,
) -> Result<HomeBlueprintSearchInfo, Retcode> {
    if !found.copy.allowed() {
        return Err(Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID);
    }

    let info = HomeBlueprintSearchInfo {
        share_code: share_code.clone(),
        module_id: found.placement.module.0,
        scene_id: found.placement.scene.0,
        block_id: found.placement.block,
        ..HomeBlueprintSearchInfo::default()
    };
    let searched = LastSearch {
        share_code,
        placement: found.placement,
    };
    world.entity_mut(player).insert(searched);

    Ok(info)
}

/// The held slot takes the searched code itself, marked as another player's.
fn saved(
    world: &mut World,
    player: Entity,
    slot: BlueprintSlotId,
    share_code: String,
    found: Found,
) -> Result<HomeBlueprintSlotInfo, Retcode> {
    already_held(world, player, &share_code)?;
    if !found.copy.allowed() {
        return Err(Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID);
    }
    if blueprints(world, player).slots.contains_key(&slot) {
        return Err(Retcode::HOME_BLUEPRINT_SLOT_FULL);
    }

    let filled = BlueprintSlot {
        share_code,
        placement: found.placement,
        created_secs: now_secs(world),
        copy: CopyOption::Allowed,
        origin: SlotOrigin::SavedFromOther,
    };
    let info = slot_info(slot, Some(&filled));
    blueprints_mut(world, player).slots.insert(slot, filled);

    Ok(info)
}

/// Official `onServerHomeGetBlueprintDetailDataRsp`.
fn previewed(share_code: String, found: Result<Found, Retcode>) -> HomePreviewBlueprintRsp {
    let layout = found.and_then(|found| {
        HomeSceneArrangementInfo::decode(&found.arrangement).map_err(|error| {
            warn!("blueprint {share_code} holds an unreadable layout: {error}");
            Retcode::FAIL
        })
    });
    match layout {
        Ok(layout) => HomePreviewBlueprintRsp {
            share_code,
            scene_arrangement_info: Some(layout),
            ..HomePreviewBlueprintRsp::default()
        },
        Err(retcode) => HomePreviewBlueprintRsp {
            retcode: retcode.0,
            ..HomePreviewBlueprintRsp::default()
        },
    }
}

/// Official `onServerHomeUpdateBlueprintBriefDataRsp`: a slot that moved on is `FAIL`.
fn copy_set(
    world: &mut World,
    player: Entity,
    slot: BlueprintSlotId,
    share_code: &str,
    copy: CopyOption,
) -> Result<(), Retcode> {
    let mut saved = blueprints_mut(world, player);
    let filled = saved.slots.get_mut(&slot);
    let filled = filled.filter(|filled| filled.share_code == share_code);
    filled.ok_or(Retcode::FAIL)?.copy = copy;

    Ok(())
}

/// Official `onServerHomeDeleteBlueprintDataRsp`: only a slot still holding the code clears.
fn cleared(
    world: &mut World,
    player: Entity,
    slot: BlueprintSlotId,
    share_code: &str,
) -> Result<(), Retcode> {
    let mut saved = blueprints_mut(world, player);
    let holds = saved
        .slots
        .get(&slot)
        .map(|filled| filled.share_code.as_str());
    match holds {
        Some(held) if held == share_code => {
            saved.slots.remove(&slot);
            Ok(())
        }
        Some(_) => Err(Retcode::FAIL),
        None => Err(Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE),
    }
}

/// Official `onHomeSetBlueprintFriendOptionReq`; the reply echoes the request even when refused.
pub(crate) fn on_set_friend_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeSetBlueprintFriendOptionReq,
) -> HomeSetBlueprintFriendOptionRsp {
    let set = in_own_home(world, ctx.uid);
    if set.is_ok() {
        let option = FriendCopyOption {
            allow_copy: req.is_allow_friend_copy,
            owner_confirms: req.is_need_owner_confirm,
        };
        blueprints_mut(world, ctx.player).friend_copy = option;
        keep_home_option(world, option);
        send(
            world,
            Recipient::World { except: None },
            info_notify(option),
        );
    }

    HomeSetBlueprintFriendOptionRsp {
        retcode: set.err().unwrap_or(Retcode::SUCC).0,
        is_allow_friend_copy: req.is_allow_friend_copy,
        is_need_owner_confirm: req.is_need_owner_confirm,
        ..HomeSetBlueprintFriendOptionRsp::default()
    }
}

/// Whom a held create asks, and the slot it holds meanwhile.
struct Asked {
    owner: Uid,
    slot: BlueprintSlotId,
}

/// 7.2 only: holds the create and asks the owner, here or through the game.
fn ask_owner(world: &mut World, ctx: &HandlerCtx, asked: Asked, publish: BlueprintRequest) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: APPLY_WAIT,
        repeat: Repeat::Once,
        owner: ctx.player,
        callback: apply_ran_out,
        payload: 0,
    };
    let timer = schedule(world, spec).expect("a one-off wall timer always schedules");

    let owner = asked.owner;
    let waiting = WaitingApply {
        owner,
        ctx: *ctx,
        slot: asked.slot,
        publish,
        timer,
    };
    world.entity_mut(ctx.player).insert(waiting);

    let card = world
        .get::<PlayerCard>(ctx.player)
        .map(|card| card.0.clone());
    let ask = PlayerApplyCreateBlueprintNotify {
        src_player_info: card,
        ..PlayerApplyCreateBlueprintNotify::default()
    };
    if is_here(world, owner) {
        send(world, Recipient::Player(owner), ask);
    } else {
        let call = AwayOwnerCall {
            owner,
            requester: ctx.uid,
            ask,
        };
        request(world, call);
    }
}

fn is_here(world: &World, uid: Uid) -> bool {
    world.resource::<PlayerIndex>().get(uid).is_some()
}

/// The owner's answer in its own home; the game's seam relays one from elsewhere.
pub fn on_apply_result(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerApplyCreateBlueprintResultReq,
) -> PlayerApplyCreateBlueprintResultRsp {
    let answered = in_own_home(world, ctx.uid)
        .and_then(|()| answer_apply(world, ctx.uid, Uid(req.apply_uid), req.is_agreed));
    apply_rsp(&req, answered)
}

/// Run in `owner`'s home: the owner's answer from another world of this server.
pub fn on_apply_result_away(
    world: &mut World,
    owner: Uid,
    req: PlayerApplyCreateBlueprintResultReq,
) -> PlayerApplyCreateBlueprintResultRsp {
    let answered = answer_apply(world, owner, Uid(req.apply_uid), req.is_agreed);
    apply_rsp(&req, answered)
}

/// The reply echoes the request, refused or not.
pub fn apply_rsp(
    req: &PlayerApplyCreateBlueprintResultReq,
    answered: Result<(), Retcode>,
) -> PlayerApplyCreateBlueprintResultRsp {
    PlayerApplyCreateBlueprintResultRsp {
        retcode: answered.err().unwrap_or(Retcode::SUCC).0,
        apply_uid: req.apply_uid,
        is_agreed: req.is_agreed,
        ..PlayerApplyCreateBlueprintResultRsp::default()
    }
}

/// `FAIL` when no apply from `requester` waits on `owner`: answered late, or it left.
fn answer_apply(
    world: &mut World,
    owner: Uid,
    requester: Uid,
    agreed: bool,
) -> Result<(), Retcode> {
    let player = world.resource::<PlayerIndex>().get(requester);
    let player = player.ok_or(Retcode::FAIL)?;
    let asked = world.get::<WaitingApply>(player).map(|apply| apply.owner);
    if asked != Some(owner) {
        return Err(Retcode::FAIL);
    }

    if agreed {
        agree(world, player);
    } else {
        refuse(world, player, Retcode::HOME_BLUEPRINT_OWNER_REJECT_COPY);
    }

    Ok(())
}

fn take_apply(world: &mut World, player: Entity) -> Option<WaitingApply> {
    let apply = world.entity_mut(player).take::<WaitingApply>()?;
    cancel(world, apply.timer);
    Some(apply)
}

/// The held create publishes as if just sent, unless the home stopped allowing copies.
fn agree(world: &mut World, player: Entity) {
    if !home_friend_copy(world).allow_copy {
        return refuse(world, player, Retcode::HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY);
    }
    if let Some(apply) = take_apply(world, player) {
        publish_create(world, &apply.ctx, apply.publish);
    }
}

/// The apply taken and its slot freed, which nothing then answers.
fn end_apply(world: &mut World, player: Entity) -> Option<WaitingApply> {
    let apply = take_apply(world, player)?;
    release(world, player, apply.slot);
    Some(apply)
}

/// The apply ends on its create's refusal alone: the stock 7.2 client drops every 1537.
fn refuse(world: &mut World, player: Entity, retcode: Retcode) {
    if let Some(apply) = end_apply(world, player) {
        respond(world, &apply.ctx, create_refusal(retcode));
    }
}

fn apply_ran_out(world: &mut World, fired: Fired) {
    refuse(world, fired.owner, Retcode::HOME_BLUEPRINT_REPLY_TIMEOUT);
}

/// The owner on no world of this server, offline or on another game, as co-op home applies say.
pub fn owner_unreachable(world: &mut World, requester: Uid) {
    if let Some(player) = world.resource::<PlayerIndex>().get(requester) {
        refuse(world, player, Retcode::HOME_OWNER_OFFLINE);
    }
}

/// A requester leaving drops its apply unanswered; the owner may still answer from elsewhere.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    end_apply(world, player);
}

/// Empty for an owner elsewhere, whose card is not here.
fn card_nickname(world: &World, owner: Uid) -> String {
    let home = world.resource::<PlayerIndex>().get(owner);
    let card = home.and_then(|home| world.get::<PlayerCard>(home));
    card.map(|card| card.0.nickname.clone()).unwrap_or_default()
}

/// Names the realm owner as the target, as the enter home result does.
fn agreed_result(owner: Uid, target_nickname: String) -> PlayerApplyCreateBlueprintResultNotify {
    PlayerApplyCreateBlueprintResultNotify {
        target_uid: owner.0,
        target_nickname,
        is_agreed: true,
        ..PlayerApplyCreateBlueprintResultNotify::default()
    }
}

/// Official `HomeBlueprintComp::notifyBlueprintInfo`: the home's option, to a visitor too.
pub fn notify_info(world: &mut World, player: Entity) {
    let option = home_friend_copy(world);
    crate::send_to(world, player, info_notify(option));
}

/// Official keeps the option on the home: the owner's setter and its facts write it here.
pub fn keep_home_option(world: &mut World, option: FriendCopyOption) {
    world.insert_resource(HomeFriendCopy(option));
}

fn home_friend_copy(world: &World) -> FriendCopyOption {
    let kept = world.get_resource::<HomeFriendCopy>();
    kept.map_or_else(FriendCopyOption::default, |kept| kept.0)
}

fn info_notify(option: FriendCopyOption) -> HomeBlueprintInfoNotify {
    HomeBlueprintInfoNotify {
        is_allow_friend_copy: option.allow_copy,
        is_need_owner_confirm: option.owner_confirms,
        ..HomeBlueprintInfoNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{HomeBlockArrangementInfo, HomeFurnitureData, OnlinePlayerInfo};
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::testing::*;

    const CODE: &str = "0000000042";
    const OTHER_CODE: &str = "1234567890";
    const FRIEND: Uid = Uid(10002);
    const FRIEND_NICKNAME: &str = "Friend";
    /// `OTHER_FREE_MODULE`'s exterior, the realm `FRIEND` stands in.
    const FRIEND_EXTERIOR: SceneId = SceneId(2002);
    const ALLOW: FriendCopyOption = FriendCopyOption {
        allow_copy: true,
        owner_confirms: false,
    };
    const CONFIRM: FriendCopyOption = FriendCopyOption {
        allow_copy: true,
        owner_confirms: true,
    };

    fn ctx(harness: &Harness) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: harness.player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    /// The owner at home with `FREE_MODULE` current and `ROOM` as its room.
    fn at_home() -> Harness {
        realm(Harness::at_home())
    }

    /// The home's own realm, as the game's seam reads it off 052 for a create.
    #[derive(Resource)]
    struct Realm(CreateHome);

    fn realm(mut harness: Harness) -> Harness {
        set_realm(&mut harness, FREE_MODULE);
        harness
    }

    fn set_realm(harness: &mut Harness, module: u32) {
        let home = CreateHome {
            module: Some(HomeModuleId(module)),
            room: ROOM,
        };
        harness.world.insert_resource(Realm(home));
    }

    fn home(harness: &Harness) -> CreateHome {
        let realm = harness.world.get_resource::<Realm>();
        realm.map_or_else(CreateHome::default, |realm| realm.0.clone())
    }

    fn placement(block: u32) -> Placement {
        Placement {
            module: HomeModuleId(FREE_MODULE),
            scene: EXTERIOR,
            block,
        }
    }

    fn fill(harness: &mut Harness, slot: u32, code: &str) {
        fill_as(harness, slot, code, SlotOrigin::Published);
    }

    fn fill_as(harness: &mut Harness, slot: u32, code: &str, origin: SlotOrigin) {
        let filled = BlueprintSlot {
            share_code: code.to_owned(),
            placement: placement(2),
            created_secs: 1_795_000_000,
            copy: CopyOption::Allowed,
            origin,
        };
        let mut blueprints = blueprints(&harness.world, harness.player);
        blueprints.slots.insert(BlueprintSlotId(slot), filled);
        harness.world.entity_mut(harness.player).insert(blueprints);
    }

    fn block(block_id: u32, deployed: &[u32]) -> HomeBlockArrangementInfo {
        let piece = |&furniture_id| HomeFurnitureData {
            furniture_id,
            ..HomeFurnitureData::default()
        };
        HomeBlockArrangementInfo {
            block_id,
            deploy_furniture_list: deployed.iter().map(piece).collect(),
            ..HomeBlockArrangementInfo::default()
        }
    }

    fn layout(scene: SceneId, blocks: Vec<HomeBlockArrangementInfo>) -> HomeSceneArrangementInfo {
        HomeSceneArrangementInfo {
            scene_id: scene.0,
            block_arrangement_info_list: blocks,
            ..HomeSceneArrangementInfo::default()
        }
    }

    fn create_req(slot: u32, layout: HomeSceneArrangementInfo) -> HomeCreateBlueprintReq {
        HomeCreateBlueprintReq {
            slot_id: slot,
            scene_arrangement_info: Some(layout),
            ..HomeCreateBlueprintReq::default()
        }
    }

    /// The calls the handler pushed, taken.
    fn calls(harness: &mut Harness) -> Vec<BlueprintRequest> {
        harness.settle();
        let calls = harness.recorded::<BlueprintCall>();
        calls.into_iter().map(|call| call.request).collect()
    }

    fn create(harness: &mut Harness, slot: u32, layout: HomeSceneArrangementInfo) -> i32 {
        let (ctx, home) = (ctx(harness), home(harness));
        on_create(&mut harness.world, &ctx, create_req(slot, layout), &home);
        let answered = harness.sent_of::<HomeCreateBlueprintRsp>();
        answered.last().map_or(0, |rsp| rsp.retcode)
    }

    fn reply(
        harness: &mut Harness,
        request: BlueprintRequest,
        reply: Result<BlueprintReply, Retcode>,
    ) {
        let ctx = ctx(harness);
        on_blueprint_reply(&mut harness.world, harness.player, ctx, request, reply);
    }

    fn search(harness: &mut Harness, code: &str) -> Option<HomeSearchBlueprintRsp> {
        let ctx = ctx(harness);
        let req = HomeSearchBlueprintReq {
            share_code: code.to_owned(),
            ..HomeSearchBlueprintReq::default()
        };
        on_search(&mut harness.world, &ctx, req);
        harness.sent_of::<HomeSearchBlueprintRsp>().pop()
    }

    fn found(owner: Uid, copy: CopyOption) -> Found {
        Found {
            owner,
            placement: placement(2),
            copy,
            arrangement: layout(EXTERIOR, vec![block(2, &[])]).encode_to_vec(),
        }
    }

    fn lookup(code: &str, purpose: LookupPurpose) -> BlueprintRequest {
        BlueprintRequest::Lookup {
            share_code: code.to_owned(),
            purpose,
        }
    }

    /// Editing, standing in the exterior of the current realm with blocks 1 and 2 unlocked.
    fn editing() -> PreviewHome {
        PreviewHome {
            editing: true,
            scene: EXTERIOR,
            module: Some(HomeModuleId(FREE_MODULE)),
            exterior_unlocked: BTreeSet::from([1, 2]),
        }
    }

    fn preview_code(harness: &mut Harness, code: &str, home: &PreviewHome) -> i32 {
        let ctx = ctx(harness);
        let req = HomePreviewBlueprintReq {
            share_code: code.to_owned(),
            ..HomePreviewBlueprintReq::default()
        };
        preview(&mut harness.world, &ctx, req, home);
        let answered = harness.sent_of::<HomePreviewBlueprintRsp>();
        answered.last().map_or(0, |rsp| rsp.retcode)
    }

    #[test]
    fn the_slot_list_names_every_table_slot_and_fills_the_saved_ones() {
        let mut harness = at_home();
        fill(&mut harness, 2, CODE);
        let ctx = ctx(&harness);

        let rsp = on_slot_info(
            &mut harness.world,
            &ctx,
            HomeGetBlueprintSlotInfoReq::default(),
        );

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let ids: Vec<u32> = rsp.slot_info_list.iter().map(|slot| slot.slot_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(rsp.slot_info_list[0].share_code, "");
        let filled = &rsp.slot_info_list[1];
        assert_eq!(filled.share_code, CODE);
        assert_eq!(
            (filled.module_id, filled.scene_id, filled.block_id),
            (FREE_MODULE, EXTERIOR.0, 2)
        );
        assert_eq!(filled.create_time, 1_795_000_000);
        assert!(filled.is_allow_copy);
        assert!(rsp.delete_slot_id_list.is_empty());
    }

    #[test]
    fn blueprint_requests_outside_a_home_are_refused() {
        let mut harness = realm(Harness::new());
        fill(&mut harness, 2, CODE);
        let ctx = ctx(&harness);

        let rsp = on_slot_info(
            &mut harness.world,
            &ctx,
            HomeGetBlueprintSlotInfoReq::default(),
        );
        let created = create(&mut harness, 1, layout(EXTERIOR, vec![block(1, &[])]));
        let delete = HomeDeleteBlueprintReq {
            slot_id: 2,
            ..HomeDeleteBlueprintReq::default()
        };
        on_delete(&mut harness.world, &ctx, delete);
        let deleted = harness.sent_of::<HomeDeleteBlueprintRsp>().pop().unwrap();

        let not_home = Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD.0;
        assert_eq!(rsp.retcode, not_home);
        assert_eq!(created, not_home);
        assert_eq!((deleted.retcode, deleted.slot_id), (not_home, 2));
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn a_layout_the_current_realm_cannot_hold_is_refused() {
        let mut harness = at_home();
        let invalid = Retcode::HOME_INVALID_CLIENT_PARAM.0;

        let elsewhere = create(&mut harness, 1, layout(SceneId(3001), vec![]));
        let twice = create(
            &mut harness,
            1,
            layout(EXTERIOR, vec![block(1, &[]), block(1, &[])]),
        );
        let animal = create(&mut harness, 1, layout(ROOM, vec![block(0, &[ANIMAL.0])]));
        let npc = create(
            &mut harness,
            1,
            layout(ROOM, vec![block(0, &[NPC_PIECE.0])]),
        );
        let paimon = create(
            &mut harness,
            1,
            layout(ROOM, vec![block(0, &[PAIMON_PIECE.0])]),
        );

        assert_eq!([elsewhere, twice, animal, npc, paimon], [invalid; 5]);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn a_slot_id_outside_the_slot_table_is_refused() {
        let mut harness = at_home();

        let created = create(&mut harness, 4, layout(EXTERIOR, vec![block(1, &[])]));

        assert_eq!(created, Retcode::FAIL.0);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn creating_into_a_filled_slot_is_refused() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);

        let created = create(&mut harness, 1, layout(EXTERIOR, vec![block(1, &[])]));

        assert_eq!(created, Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn an_exterior_layout_publishes_its_one_block_and_a_room_block_zero() {
        let mut harness = at_home();
        let exterior = layout(EXTERIOR, vec![block(2, &[TABLE.0])]);
        let room = layout(ROOM, vec![block(0, &[]), block(1, &[])]);

        let two_blocks = create(
            &mut harness,
            1,
            layout(EXTERIOR, vec![block(1, &[]), block(2, &[])]),
        );
        assert_eq!(two_blocks, Retcode::FAIL.0);
        assert_eq!(create(&mut harness, 1, exterior.clone()), 0);
        harness.advance_secs(u64::from(BLUEPRINT_CD_SECS));
        assert_eq!(create(&mut harness, 2, room.clone()), 0);

        let room_placement = Placement {
            scene: ROOM,
            ..placement(0)
        };
        let expected = vec![
            BlueprintRequest::Publish {
                slot: BlueprintSlotId(1),
                placement: placement(2),
                arrangement: exterior.encode_to_vec(),
            },
            BlueprintRequest::Publish {
                slot: BlueprintSlotId(2),
                placement: room_placement,
                arrangement: room.encode_to_vec(),
            },
        ];
        assert_eq!(calls(&mut harness), expected);
    }

    #[test]
    fn a_publish_reply_fills_the_slot_with_its_share_code() {
        let mut harness = at_home();
        let publish = BlueprintRequest::Publish {
            slot: BlueprintSlotId(1),
            placement: placement(2),
            arrangement: vec![1],
        };
        let published = BlueprintReply::Published {
            share_code: CODE.to_owned(),
        };

        reply(&mut harness, publish, Ok(published));

        let rsp = harness.sent_of::<HomeCreateBlueprintRsp>().pop().unwrap();
        assert_eq!(rsp.retcode, 0);
        let info = rsp.slot_info.unwrap();
        assert_eq!((info.slot_id, info.share_code.as_str()), (1, CODE));
        assert_eq!((info.scene_id, info.block_id), (EXTERIOR.0, 2));
        assert_eq!(info.create_time, harness.now_secs());
        assert!(info.is_allow_copy);
        let saved = &blueprints(&harness.world, harness.player).slots[&BlueprintSlotId(1)];
        assert_eq!(saved.share_code, CODE);
        assert_eq!(saved.copy, CopyOption::Allowed);
    }

    #[test]
    fn a_publish_reply_for_a_slot_filled_meanwhile_is_refused() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let publish = BlueprintRequest::Publish {
            slot: BlueprintSlotId(1),
            placement: placement(2),
            arrangement: vec![1],
        };
        let published = BlueprintReply::Published {
            share_code: OTHER_CODE.to_owned(),
        };

        reply(&mut harness, publish, Ok(published));

        let rsp = harness.sent_of::<HomeCreateBlueprintRsp>().pop().unwrap();
        assert_eq!(
            rsp.retcode,
            Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0
        );
        let kept = &blueprints(&harness.world, harness.player).slots[&BlueprintSlotId(1)];
        assert_eq!(kept.share_code, CODE);
    }

    #[test]
    fn a_failed_publish_answers_its_retcode_and_leaves_the_slot_empty() {
        let mut harness = at_home();
        let publish = BlueprintRequest::Publish {
            slot: BlueprintSlotId(1),
            placement: placement(2),
            arrangement: vec![1],
        };

        reply(
            &mut harness,
            publish,
            Err(Retcode::HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL),
        );

        let rsp = harness.sent_of::<HomeCreateBlueprintRsp>().pop().unwrap();
        assert_eq!(rsp.retcode, Retcode::HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL.0);
        assert!(blueprints(&harness.world, harness.player).slots.is_empty());
    }

    #[test]
    fn an_empty_slot_has_no_option_and_nothing_to_delete() {
        let mut harness = at_home();
        let ctx = ctx(&harness);
        let option = |slot_id| HomeSetBlueprintSlotOptionReq {
            slot_id,
            is_allow_copy: false,
            ..HomeSetBlueprintSlotOptionReq::default()
        };
        let delete = |slot_id| HomeDeleteBlueprintReq {
            slot_id,
            ..HomeDeleteBlueprintReq::default()
        };

        on_set_option(&mut harness.world, &ctx, option(1));
        on_set_option(&mut harness.world, &ctx, option(4));
        let options = harness.sent_of::<HomeSetBlueprintSlotOptionRsp>();
        on_delete(&mut harness.world, &ctx, delete(1));
        on_delete(&mut harness.world, &ctx, delete(4));
        let deletes = harness.sent_of::<HomeDeleteBlueprintRsp>();

        let empty = Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE.0;
        let codes: Vec<_> = options
            .iter()
            .map(|rsp| (rsp.slot_id, rsp.retcode))
            .collect();
        assert_eq!(codes, vec![(1, empty), (4, Retcode::FAIL.0)]);
        let codes: Vec<_> = deletes
            .iter()
            .map(|rsp| (rsp.slot_id, rsp.retcode))
            .collect();
        assert_eq!(codes, vec![(1, empty), (4, Retcode::FAIL.0)]);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn an_option_reply_sets_the_slot_option() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let ctx = ctx(&harness);
        let req = HomeSetBlueprintSlotOptionReq {
            slot_id: 1,
            is_allow_copy: false,
            ..HomeSetBlueprintSlotOptionReq::default()
        };

        on_set_option(&mut harness.world, &ctx, req);
        let pushed = calls(&mut harness);
        let set_copy = BlueprintRequest::SetCopy {
            slot: BlueprintSlotId(1),
            share_code: CODE.to_owned(),
            copy: CopyOption::Denied,
        };
        assert_eq!(pushed, vec![set_copy.clone()]);
        reply(&mut harness, set_copy, Ok(BlueprintReply::Done));

        let rsp = harness
            .sent_of::<HomeSetBlueprintSlotOptionRsp>()
            .pop()
            .unwrap();
        assert_eq!((rsp.retcode, rsp.slot_id, rsp.is_allow_copy), (0, 1, false));
        let slot = &blueprints(&harness.world, harness.player).slots[&BlueprintSlotId(1)];
        assert_eq!(slot.copy, CopyOption::Denied);
    }

    #[test]
    fn a_delete_reply_clears_the_slot() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let ctx = ctx(&harness);
        let req = HomeDeleteBlueprintReq {
            slot_id: 1,
            ..HomeDeleteBlueprintReq::default()
        };

        on_delete(&mut harness.world, &ctx, req);
        let delete = BlueprintRequest::Delete {
            slot: BlueprintSlotId(1),
            share_code: CODE.to_owned(),
        };
        assert_eq!(calls(&mut harness), vec![delete.clone()]);
        reply(&mut harness, delete, Ok(BlueprintReply::Done));

        let rsp = harness.sent_of::<HomeDeleteBlueprintRsp>().pop().unwrap();
        assert_eq!((rsp.retcode, rsp.slot_id), (0, 1));
        assert!(blueprints(&harness.world, harness.player).slots.is_empty());
    }

    #[test]
    fn searching_needs_the_own_home_and_a_well_formed_code() {
        let mut away = realm(Harness::in_home_of(FRIEND));
        let mut harness = at_home();

        let visiting = search(&mut away, CODE).unwrap();
        let malformed: Vec<i32> = ["42", "00000000042", "4294967296", "000000004x", ""]
            .into_iter()
            .map(|code| search(&mut harness, code).unwrap().retcode)
            .collect();

        assert_eq!(
            visiting.retcode,
            Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0
        );
        let invalid = Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID.0;
        assert_eq!(malformed, vec![invalid; 5]);
        assert!(calls(&mut away).is_empty());
        assert!(calls(&mut harness).is_empty());
    }

    fn set_option(harness: &mut Harness, slot_id: u32) -> Option<HomeSetBlueprintSlotOptionRsp> {
        let ctx = ctx(harness);
        let req = HomeSetBlueprintSlotOptionReq {
            slot_id,
            is_allow_copy: false,
            ..HomeSetBlueprintSlotOptionReq::default()
        };
        on_set_option(&mut harness.world, &ctx, req);
        harness.sent_of::<HomeSetBlueprintSlotOptionRsp>().pop()
    }

    #[test]
    fn a_search_in_its_cooldown_is_refused_and_the_refusal_starts_no_new_wait() {
        let mut harness = at_home();

        let malformed = search(&mut harness, "42").unwrap();
        let first = search(&mut harness, CODE);
        harness.advance_secs(1);
        let early = search(&mut harness, OTHER_CODE).unwrap();
        harness.advance_secs(u64::from(BLUEPRINT_CD_SECS) - 1);
        let later = search(&mut harness, OTHER_CODE);

        let invalid = Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID.0;
        assert_eq!(malformed.retcode, invalid);
        assert_eq!(first, None);
        assert_eq!(early.retcode, Retcode::HOME_BLUEPRINT_SEARCH_CD.0);
        assert_eq!(later, None);
        let searches = vec![
            lookup(CODE, LookupPurpose::Search),
            lookup(OTHER_CODE, LookupPurpose::Search),
        ];
        assert_eq!(calls(&mut harness), searches);
    }

    #[test]
    fn a_preview_in_its_cooldown_is_refused_after_the_edit_mode_check() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let not_editing = PreviewHome {
            editing: false,
            ..editing()
        };

        let first = preview_code(&mut harness, CODE, &editing());
        let outside_edit_mode = preview_code(&mut harness, CODE, &not_editing);
        let early = preview_code(&mut harness, CODE, &editing());
        harness.advance_secs(u64::from(BLUEPRINT_CD_SECS));
        let later = preview_code(&mut harness, CODE, &editing());

        assert_eq!(first, 0);
        assert_eq!(outside_edit_mode, Retcode::HOME_NOT_IN_EDIT_MODE.0);
        assert_eq!(early, Retcode::HOME_BLUEPRINT_PREVIEW_CD.0);
        assert_eq!(later, 0);
        assert_eq!(calls(&mut harness).len(), 2);
    }

    #[test]
    fn a_create_in_its_cooldown_is_refused() {
        let mut harness = at_home();
        let exterior = || layout(EXTERIOR, vec![block(1, &[])]);

        let first = create(&mut harness, 1, exterior());
        let early = create(&mut harness, 2, exterior());
        harness.advance_secs(u64::from(BLUEPRINT_CD_SECS));
        let later = create(&mut harness, 2, exterior());

        assert_eq!(first, 0);
        assert_eq!(early, Retcode::HOME_BLUEPRINT_CREATE_CD.0);
        assert_eq!(later, 0);
        assert_eq!(calls(&mut harness).len(), 2);
    }

    #[test]
    fn a_slot_option_in_its_cooldown_is_refused_after_the_home_check() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);

        let first = set_option(&mut harness, 1);
        let early = set_option(&mut harness, 1).unwrap();
        let empty_early = set_option(&mut harness, 2).unwrap();
        harness.advance_secs(u64::from(BLUEPRINT_CD_SECS));
        let later = set_option(&mut harness, 1);

        let cooling = Retcode::HOME_BLUEPRINT_SET_OPTION_CD.0;
        assert_eq!(first, None);
        assert_eq!((early.retcode, empty_early.retcode), (cooling, cooling));
        assert_eq!(later, None);
        assert_eq!(calls(&mut harness).len(), 2);
    }

    #[test]
    fn searching_an_own_code_answers_search_self() {
        let mut harness = at_home();
        fill(&mut harness, 3, CODE);

        let own = search(&mut harness, CODE).unwrap();
        let other = search(&mut harness, OTHER_CODE);

        assert_eq!(own.retcode, Retcode::HOME_BLUEPRINT_SEARCH_SELF.0);
        assert_eq!(other, None);
        assert_eq!(
            calls(&mut harness),
            vec![lookup(OTHER_CODE, LookupPurpose::Search)]
        );
    }

    #[test]
    fn searching_a_code_saved_from_another_player_looks_it_up() {
        let mut harness = at_home();
        fill_as(&mut harness, 2, OTHER_CODE, SlotOrigin::SavedFromOther);

        let searched = search(&mut harness, OTHER_CODE);

        assert_eq!(searched, None);
        assert_eq!(
            calls(&mut harness),
            vec![lookup(OTHER_CODE, LookupPurpose::Search)]
        );
    }

    #[test]
    fn a_lookup_of_an_unknown_or_uncopyable_code_answers_share_code_invalid() {
        let mut harness = at_home();
        let searched = lookup(OTHER_CODE, LookupPurpose::Search);

        reply(
            &mut harness,
            searched.clone(),
            Err(Retcode::HOME_BLUEPRINT_NOT_EXIST),
        );
        let denied = found(FRIEND, CopyOption::Denied);
        reply(&mut harness, searched, Ok(BlueprintReply::Found(denied)));

        let answers = harness.sent_of::<HomeSearchBlueprintRsp>();
        let invalid = Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID.0;
        let codes: Vec<_> = answers.iter().map(|rsp| rsp.retcode).collect();
        assert_eq!(codes, vec![invalid, invalid]);
        assert!(answers.iter().all(|rsp| rsp.search_info.is_none()));
        let previewed = preview_code(&mut harness, OTHER_CODE, &editing());
        assert_eq!(
            previewed,
            Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE.0
        );
    }

    #[test]
    fn a_found_code_answers_its_search_info() {
        let mut harness = at_home();
        let searched = lookup(OTHER_CODE, LookupPurpose::Search);

        let allowed = found(FRIEND, CopyOption::Allowed);
        reply(&mut harness, searched, Ok(BlueprintReply::Found(allowed)));

        let rsp = harness.sent_of::<HomeSearchBlueprintRsp>().pop().unwrap();
        assert_eq!(rsp.retcode, 0);
        let info = rsp.search_info.unwrap();
        assert_eq!(info.share_code, OTHER_CODE);
        assert_eq!(
            (info.module_id, info.scene_id, info.block_id),
            (FREE_MODULE, EXTERIOR.0, 2)
        );
        assert_eq!(preview_code(&mut harness, OTHER_CODE, &editing()), 0);
        assert_eq!(
            calls(&mut harness),
            vec![lookup(OTHER_CODE, LookupPurpose::Preview)]
        );
    }

    #[test]
    fn previewing_needs_edit_mode_and_a_known_code() {
        let mut away = realm(Harness::in_home_of(FRIEND));
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let idle = PreviewHome {
            editing: false,
            ..editing()
        };

        let visiting = preview_code(&mut away, CODE, &editing());
        let not_editing = preview_code(&mut harness, CODE, &idle);
        let empty = preview_code(&mut harness, "", &editing());
        let unknown = preview_code(&mut harness, OTHER_CODE, &editing());
        let own = preview_code(&mut harness, CODE, &editing());

        assert_eq!(visiting, Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0);
        assert_eq!(not_editing, Retcode::HOME_NOT_IN_EDIT_MODE.0);
        assert_eq!(empty, Retcode::FAIL.0);
        assert_eq!(unknown, Retcode::HOME_BLUEPRINT_SLOT_NOT_EXIST_SHARE_CODE.0);
        assert_eq!(own, 0);
        assert_eq!(
            calls(&mut harness),
            vec![lookup(CODE, LookupPurpose::Preview)]
        );
    }

    #[test]
    fn previewing_needs_the_layouts_scene_realm_and_block() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let in_room = PreviewHome {
            scene: ROOM,
            ..editing()
        };
        let other_realm = PreviewHome {
            module: Some(HomeModuleId(OTHER_FREE_MODULE)),
            ..editing()
        };
        let locked = PreviewHome {
            exterior_unlocked: BTreeSet::from([1]),
            ..editing()
        };

        let codes =
            [in_room, other_realm, locked].map(|home| preview_code(&mut harness, CODE, &home));

        let not_match = Retcode::HOME_BLUEPRINT_PREVIEW_SCENE_NOT_MATCH.0;
        assert_eq!(
            codes,
            [not_match, not_match, Retcode::HOME_BLOCK_NOT_UNLOCKED.0]
        );
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn a_preview_reply_answers_the_layout() {
        let mut harness = at_home();
        let shown = found(FRIEND, CopyOption::Denied);
        let arrangement = HomeSceneArrangementInfo::decode(&shown.arrangement).unwrap();

        reply(
            &mut harness,
            lookup(OTHER_CODE, LookupPurpose::Preview),
            Ok(BlueprintReply::Found(shown)),
        );

        let rsp = harness.sent_of::<HomePreviewBlueprintRsp>().pop().unwrap();
        assert_eq!((rsp.retcode, rsp.share_code.as_str()), (0, OTHER_CODE));
        assert_eq!(rsp.scene_arrangement_info, Some(arrangement));
    }

    #[test]
    fn a_preview_of_a_deleted_code_answers_not_exist() {
        let mut harness = at_home();

        reply(
            &mut harness,
            lookup(OTHER_CODE, LookupPurpose::Preview),
            Err(Retcode::HOME_BLUEPRINT_NOT_EXIST),
        );

        let rsp = harness.sent_of::<HomePreviewBlueprintRsp>().pop().unwrap();
        assert_eq!(rsp.retcode, Retcode::HOME_BLUEPRINT_NOT_EXIST.0);
        assert_eq!(rsp.scene_arrangement_info, None);
    }

    fn save(harness: &mut Harness, code: &str) -> Option<HomeSaveBlueprintToSlotRsp> {
        let ctx = ctx(harness);
        let req = HomeSaveBlueprintToSlotReq {
            share_code: code.to_owned(),
            ..HomeSaveBlueprintToSlotReq::default()
        };
        on_save(&mut harness.world, &ctx, req);
        harness.sent_of::<HomeSaveBlueprintToSlotRsp>().pop()
    }

    fn fill_every_slot(harness: &mut Harness) {
        let data = harness.world.resource::<GameData>().0.clone();
        for row in data.home().blueprint_slots.iter() {
            fill(harness, row.slot_id, &format!("{:010}", row.slot_id));
        }
    }

    #[test]
    fn saving_needs_the_own_home_a_well_formed_new_code_and_an_empty_slot() {
        let mut away = realm(Harness::in_home_of(FRIEND));
        let mut harness = at_home();
        fill(&mut harness, 3, CODE);
        let mut full = at_home();
        fill_every_slot(&mut full);

        let visiting = save(&mut away, OTHER_CODE).unwrap().retcode;
        let malformed = save(&mut harness, "42").unwrap().retcode;
        let own = save(&mut harness, CODE).unwrap().retcode;
        let no_room = save(&mut full, OTHER_CODE).unwrap().retcode;
        let asked = save(&mut harness, OTHER_CODE);

        assert_eq!(visiting, Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0);
        assert_eq!(malformed, Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID.0);
        assert_eq!(own, Retcode::HOME_BLUEPRINT_SEARCH_SELF.0);
        assert_eq!(no_room, Retcode::HOME_BLUEPRINT_SLOT_FULL.0);
        assert_eq!(asked, None);
        assert!(calls(&mut away).is_empty());
        assert!(calls(&mut full).is_empty());
        let first_empty = LookupPurpose::Save {
            slot: BlueprintSlotId(1),
        };
        assert_eq!(calls(&mut harness), vec![lookup(OTHER_CODE, first_empty)]);
    }

    #[test]
    fn a_saved_code_fills_the_first_empty_slot_as_another_players() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        fill(&mut harness, 3, "0000000043");
        let found = found(FRIEND, CopyOption::Allowed);

        let saving = lookup(OTHER_CODE, saving_into(2));
        reply(&mut harness, saving, Ok(BlueprintReply::Found(found)));

        let rsp = harness
            .sent_of::<HomeSaveBlueprintToSlotRsp>()
            .pop()
            .unwrap();
        assert_eq!(rsp.retcode, 0);
        let info = rsp.slot_info.unwrap();
        assert_eq!((info.slot_id, info.share_code.as_str()), (2, OTHER_CODE));
        assert_eq!((info.scene_id, info.block_id), (EXTERIOR.0, 2));
        assert!(!info.is_copy_need_approval, "field 4 is the approval flag");
        let slot = &blueprints(&harness.world, harness.player).slots[&BlueprintSlotId(2)];
        assert_eq!(slot.origin, SlotOrigin::SavedFromOther);
        assert_eq!(slot.placement, placement(2));
    }

    #[test]
    fn a_save_of_an_unknown_or_uncopyable_code_or_into_a_full_set_is_refused() {
        let mut harness = at_home();
        let saving = lookup(OTHER_CODE, saving_into(1));
        let mut full = at_home();
        fill_every_slot(&mut full);
        let allowed = found(FRIEND, CopyOption::Allowed);
        let denied = found(FRIEND, CopyOption::Denied);

        let unknown = Err(Retcode::HOME_BLUEPRINT_NOT_EXIST);
        reply(&mut harness, saving.clone(), unknown);
        reply(
            &mut harness,
            saving.clone(),
            Ok(BlueprintReply::Found(denied)),
        );
        reply(&mut full, saving, Ok(BlueprintReply::Found(allowed)));

        let answers = harness.sent_of::<HomeSaveBlueprintToSlotRsp>();
        let codes: Vec<i32> = answers.iter().map(|rsp| rsp.retcode).collect();
        let invalid = Retcode::HOME_BLUEPRINT_SHARE_CODE_INVALID.0;
        assert_eq!(codes, vec![invalid, invalid]);
        assert!(blueprints(&harness.world, harness.player).slots.is_empty());
        let no_room = full.sent_of::<HomeSaveBlueprintToSlotRsp>().pop().unwrap();
        assert_eq!(no_room.retcode, Retcode::HOME_BLUEPRINT_SLOT_FULL.0);
    }

    fn saving_into(slot: u32) -> LookupPurpose {
        LookupPurpose::Save {
            slot: BlueprintSlotId(slot),
        }
    }

    #[test]
    fn saving_a_code_already_saved_is_refused_as_a_filled_slot() {
        let mut harness = at_home();
        fill_as(&mut harness, 2, OTHER_CODE, SlotOrigin::SavedFromOther);

        let again = save(&mut harness, OTHER_CODE).unwrap();

        assert_eq!(
            again.retcode,
            Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0
        );
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn two_saves_of_one_code_in_flight_fill_one_slot() {
        let mut harness = at_home();
        assert_eq!(save(&mut harness, OTHER_CODE), None);
        assert_eq!(save(&mut harness, OTHER_CODE), None);
        let allowed = || Ok(BlueprintReply::Found(found(FRIEND, CopyOption::Allowed)));

        for saving in calls(&mut harness) {
            reply(&mut harness, saving, allowed());
        }

        let answers = harness.sent_of::<HomeSaveBlueprintToSlotRsp>();
        let codes: Vec<i32> = answers.iter().map(|rsp| rsp.retcode).collect();
        let filled = Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0;
        assert_eq!(codes, vec![0, filled]);
        let slots = blueprints(&harness.world, harness.player).slots;
        assert_eq!(
            slots.keys().copied().collect::<Vec<_>>(),
            [BlueprintSlotId(1)]
        );
    }

    #[test]
    fn a_pending_save_and_a_pending_create_each_keep_their_slot_from_the_other() {
        let mut harness = at_home();
        fill(&mut harness, 1, CODE);
        let exterior = layout(EXTERIOR, vec![block(2, &[TABLE.0])]);

        let saving = save(&mut harness, OTHER_CODE);
        let into_saved = create(&mut harness, 2, exterior.clone());
        let created = create(&mut harness, 3, exterior);
        let no_room = save(&mut harness, "0000000043").unwrap().retcode;
        let pending = calls(&mut harness);
        for call in pending.clone() {
            let answer = match call {
                BlueprintRequest::Publish { .. } => BlueprintReply::Published {
                    share_code: "0000000044".to_owned(),
                },
                _ => BlueprintReply::Found(found(FRIEND, CopyOption::Allowed)),
            };
            reply(&mut harness, call, Ok(answer));
        }

        assert_eq!(saving, None);
        assert_eq!(
            into_saved,
            Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0
        );
        assert_eq!(created, 0);
        assert_eq!(no_room, Retcode::HOME_BLUEPRINT_SLOT_FULL.0);
        assert_eq!(pending[0], lookup(OTHER_CODE, saving_into(2)));
        let slots = blueprints(&harness.world, harness.player).slots;
        assert_eq!(slots[&BlueprintSlotId(2)].share_code, OTHER_CODE);
        assert_eq!(slots[&BlueprintSlotId(3)].share_code, "0000000044");
    }

    #[test]
    fn a_refused_save_gives_its_slot_back() {
        let mut harness = at_home();
        save(&mut harness, OTHER_CODE);
        for call in calls(&mut harness) {
            reply(&mut harness, call, Err(Retcode::HOME_BLUEPRINT_NOT_EXIST));
        }

        let created = create(
            &mut harness,
            1,
            layout(EXTERIOR, vec![block(2, &[TABLE.0])]),
        );

        assert_eq!(created, 0);
        assert_eq!(calls(&mut harness).len(), 1);
    }

    #[test]
    fn deleting_a_saved_slot_clears_it_without_touching_the_authors_code() {
        let mut harness = at_home();
        fill(&mut harness, 2, OTHER_CODE);
        let mut saved = blueprints(&harness.world, harness.player);
        let slot = saved.slots.get_mut(&BlueprintSlotId(2)).unwrap();
        slot.origin = SlotOrigin::SavedFromOther;
        harness.world.entity_mut(harness.player).insert(saved);
        let ctx = ctx(&harness);
        let req = HomeDeleteBlueprintReq {
            slot_id: 2,
            ..HomeDeleteBlueprintReq::default()
        };

        on_delete(&mut harness.world, &ctx, req);

        let rsp = harness.sent_of::<HomeDeleteBlueprintRsp>().pop().unwrap();
        assert_eq!((rsp.retcode, rsp.slot_id), (0, 2));
        assert!(calls(&mut harness).is_empty());
        assert!(blueprints(&harness.world, harness.player).slots.is_empty());
    }

    fn set_friend_option(
        harness: &mut Harness,
        allow: bool,
        confirm: bool,
    ) -> HomeSetBlueprintFriendOptionRsp {
        let ctx = ctx(harness);
        let req = HomeSetBlueprintFriendOptionReq {
            is_allow_friend_copy: allow,
            is_need_owner_confirm: confirm,
            ..HomeSetBlueprintFriendOptionReq::default()
        };
        let rsp = on_set_friend_option(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn info_notifies(harness: &mut Harness) -> Vec<(Recipient, bool, bool)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        let notifies = sent.into_iter().filter_map(|out| {
            let notify = HomeBlueprintInfoNotify::try_from(out.packet).ok()?;
            Some((
                out.to,
                notify.is_allow_friend_copy,
                notify.is_need_owner_confirm,
            ))
        });
        notifies.collect()
    }

    #[test]
    fn the_friend_option_is_kept_and_told_to_the_whole_home() {
        let mut harness = at_home();
        harness.sent();

        let rsp = set_friend_option(&mut harness, true, true);

        assert_eq!(rsp.retcode, 0);
        assert!(rsp.is_allow_friend_copy && rsp.is_need_owner_confirm);
        let option = FriendCopyOption {
            allow_copy: true,
            owner_confirms: true,
        };
        assert_eq!(
            blueprints(&harness.world, harness.player).friend_copy,
            option
        );
        assert_eq!(home_friend_copy(&harness.world), option);
        let everyone = Recipient::World { except: None };
        assert_eq!(info_notifies(&mut harness), [(everyone, true, true)]);
    }

    #[test]
    fn the_friend_option_outside_the_own_home_is_refused_and_still_echoed() {
        let mut harness = realm(Harness::in_home_of(FRIEND));
        harness.sent();

        let rsp = set_friend_option(&mut harness, true, false);

        let not_own = Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD;
        assert_eq!(rsp.retcode, not_own.0);
        assert!(rsp.is_allow_friend_copy && !rsp.is_need_owner_confirm);
        let kept = blueprints(&harness.world, harness.player).friend_copy;
        assert_eq!(kept, FriendCopyOption::default());
        assert!(info_notifies(&mut harness).is_empty());
    }

    #[test]
    fn the_info_notify_carries_the_home_owners_friend_option() {
        let mut harness = at_home();
        set_friend_option(&mut harness, true, false);
        harness.sent();

        notify_info(&mut harness.world, harness.player);

        let owner = Recipient::Player(UID);
        assert_eq!(info_notifies(&mut harness), [(owner, true, false)]);
    }

    #[test]
    fn a_visitor_with_the_owner_away_hears_the_option_off() {
        let mut harness = realm(Harness::in_home_of(FRIEND));
        let mut own = blueprints(&harness.world, harness.player);
        own.friend_copy.allow_copy = true;
        harness.world.entity_mut(harness.player).insert(own);
        harness.sent();

        notify_info(&mut harness.world, harness.player);

        let visitor = Recipient::Player(UID);
        assert_eq!(info_notifies(&mut harness), [(visitor, false, false)]);
    }

    #[test]
    fn an_apply_answer_with_no_apply_waiting_fails_and_echoes_it() {
        let mut harness = at_home();
        let ctx = ctx(&harness);
        let req = PlayerApplyCreateBlueprintResultReq {
            apply_uid: FRIEND.0,
            is_agreed: true,
            ..PlayerApplyCreateBlueprintResultReq::default()
        };

        let rsp = on_apply_result(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.apply_uid, FRIEND.0);
        assert!(rsp.is_agreed);
    }

    /// The requester in `FRIEND`'s home on `OTHER_FREE_MODULE`, `FRIEND` elsewhere.
    fn away(option: FriendCopyOption) -> Harness {
        let mut harness = Harness::in_home_of(FRIEND);
        set_realm(&mut harness, OTHER_FREE_MODULE);
        keep_home_option(&mut harness.world, option);
        harness
    }

    /// As `away`, with `FRIEND` standing in its home.
    fn visiting(option: FriendCopyOption) -> (Harness, Entity) {
        let mut harness = away(option);
        let owner = harness.join(FRIEND);
        let card = OnlinePlayerInfo {
            uid: FRIEND.0,
            nickname: FRIEND_NICKNAME.to_owned(),
            ..OnlinePlayerInfo::default()
        };
        harness.world.entity_mut(owner).insert(PlayerCard(card));

        (harness, owner)
    }

    fn owner_ctx(owner: Entity) -> HandlerCtx {
        HandlerCtx {
            uid: FRIEND,
            player: owner,
            client_seq: ClientSeq(9),
            sent_ms: None,
        }
    }

    fn friend_layout() -> HomeSceneArrangementInfo {
        layout(FRIEND_EXTERIOR, vec![block(1, &[])])
    }

    fn friend_publish(slot: u32) -> BlueprintRequest {
        BlueprintRequest::Publish {
            slot: BlueprintSlotId(slot),
            placement: Placement {
                module: HomeModuleId(OTHER_FREE_MODULE),
                scene: FRIEND_EXTERIOR,
                block: 1,
            },
            arrangement: friend_layout().encode_to_vec(),
        }
    }

    fn answer(harness: &mut Harness, owner: Entity, agreed: bool) -> i32 {
        let req = PlayerApplyCreateBlueprintResultReq {
            apply_uid: UID.0,
            is_agreed: agreed,
            ..PlayerApplyCreateBlueprintResultReq::default()
        };
        let rsp = on_apply_result(&mut harness.world, &owner_ctx(owner), req);
        assert_eq!((rsp.apply_uid, rsp.is_agreed), (UID.0, agreed));
        rsp.retcode
    }

    /// The `PlayerApplyCreateBlueprintResultNotify`s sent, with their recipient.
    fn results(
        sent: &[(Recipient, Packet)],
    ) -> Vec<(Recipient, PlayerApplyCreateBlueprintResultNotify)> {
        let decoded = sent.iter().filter_map(|(to, packet)| {
            let notify = PlayerApplyCreateBlueprintResultNotify::try_from(packet.clone()).ok()?;
            Some((to.clone(), notify))
        });
        decoded.collect()
    }

    fn agreed() -> PlayerApplyCreateBlueprintResultNotify {
        PlayerApplyCreateBlueprintResultNotify {
            target_uid: FRIEND.0,
            target_nickname: FRIEND_NICKNAME.to_owned(),
            is_agreed: true,
            ..PlayerApplyCreateBlueprintResultNotify::default()
        }
    }

    /// The `HomeCreateBlueprintRsp` retcodes sent, with their recipient.
    fn create_answers(sent: &[(Recipient, Packet)]) -> Vec<(Recipient, i32)> {
        let decoded = sent.iter().filter_map(|(to, packet)| {
            let rsp = HomeCreateBlueprintRsp::try_from(packet.clone()).ok()?;
            Some((to.clone(), rsp.retcode))
        });
        decoded.collect()
    }

    #[test]
    fn creating_in_a_friends_home_is_refused_while_friends_may_not_copy() {
        let (mut harness, owner) = visiting(FriendCopyOption::default());
        let not_allowed = Retcode::HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY.0;

        let closed = create(&mut harness, 1, friend_layout());
        let confirm_only = FriendCopyOption {
            allow_copy: false,
            owner_confirms: true,
        };
        keep_home_option(&mut harness.world, confirm_only);
        let still_closed = create(&mut harness, 1, friend_layout());
        blueprints_mut(&mut harness.world, owner).friend_copy = ALLOW;
        let owners_own = create(&mut harness, 1, friend_layout());

        assert_eq!([closed, still_closed, owners_own], [not_allowed; 3]);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn a_friends_create_fits_the_owners_realm_not_the_requesters() {
        let (mut harness, _) = visiting(ALLOW);

        let own_realm = create(&mut harness, 1, layout(EXTERIOR, vec![block(1, &[])]));
        let owners_realm = create(&mut harness, 1, friend_layout());

        assert_eq!(own_realm, Retcode::HOME_INVALID_CLIENT_PARAM.0);
        assert_eq!(owners_realm, 0);
        assert_eq!(calls(&mut harness), vec![friend_publish(1)]);
    }

    #[test]
    fn a_friends_create_reply_is_followed_by_the_agreed_result() {
        let (mut harness, _) = visiting(ALLOW);
        create(&mut harness, 1, friend_layout());
        let published = BlueprintReply::Published {
            share_code: CODE.to_owned(),
        };

        reply(&mut harness, friend_publish(1), Ok(published));
        let sent = harness.outbound();
        reply(&mut harness, friend_publish(2), Err(Retcode::FAIL));
        let failed = harness.outbound();

        let order: Vec<bool> = sent
            .iter()
            .map(|(_, packet)| matches!(packet, Packet::HomeCreateBlueprintRsp(_)))
            .collect();
        assert_eq!(order, vec![true, false]);
        assert_eq!(results(&sent), vec![(Recipient::Player(UID), agreed())]);
        let slot = &blueprints(&harness.world, harness.player).slots[&BlueprintSlotId(1)];
        assert_eq!(slot.placement.module, HomeModuleId(OTHER_FREE_MODULE));
        assert_eq!(failed.len(), 2);
        assert_eq!(results(&failed), vec![(Recipient::Player(UID), agreed())]);
    }

    #[test]
    fn an_own_realm_create_is_answered_by_its_reply_alone() {
        let mut harness = at_home();
        let published = BlueprintReply::Published {
            share_code: CODE.to_owned(),
        };

        let publish = BlueprintRequest::Publish {
            slot: BlueprintSlotId(1),
            placement: placement(2),
            arrangement: vec![1],
        };

        reply(&mut harness, publish, Ok(published));

        let sent = harness.outbound();
        assert_eq!(sent.len(), 1);
        assert!(results(&sent).is_empty());
    }

    #[test]
    fn with_owner_confirmation_a_friends_create_asks_the_owner_and_waits() {
        let (mut harness, _) = visiting(CONFIRM);
        let card = OnlinePlayerInfo {
            uid: UID.0,
            nickname: "Visitor".to_owned(),
            ..OnlinePlayerInfo::default()
        };
        let requester = harness.player;
        harness
            .world
            .entity_mut(requester)
            .insert(PlayerCard(card.clone()));

        let (ctx, home) = (ctx(&harness), home(&harness));
        on_create(
            &mut harness.world,
            &ctx,
            create_req(1, friend_layout()),
            &home,
        );
        let sent = harness.outbound();
        on_create(
            &mut harness.world,
            &ctx,
            create_req(1, friend_layout()),
            &home,
        );
        on_create(
            &mut harness.world,
            &ctx,
            create_req(2, friend_layout()),
            &home,
        );
        let refused = harness.outbound();

        let [(to, packet)] = sent.as_slice() else {
            panic!("one ask expected, got {sent:?}");
        };
        let ask = PlayerApplyCreateBlueprintNotify::try_from(packet.clone()).unwrap();
        assert_eq!(*to, Recipient::Player(FRIEND));
        assert_eq!(ask.src_player_info, Some(card));
        let retcodes: Vec<i32> = refused
            .iter()
            .filter_map(|(_, packet)| HomeCreateBlueprintRsp::try_from(packet.clone()).ok())
            .map(|rsp| rsp.retcode)
            .collect();
        let same_slot = Retcode::HOME_BLUEPRINT_SLOT_HAS_EXIST_SHARE_CODE.0;
        assert_eq!(retcodes, [same_slot, Retcode::FAIL.0]);
        assert!(results(&refused).is_empty());
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn a_create_refused_in_another_realm_is_followed_by_the_agreed_result() {
        let (mut harness, _) = visiting(FriendCopyOption::default());
        let mut own = at_home();

        let (friend_ctx, friend_home) = (ctx(&harness), home(&harness));
        let req = create_req(1, friend_layout());
        on_create(&mut harness.world, &friend_ctx, req, &friend_home);
        let sent = harness.outbound();
        let (own_ctx, own_home) = (ctx(&own), home(&own));
        let req = create_req(9, friend_layout());
        on_create(&mut own.world, &own_ctx, req, &own_home);
        let own_sent = own.outbound();

        let rsp = HomeCreateBlueprintRsp::try_from(sent[0].1.clone()).unwrap();
        let not_allowed = Retcode::HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY.0;
        assert_eq!((sent.len(), rsp.retcode), (2, not_allowed));
        assert_eq!(results(&sent), vec![(Recipient::Player(UID), agreed())]);
        assert_eq!(own_sent.len(), 1);
        assert!(results(&own_sent).is_empty());
    }

    #[test]
    fn the_owners_agreement_publishes_the_held_create() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        let answered = answer(&mut harness, owner, true);
        let pushed = calls(&mut harness);
        let published = BlueprintReply::Published {
            share_code: CODE.to_owned(),
        };
        reply(&mut harness, friend_publish(1), Ok(published));
        let sent = harness.outbound();

        assert_eq!(answered, 0);
        assert_eq!(pushed, vec![friend_publish(1)]);
        assert!(matches!(sent[0].1, Packet::HomeCreateBlueprintRsp(_)));
        assert_eq!(results(&sent), vec![(Recipient::Player(UID), agreed())]);
        assert_eq!(answer(&mut harness, owner, true), Retcode::FAIL.0);
    }

    #[test]
    fn an_agreement_after_copies_were_turned_off_refuses_the_apply() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        keep_home_option(&mut harness.world, FriendCopyOption::default());
        let answered = answer(&mut harness, owner, true);
        let sent = harness.outbound();

        assert_eq!(answered, 0);
        assert!(calls(&mut harness).is_empty());
        let not_allowed = Retcode::HOME_BLUEPRINT_NOT_ALLOW_FRIEND_COPY.0;
        assert_eq!(
            create_answers(&sent),
            [(Recipient::Player(UID), not_allowed)]
        );
        assert_eq!(sent.len(), 1);
        assert!(!is_held(&harness.world, harness.player, BlueprintSlotId(1)));
    }

    #[test]
    fn the_owners_refusal_frees_the_slot_and_answers_the_create_rejected() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        let answered = answer(&mut harness, owner, false);
        let sent = harness.outbound();
        keep_home_option(&mut harness.world, ALLOW);
        let again = create(&mut harness, 1, friend_layout());

        assert_eq!(answered, 0);
        assert_eq!(sent.len(), 1);
        let rejected = Retcode::HOME_BLUEPRINT_OWNER_REJECT_COPY.0;
        assert_eq!(create_answers(&sent), [(Recipient::Player(UID), rejected)]);
        assert_eq!(again, 0);
        assert_eq!(calls(&mut harness), vec![friend_publish(1)]);
    }

    #[test]
    fn an_unanswered_apply_runs_out_after_ten_seconds() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        harness.advance_secs(9);
        let early = harness.outbound();
        harness.advance_secs(1);
        let ran_out = harness.outbound();

        assert!(early.is_empty());
        assert_eq!(ran_out.len(), 1);
        let timeout = Retcode::HOME_BLUEPRINT_REPLY_TIMEOUT.0;
        assert_eq!(
            create_answers(&ran_out),
            [(Recipient::Player(UID), timeout)]
        );
        assert_eq!(answer(&mut harness, owner, true), Retcode::FAIL.0);
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn the_owner_leaving_the_home_keeps_the_apply_for_its_answer_from_elsewhere() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        harness.leave(owner);
        let sent = harness.outbound();
        let answered = answer_away(&mut harness, true);

        assert!(sent.is_empty(), "{sent:?}");
        assert_eq!(answered, 0);
        assert_eq!(calls(&mut harness), vec![friend_publish(1)]);
    }

    fn answer_away(harness: &mut Harness, agreed: bool) -> i32 {
        let req = PlayerApplyCreateBlueprintResultReq {
            apply_uid: UID.0,
            is_agreed: agreed,
            ..PlayerApplyCreateBlueprintResultReq::default()
        };
        let rsp = on_apply_result_away(&mut harness.world, FRIEND, req);
        assert_eq!((rsp.apply_uid, rsp.is_agreed), (UID.0, agreed));
        rsp.retcode
    }

    fn asked_away(harness: &mut Harness) -> Vec<AwayOwnerCall> {
        harness.settle();
        harness.recorded::<AwayOwnerCall>()
    }

    #[test]
    fn a_friend_copies_by_the_homes_option_with_the_owner_elsewhere() {
        let mut harness = away(ALLOW);

        let created = create(&mut harness, 1, friend_layout());
        let pushed = calls(&mut harness);
        notify_info(&mut harness.world, harness.player);

        assert_eq!(created, 0);
        assert_eq!(pushed, vec![friend_publish(1)]);
        let visitor = Recipient::Player(UID);
        assert_eq!(info_notifies(&mut harness), [(visitor, true, false)]);
    }

    #[test]
    fn with_the_owner_elsewhere_the_apply_is_asked_through_the_game() {
        let mut harness = away(CONFIRM);
        let (ctx, home) = (ctx(&harness), home(&harness));

        on_create(
            &mut harness.world,
            &ctx,
            create_req(1, friend_layout()),
            &home,
        );
        let sent = harness.outbound();
        let asked = asked_away(&mut harness);

        assert!(sent.is_empty(), "{sent:?}");
        let [call] = asked.as_slice() else {
            panic!("one call expected, got {asked:?}");
        };
        assert_eq!((call.owner, call.requester), (FRIEND, UID));
        assert!(is_held(&harness.world, harness.player, BlueprintSlotId(1)));
        assert!(calls(&mut harness).is_empty());
    }

    #[test]
    fn an_unreachable_owner_ends_the_apply_as_owner_offline() {
        let mut harness = away(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        owner_unreachable(&mut harness.world, UID);
        let sent = harness.outbound();
        owner_unreachable(&mut harness.world, UID);

        let offline = Retcode::HOME_OWNER_OFFLINE.0;
        assert_eq!(create_answers(&sent), [(Recipient::Player(UID), offline)]);
        assert_eq!(sent.len(), 1);
        assert!(harness.outbound().is_empty());
        assert!(!is_held(&harness.world, harness.player, BlueprintSlotId(1)));
        assert_eq!(answer_away(&mut harness, true), Retcode::FAIL.0);
    }

    #[test]
    fn the_owners_answer_from_elsewhere_reaches_its_apply() {
        let mut agreeing = away(CONFIRM);
        let mut refusing = away(CONFIRM);
        create(&mut agreeing, 1, friend_layout());
        create(&mut refusing, 1, friend_layout());
        refusing.outbound();

        let agreed = answer_away(&mut agreeing, true);
        let pushed = calls(&mut agreeing);
        let late = answer_away(&mut agreeing, true);
        let refused_answer = answer_away(&mut refusing, false);
        let sent = refusing.outbound();

        assert_eq!((agreed, late), (0, Retcode::FAIL.0));
        assert_eq!(pushed, vec![friend_publish(1)]);
        assert_eq!(refused_answer, 0);
        let rejected = Retcode::HOME_BLUEPRINT_OWNER_REJECT_COPY.0;
        assert_eq!(create_answers(&sent), [(Recipient::Player(UID), rejected)]);
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn a_run_out_with_the_owner_elsewhere_answers_the_create_here() {
        let mut harness = away(CONFIRM);
        create(&mut harness, 1, friend_layout());
        asked_away(&mut harness);
        harness.outbound();

        harness.advance_secs(10);
        let sent = harness.outbound();
        let asked = asked_away(&mut harness);

        let timeout = Retcode::HOME_BLUEPRINT_REPLY_TIMEOUT.0;
        assert_eq!(create_answers(&sent), [(Recipient::Player(UID), timeout)]);
        assert_eq!(sent.len(), 1);
        assert!(asked.is_empty(), "{asked:?}");
        assert!(!is_held(&harness.world, harness.player, BlueprintSlotId(1)));
        assert_eq!(answer_away(&mut harness, true), Retcode::FAIL.0);
    }

    #[test]
    fn the_requester_leaving_drops_its_apply_without_a_word() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        harness.outbound();

        let requester = harness.player;
        harness.leave(requester);
        let sent = harness.outbound();

        assert!(sent.is_empty(), "{sent:?}");
        assert!(!is_held(&harness.world, requester, BlueprintSlotId(1)));
        assert_eq!(answer(&mut harness, owner, true), Retcode::FAIL.0);
    }

    #[test]
    fn an_apply_answer_outside_the_own_home_is_refused() {
        let (mut harness, owner) = visiting(CONFIRM);
        create(&mut harness, 1, friend_layout());
        let requester_ctx = ctx(&harness);
        let req = PlayerApplyCreateBlueprintResultReq {
            apply_uid: UID.0,
            is_agreed: true,
            ..PlayerApplyCreateBlueprintResultReq::default()
        };

        let rsp = on_apply_result(&mut harness.world, &requester_ctx, req);

        assert_eq!(rsp.retcode, Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD.0);
        assert_eq!(answer(&mut harness, owner, true), 0);
    }
}
