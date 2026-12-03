//! Server buffs, official `BuffComp` on each avatar and the team buffs of `PlayerAvatarComp`.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::server_buff_change_notify::ServerBuffChangeType;
use open_shen_proto::game::{
    AvatarEnterSceneInfo, SceneEntityInfo, SceneTeamAvatar, ServerBuff, ServerBuffChangeNotify,
    scene_entity_info,
};
use open_shen_resources::{BuffRow, BuffStackType, ServerBuffType};
use open_shen_types::Guid;
use open_shen_world_scene::events::{LeftScene, SceneTeamChanged};
use open_shen_world_scene::team::on_field;
use tracing::debug;

use crate::error::CombatError;
use crate::props::notify::avatar_owner;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BuffId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerBuffUid(pub u32);

/// Official `Buff`'s clock, in the player's game time (`PausableClock`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffTime {
    Permanent,
    Until(u64),
    /// The time left, while its player is out of any scene or just loaded.
    Paused(u64),
}

impl BuffTime {
    pub(crate) fn is_expired(self, now_ms: u64) -> bool {
        matches!(self, Self::Until(at) if now_ms >= at)
    }

    /// `None` once it ran out.
    pub(crate) fn left_ms(self, now_ms: u64) -> Option<u64> {
        match self {
            Self::Permanent => Some(0),
            Self::Until(at) => Some(at.saturating_sub(now_ms)).filter(|left| *left > 0),
            Self::Paused(left) => Some(left).filter(|left| *left > 0),
        }
    }

    fn pause(self, now_ms: u64) -> Self {
        match self {
            Self::Until(at) => Self::Paused(at.saturating_sub(now_ms)),
            other => other,
        }
    }

    fn resume(self, now_ms: u64) -> Self {
        match self {
            Self::Paused(left) => Self::Until(now_ms.saturating_add(left)),
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffSource {
    Own(BuffTime),
    /// A copy of one of the player's `TeamBuffs`, which keeps its time.
    Team,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub source: BuffSource,
    /// Server allocated: the smallest id no other buff of this avatar holds.
    pub modifier_id: u32,
    /// False until the client reports the modifier (official `onadded_avatars_set_`).
    pub modifier_added: bool,
}

/// On an avatar: its own buffs and its copies of the team buffs, in add order.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ServerBuffs(pub(crate) Vec<AvatarBuff>);

impl ServerBuffs {
    pub fn iter(&self) -> impl Iterator<Item = &AvatarBuff> {
        self.0.iter()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamBuff {
    pub uid: ServerBuffUid,
    pub id: BuffId,
    pub time: BuffTime,
    /// Official `onadded_avatars_set_`: only a report takes a guid out, not leaving the field.
    pub pending: Vec<Guid>,
}

/// On the player: the team buffs and the buff uid counter (official `last_server_buff_uid_`).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TeamBuffs {
    pub(crate) last_uid: u32,
    pub(crate) buffs: Vec<TeamBuff>,
}

impl TeamBuffs {
    pub fn iter(&self) -> impl Iterator<Item = &TeamBuff> {
        self.buffs.iter()
    }
}

/// The row fields the add rules read; copied so the pack is not borrowed across writes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule {
    pub(crate) time_s: f32,
    pub(crate) group: u32,
    pub(crate) stack: BuffStackType,
}

impl Rule {
    pub(crate) fn of(row: &BuffRow) -> Self {
        Self {
            time_s: row.time_s,
            group: row.group_id,
            stack: row.stack_type,
        }
    }

    /// Official `Buff::start`: below 0 is permanent, else the given time or `(int)(1000 * time)`.
    pub(crate) fn start(self, duration_ms: u32, now_ms: u64) -> BuffTime {
        if self.time_s < 0.0 {
            return BuffTime::Permanent;
        }
        let duration_ms = match duration_ms {
            0 => (1000.0 * self.time_s) as i32 as u32,
            given => given,
        };
        BuffTime::Until(now_ms.saturating_add(duration_ms.into()))
    }
}

fn rule(world: &World, buff: BuffId, kind: ServerBuffType) -> Result<Rule, CombatError> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .item()
        .buffs
        .get(buff.0)
        .ok_or(CombatError::UnknownBuff(buff))?;
    if row.server_buff_type != kind {
        return Err(CombatError::WrongBuffType(buff));
    }
    Ok(Rule::of(row))
}

fn group_of(world: &World, buff: BuffId) -> u32 {
    let data = &world.resource::<GameData>().0;
    data.item().buffs.get(buff.0).map_or(0, |row| row.group_id)
}

pub(crate) fn type_code(world: &World, buff: BuffId) -> u32 {
    let data = &world.resource::<GameData>().0;
    data.item()
        .buffs
        .get(buff.0)
        .map_or(0, |row| row.server_buff_type.code())
}

fn now_ms(world: &World, player: Entity) -> Result<u64, CombatError> {
    world
        .get::<PausableClock>(player)
        .map(PausableClock::now_ms)
        .ok_or(CombatError::NoPlayerClock(player))
}

/// Official `BuffComp::addBuff(id, time)`; `duration_ms` 0 takes the row's `time`.
pub fn add_avatar_buff(
    world: &mut World,
    avatar: Entity,
    buff: BuffId,
    duration_ms: u32,
) -> Result<(), CombatError> {
    let rule = rule(world, buff, ServerBuffType::Avatar)?;
    let (player, _) = owner_of(world, avatar).ok_or(CombatError::NoPlayerClock(avatar))?;
    let now = now_ms(world, player)?;
    let time = rule.start(duration_ms, now);

    match rule.stack {
        BuffStackType::Refresh => del_avatar_buff(world, avatar, buff),
        BuffStackType::Extend if extend_own(world, avatar, player, buff, time, now) => {
            return Ok(());
        }
        BuffStackType::Extend | BuffStackType::Stack => {}
    }
    del_avatar_group(world, avatar, rule.group, buff);
    let uid = next_uid(world, player);
    attach(
        world,
        avatar,
        uid,
        buff,
        BuffSource::Own(time),
        Pending::Yes,
    );
    schedule_expiry(world, player, avatar, time, now);
    sweep_avatar(world, avatar);
    Ok(())
}

/// Official `PlayerAvatarComp::addTeamBuff`; `duration_ms` 0 takes the row's `time`.
pub fn add_team_buff(
    world: &mut World,
    player: Entity,
    buff: BuffId,
    duration_ms: u32,
) -> Result<(), CombatError> {
    let rule = rule(world, buff, ServerBuffType::Team)?;
    let now = now_ms(world, player)?;
    let time = rule.start(duration_ms, now);

    match rule.stack {
        BuffStackType::Refresh => del_team_buff(world, player, |_, id| id == buff),
        BuffStackType::Extend if extend_team(world, player, buff, time, now) => return Ok(()),
        BuffStackType::Extend | BuffStackType::Stack => {}
    }
    let group = rule.group;
    del_team_buff(world, player, |world, id| {
        group != 0 && id != buff && group_of(world, id) == group
    });
    let uid = next_uid(world, player);
    let field = on_field(world, player);
    let pending = field
        .iter()
        .filter_map(|avatar| world.get::<ObjectGuid>(*avatar).map(|guid| guid.0))
        .collect();
    let team = TeamBuff {
        uid,
        id: buff,
        time,
        pending,
    };
    world
        .entity_mut(player)
        .entry::<TeamBuffs>()
        .or_default()
        .into_mut()
        .buffs
        .push(team);
    for avatar in field {
        attach(world, avatar, uid, buff, BuffSource::Team, Pending::Yes);
    }
    schedule_expiry(world, player, player, time, now);
    sweep_team(world, player);
    Ok(())
}

/// Official `PlayerAvatarComp::addServerBuff`: the row type picks the avatar or its team.
pub fn add_server_buff(
    world: &mut World,
    avatar: Entity,
    buff: BuffId,
    duration_ms: u32,
) -> Result<(), CombatError> {
    let data = &world.resource::<GameData>().0;
    let row = data.item().buffs.get(buff.0);
    let kind = row.ok_or(CombatError::UnknownBuff(buff))?.server_buff_type;

    match kind {
        ServerBuffType::Avatar => add_avatar_buff(world, avatar, buff, duration_ms),
        ServerBuffType::Team => {
            let (player, _) = owner_of(world, avatar).ok_or(CombatError::NoPlayerClock(avatar))?;
            add_team_buff(world, player, buff, duration_ms)
        }
        ServerBuffType::None | ServerBuffType::Other => Err(CombatError::WrongBuffType(buff)),
    }
}

/// Official `Buff::extend`: only a running buff moves; a held one counts as extended anyway.
fn extend_own(
    world: &mut World,
    avatar: Entity,
    player: Entity,
    buff: BuffId,
    time: BuffTime,
    now: u64,
) -> bool {
    let Some(mut buffs) = world.get_mut::<ServerBuffs>(avatar) else {
        return false;
    };
    let Some(held) = buffs.0.iter_mut().find(|held| held.id == buff) else {
        return false;
    };
    let BuffSource::Own(held_time) = &mut held.source else {
        return true;
    };
    let Some(extended) = extended(*held_time, time, now) else {
        return true;
    };
    *held_time = extended;
    schedule_expiry(world, player, avatar, extended, now);
    true
}

fn extend_team(world: &mut World, player: Entity, buff: BuffId, time: BuffTime, now: u64) -> bool {
    let Some(mut team) = world.get_mut::<TeamBuffs>(player) else {
        return false;
    };
    let Some(held) = team.buffs.iter_mut().find(|held| held.id == buff) else {
        return false;
    };
    let Some(extended) = extended(held.time, time, now) else {
        return true;
    };
    held.time = extended;
    schedule_expiry(world, player, player, extended, now);
    true
}

/// The held expiry plus the new buff's duration; `None` for a paused or permanent one.
pub(crate) fn extended(held: BuffTime, time: BuffTime, now: u64) -> Option<BuffTime> {
    let (BuffTime::Until(held_at), BuffTime::Until(at)) = (held, time) else {
        return None;
    };
    Some(BuffTime::Until(held_at.saturating_add(at - now)))
}

fn next_uid(world: &mut World, player: Entity) -> ServerBuffUid {
    let mut entity = world.entity_mut(player);
    let mut team = entity.entry::<TeamBuffs>().or_default().into_mut();
    team.last_uid += 1;
    ServerBuffUid(team.last_uid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Yes,
    No,
}

/// Official `internalAddBuff` and `notifyBuffAdd`: a fresh modifier id, then the avatar's notify.
fn attach(
    world: &mut World,
    avatar: Entity,
    uid: ServerBuffUid,
    id: BuffId,
    source: BuffSource,
    pending: Pending,
) {
    let mut entity = world.entity_mut(avatar);
    let mut buffs = entity.entry::<ServerBuffs>().or_default().into_mut();
    let modifier_id = smallest_unused_modifier(&buffs);
    let added = AvatarBuff {
        uid,
        id,
        source,
        modifier_id,
        modifier_added: pending == Pending::No,
    };
    buffs.0.push(added);

    notify(world, avatar, ServerBuffChangeType::ADD_SERVER_BUFF, &added);
}

/// Official `getSmallestUnusedServerModifierId`.
fn smallest_unused_modifier(buffs: &ServerBuffs) -> u32 {
    (1..)
        .find(|id| buffs.iter().all(|buff| buff.modifier_id != *id))
        .expect("an avatar holds fewer than u32::MAX buffs")
}

fn notify(world: &mut World, avatar: Entity, change: ServerBuffChangeType, buff: &AvatarBuff) {
    let Some((guid, uid)) = avatar_owner(world, avatar) else {
        return;
    };
    let notify = ServerBuffChangeNotify {
        server_buff_change_type: change,
        avatar_guid_list: vec![guid],
        server_buff_list: vec![to_client(world, buff)],
        ..ServerBuffChangeNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `Buff::toClient` with the avatar's guid.
fn to_client(world: &World, buff: &AvatarBuff) -> ServerBuff {
    ServerBuff {
        server_buff_uid: buff.uid.0,
        server_buff_id: buff.id.0,
        server_buff_type: type_code(world, buff.id),
        instanced_modifier_id: buff.modifier_id,
        is_modifier_added: buff.modifier_added,
        ..ServerBuff::default()
    }
}

/// Removes the avatar's entries `doomed` picks, each with its own `DEL` notify.
fn detach(world: &mut World, avatar: Entity, doomed: impl Fn(&World, &AvatarBuff) -> bool) {
    let Some(buffs) = world.get::<ServerBuffs>(avatar) else {
        return;
    };
    let (gone, kept): (Vec<AvatarBuff>, Vec<AvatarBuff>) =
        buffs.0.iter().partition(|buff| doomed(world, buff));
    if gone.is_empty() {
        return;
    }
    world.entity_mut(avatar).insert(ServerBuffs(kept));

    for buff in &gone {
        notify(world, avatar, ServerBuffChangeType::DEL_SERVER_BUFF, buff);
    }
}

/// Official `BuffComp::delBuff`: every entry of the id, team copies included.
pub fn del_avatar_buff(world: &mut World, avatar: Entity, buff: BuffId) {
    detach(world, avatar, |_, held| held.id == buff);
}

/// Official `BuffComp::delAllBuffByGroupId`, which also reaches the avatar's team copies.
fn del_avatar_group(world: &mut World, avatar: Entity, group: u32, except: BuffId) {
    if group == 0 {
        return;
    }
    detach(world, avatar, |world, held| {
        held.id != except && group_of(world, held.id) == group
    });
}

/// Official `delTeamBuff` for each id `doomed` picks: off the player, then off every copy.
fn del_team_buff(world: &mut World, player: Entity, doomed: impl Fn(&World, BuffId) -> bool) {
    let Some(team) = world.get::<TeamBuffs>(player) else {
        return;
    };
    let ids: Vec<BuffId> = team
        .buffs
        .iter()
        .map(|buff| buff.id)
        .filter(|id| doomed(world, *id))
        .collect();
    if ids.is_empty() {
        return;
    }
    if let Some(mut team) = world.get_mut::<TeamBuffs>(player) {
        team.buffs.retain(|buff| !ids.contains(&buff.id));
    }

    // Not `on_field`: 041's leave takes every avatar off the field before `LeftScene`.
    for avatar in avatars_of(world, player) {
        detach(world, avatar, |_, held| ids.contains(&held.id));
    }
}

/// Official `PlayerAvatarComp::delTeamBuff` for one id.
pub fn del_team_buff_id(world: &mut World, player: Entity, buff: BuffId) {
    del_team_buff(world, player, |_, id| id == buff);
}

/// Official `PlayerAvatarComp::delAllBuffs`: the team buffs, then every buff of the field avatars.
pub fn del_all_buffs(world: &mut World, player: Entity) {
    if let Some(mut team) = world.get_mut::<TeamBuffs>(player) {
        team.buffs.clear();
    }

    let field = on_field(world, player);
    for avatar in avatars_of(world, player) {
        let all = field.contains(&avatar);
        detach(world, avatar, |_, held| {
            all || held.source == BuffSource::Team
        });
    }
}

/// Official `BuffComp::onMsTimer`: the avatar's own expired buffs go.
fn sweep_avatar(world: &mut World, avatar: Entity) {
    let Some(now) = owner_of(world, avatar).and_then(|(player, _)| now_ms(world, player).ok())
    else {
        return;
    };
    detach(
        world,
        avatar,
        |_, held| matches!(held.source, BuffSource::Own(time) if time.is_expired(now)),
    );
}

/// Official `checkAvatarBuff`: expired team buffs go from the player and every avatar holding them.
fn sweep_team(world: &mut World, player: Entity) {
    let (Ok(now), Some(team)) = (now_ms(world, player), world.get::<TeamBuffs>(player)) else {
        return;
    };
    let expired: Vec<ServerBuffUid> = team
        .buffs
        .iter()
        .filter(|buff| buff.time.is_expired(now))
        .map(|buff| buff.uid)
        .collect();
    if expired.is_empty() {
        return;
    }
    if let Some(mut team) = world.get_mut::<TeamBuffs>(player) {
        team.buffs.retain(|buff| !expired.contains(&buff.uid));
    }

    for avatar in avatars_of(world, player) {
        detach(world, avatar, |_, held| {
            held.source == BuffSource::Team && expired.contains(&held.uid)
        });
    }
}

/// Every avatar of the player holding a buff, field or not.
fn avatars_of(world: &World, player: Entity) -> Vec<Entity> {
    let Some(mut holders) = world.try_query_filtered::<Entity, With<ServerBuffs>>() else {
        return Vec::new();
    };
    holders
        .iter(world)
        .filter(|avatar| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .collect()
}

const OWN_EXPIRY: u64 = 0;
const TEAM_EXPIRY: u64 = 1;

/// A game clock timer at the expiry; an extended or deleted buff leaves a timer that finds nothing.
fn schedule_expiry(world: &mut World, player: Entity, holder: Entity, time: BuffTime, now: u64) {
    let BuffTime::Until(at) = time else {
        return;
    };
    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: Duration::from_millis(at.saturating_sub(now)),
        repeat: Repeat::Once,
        owner: holder,
        callback: on_expiry,
        payload: if holder == player {
            TEAM_EXPIRY
        } else {
            OWN_EXPIRY
        },
    };
    if let Err(error) = schedule(world, spec) {
        debug!("{holder}'s buff expiry was not scheduled: {error}");
    }
}

fn on_expiry(world: &mut World, fired: Fired) {
    match fired.payload {
        TEAM_EXPIRY => sweep_team(world, fired.owner),
        _ => sweep_avatar(world, fired.owner),
    }
}

/// Official `BuffComp::toClient`, for the appear infos and the life state notifies.
pub fn server_buff_list(world: &World, avatar: Entity) -> Vec<ServerBuff> {
    world
        .get::<ServerBuffs>(avatar)
        .map(|buffs| buffs.iter().map(|buff| to_client(world, buff)).collect())
        .unwrap_or_default()
}

/// Official `BuffComp::tryRecordModifierAdded`, for 044's `META_MODIFIER_CHANGE`.
pub fn record_modifier_added(world: &mut World, avatar: Entity, uid: ServerBuffUid) {
    let Some(mut buffs) = world.get_mut::<ServerBuffs>(avatar) else {
        return;
    };
    let Some(buff) = buffs.0.iter_mut().find(|buff| buff.uid == uid) else {
        return;
    };
    buff.modifier_added = true;
    if buff.source != BuffSource::Team {
        return;
    }

    let (Some(guid), Some((player, _))) =
        (world.get::<ObjectGuid>(avatar), owner_of(world, avatar))
    else {
        return;
    };
    let guid = guid.0;
    let Some(mut team) = world.get_mut::<TeamBuffs>(player) else {
        return;
    };
    if let Some(held) = team.buffs.iter_mut().find(|held| held.uid == uid) {
        held.pending.retain(|pending| *pending != guid);
    }
}

/// Official `getInstancedModifierIdByBuffUid`; 0 for a uid the avatar does not hold.
pub fn buff_modifier_id(world: &World, avatar: Entity, uid: ServerBuffUid) -> u32 {
    world
        .get::<ServerBuffs>(avatar)
        .and_then(|buffs| buffs.iter().find(|buff| buff.uid == uid))
        .map_or(0, |buff| buff.modifier_id)
}

/// Official `onRemoveFromSceneTeam`, then `onAddToSceneTeam`, for every avatar of the player.
pub(crate) fn on_team_changed(world: &mut World, changed: &SceneTeamChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(changed.uid) else {
        return;
    };
    let field = on_field(world, player);
    for avatar in avatars_of(world, player) {
        if !field.contains(&avatar) {
            detach(world, avatar, |_, held| held.source == BuffSource::Team);
        }
    }
    give_team_buffs(world, player, &field);
}

/// Official `addAllTeamBuffToAvatar`: every live team buff an avatar lacks, pending if listed.
fn give_team_buffs(world: &mut World, player: Entity, avatars: &[Entity]) {
    let (Ok(now), Some(team)) = (now_ms(world, player), world.get::<TeamBuffs>(player)) else {
        return;
    };
    let live: Vec<TeamBuff> = team
        .buffs
        .iter()
        .filter(|buff| !buff.time.is_expired(now))
        .cloned()
        .collect();
    for &avatar in avatars {
        for buff in &live {
            let held = world
                .get::<ServerBuffs>(avatar)
                .is_some_and(|buffs| buffs.iter().any(|held| held.uid == buff.uid));
            if held {
                continue;
            }
            let listed = world
                .get::<ObjectGuid>(avatar)
                .is_some_and(|guid| buff.pending.contains(&guid.0));
            let pending = if listed { Pending::Yes } else { Pending::No };
            attach(world, avatar, buff.uid, buff.id, BuffSource::Team, pending);
        }
    }
}

/// Official `PlayerAvatarComp::onLeaveScene`: leave scene team buffs go, the rest pause.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(left.uid) else {
        return;
    };
    del_team_buff(world, player, |world, id| {
        let data = &world.resource::<GameData>().0;
        data.item()
            .buffs
            .get(id.0)
            .is_some_and(|row| row.is_del_when_leave_scene)
    });

    let Ok(now) = now_ms(world, player) else {
        return;
    };
    if let Some(mut team) = world.get_mut::<TeamBuffs>(player) {
        for buff in &mut team.buffs {
            buff.time = buff.time.pause(now);
        }
    }
}

/// Official `tryRecoverAllTeamBuff` and `tryRecoverAllBuff` at the scene entry.
pub(crate) fn recover_on_entry(world: &mut World, player: Entity) {
    let Ok(now) = now_ms(world, player) else {
        return;
    };
    let mut resumed = Vec::new();
    if let Some(mut team) = world.get_mut::<TeamBuffs>(player) {
        for buff in &mut team.buffs {
            let time = buff.time.resume(now);
            if time != buff.time {
                resumed.push((player, time));
            }
            buff.time = time;
        }
    }
    for avatar in avatars_of(world, player) {
        let Some(mut buffs) = world.get_mut::<ServerBuffs>(avatar) else {
            continue;
        };
        for buff in &mut buffs.0 {
            if let BuffSource::Own(time) = &mut buff.source {
                let resumed_time = time.resume(now);
                if resumed_time != *time {
                    resumed.push((avatar, resumed_time));
                }
                *time = resumed_time;
            }
        }
    }
    for (holder, time) in resumed {
        schedule_expiry(world, player, holder, time, now);
    }

    let field = on_field(world, player);
    give_team_buffs(world, player, &field);
    sweep_team(world, player);
    for avatar in field {
        sweep_avatar(world, avatar);
    }
}

pub(crate) fn fill_entity_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    if let Some(scene_entity_info::Entity::Avatar(avatar_info)) = &mut info.entity {
        avatar_info.server_buff_list = server_buff_list(world, entity);
    }
}

pub(crate) fn fill_enter_info(world: &World, avatar: Entity, info: &mut AvatarEnterSceneInfo) {
    info.server_buff_list = server_buff_list(world, avatar);
}

pub(crate) fn fill_team_avatar(world: &World, avatar: Entity, entry: &mut SceneTeamAvatar) {
    entry.server_buff_list = server_buff_list(world, avatar);
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Arc;

    use open_shen_resources::{ItemTables, ResourcePack, Table};

    use super::*;

    pub const HEAL: BuffId = BuffId(100_101);
    pub const HEAL_2: BuffId = BuffId(100_102);
    pub const SHIELD: BuffId = BuffId(150_401);
    pub const EXTENDED: BuffId = BuffId(900_001);
    pub const STACKED: BuffId = BuffId(900_002);
    pub const FOREVER: BuffId = BuffId(900_003);
    pub const LEAVES: BuffId = BuffId(900_004);
    pub const UNTYPED: BuffId = BuffId(900_005);

    fn row(id: BuffId, kind: ServerBuffType, time_s: f32, group_id: u32) -> BuffRow {
        BuffRow {
            server_buff_id: id.0,
            server_buff_type: kind,
            time_s,
            group_id,
            is_persistent: true,
            ..BuffRow::default()
        }
    }

    /// 7.2's first two avatar heals and team shield, then made-up rows for the other rules.
    pub fn buff_rows() -> Vec<BuffRow> {
        vec![
            row(HEAL, ServerBuffType::Avatar, 31.0, 10),
            row(HEAL_2, ServerBuffType::Avatar, 31.0, 10),
            row(SHIELD, ServerBuffType::Team, 300.0, 12),
            BuffRow {
                stack_type: BuffStackType::Extend,
                ..row(EXTENDED, ServerBuffType::Avatar, 10.0, 0)
            },
            BuffRow {
                stack_type: BuffStackType::Stack,
                ..row(STACKED, ServerBuffType::Team, 10.0, 0)
            },
            row(FOREVER, ServerBuffType::Avatar, -1.0, 0),
            BuffRow {
                is_del_when_leave_scene: true,
                is_persistent: false,
                ..row(LEAVES, ServerBuffType::Team, 60.0, 0)
            },
            row(UNTYPED, ServerBuffType::None, 10.0, 0),
        ]
    }

    pub fn insert_buff_data(world: &mut World) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            buffs: Table::from_rows("buffs", buff_rows()).unwrap(),
            ..ItemTables::default()
        });
        world.insert_resource(GameData(Arc::new(pack)));
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{FightProp, Guid, UnixMillis};

    use super::testing::*;
    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, START, Scene};

    const SECOND: Guid = Guid::new(OWNER, 8);

    /// The owner's two avatars on the field, its clock at 1000 s.
    fn stage() -> (Scene, Entity, Entity) {
        let mut scene = Scene::new();
        insert_buff_data(&mut scene.world);
        let props = || with_base(&[(FightProp::BaseHp, 1000.0)]);
        let first = scene.avatar(props());
        let second = scene.avatar_with(SECOND, props());
        scene.field(first, 0);
        scene.field(second, 1);
        let player = scene.player;
        scene
            .world
            .entity_mut(player)
            .insert(PausableClock::new(1_000_000, START));
        (scene, first, second)
    }

    fn changes(scene: &mut Scene) -> Vec<(ServerBuffChangeType, u64, ServerBuff)> {
        scene
            .sent::<ServerBuffChangeNotify>()
            .into_iter()
            .map(|(_, notify)| {
                let guid = notify.avatar_guid_list[0];
                let buff = notify.server_buff_list[0].clone();
                (notify.server_buff_change_type, guid, buff)
            })
            .collect()
    }

    fn held(scene: &Scene, avatar: Entity) -> Vec<(BuffId, BuffSource)> {
        scene
            .world
            .get::<ServerBuffs>(avatar)
            .map(|buffs| buffs.iter().map(|buff| (buff.id, buff.source)).collect())
            .unwrap_or_default()
    }

    fn team(scene: &Scene) -> Vec<TeamBuff> {
        let player = scene.player;
        scene
            .world
            .get::<TeamBuffs>(player)
            .map(|buffs| buffs.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Moves the wall clock and every game clock by `ms`, then fires what is due.
    fn pass(scene: &mut Scene, ms: u64) {
        let now = scene.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + ms);
        scene.world.resource_mut::<WallClock>().set(later);
        advance_clocks(&mut scene.world);
        fire_due(&mut scene.world, &mut |_| {});
    }

    const ADD: ServerBuffChangeType = ServerBuffChangeType::ADD_SERVER_BUFF;
    const DEL: ServerBuffChangeType = ServerBuffChangeType::DEL_SERVER_BUFF;

    #[test]
    fn an_avatar_buff_notifies_its_avatar_with_a_server_modifier_id() {
        let (mut scene, first, _) = stage();

        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();
        add_avatar_buff(&mut scene.world, first, FOREVER, 0).unwrap();

        let buff = |uid, id, modifier| ServerBuff {
            server_buff_uid: uid,
            server_buff_id: id,
            server_buff_type: 1,
            instanced_modifier_id: modifier,
            is_modifier_added: false,
            ..ServerBuff::default()
        };
        let sent = changes(&mut scene);
        assert_eq!(
            sent,
            [
                (ADD, GUID.0, buff(1, HEAL.0, 1)),
                (ADD, GUID.0, buff(2, FOREVER.0, 2))
            ]
        );
        assert_eq!(
            server_buff_list(&scene.world, first),
            [buff(1, HEAL.0, 1), buff(2, FOREVER.0, 2)]
        );
        let until = BuffSource::Own(BuffTime::Until(1_031_000));
        assert_eq!(held(&scene, first)[0], (HEAL, until));
    }

    #[test]
    fn a_buff_of_the_same_group_replaces_the_old_one() {
        let (mut scene, first, _) = stage();
        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();
        scene.clear();

        add_avatar_buff(&mut scene.world, first, HEAL_2, 0).unwrap();

        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, _, buff)| (change, buff.server_buff_id, buff.server_buff_uid))
            .collect();
        assert_eq!(sent, [(DEL, HEAL.0, 1), (ADD, HEAL_2.0, 2)]);
        assert_eq!(held(&scene, first).len(), 1);
    }

    #[test]
    fn a_refreshed_buff_is_deleted_then_added_anew() {
        let (mut scene, first, _) = stage();
        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();
        pass(&mut scene, 10_000);
        scene.clear();

        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();

        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, _, buff)| (change, buff.server_buff_uid))
            .collect();
        assert_eq!(sent, [(DEL, 1), (ADD, 2)]);
        let until = BuffSource::Own(BuffTime::Until(1_041_000));
        assert_eq!(held(&scene, first), [(HEAL, until)]);
    }

    #[test]
    fn an_extended_buff_keeps_its_uid_and_runs_longer() {
        let (mut scene, first, _) = stage();
        add_avatar_buff(&mut scene.world, first, EXTENDED, 0).unwrap();
        scene.clear();

        add_avatar_buff(&mut scene.world, first, EXTENDED, 5_000).unwrap();

        assert!(changes(&mut scene).is_empty());
        let until = BuffSource::Own(BuffTime::Until(1_015_000));
        assert_eq!(held(&scene, first), [(EXTENDED, until)]);
        pass(&mut scene, 12_000);
        assert_eq!(held(&scene, first).len(), 1);
        pass(&mut scene, 3_000);
        assert!(held(&scene, first).is_empty());
    }

    #[test]
    fn a_stacked_buff_is_held_twice() {
        let (mut scene, first, _) = stage();
        let player = scene.player;

        add_team_buff(&mut scene.world, player, STACKED, 0).unwrap();
        add_team_buff(&mut scene.world, player, STACKED, 0).unwrap();

        assert_eq!(team(&scene).len(), 2);
        assert_eq!(held(&scene, first).len(), 2);
    }

    #[test]
    fn a_team_buff_goes_to_every_field_avatar_of_its_player() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_avatar_buff(&mut scene.world, second, HEAL, 0).unwrap();
        scene.clear();

        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();

        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, guid, buff)| {
                (
                    change,
                    guid,
                    buff.server_buff_type,
                    buff.instanced_modifier_id,
                )
            })
            .collect();
        assert_eq!(sent, [(ADD, GUID.0, 2, 1), (ADD, SECOND.0, 2, 2)]);
        let shield = TeamBuff {
            uid: ServerBuffUid(2),
            id: SHIELD,
            time: BuffTime::Until(1_300_000),
            pending: vec![GUID, SECOND],
        };
        assert_eq!(team(&scene), [shield]);
        assert_eq!(held(&scene, first), [(SHIELD, BuffSource::Team)]);
    }

    #[test]
    fn a_buff_of_the_other_type_is_refused() {
        let (mut scene, first, _) = stage();
        let player = scene.player;

        let avatar_row = add_team_buff(&mut scene.world, player, HEAL, 0);
        let team_row = add_avatar_buff(&mut scene.world, first, SHIELD, 0);

        assert!(matches!(avatar_row, Err(CombatError::WrongBuffType(HEAL))));
        assert!(matches!(team_row, Err(CombatError::WrongBuffType(SHIELD))));
        assert!(changes(&mut scene).is_empty());
    }

    #[test]
    fn a_server_buff_goes_where_its_row_type_says() {
        let (mut scene, first, second) = stage();

        add_server_buff(&mut scene.world, second, HEAL, 0).unwrap();
        add_server_buff(&mut scene.world, second, SHIELD, 0).unwrap();

        assert_eq!(held(&scene, second)[0].0, HEAL);
        assert_eq!(team(&scene)[0].id, SHIELD);
        assert_eq!(held(&scene, first), [(SHIELD, BuffSource::Team)]);
    }

    #[test]
    fn a_server_buff_of_no_type_or_no_row_is_refused() {
        let (mut scene, first, _) = stage();

        let untyped = add_server_buff(&mut scene.world, first, UNTYPED, 0);
        let unknown = add_server_buff(&mut scene.world, first, BuffId(7), 0);

        assert!(matches!(untyped, Err(CombatError::WrongBuffType(UNTYPED))));
        assert!(matches!(unknown, Err(CombatError::UnknownBuff(BuffId(7)))));
        assert!(changes(&mut scene).is_empty());
        assert!(team(&scene).is_empty());
    }

    #[test]
    fn an_unknown_buff_id_fails() {
        let (mut scene, first, _) = stage();

        let added = add_avatar_buff(&mut scene.world, first, BuffId(7), 0);

        assert!(matches!(added, Err(CombatError::UnknownBuff(BuffId(7)))));
        assert!(held(&scene, first).is_empty());
    }

    #[test]
    fn a_given_duration_overrides_the_row_time() {
        let (mut scene, first, _) = stage();
        let player = scene.player;

        add_avatar_buff(&mut scene.world, first, HEAL, 5_000).unwrap();
        add_team_buff(&mut scene.world, player, SHIELD, 900_000).unwrap();

        let until = BuffSource::Own(BuffTime::Until(1_005_000));
        assert_eq!(held(&scene, first)[0], (HEAL, until));
        assert_eq!(team(&scene)[0].time, BuffTime::Until(1_900_000));
    }

    #[test]
    fn a_buff_expires_on_the_players_game_clock() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        scene.clear();

        pass(&mut scene, 30_999);
        assert!(changes(&mut scene).is_empty());
        pass(&mut scene, 1);
        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, guid, buff)| (change, guid, buff.server_buff_id))
            .collect();
        assert_eq!(sent, [(DEL, GUID.0, HEAL.0)]);

        pass(&mut scene, 269_000);
        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, guid, _)| (change, guid))
            .collect();
        assert_eq!(sent, [(DEL, GUID.0), (DEL, SECOND.0)]);
        assert!(team(&scene).is_empty());
        assert!(held(&scene, second).is_empty());
    }

    #[test]
    fn a_buff_without_a_time_never_expires() {
        let (mut scene, first, _) = stage();

        add_avatar_buff(&mut scene.world, first, FOREVER, 0).unwrap();
        pass(&mut scene, 1_000_000_000);

        let forever = BuffSource::Own(BuffTime::Permanent);
        assert_eq!(held(&scene, first), [(FOREVER, forever)]);
    }

    #[test]
    fn deleting_all_buffs_clears_the_team_and_every_field_avatar() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_avatar_buff(&mut scene.world, first, FOREVER, 0).unwrap();
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        let off_field = scene.avatar_with(Guid::new(OWNER, 9), with_base(&[]));
        add_avatar_buff(&mut scene.world, off_field, HEAL, 0).unwrap();
        scene.clear();

        del_all_buffs(&mut scene.world, player);

        let deleted: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, guid, buff)| (change, guid, buff.server_buff_id))
            .collect();
        assert_eq!(
            deleted,
            [
                (DEL, GUID.0, FOREVER.0),
                (DEL, GUID.0, SHIELD.0),
                (DEL, SECOND.0, SHIELD.0)
            ]
        );
        assert!(team(&scene).is_empty());
        assert!(held(&scene, first).is_empty() && held(&scene, second).is_empty());
        assert_eq!(held(&scene, off_field).len(), 1);
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        assert_eq!(team(&scene)[0].uid, ServerBuffUid(4));
    }

    #[test]
    fn a_team_change_moves_the_team_buffs_with_the_field() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        let third = scene.avatar_with(Guid::new(OWNER, 9), with_base(&[]));
        scene
            .world
            .entity_mut(second)
            .remove::<open_shen_world_scene::team::OnField>();
        scene.field(third, 1);
        scene.clear();

        on_team_changed(&mut scene.world, &SceneTeamChanged { uid: OWNER });

        let sent: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, guid, buff)| (change, guid, buff.is_modifier_added))
            .collect();
        assert_eq!(
            sent,
            [(DEL, SECOND.0, false), (ADD, Guid::new(OWNER, 9).0, true)]
        );
        assert_eq!(held(&scene, first), [(SHIELD, BuffSource::Team)]);
        assert!(held(&scene, second).is_empty());
    }

    #[test]
    fn a_team_copy_stays_pending_across_a_trip_off_the_field() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        record_modifier_added(&mut scene.world, first, ServerBuffUid(1));
        let changed = SceneTeamChanged { uid: OWNER };

        scene
            .world
            .entity_mut(second)
            .remove::<open_shen_world_scene::team::OnField>();
        on_team_changed(&mut scene.world, &changed);
        assert_eq!(team(&scene)[0].pending, [SECOND]);

        scene.field(second, 1);
        on_team_changed(&mut scene.world, &changed);
        let added = |scene: &Scene, avatar| -> Vec<bool> {
            server_buff_list(&scene.world, avatar)
                .iter()
                .map(|buff| buff.is_modifier_added)
                .collect()
        };
        assert_eq!(added(&scene, first), [true]);
        assert_eq!(added(&scene, second), [false]);

        record_modifier_added(&mut scene.world, second, ServerBuffUid(1));
        assert!(team(&scene)[0].pending.is_empty());
    }

    #[test]
    fn leaving_a_scene_pauses_team_buffs_and_drops_the_leave_scene_ones() {
        let (mut scene, first, second) = stage();
        let player = scene.player;
        add_team_buff(&mut scene.world, player, SHIELD, 0).unwrap();
        add_team_buff(&mut scene.world, player, LEAVES, 0).unwrap();
        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();
        pass(&mut scene, 10_000);
        scene.clear();
        for avatar in [first, second] {
            scene
                .world
                .entity_mut(avatar)
                .remove::<open_shen_world_scene::team::OnField>();
        }

        let left = LeftScene {
            uid: OWNER,
            scene_id: open_shen_types::SceneId(3),
        };
        on_left_scene(&mut scene.world, &left);
        pass(&mut scene, 500_000);

        let ids: Vec<_> = team(&scene)
            .iter()
            .map(|buff| (buff.id, buff.time))
            .collect();
        assert_eq!(ids, [(SHIELD, BuffTime::Paused(290_000))]);
        let dropped: Vec<_> = changes(&mut scene)
            .into_iter()
            .map(|(change, _, buff)| (change, buff.server_buff_id))
            .collect();
        assert_eq!(dropped, [(DEL, LEAVES.0), (DEL, LEAVES.0), (DEL, HEAL.0)]);
        assert_eq!(held(&scene, second), [(SHIELD, BuffSource::Team)]);

        scene.field(first, 0);
        scene.field(second, 1);
        recover_on_entry(&mut scene.world, player);
        assert_eq!(team(&scene)[0].time, BuffTime::Until(1_800_000));
        assert_eq!(held(&scene, first), [(SHIELD, BuffSource::Team)]);
    }

    #[test]
    fn a_reported_modifier_is_marked_added() {
        let (mut scene, first, _) = stage();
        add_avatar_buff(&mut scene.world, first, HEAL, 0).unwrap();

        record_modifier_added(&mut scene.world, first, ServerBuffUid(1));

        assert!(server_buff_list(&scene.world, first)[0].is_modifier_added);
        assert_eq!(buff_modifier_id(&scene.world, first, ServerBuffUid(1)), 1);
        assert_eq!(buff_modifier_id(&scene.world, first, ServerBuffUid(9)), 0);
    }
}
