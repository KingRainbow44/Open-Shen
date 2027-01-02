//! `exec`: one admin op on a player entity, handed to the crate that owns it.

use std::collections::{HashMap, VecDeque};
use std::fmt::{self, Display};
use std::time::Duration;

use open_shen_commands::{Caller, Origin, Reply, Status, Text};
use open_shen_ecs::prelude::{
    Clock, Component, Entity, Fired, GameData, PlayerIndex, PlayerUid, Repeat, StaminaValue,
    TimerSpec, World, WorldKind, WorldOwner, schedule,
};
use open_shen_i18n::Locale;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::props::{self, PlayerProp, PropOwner, set_prop};
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::item::{
    ActionReason, Cost, Currency, WeaponGrant, WeaponGrantError, check_cost, check_grant, count,
    grant, grant_weapon, pay, set_debt,
};
use open_shen_player_core::scene_progress::{MapCategory, open_all, unlock_all};
use open_shen_player_quest::content::ContentList;
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_quest::vars::{VarOp, VarWrite, write_quest_vars};
use open_shen_player_quest::{
    BlockReason, Gate, HandlerKind, QuestError, clear_parent, force_accept, force_fail,
    force_finish, force_finish_parent, parent_state, restart_parent, rollback_refuses,
    rollback_removes, set_content, set_global_var, set_state, state,
};
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, MonsterBornType, Retcode as ProtoRetcode, VisionType,
};
use open_shen_resources::{ItemUseOp, Lang};
use open_shen_transport::admin::{
    AdminError, AdminOp, CustomOp, GodmodeOp, GrantItemsOp, GrantProductOp, GrantWeaponOp,
    QuestAction, QuestContentList, QuestOp, QuestStepState, SetPropOp, SpawnKind, SpawnOp,
    TeleportOp, UnlockMapCategory, UnlockMapOp, admin_op,
};
use open_shen_types::{
    DungeonId, GadgetId, ItemCount, ItemId, ItemLimitType, LifeState, MainQuestId, MonsterId,
    QuestId, Retcode, SceneId, SceneType, Uid, Vec3,
};
use open_shen_world_combat::{
    GmInvincible, HealAmount, HpReason, Life, ReviveHp, StaminaReason, change_avatar_stamina,
    change_stamina, heal, revive, set_temporary_stamina,
};
use open_shen_world_dungeon::{DungeonScene, dungeon_of, replace_rule};
use open_shen_world_gadget::{
    GadgetSpawn, Interactable, Monster, MonsterSpawn, SpawnError, VehicleError, VehicleSpawn,
    create_player_vehicle, spawn_gadget, spawn_monster,
};
use open_shen_world_scene::enter::{
    ConsoleTeleport, Resolved, ScenePresence, TransferDest, TransferReason, TransferStart,
    begin_transfer_replacing, resolve,
};
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::team::{current_avatar, on_field};
use tracing::warn;

use crate::admin::{said, styled};
use crate::commands::{self, Commands, MONSTER_LEVEL, SPAWN_AHEAD_M, SPAWN_COUNT};
use crate::coop::reachable;

/// The 7.2 client acks too slowly for a whole map's events at once, and the gate then drops it.
const MAP_EVENT_BATCH: usize = 10;
const MAP_EVENT_PERIOD: Duration = Duration::from_millis(250);

/// `unlockmap` events still to emit, a batch per `MAP_EVENT_PERIOD`.
#[derive(Component, Debug, Default)]
pub(crate) struct PendingMapEvents(VecDeque<PlayerEventKind>);

/// `into_admin` writes its text in the caller's locale.
///
/// `Display` writes en-US.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecError {
    Rejected(Retcode),
    /// Already in the caller's locale.
    Custom(String),
    UnknownCommand(String),
    OutOfBounds {
        /// A message id, or a prop name shown as is.
        what: &'static str,
        min: i64,
        max: i64,
    },
    UnknownProp(String),
    WrongServer,
    /// Already in the caller's locale.
    QuestRefused(String),
    /// `spawned` came before the failure and were despawned, and `error` names the cause.
    Spawn {
        spawned: u32,
        count: u32,
        error: String,
    },
}

impl ExecError {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Rejected(retcode) => AdminError::Rejected(*retcode).message(locale),
            Self::Custom(text) | Self::QuestRefused(text) => text.clone(),
            Self::UnknownCommand(command) => {
                said(locale, "admin-unknown-command", &[("command", command)])
            }
            Self::OutOfBounds { what, min, max } => {
                let what = locale
                    .lookup(what, &[])
                    .unwrap_or_else(|| (*what).to_owned());
                let (min, max) = (locale.number(*min), locale.number(*max));

                said(
                    locale,
                    "admin-out-of-bounds",
                    &[("what", &what), ("min", &min), ("max", &max)],
                )
            }
            Self::UnknownProp(prop) => said(locale, "admin-unknown-prop", &[("prop", prop)]),
            Self::WrongServer => locale.text("admin-wrong-server"),
            Self::Spawn { spawned, count, error } => said(
                locale,
                "admin-spawn-failed",
                &[("nth", &(spawned + 1)), ("count", count), ("error", error)],
            ),
        }
    }

    /// The router's error, its text in `locale`.
    pub fn into_admin(self, locale: Locale) -> AdminError {
        match self {
            Self::Rejected(retcode) => AdminError::Rejected(retcode),
            Self::WrongServer => AdminError::WrongServer,
            Self::UnknownCommand(_) => AdminError::UnknownCommand(self.message(locale)),
            other => AdminError::BadArgument(other.message(locale)),
        }
    }
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Locale::default()))
    }
}

impl std::error::Error for ExecError {}

/// Runs one online op, a world command reading names in `lang`.
///
/// The caller already resolved `player` in this world.
/// A stock op's reply is a success; a world command's keeps its handler's status.
pub fn exec(
    world: &mut World,
    player: Entity,
    op: &AdminOp,
    lang: Lang,
    caller: Caller,
) -> Result<Reply, ExecError> {
    let locale = Locale::from(lang);
    let lines = match &op.op {
        Some(admin_op::Op::GrantItems(op)) => give(world, player, op, locale),
        Some(admin_op::Op::GrantWeapon(op)) => give_weapon(world, player, op, locale),
        Some(admin_op::Op::Teleport(op)) => teleport(world, player, op, locale),
        Some(admin_op::Op::Spawn(op)) => spawn(world, player, op, locale),
        Some(admin_op::Op::SetProp(op)) => set(world, player, op, locale),
        Some(admin_op::Op::Custom(op)) => return custom(world, player, op, lang, caller),
        Some(admin_op::Op::Godmode(op)) => godmode(world, player, op, locale),
        Some(admin_op::Op::Quest(op)) => quest(world, player, op, locale),
        Some(admin_op::Op::Heal(_)) => heal_team(world, player, locale),
        Some(admin_op::Op::UnlockMap(op)) => unlock_map(world, player, op, locale),
        Some(admin_op::Op::GrantProduct(op)) => recharge(world, player, op, locale),
        Some(admin_op::Op::WorldMembers(_)) => Ok(world_members(world)),
        Some(
            admin_op::Op::Kick(_)
            | admin_op::Op::OnlineCount(_)
            | admin_op::Op::Announce(_)
            | admin_op::Op::SendMail(_)
            | admin_op::Op::QuestReport(_)
            | admin_op::Op::AuditResult(_)
            | admin_op::Op::ChargeBack(_)
            | admin_op::Op::AvatarRenameAuditResult(_)
            | admin_op::Op::ResetAvatarRename(_)
            | admin_op::Op::Clock(_)
            | admin_op::Op::TeleportToPlayer(_),
        )
        | None => Err(ExecError::WrongServer),
    };

    lines.map(|lines| Reply { status: Status::Success, lines, breaks: Vec::new() })
}

/// One uid per line, lowest first, as the router's `world_members` reads them.
fn world_members(world: &World) -> Vec<Text> {
    let mut uids: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    uids.sort_unstable();

    uids.iter().map(|uid| Text::from(uid.to_string())).collect()
}

/// Every GM reason carries `ItemLimitType::GM`: no caps, no total.
const GM_REASON: ActionReason = ActionReason::limited(ActionReasonType::GM, ItemLimitType::GM);

/// The bag check first, so a refused grant adds nothing.
fn give(
    world: &mut World,
    player: Entity,
    op: &GrantItemsOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let items: Vec<ItemCount> = op.items.iter().cloned().map(ItemCount::from).collect();
    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .unwrap_or_default();

    // The born request refuses a player who already has an avatar.
    if avatar::count(world, player) == 0 && items.iter().any(|line| is_avatar_card(world, line)) {
        let text = said(locale, "admin-card-before-born", &[("uid", &uid)]);
        return Err(ExecError::Custom(text));
    }

    check_grant(world, player, &items, GM_REASON)
        .map_err(|retcode| ExecError::Rejected(Retcode(retcode.0)))?;

    let report = grant(world, player, &items, GM_REASON);

    Ok(gave(&items, &report.lost, uid, locale))
}

fn is_avatar_card(world: &World, line: &ItemCount) -> bool {
    let pack = &world.resource::<GameData>().0;
    let row = pack.item().materials.get(line.item);

    row.is_some_and(|row| {
        let mut uses = row.item_use.iter();
        uses.any(|item_use| item_use.use_op == ItemUseOp::GainAvatar)
    })
}

fn give_weapon(
    world: &mut World,
    player: Entity,
    op: &GrantWeaponOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let weapon = WeaponGrant {
        item: ItemId(op.item_id),
        count: op.count,
        level: op.level,
        ascension: op.ascension,
        rank: op.refinement_rank,
    };

    let report = grant_weapon(world, player, weapon, GM_REASON)
        .map_err(|error| weapon_refused(&error, weapon.item, locale))?;

    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .unwrap_or_default();
    let line = ItemCount { item: weapon.item, count: weapon.count };

    Ok(gave(&[line], &report.lost, uid, locale))
}

fn weapon_refused(error: &WeaponGrantError, item: ItemId, locale: Locale) -> ExecError {
    let item: (&str, &dyn Display) = ("item", &item);
    let text = match error {
        WeaponGrantError::NotWeapon(_) => said(locale, "admin-weapon-not-weapon", &[item]),
        WeaponGrantError::Level(top) => {
            said(locale, "admin-weapon-bad-level", &[item, ("top", top)])
        }
        WeaponGrantError::Ascension { ascension, level } => {
            let args = [item, ("ascension", ascension), ("level", level)];
            said(locale, "admin-weapon-bad-ascension", &args)
        }
        WeaponGrantError::Rank(top) => said(locale, "admin-weapon-bad-rank", &[item, ("top", top)]),
        WeaponGrantError::Refused(retcode) => return ExecError::Rejected(Retcode(retcode.0)),
    };

    ExecError::Custom(text)
}

/// Each line as given, less what the grant lost of its item.
fn gave(items: &[ItemCount], lost: &[ItemCount], uid: Uid, locale: Locale) -> Vec<Text> {
    let mut lost_of: HashMap<ItemId, u32> = HashMap::new();
    for line in lost {
        let held = lost_of.entry(line.item).or_default();
        *held = held.saturating_add(line.count);
    }

    let mut lines = Vec::with_capacity(items.len());
    for line in items {
        let left = lost_of.get_mut(&line.item);
        let cut = left.map_or(0, |left| {
            let cut = (*left).min(line.count);
            *left -= cut;
            cut
        });
        let added = line.count - cut;
        let (item, added, kept) = (
            line.item,
            locale.number(added.into()),
            locale.number(cut.into()),
        );
        let args: [(&str, &dyn Display); 4] = [
            ("count:value", &added),
            ("item:value", &item),
            ("uid:player", &uid),
            ("cut:value", &kept),
        ];

        lines.push(match cut {
            0 => styled(locale, "admin-gave", &args[..3]),
            _ => styled(locale, "admin-gave-capped", &args),
        });
    }

    lines
}

/// Teleports the player to a position, keeping the avatar's facing, or to a scene's born point.
fn teleport(
    world: &mut World,
    player: Entity,
    op: &TeleportOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(ExecError::Rejected(Retcode::CUR_SCENE_IS_NULL))?;
    let scene_id = match op.scene_id {
        0 => presence.scene_id,
        id => SceneId(id),
    };

    let pos = Vec3 { x: op.x, y: op.y, z: op.z };
    let rot = world
        .get::<PlayerLocation>(player)
        .map(|location| location.rot);
    let dest = if op.born {
        TransferDest::Born { scene_id }
    } else {
        TransferDest::Pos { scene_id, pos, rot }
    };
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let owner = world.resource::<WorldOwner>().uid;

    match resolve(world, player, &dest) {
        Ok(Resolved::OtherWorld(cross)) if !reachable(uid, &cross) => {
            let unreachable = match cross.kind {
                WorldKind::Home => "admin-teleport-unreachable-home",
                WorldKind::Big => "admin-teleport-unreachable-world",
            };
            let args: [(&str, &dyn Display); 2] = [("scene", &scene_id), ("owner", &cross.owner)];

            return Err(ExecError::Custom(said(locale, unreachable, &args)));
        }
        // A guest stays in their scene for every caller, as `PlayerEnterDungeonReq` refuses them.
        Ok(Resolved::Here(at)) if uid != owner && at.scene_id != presence.scene_id => {
            let args: [(&str, &dyn Display); 3] = [
                ("uid", &uid),
                ("owner", &owner),
                ("scene", &presence.scene_id),
            ];

            return Err(ExecError::Custom(said(
                locale,
                "admin-teleport-guest-scene",
                &args,
            )));
        }
        _ => {}
    }

    if scene_id != presence.scene_id
        && let Some(refusal) = dungeon_scene_refusal(world, uid, scene_id, locale)
    {
        return Err(ExecError::Custom(refusal));
    }

    let started =
        begin_transfer_replacing(world, player, dest, TransferReason::Gm, replace_rule(world))
            .map_err(ExecError::Rejected)?;
    if let TransferStart::Started(token) = started {
        world.entity_mut(player).insert(ConsoleTeleport(token));
    }

    if op.born {
        let args: [(&str, &dyn Display); 2] = [("uid:player", &uid), ("scene:value", &scene_id)];
        return Ok(vec![styled(locale, "admin-teleported-born", &args)]);
    }

    let args: [(&str, &dyn Display); 5] = [
        ("uid:player", &uid),
        ("x:value", &op.x),
        ("y:value", &op.y),
        ("z:value", &op.z),
        ("scene:value", &scene_id),
    ];

    Ok(vec![styled(locale, "admin-teleported", &args)])
}

/// Names the `dungeon` line to use for a dungeon's scene.
///
/// Without its dungeon the scene has no quest states, and its scripts do nothing.
fn dungeon_scene_refusal(
    world: &World,
    uid: Uid,
    scene_id: SceneId,
    locale: Locale,
) -> Option<String> {
    let data = &world.resource::<GameData>().0;
    let scene = data.scene().scenes.get(scene_id)?;
    if scene.scene_type != SceneType::Dungeon {
        return None;
    }

    let rows = data.dungeon().dungeons.iter();
    let dungeons = rows.filter(|row| row.scene_id == scene_id);
    let dungeons: Vec<String> = dungeons.map(|row| row.id.to_string()).collect();
    let id = match dungeons.as_slice() {
        [] => return None,
        [_] => "admin-teleport-dungeon-scene",
        _ => "admin-teleport-dungeon-scene-shared",
    };
    let args: [(&str, &dyn Display); 3] = [
        ("scene", &scene_id),
        ("dungeons", &dungeons.join(", ")),
        ("uid", &uid),
    ];

    Some(said(locale, id, &args))
}

/// The dungeon the player is inside.
pub(crate) fn inside_dungeon(world: &World, player: Entity) -> Option<DungeonId> {
    let scene = dungeon_of(world, player)?;

    world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.def.id)
}

/// Why a player's spot can't be read on this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unplaced {
    /// Offline, or on another game process.
    Away,
    /// Here, but between scenes or not yet in the player index.
    Loading,
    /// Here, but the client's last spot isn't finite.
    NoSpot,
}

/// The scene the player is in and where they stand, as `~` and a teleport to them read it.
pub(crate) fn origin(world: &World, player: Entity) -> Result<Origin, Unplaced> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Unplaced::Loading)?;
    let pos = world
        .get::<PlayerLocation>(player)
        .ok_or(Unplaced::Loading)?
        .pos;
    let pos = [pos.x, pos.y, pos.z];

    match pos.iter().all(|axis| axis.is_finite()) {
        true => Ok(Origin { scene: scene.scene_id.0, pos }),
        false => Err(Unplaced::NoSpot),
    }
}

/// Spawns `count` times at the player or `ahead_m` before it, a failure despawning the rest.
fn spawn(
    world: &mut World,
    player: Entity,
    op: &SpawnOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    within("admin-bound-count", op.count, SPAWN_COUNT)?;
    within("admin-bound-ahead", op.ahead_m, SPAWN_AHEAD_M)?;
    if op.kind == SpawnKind::MONSTER {
        within("admin-bound-level", op.level, MONSTER_LEVEL)?;
    }

    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(ExecError::Rejected(Retcode::CUR_SCENE_IS_NULL))?;
    let owner = world
        .get::<PlayerUid>(player)
        .ok_or(ExecError::Rejected(Retcode::FAIL))?
        .0;
    let at = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();
    let at = ahead(at, op.ahead_m);

    let mut spawned = Vec::new();
    for index in 0..op.count {
        match spawn_one(world, presence.scene, owner, at, op, locale) {
            Ok(entity) => spawned.push(entity),
            Err(error) => {
                despawn_all(world, &spawned);
                return Err(ExecError::Spawn { spawned: index, count: op.count, error });
            }
        }
    }

    let message = match op.kind {
        SpawnKind::MONSTER => "admin-spawned-monster",
        _ => "admin-spawned-gadget",
    };

    let args: [(&str, &dyn Display); 2] = [("count:value", &op.count), ("id:value", &op.id)];

    Ok(vec![styled(locale, message, &args)])
}

/// Unity's yaw: 0 faces +z, 90 faces +x.
fn ahead(mut at: PlayerLocation, metres: u32) -> PlayerLocation {
    let yaw = at.rot.y.to_radians();
    let metres = metres as f32;
    at.pos.x += yaw.sin() * metres;
    at.pos.z += yaw.cos() * metres;

    at
}

/// The parser's bounds again: `admin.command` also arrives from other senders.
fn within(
    what: &'static str,
    value: u32,
    bounds: std::ops::RangeInclusive<u32>,
) -> Result<(), ExecError> {
    if bounds.contains(&value) {
        return Ok(());
    }

    Err(ExecError::OutOfBounds {
        what,
        min: i64::from(*bounds.start()),
        max: i64::from(*bounds.end()),
    })
}

/// Monsters with their weapons.
fn despawn_all(world: &mut World, spawned: &[Entity]) {
    let mut leaving = Vec::with_capacity(spawned.len());
    for &entity in spawned {
        leaving.push(entity);
        if let Some(monster) = world.get::<Monster>(entity) {
            leaving.extend(&monster.weapons);
        }
    }

    let miss = VisionContext { kind: VisionType::MISS, param: 0 };
    despawn_entities(world, &leaving, miss);
}

fn spawn_one(
    world: &mut World,
    scene: Entity,
    owner: Uid,
    at: PlayerLocation,
    op: &SpawnOp,
    locale: Locale,
) -> Result<Entity, String> {
    let spawned = match op.kind {
        SpawnKind::MONSTER => {
            let monster = MonsterSpawn {
                entity: None,
                scene,
                monster_id: MonsterId(op.id),
                pos: at.pos,
                rot: at.rot,
                level: op.level,
                born: MonsterBornType::DEFAULT,
                script: None,
                affixes: &op.affixes,
                is_elite: false,
            };
            spawn_monster(world, monster)
        }
        SpawnKind::GADGET => {
            if let Some(vehicle) = spawn_owned_vehicle(world, scene, owner, at, GadgetId(op.id)) {
                return vehicle;
            }

            let gadget = GadgetSpawn {
                entity: None,
                scene,
                gadget_id: GadgetId(op.id),
                pos: at.pos,
                rot: at.rot,
                born: GadgetBornType::NONE,
                state: 0,
                interact: Interactable::Enabled,
                owner: None,
                script: None,
                level: op.level,
            };

            spawn_gadget(world, gadget)
        }
        other => {
            let kind = other.0;
            return Err(said(locale, "admin-spawn-unknown-kind", &[("kind", &kind)]));
        }
    };

    spawned.map_err(|error: SpawnError| error.to_string())
}

/// Spawns the vehicle `CreateVehicleReq` would make for the player, if the gadget is one.
fn spawn_owned_vehicle(
    world: &mut World,
    scene: Entity,
    owner: Uid,
    at: PlayerLocation,
    gadget_id: GadgetId,
) -> Option<Result<Entity, String>> {
    let spawn = VehicleSpawn { scene, owner, gadget_id, pos: at.pos, rot: at.rot };

    match create_player_vehicle(world, spawn) {
        Err(VehicleError::NotAVehicle(_)) => None,
        made => Some(made.map_err(|error| error.to_string())),
    }
}

/// `set_prop` clamps silently, so a value past the bounds is refused here, naming them.
fn set(
    world: &mut World,
    player: Entity,
    op: &SetPropOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let prop =
        PlayerProp::from_name(&op.prop).ok_or_else(|| ExecError::UnknownProp(op.prop.clone()))?;
    if let Some((min, max)) = settable_bounds(prop)
        && !(min..=max).contains(&op.value)
    {
        return Err(ExecError::OutOfBounds { what: prop.name(), min, max });
    }

    match prop.owner() {
        PropOwner::Basic | PropOwner::Feature => set_prop(world, player, prop, op.value),
        PropOwner::Currency => set_currency(world, player, prop, stored(op.value))?,
        PropOwner::Stamina => set_stamina(world, player, prop, stored(op.value)),
    }

    let value = locale.number(props::prop(world, player, prop));
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let prop = format!("PROP_{}", prop.name());
    let args: [(&str, &dyn Display); 3] = [
        ("prop:value", &prop),
        ("uid:player", &uid),
        ("value:value", &value),
    ];

    Ok(vec![styled(locale, "admin-prop-set", &args)])
}

/// Currency and stamina props are `u32` counts where the prop table names no bounds.
fn settable_bounds(prop: PlayerProp) -> Option<(i64, i64)> {
    match prop.owner() {
        PropOwner::Currency | PropOwner::Stamina => {
            Some(prop.bounds().unwrap_or((0, i64::from(u32::MAX))))
        }
        PropOwner::Basic | PropOwner::Feature => prop.bounds(),
    }
}

fn stored(value: i64) -> u32 {
    u32::try_from(value).expect("checked against `settable_bounds`")
}

/// Moves the currency to `value`: up through the GM grant, down through a payment.
///
/// The grant repays a debt first, and a debt prop is set directly.
fn set_currency(
    world: &mut World,
    player: Entity,
    prop: PlayerProp,
    value: u32,
) -> Result<(), ExecError> {
    if let Some(currency) = Currency::from_debt_prop(prop) {
        set_debt(world, player, currency, value);
        return Ok(());
    }

    let currency = Currency::from_prop(prop).expect("a currency prop names a currency or a debt");
    let item = currency.item_id();
    let held = count(world, player, item);
    let rejected = |retcode: ProtoRetcode| ExecError::Rejected(Retcode(retcode.0));

    if value > held {
        let items = [ItemCount { item, count: value - held }];
        check_grant(world, player, &items, GM_REASON).map_err(rejected)?;
        grant(world, player, &items, GM_REASON);
    } else if value < held {
        let cost = Cost(vec![ItemCount { item, count: held - value }]);
        let token = check_cost(world, player, &cost, ActionReasonType::GM).map_err(rejected)?;
        pay(world, token);
    }

    Ok(())
}

/// Moves persistent stamina under the limit, leaving temporary stamina uncapped.
fn set_stamina(world: &mut World, player: Entity, prop: PlayerProp, value: u32) {
    if prop == PlayerProp::CurTemporaryStamina {
        set_temporary_stamina(world, player, StaminaValue(value));
        return;
    }

    let held = props::prop(world, player, prop);
    let delta = (i64::from(value) - held).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let delta = i32::try_from(delta).expect("clamped to the i32 range");

    let Some(avatar) = current_avatar(world, player) else {
        change_stamina(world, player, delta, StaminaReason::Gm);
        return;
    };

    change_avatar_stamina(world, player, avatar, delta, StaminaReason::Gm, false);
}

fn godmode(
    world: &mut World,
    player: Entity,
    op: &GodmodeOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let mut player = world.entity_mut(player);
    if op.on {
        player.insert(GmInvincible);
        return Ok(vec![styled(
            locale,
            "admin-godmode-on",
            &[("uid:player", &uid)],
        )]);
    }

    player.remove::<GmInvincible>();

    Ok(vec![styled(
        locale,
        "admin-godmode-off",
        &[("uid:player", &uid)],
    )])
}

/// A refused quest change as the caller reads it.
fn quest_refusal(error: &QuestError, locale: Locale) -> String {
    let of_quest = |id, quest: &QuestId| said(locale, id, &[("quest", quest)]);
    let of_main = |id, main: &MainQuestId| said(locale, id, &[("main", main)]);

    match error {
        QuestError::UnknownQuest(id) => of_quest("admin-quest-unknown", id),
        QuestError::UnknownMain(id) => of_main("admin-quest-unknown-main", id),
        QuestError::Blocked(id, reasons) => {
            let reasons: Vec<String> = reasons
                .iter()
                .map(|reason| block_reason(reason, locale))
                .collect();
            let args: [(&str, &dyn Display); 2] = [("main", id), ("reasons", &reasons.join("; "))];

            said(locale, "admin-quest-blocked", &args)
        }
        QuestError::Exists(id) => of_quest("admin-quest-exists", id),
        QuestError::NotLive(id) => of_quest("admin-quest-not-live", id),
        QuestError::ParentNotLive(id) => of_main("admin-quest-main-never-started", id),
        QuestError::ParentEnded(id) => of_main("admin-quest-main-ended", id),
        QuestError::CondsNotMet(id) => of_quest("admin-quest-conds-not-met", id),
        QuestError::StartRolledBack(id) => of_quest("admin-quest-start-rolled-back", id),
        QuestError::SingleMode(id) => of_quest("admin-quest-single-mode", id),
        QuestError::ParentDone(id) => of_main("admin-quest-main-done", id),
        QuestError::CoopPoint(id) => of_quest("admin-quest-coop-point", id),
        QuestError::NotRewind(id) => of_quest("admin-quest-not-rewind", id),
        QuestError::NoContent { quest, index, len } => {
            let args: [(&str, &dyn Display); 3] =
                [("quest", quest), ("index", index), ("len", len)];
            said(locale, "admin-quest-no-content", &args)
        }
        QuestError::Settled(quest, state) => {
            let state = crate::frontend::gm_talk::quest_state(*state);
            let args: [(&str, &dyn Display); 2] = [("quest", quest), ("state", &state)];

            said(locale, "admin-quest-settled", &args)
        }
    }
}

fn block_reason(reason: &BlockReason, locale: Locale) -> String {
    match reason {
        BlockReason::NoSubQuests => locale.text("admin-quest-block-no-steps"),
        BlockReason::NoAcceptData(quest) => said(
            locale,
            "admin-quest-block-no-accept-data",
            &[("quest", quest)],
        ),
        BlockReason::NoFinishData(quest) => said(
            locale,
            "admin-quest-block-no-finish-data",
            &[("quest", quest)],
        ),
        BlockReason::NoExhibitionData(id) => said(
            locale,
            "admin-quest-block-no-exhibition-data",
            &[("id", id)],
        ),
        BlockReason::UnknownTypeName(name) => {
            said(locale, "admin-quest-block-unknown-type", &[("name", name)])
        }
        BlockReason::Unsupported(kind) => {
            let handler = handler(*kind);
            said(
                locale,
                "admin-quest-block-unsupported",
                &[("handler", &handler)],
            )
        }
        BlockReason::NeedsPlugin { kind, plugin } => {
            let handler = handler(*kind);
            let args: [(&str, &dyn Display); 2] = [("handler", &handler), ("plugin", plugin)];

            said(locale, "admin-quest-block-needs-plugin", &args)
        }
        BlockReason::HoldsPlayer { step, .. } => {
            said(locale, "admin-quest-block-holds-player", &[("quest", step)])
        }
    }
}

fn handler(kind: HandlerKind) -> &'static str {
    match kind {
        HandlerKind::Cond(kind) => kind.excel_name(),
        HandlerKind::Content(kind) => kind.excel_name(),
        HandlerKind::Exec(kind) => kind.excel_name(),
        HandlerKind::TalkExec(kind) => kind.excel_name(),
    }
}

/// Runs one `quest` action, its finishes and fails running their execs as normal.
fn quest(
    world: &mut World,
    player: Entity,
    op: &QuestOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let quest = QuestId(op.quest_id);
    let main = MainQuestId(op.quest_id);
    let refused = |error: QuestError| ExecError::QuestRefused(quest_refusal(&error, locale));
    let of_quest = |id| styled(locale, id, &[("quest:value", &quest)]);
    let of_main = |id| styled(locale, id, &[("main:value", &main)]);
    let refusal = |id| ExecError::Custom(said(locale, id, &[("quest", &quest), ("main", &main)]));

    match op.action {
        QuestAction::ACCEPT => {
            let gate = if op.force { Gate::Skip } else { Gate::Honour };
            force_accept(world, player, quest, gate).map_err(refused)?;

            let mut lines = vec![of_quest("admin-quest-accepted")];
            if rollback_removes(world, quest) {
                lines.push(of_quest("admin-quest-rewind-no-row"));
            } else if rollback_refuses(world, player, quest) {
                lines.push(of_quest("admin-quest-rewind-conds-fail"));
            }

            Ok(lines)
        }

        QuestAction::FINISH => {
            // An ended step stays in the book until its main ends, and a finish of it is a no-op.
            if state(world, player, quest) != QuestState::Unfinished {
                return Err(refused(QuestError::NotLive(quest)));
            }
            force_finish(world, player, quest).map_err(|_| refused(QuestError::NotLive(quest)))?;

            Ok(vec![of_quest("admin-quest-finished")])
        }

        QuestAction::FAIL => {
            let not_running = || refusal("admin-quest-not-running-fail");
            if state(world, player, quest) != QuestState::Unfinished {
                return Err(not_running());
            }
            force_fail(world, player, quest).map_err(|_| not_running())?;

            Ok(vec![of_quest("admin-quest-failed")])
        }

        QuestAction::CLEAR => {
            clear_parent(world, player, main).map_err(|_| refusal("admin-quest-unknown-main"))?;
            Ok(vec![of_main("admin-quest-main-cleared")])
        }

        QuestAction::FINISH_PARENT => {
            let was_finished =
                parent_state(world, player, main) == Some(ParentQuestState::Finished);
            let ended = force_finish_parent(world, player, main).map_err(|error| match error {
                QuestError::ParentNotLive(_) => refusal("admin-quest-main-never-started"),
                error => refused(error),
            })?;

            let line = if ended {
                of_main("admin-quest-main-finished")
            } else if was_finished {
                of_main("admin-quest-main-already-finished")
            } else {
                of_main("admin-quest-main-not-finished")
            };

            Ok(vec![line])
        }

        QuestAction::ROLLBACK => {
            restart_parent(world, player, main).map_err(|error| match error {
                QuestError::ParentNotLive(_) => refusal("admin-quest-main-never-started"),
                QuestError::ParentEnded(_) => refusal("admin-quest-main-ended-rollback"),
                error => refused(error),
            })?;

            let line = match parent_state(world, player, main) {
                Some(_) => of_main("admin-quest-main-rolled-back"),
                None => of_main("admin-quest-main-rolled-back-dropped"),
            };

            Ok(vec![line])
        }

        QuestAction::VAR => set_quest_var(world, player, op, locale),
        QuestAction::GLOBAL => set_quest_global_var(world, player, op, locale),
        QuestAction::STATE => set_step_state(world, player, op, locale),
        QuestAction::CONTENT => set_step_content(world, player, op, locale),

        _ => Err(ExecError::Custom(locale.text("admin-quest-bad-action"))),
    }
}

/// Moves a step to any state, an ended main dropped first when the step must run again.
fn set_step_state(
    world: &mut World,
    player: Entity,
    op: &QuestOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let quest = QuestId(op.quest_id);
    let (to, name) = match op.state {
        QuestStepState::UNSTARTED => (QuestState::Unstarted, "unstarted"),
        QuestStepState::RUNNING => (QuestState::Unfinished, "running"),
        QuestStepState::FINISHED => (QuestState::Finished, "finished"),
        QuestStepState::FAILED => (QuestState::Failed, "failed"),
        _ => return Err(ExecError::Custom(locale.text("admin-quest-bad-state"))),
    };

    set_state(world, player, quest, to).map_err(|error| match error {
        QuestError::NotLive(_) => {
            let args: [(&str, &dyn Display); 2] = [("quest", &quest), ("state", &name)];
            ExecError::QuestRefused(said(locale, "admin-quest-not-running-state", &args))
        }
        error => ExecError::QuestRefused(quest_refusal(&error, locale)),
    })?;

    let args: [(&str, &dyn Display); 2] = [("quest:value", &quest), ("state:value", &name)];

    Ok(vec![styled(locale, "admin-quest-state-set", &args)])
}

/// Sets one finish or fail content of a running step, which then finishes or fails if it holds.
fn set_step_content(
    world: &mut World,
    player: Entity,
    op: &QuestOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let (quest, index) = (QuestId(op.quest_id), op.index);
    let (list, name) = match op.list {
        QuestContentList::FINISH => (ContentList::Finish, "finish"),
        QuestContentList::FAIL => (ContentList::Fail, "fail"),
        _ => return Err(ExecError::Custom(locale.text("admin-quest-bad-list"))),
    };

    let Ok(asked) = u32::try_from(op.value) else {
        let negative = said(
            locale,
            "admin-quest-negative-progress",
            &[("value", &op.value)],
        );
        return Err(ExecError::Custom(negative));
    };
    let progress = set_content(world, player, quest, list, index as usize, asked).map_err(
        |error| match error {
            QuestError::NotLive(_) => ExecError::Custom(said(
                locale,
                "admin-quest-not-running-progress",
                &[("quest", &quest)],
            )),
            QuestError::NoContent { len, .. } => {
                let args: [(&str, &dyn Display); 4] = [
                    ("quest", &quest),
                    ("list", &name),
                    ("index", &index),
                    ("len", &len),
                ];
                ExecError::Custom(said(locale, "admin-quest-no-list-content", &args))
            }
            error => ExecError::QuestRefused(quest_refusal(&error, locale)),
        },
    )?;

    let args: [(&str, &dyn Display); 4] = [
        ("list:value", &name),
        ("index:value", &index),
        ("quest:value", &quest),
        ("progress:value", &progress),
    ];

    Ok(vec![styled(locale, "admin-quest-content-set", &args)])
}

/// Sets a quest var as `SET_QUEST_VAR` does, so the conds reading it recheck.
fn set_quest_var(
    world: &mut World,
    player: Entity,
    op: &QuestOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let (main, index, value) = (MainQuestId(op.quest_id), op.index, op.value);
    if parent_state(world, player, main).is_none() {
        let never = said(locale, "admin-quest-main-never-started", &[("main", &main)]);
        return Err(ExecError::Custom(never));
    }

    let write = VarWrite { index: index as usize, value, op: VarOp::Set };
    write_quest_vars(world, player, main, &[write]).map_err(|_| {
        let args: [(&str, &dyn Display); 2] = [("main", &main), ("index", &index)];
        ExecError::Custom(said(locale, "admin-quest-no-var", &args))
    })?;

    let args: [(&str, &dyn Display); 3] = [
        ("index:value", &index),
        ("main:value", &main),
        ("value:value", &value),
    ];

    Ok(vec![styled(locale, "admin-quest-var-set", &args)])
}

/// Sets a global var as `SET_QUEST_GLOBAL_VAR` does, so the conds reading it recheck.
fn set_quest_global_var(
    world: &mut World,
    player: Entity,
    op: &QuestOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let (key, value) = (op.quest_id, op.value);
    if !world
        .resource::<GameData>()
        .0
        .quest()
        .global_vars
        .contains(key)
    {
        let unknown = said(locale, "admin-quest-unknown-global", &[("key", &key)]);
        return Err(ExecError::Custom(unknown));
    }

    set_global_var(world, player, key, value);

    let args: [(&str, &dyn Display); 2] = [("key:value", &key), ("value:value", &value)];

    Ok(vec![styled(locale, "admin-quest-global-set", &args)])
}

/// Revives every dead field avatar, then refills each under `HpReason::AddGm`.
fn heal_team(world: &mut World, player: Entity, locale: Locale) -> Result<Vec<Text>, ExecError> {
    let team = on_field(world, player);
    for &avatar in &team {
        let dead = world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Dead);
        if dead {
            revive(world, avatar, ReviveHp::Ratio(1.0), HpReason::AddGm).map_err(|error| {
                warn!("heal could not revive avatar {avatar:?}: {error}");
                ExecError::Custom(locale.text("admin-heal-revive-failed"))
            })?;
        }
        heal(world, avatar, HealAmount::MaxHpRatio(1.0), HpReason::AddGm);
    }

    let healed = locale.format("admin-healed", &[("avatars", team.len().into())]);

    Ok(vec![Text::from(healed)])
}

/// Unlocks the category's points in every scene, quest doors aside, and its areas and map areas.
fn unlock_map(
    world: &mut World,
    player: Entity,
    op: &UnlockMapOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    let category = map_category(op.category, locale)?;
    let data = world.resource::<GameData>().0.clone();
    let (mut points, mut areas) = (0, 0);
    let mut events = Vec::new();
    for scene in data.scene().scenes.iter() {
        let unlocked = unlock_all(world, player, scene.id, category);
        points += unlocked.points.len();
        areas += unlocked.areas.len();
        events.extend(unlocked.events());
    }

    queue_map_events(world, player, events);

    let map_areas = if category.opens_areas() {
        open_all(world, player)
    } else {
        0
    };

    let args = [
        ("points", points.into()),
        ("areas", areas.into()),
        ("map-areas", map_areas.into()),
    ];

    Ok(vec![Text::from(locale.format("admin-map-unlocked", &args))])
}

fn map_category(category: UnlockMapCategory, locale: Locale) -> Result<MapCategory, ExecError> {
    match category {
        UnlockMapCategory::ALL => Ok(MapCategory::All),
        UnlockMapCategory::WAYPOINTS => Ok(MapCategory::Waypoints),
        UnlockMapCategory::STATUES => Ok(MapCategory::Statues),
        UnlockMapCategory::DOMAINS => Ok(MapCategory::Domains),
        UnlockMapCategory::WORLD => Ok(MapCategory::World),
        _ => Err(ExecError::Custom(locale.text("admin-map-bad-category"))),
    }
}

/// A whole map in one settle also trips its guard, so the events go out a batch at a time.
fn queue_map_events(world: &mut World, player: Entity, events: Vec<PlayerEventKind>) {
    let mut entity = world.entity_mut(player);
    let mut pending = entity.entry::<PendingMapEvents>().or_default().into_mut();
    let idle = pending.0.is_empty();
    pending.0.extend(events);
    let started = idle && !pending.0.is_empty();
    if started {
        schedule_map_batch(world, player);
    }
}

fn schedule_map_batch(world: &mut World, player: Entity) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: MAP_EVENT_PERIOD,
        repeat: Repeat::Once,
        owner: player,
        callback: emit_map_batch,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("unlockmap event timer not scheduled: {error}");
    }
}

fn emit_map_batch(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let Some(mut pending) = world.get_mut::<PendingMapEvents>(player) else {
        return;
    };

    let take = pending.0.len().min(MAP_EVENT_BATCH);
    let batch: Vec<_> = pending.0.drain(..take).collect();
    let done = pending.0.is_empty();
    if done {
        world.entity_mut(player).remove::<PendingMapEvents>();
    } else {
        schedule_map_batch(world, player);
    }

    for kind in batch {
        emit_player(world, player, kind);
    }
}

#[cfg(feature = "feature-shop")]
fn recharge(
    world: &mut World,
    player: Entity,
    op: &GrantProductOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    use open_shen_feature_shop::{Product, grant_product};
    use open_shen_transport::admin::ProductKind;

    let config_id = op.config_id;
    let product = match op.kind {
        ProductKind::MCOIN => Product::Mcoin { config_id },
        ProductKind::CARD => Product::Card { config_id },
        ProductKind::BATTLE_PASS => Product::BattlePass,
        _ => return Err(ExecError::Custom(locale.text("admin-product-bad-kind"))),
    };

    grant_product(world, player, product).map_err(ExecError::Rejected)?;

    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .unwrap_or_default();
    let granted = match product {
        Product::BattlePass => "admin-product-battle-pass",
        Product::Mcoin { .. } => "admin-product-mcoin",
        _ => "admin-product-card",
    };
    let args: [(&str, &dyn Display); 2] = [("product:value", &config_id), ("uid:player", &uid)];

    Ok(vec![styled(locale, granted, &args)])
}

#[cfg(not(feature = "feature-shop"))]
fn recharge(
    _: &mut World,
    _: Entity,
    _: &GrantProductOp,
    locale: Locale,
) -> Result<Vec<Text>, ExecError> {
    Err(ExecError::Custom(locale.text("admin-product-no-shop")))
}

/// By canonical name only: on this game the name may be another command's alias.
fn custom(
    world: &mut World,
    player: Entity,
    op: &CustomOp,
    lang: Lang,
    caller: Caller,
) -> Result<Reply, ExecError> {
    let unknown = || ExecError::UnknownCommand(op.name.clone());
    let registry = world
        .get_resource::<Commands>()
        .map(|commands| commands.0.clone())
        .ok_or_else(unknown)?;
    let tree = registry.world_command(&op.name).ok_or_else(unknown)?;
    let hash = registry.tree_hash(&op.name);

    commands::line::world::run(world, player, tree, hash, op, lang, caller)
        .map_err(ExecError::Custom)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::sync::Arc;

    use open_shen_ecs::persist::WorldRole;
    use open_shen_ecs::prelude::{
        GameData, Outbox, PlayerIndex, PropMap, PropSource, PropSources, Registrar, Registry,
        SaveEnvelope, Schedule, SettleLimits, SignalQueue, Stamina, StaminaValue, WallClock,
        WorldInit, WorldKind, fire_due, settle, spawn_object, spawn_player,
    };
    use open_shen_player_core::basic::resin::ResinRules;
    use open_shen_player_core::item::{BagLimits, LegendaryKeyLimit, ObtainTotals};
    use open_shen_player_core::scene_progress::{is_area_unlocked, is_point_unlocked};
    use open_shen_player_quest::talk::is_talk_finished;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{ChangeHpReason, MotionState};
    use open_shen_resources::{
        AbilityConfigs, AbilityTables, AcceptData, AvatarTables, ConfigAbility, DefaultAbilities,
        DungeonRow, DungeonTables, ItemTables, ItemUse, LogicType, MainQuestRow, MaterialRow,
        MonsterAffixRow, MonsterRow, MonsterTables, OverlaySource, QuestCond, QuestCondType,
        QuestContent, QuestContentType, QuestGlobalVarRow, QuestTables, ResourcePack, Sites,
        SubQuestRow, Table, TalkExec, TalkExecType, TalkRow, TalkTables, TypeName, WeaponTables,
    };
    use open_shen_resources::{
        GadgetConfigs, GadgetRow, GadgetTables, VehicleConfig, VehicleStamina, VehicleType,
    };
    use open_shen_resources::{
        MapAreaRow, MapAreaState, ScenePoint, ScenePointKind, ScenePoints, SceneRow, SceneTables,
        TransPointType, WorldAreaRow, WorldAreaType,
    };
    use open_shen_transport::admin::{HealOp, WorldMembersOp};
    use open_shen_types::{
        AbilityHash, EntityCategory, EntityId, FightProp, Guid, ItemId, ItemType, MainQuestId,
        PlayerDieType, TalkId, Uid, UnixMillis,
    };
    use open_shen_types::{PointId, Vec2};
    use open_shen_world_ability::Abilities;
    use open_shen_world_combat::StaminaRecovery;
    use open_shen_world_combat::vitals::stamina::StaminaMotion;
    use open_shen_world_combat::{
        DieInfo, DieRecords, FightProps, refresh, set_hp_ratio, set_life_state,
    };
    use open_shen_world_dungeon::DungeonConfig;
    use open_shen_world_gadget::Vehicle;
    use open_shen_world_scene::aoi::{PlayerView, ViewState};
    use open_shen_world_scene::enter::{EnterState, Entering, LeavingWorld};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;
    use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use open_shen_commands::text;

    use super::*;
    use crate::commands::CommandRegistry;
    use crate::commands::line::handler::Handler;
    use crate::runtime::testing::fixture_pack;

    fn rain(
        _: &mut World,
        _: Entity,
        args: &open_shen_commands::Args,
    ) -> Result<open_shen_commands::Reply, open_shen_commands::Failure> {
        let seconds = args.u32("seconds")?;

        Ok(open_shen_commands::Reply::success(format!(
            "It rains for {seconds} seconds."
        )))
    }

    /// `rain <player> <seconds>`, a world command also called `drizzle`.
    fn rain_command() -> open_shen_commands::CommandDef<Handler> {
        use open_shen_commands::{ArgType, TargetRule, arg, command};

        let seconds = arg("seconds", ArgType::int(1, 600)).runs(Handler::World(rain));
        command("rain", "command.rain")
            .alias("drizzle")
            .target(TargetRule::Online)
            .then(open_shen_commands::player().then(seconds))
    }

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.insert_resource(GameData(Arc::new(fixture_pack())));

        let registry = CommandRegistry::new(vec![rain_command()]).unwrap();
        world.insert_resource(Commands(Arc::new(registry)));
        let player = spawn_player(&mut world, Uid(100_000_001)).unwrap();

        (world, player)
    }

    fn op(op: admin_op::Op) -> AdminOp {
        AdminOp { op: Some(op), ..AdminOp::default() }
    }

    fn plain(lines: Vec<Text>) -> Vec<String> {
        lines.iter().map(Text::to_plain).collect()
    }

    /// The op's lines as the plain `output` the router reads.
    fn exec(
        world: &mut World,
        player: Entity,
        op: &AdminOp,
        lang: Lang,
    ) -> Result<Vec<String>, ExecError> {
        super::exec(world, player, op, lang, Caller::Operator).map(|reply| plain(reply.lines))
    }

    fn custom(name: &str, args: &[&str]) -> AdminOp {
        op(admin_op::Op::Custom(CustomOp {
            name: name.to_owned(),
            args: args.iter().map(|&arg| arg.to_owned()).collect(),
            ..CustomOp::default()
        }))
    }

    #[test]
    fn world_members_lists_every_player_of_the_world_lowest_uid_first() {
        let (mut world, player) = world();
        spawn_player(&mut world, Uid(100_000_000)).unwrap();
        let members = op(admin_op::Op::WorldMembers(WorldMembersOp::default()));

        let listed = exec(&mut world, player, &members, Lang::En);

        assert_eq!(listed.unwrap(), ["100000000", "100000001"]);
    }

    #[test]
    fn a_rejected_grant_leaves_the_bag_unchanged() {
        let (mut world, player) = world();
        let unknown = ItemCount { item: ItemId(999_999), count: 5 };
        let give = op(admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![unknown.into()],
            ..GrantItemsOp::default()
        }));

        let ran = exec(&mut world, player, &give, Lang::En);

        assert_eq!(ran, Err(ExecError::Rejected(Retcode::FAIL)));
        let count = open_shen_player_core::item::count(&world, player, ItemId(999_999));
        assert_eq!(count, 0);
    }

    /// A player still on the born screen, in a world whose pack holds one material.
    fn world_with_material(row: MaterialRow) -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![row]).unwrap(),
            ..ItemTables::default()
        });

        let mut registrar = Registrar::new();
        registrar.add(open_shen_player_core::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: QUEST_UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: UnixMillis(1_795_003_200_000),
        };

        let mut world = registry.new_world(&init, &|_| {}).world;
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, QUEST_UID, &envelope, WorldRole::Owner)
            .unwrap();

        (world, player)
    }

    #[test]
    fn a_give_of_an_avatar_card_waits_for_the_born_screen() {
        let card = ItemId(1_021);
        let gain = ItemUse {
            use_op: ItemUseOp::GainAvatar,
            ..ItemUse::default()
        };
        let row = MaterialRow {
            id: card,
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: true,
            item_use: vec![gain],
            ..MaterialRow::default()
        };

        let (mut world, player) = world_with_material(row);
        let give = op(admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![ItemCount { item: card, count: 1 }.into()],
            ..GrantItemsOp::default()
        }));

        let ran = exec(&mut world, player, &give, Lang::En);

        let refused = format!(
            "Player {QUEST_UID} has not chosen a Traveler yet. Give avatar cards once the opening has chosen one."
        );
        assert_eq!(ran, Err(ExecError::Custom(refused)));
    }

    #[test]
    fn a_give_skips_the_lifetime_item_limit() {
        let keepsake = ItemId(101_501);
        let row = MaterialRow {
            id: keepsake,
            item_type: ItemType::Material,
            stack_limit: 100,
            global_item_limit: 10,
            ..MaterialRow::default()
        };

        let (mut world, player) = world_with_material(row);
        let give = op(admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![ItemCount { item: keepsake, count: 20 }.into()],
            ..GrantItemsOp::default()
        }));

        let ran = exec(&mut world, player, &give, Lang::En);

        assert_eq!(
            ran,
            reply(&format!("Gave 20 of item 101501 to player {QUEST_UID}."))
        );
        assert_eq!(
            open_shen_player_core::item::count(&world, player, keepsake),
            20
        );
        assert_eq!(world.get::<ObtainTotals>(player), None);
    }

    #[test]
    fn each_weapon_refusal_comes_from_the_locale_files() {
        let refused =
            |error| weapon_refused(&error, ItemId(11501), Locale::EnUs).message(Locale::EnUs);

        assert_eq!(
            refused(WeaponGrantError::NotWeapon(ItemId(11501))),
            "Item 11501 is not a weapon, so it takes no level, ascension or refinement."
        );
        assert_eq!(
            refused(WeaponGrantError::Level(90)),
            "Weapon 11501 takes a level from 1 to 90."
        );
        assert_eq!(
            refused(WeaponGrantError::Ascension { ascension: 1, level: 19 }),
            "Weapon 11501 cannot be at ascension 1 and level 19."
        );
        assert_eq!(
            refused(WeaponGrantError::Rank(5)),
            "Weapon 11501 takes a refinement rank from 1 to 5."
        );
    }

    #[test]
    fn a_give_reply_names_what_each_line_lost() {
        let line = |item, count| ItemCount { item: ItemId(item), count };
        let items = [line(201, 5), line(101_501, 20), line(101_501, 4)];
        let lost = [line(101_501, 12)];

        let lines = plain(gave(&items, &lost, Uid(7), Locale::EnUs));

        let expected = [
            "Gave 5 of item 201 to player 7.",
            "Gave 8 of item 101501 to player 7. A cap kept back 12 more.",
            "Gave 4 of item 101501 to player 7.",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn a_give_reply_styles_the_count_and_item_as_values_and_the_uid_as_a_player() {
        let line = |item, count| ItemCount { item: ItemId(item), count };

        let lines = gave(
            &[line(202, 1_000), line(101_501, 20)],
            &[line(101_501, 12)],
            Uid(7),
            Locale::EnUs,
        );

        let gave = Text::new()
            .plain("Gave ")
            .value("1,000")
            .plain(" of item ")
            .value(202)
            .plain(" to player ")
            .player(7)
            .plain(".");
        assert_eq!(lines[0], gave);
        let capped = text!(
            "Gave {n:value} of item {item:value} to player {uid:player}. A cap kept back \
             {cut:value} more.",
            n = 8,
            item = 101_501,
            uid = 7,
            cut = 12
        );
        assert_eq!(lines[1], capped);
    }

    #[test]
    fn heal_replies_count_the_avatars_and_godmode_replies_style_the_player() {
        let (mut world, player) = world();
        let godmode = op(admin_op::Op::Godmode(GodmodeOp {
            on: true,
            ..GodmodeOp::default()
        }));

        let healed = super::exec(
            &mut world,
            player,
            &op(admin_op::Op::Heal(HealOp::default())),
            Lang::En,
            Caller::Operator,
        );
        let invincible = super::exec(&mut world, player, &godmode, Lang::En, Caller::Operator);

        assert_eq!(healed.unwrap().lines, [Text::from("Healed 0 avatars.")]);
        assert_eq!(
            invincible.unwrap().lines,
            [text!(
                "The avatars of player {uid:player} now take no damage.",
                uid = 100_000_001
            )]
        );
    }

    #[test]
    fn a_prop_value_out_of_bounds_is_rejected_naming_the_bound() {
        let (mut world, player) = world();
        let set = |value| {
            op(admin_op::Op::SetProp(SetPropOp {
                prop: "PLAYER_LEVEL".to_owned(),
                value,
                ..SetPropOp::default()
            }))
        };

        let ran = exec(&mut world, player, &set(61), Lang::En);

        let bound = ExecError::OutOfBounds { what: "PLAYER_LEVEL", min: 1, max: 60 };
        assert_eq!(ran, Err(bound.clone()));
        assert_eq!(bound.to_string(), "PLAYER_LEVEL must be from 1 to 60.");
    }

    #[test]
    fn a_spawn_count_or_monster_level_past_the_parsers_bounds_is_rejected() {
        let (mut world, player) = world();
        let spawn = |kind, count, level| {
            op(admin_op::Op::Spawn(SpawnOp {
                kind,
                id: 21010101,
                count,
                level,
                ..SpawnOp::default()
            }))
        };

        let bound = |what, max| ExecError::OutOfBounds { what, min: 1, max };
        let cases = [
            (
                spawn(SpawnKind::MONSTER, 0, 1),
                bound("admin-bound-count", 50),
            ),
            (
                spawn(SpawnKind::GADGET, 4_000_000_000, 0),
                bound("admin-bound-count", 50),
            ),
            (
                spawn(SpawnKind::MONSTER, 1, 0),
                bound("admin-bound-level", 200),
            ),
            (
                spawn(SpawnKind::MONSTER, 1, 201),
                bound("admin-bound-level", 200),
            ),
            (
                spawn(SpawnKind::GADGET, 1, 0),
                ExecError::Rejected(Retcode::CUR_SCENE_IS_NULL),
            ),
        ];

        for (spawn, error) in cases {
            assert_eq!(exec(&mut world, player, &spawn, Lang::En), Err(error));
        }
    }

    #[test]
    fn a_spawned_monster_gets_the_ops_affixes_and_their_abilities_once() {
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, Uid(100_000_001));
        let unarmed = MonsterRow {
            id: MonsterId(21010101),
            affix: vec![9009],
            ..MonsterRow::default()
        };

        let affix = |id, name: &str| MonsterAffixRow {
            id,
            ability_name: vec![name.to_owned()],
            pre_add: false,
        };

        let affixes = vec![affix(8005, "Affix_Gm"), affix(9009, "Affix_Excel")];
        let config = |name: &str| ConfigAbility {
            name: name.to_owned(),
            hash: AbilityHash::of(name),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: Sites::default(),
        };

        let configs = vec![config("Affix_Gm"), config("Affix_Excel")];
        let mut pack = fixture_pack();
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", vec![unarmed]).unwrap(),
            affixes: Table::from_rows("affixes", affixes).unwrap(),
            ..MonsterTables::default()
        });

        pack.set_ability(AbilityTables {
            configs: AbilityConfigs::from_configs("test", configs).unwrap(),
            defaults: DefaultAbilities {
                non_humanoid_move_abilities: Some(Vec::new()),
                ..DefaultAbilities::default()
            },
            ..AbilityTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let player = crate::coop::testing::player(
            &mut world,
            &registry,
            Uid(100_000_001),
            SceneKind::BigWorld,
        );
        let spawn = op(admin_op::Op::Spawn(SpawnOp {
            kind: SpawnKind::MONSTER,
            id: 21010101,
            count: 1,
            level: 1,
            affixes: vec![9009, 8005],
            ..SpawnOp::default()
        }));

        let ran = exec(&mut world, player, &spawn, Lang::En);

        assert_eq!(ran, reply("Spawned 1 of monster 21010101."));
        let mut monsters = world.query::<(&Monster, &Abilities)>();
        let (monster, abilities) = monsters.single(&world).unwrap();
        assert_eq!(monster.affixes, [8005, 9009]);
        let granted: Vec<_> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        let names = ["Affix_Gm", "Affix_Excel"].map(AbilityHash::of);
        assert_eq!(granted, names);
    }

    #[test]
    fn a_spawned_vehicle_is_the_players_own_and_a_second_replaces_the_first() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let sorush = GadgetRow {
            id: GadgetId(45_002_001),
            gadget_type: "Vehicle".to_owned(),
            json_name: "Vehicle_Sorush".to_owned(),
            ..GadgetRow::default()
        };

        let config = VehicleConfig {
            vehicle_type: VehicleType::Sorush,
            default_level: 1,
            server_buff_id: None,
            stamina: VehicleStamina::default(),
            has_seats: true,
        };

        let mut pack = fixture_pack();
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![sorush]).unwrap(),
            configs: GadgetConfigs::default().with_vehicle("Vehicle_Sorush", config),
            ..GadgetTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let spawn = op(admin_op::Op::Spawn(SpawnOp {
            kind: SpawnKind::GADGET,
            id: 45_002_001,
            count: 1,
            ..SpawnOp::default()
        }));

        let first = exec(&mut world, player, &spawn, Lang::En);
        let second = exec(&mut world, player, &spawn, Lang::En);

        assert_eq!(first, reply("Spawned 1 of gadget 45002001."));
        assert_eq!(second, first);
        let mut vehicles = world.query::<&Vehicle>();
        let owners: Vec<_> = vehicles.iter(&world).map(|vehicle| vehicle.owner).collect();
        assert_eq!(owners, [Some(uid)]);
    }

    fn bag_world() -> (World, Entity) {
        let (mut world, player) = world();
        world.insert_resource(BagLimits::default());
        world.insert_resource(LegendaryKeyLimit::default());
        world.insert_resource(ResinRules::default());
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();

        (world, player)
    }

    fn set_to(prop: &str, value: i64) -> AdminOp {
        op(admin_op::Op::SetProp(SetPropOp {
            prop: prop.to_owned(),
            value,
            ..SetPropOp::default()
        }))
    }

    fn reply(line: &str) -> Result<Vec<String>, ExecError> {
        Ok(vec![line.to_owned()])
    }

    #[test]
    fn a_currency_prop_grants_or_pays_the_difference() {
        let (mut world, player) = bag_world();

        let raised = exec(&mut world, player, &set_to("PLAYER_SCOIN", 500), Lang::En);
        let lowered = exec(&mut world, player, &set_to("PLAYER_SCOIN", 200), Lang::En);

        assert_eq!(
            raised,
            reply("Set PROP_PLAYER_SCOIN of player 100000001 to 500.")
        );
        assert_eq!(
            lowered,
            reply("Set PROP_PLAYER_SCOIN of player 100000001 to 200.")
        );
        let mora = open_shen_player_core::item::count(&world, player, ItemId(202));
        assert_eq!(mora, 200);
    }

    #[test]
    fn a_debt_prop_sets_the_debt_that_a_later_raise_repays_first() {
        let (mut world, player) = bag_world();

        let owed = exec(
            &mut world,
            player,
            &set_to("PLAYER_WAIT_SUB_SCOIN", 70),
            Lang::En,
        );
        let lowered = exec(&mut world, player, &set_to("PLAYER_SCOIN", 0), Lang::En);
        let raised = exec(&mut world, player, &set_to("PLAYER_SCOIN", 100), Lang::En);

        assert_eq!(
            owed,
            reply("Set PROP_PLAYER_WAIT_SUB_SCOIN of player 100000001 to 70.")
        );
        assert_eq!(
            lowered,
            reply("Set PROP_PLAYER_SCOIN of player 100000001 to 0.")
        );
        assert_eq!(
            raised,
            reply("Set PROP_PLAYER_SCOIN of player 100000001 to 30.")
        );
        let debt = props::prop(&world, player, PlayerProp::WaitSubScoin);
        assert_eq!(debt, 0);
    }

    #[test]
    fn a_currency_the_bag_or_the_wallet_refuses_is_rejected_unchanged() {
        let (mut world, player) = bag_world();
        exec(&mut world, player, &set_to("PLAYER_SCOIN", 50), Lang::En).unwrap();
        exec(
            &mut world,
            player,
            &set_to("PLAYER_WAIT_SUB_SCOIN", 5),
            Lang::En,
        )
        .unwrap();

        let in_debt = exec(&mut world, player, &set_to("PLAYER_SCOIN", 10), Lang::En);
        let genesis = exec(&mut world, player, &set_to("PLAYER_MCOIN", 10), Lang::En);
        let resin = exec(&mut world, player, &set_to("PLAYER_RESIN", 2001), Lang::En);

        let short = Retcode(open_shen_proto::game::Retcode::SCOIN_NOT_ENOUGH.0);
        assert_eq!(in_debt, Err(ExecError::Rejected(short)));
        assert_eq!(genesis, Err(ExecError::Rejected(Retcode::FAIL)));
        let bound = ExecError::OutOfBounds { what: "PLAYER_RESIN", min: 0, max: 2000 };
        assert_eq!(resin, Err(bound));
        let mora = open_shen_player_core::item::count(&world, player, ItemId(202));
        assert_eq!(mora, 50);
    }

    #[test]
    fn persist_stamina_moves_under_its_limit_and_temporary_is_written_as_given() {
        let (mut world, player) = bag_world();
        let stamina = Stamina {
            cur_persist: StaminaValue(5_000),
            cur_temporary: StaminaValue(0),
        };

        let recovery = StaminaRecovery {
            limit: StaminaValue(10_000),
            ..StaminaRecovery::default()
        };

        world.entity_mut(player).insert((stamina, recovery));

        let lowered = exec(
            &mut world,
            player,
            &set_to("CUR_PERSIST_STAMINA", 3_000),
            Lang::En,
        );
        let capped = exec(
            &mut world,
            player,
            &set_to("CUR_PERSIST_STAMINA", 12_000),
            Lang::En,
        );
        let temporary = exec(
            &mut world,
            player,
            &set_to("CUR_TEMPORARY_STAMINA", 300),
            Lang::En,
        );

        assert_eq!(
            lowered,
            reply("Set PROP_CUR_PERSIST_STAMINA of player 100000001 to 3,000.")
        );
        assert_eq!(
            capped,
            reply("Set PROP_CUR_PERSIST_STAMINA of player 100000001 to 10,000.")
        );
        assert_eq!(
            temporary,
            reply("Set PROP_CUR_TEMPORARY_STAMINA of player 100000001 to 300.")
        );
        let stamina = *world.get::<Stamina>(player).unwrap();
        assert_eq!(stamina.cur_persist, StaminaValue(10_000));
    }

    #[test]
    fn a_gm_stamina_of_zero_drowns_a_swimming_team() {
        let (mut world, player) = bag_world();
        world.register_component::<Peer>();
        world.init_resource::<DieRecords>();
        let scene = world.spawn_empty().id();
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            ..PlayerView::default()
        };

        let stamina = Stamina {
            cur_persist: StaminaValue(5_000),
            cur_temporary: StaminaValue(0),
        };

        world.entity_mut(player).insert((view, stamina));
        let avatar = team_avatar(&mut world, player, scene, 1, Some(0));
        let swimming = StaminaMotion {
            state: MotionState::SWIM_IDLE,
            ..StaminaMotion::default()
        };

        world.entity_mut(avatar).insert((CurrentAvatar, swimming));

        let emptied = exec(
            &mut world,
            player,
            &set_to("CUR_PERSIST_STAMINA", 0),
            Lang::En,
        );

        assert_eq!(
            emptied,
            reply("Set PROP_CUR_PERSIST_STAMINA of player 100000001 to 0.")
        );
        let life = *world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Dead);
        assert_eq!(life.die_type, PlayerDieType::Drawn);
    }

    #[test]
    fn a_gm_stamina_of_zero_on_land_drowns_nobody() {
        let (mut world, player) = bag_world();
        world.register_component::<Peer>();
        world.init_resource::<DieRecords>();
        let scene = world.spawn_empty().id();
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            ..PlayerView::default()
        };

        let stamina = Stamina {
            cur_persist: StaminaValue(5_000),
            cur_temporary: StaminaValue(0),
        };

        world.entity_mut(player).insert((view, stamina));
        let avatar = team_avatar(&mut world, player, scene, 1, Some(0));
        world.entity_mut(avatar).insert(CurrentAvatar);

        let emptied = exec(
            &mut world,
            player,
            &set_to("CUR_PERSIST_STAMINA", 0),
            Lang::En,
        );

        assert_eq!(
            emptied,
            reply("Set PROP_CUR_PERSIST_STAMINA of player 100000001 to 0.")
        );
        let stamina = world.get::<Stamina>(player).unwrap();
        assert_eq!(stamina.cur_persist, StaminaValue(0));
        assert_eq!(world.get::<Life>(avatar).unwrap().state, LifeState::Alive);
    }

    #[test]
    fn godmode_on_and_off_insert_and_remove_the_marker_on_the_player() {
        let (mut world, player) = world();
        let toggle = |on| {
            op(admin_op::Op::Godmode(GodmodeOp {
                on,
                ..GodmodeOp::default()
            }))
        };

        let on = exec(&mut world, player, &toggle(true), Lang::En);
        let marked = world.get::<GmInvincible>(player).is_some();
        let off = exec(&mut world, player, &toggle(false), Lang::En);
        let again = exec(&mut world, player, &toggle(false), Lang::En);

        assert_eq!(
            on,
            reply("The avatars of player 100000001 now take no damage.")
        );
        assert!(marked);
        let off_text = "The avatars of player 100000001 take damage again.";
        assert_eq!(off, reply(off_text));
        assert_eq!(again, reply(off_text));
        assert!(world.get::<GmInvincible>(player).is_none());
    }

    const QUEST_UID: Uid = Uid(10001);
    const FIRST: QuestId = QuestId(90101);
    const NEXT: QuestId = QuestId(90102);
    /// Main 902's only step finishes on a content type no build knows, so the gate blocks it.
    const BLOCKED: QuestId = QuestId(90201);
    /// Main 903's only step: a rewind step with no accept row.
    const ROWLESS_REWIND: QuestId = QuestId(90301);
    /// Main 905's only step: a rewind step accepted once `FIRST` is finished.
    const CONDED_REWIND: QuestId = QuestId(90501);
    /// Main 906's only step: a rewind step with no accept conds.
    const FREE_REWIND: QuestId = QuestId(90601);
    /// Main 904's only step, finished by `TALK`, which saves itself as finished.
    const TALKED_STEP: QuestId = QuestId(90401);
    const TALK: TalkId = TalkId(90401);
    /// Main 907's first step, then `VAR_STEP`, accepted once its quest var 0 is 2.
    const VAR_FIRST: QuestId = QuestId(90701);
    const VAR_STEP: QuestId = QuestId(90702);
    /// Main 908's only step, accepted once `GLOBAL_KEY` is 5.
    const GLOBAL_STEP: QuestId = QuestId(90801);
    const GLOBAL_KEY: u32 = 9001;

    fn sub_quest(id: QuestId, main: u32, order: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        SubQuestRow {
            id,
            main: MainQuestId(main),
            order,
            accept: Some(AcceptData {
                cond_comb: LogicType::None,
                conds,
                begin_exec: Vec::new(),
                source: OverlaySource::Curated,
            }),
            finish_cond: vec![QuestContent {
                kind: TypeName::Known(QuestContentType::FinishPlot),
                ..QuestContent::default()
            }],
            ..SubQuestRow::default()
        }
    }

    /// Main 901 in two steps, the second accepted once the first is finished.
    ///
    /// 902 and 903 stay blocked.
    fn quest_pack() -> ResourcePack {
        let after_first = QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![i64::from(FIRST.0), 3],
            ..QuestCond::default()
        };

        let unknown = QuestContent {
            kind: TypeName::Unknown("QUEST_CONTENT_FROM_A_LATER_CLIENT".into()),
            ..QuestContent::default()
        };

        let blocked = SubQuestRow {
            finish_cond: vec![unknown],
            ..sub_quest(BLOCKED, 902, 1, Vec::new())
        };

        let rowless_rewind = SubQuestRow {
            accept: None,
            is_rewind: true,
            ..sub_quest(ROWLESS_REWIND, 903, 1, Vec::new())
        };

        let rewind =
            |id, main, conds| SubQuestRow { is_rewind: true, ..sub_quest(id, main, 1, conds) };
        let talked = QuestContent {
            kind: TypeName::Known(QuestContentType::CompleteTalk),
            params: vec![i64::from(TALK.0)],
            ..QuestContent::default()
        };

        let talked_step = SubQuestRow {
            finish_cond: vec![talked],
            ..sub_quest(TALKED_STEP, 904, 1, Vec::new())
        };

        let next = SubQuestRow {
            finish_parent: true,
            ..sub_quest(NEXT, 901, 2, vec![after_first.clone()])
        };

        let var_is_2 = QuestCond {
            kind: TypeName::Known(QuestCondType::QuestVarEqual),
            params: vec![0, 2, 0, 0, 0],
            ..QuestCond::default()
        };

        let global_is_5 = QuestCond {
            kind: TypeName::Known(QuestCondType::QuestGlobalVarEqual),
            params: vec![i64::from(GLOBAL_KEY), 5, 0, 0, 0],
            ..QuestCond::default()
        };

        let subs = vec![
            sub_quest(FIRST, 901, 1, Vec::new()),
            next,
            blocked,
            rowless_rewind,
            talked_step,
            rewind(CONDED_REWIND, 905, vec![after_first]),
            rewind(FREE_REWIND, 906, Vec::new()),
            sub_quest(VAR_FIRST, 907, 1, Vec::new()),
            sub_quest(VAR_STEP, 907, 2, vec![var_is_2]),
            sub_quest(GLOBAL_STEP, 908, 1, vec![global_is_5]),
        ];
        let main = |id| MainQuestRow { id: MainQuestId(id), ..MainQuestRow::default() };
        let mains = vec![
            main(901),
            main(902),
            main(903),
            main(904),
            main(905),
            main(906),
            main(907),
            main(908),
        ];
        let global = QuestGlobalVarRow { id: GLOBAL_KEY, ..QuestGlobalVarRow::default() };
        let mut quests = QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::from_rows("global vars", vec![global]).unwrap(),
        );
        let save_talk = TalkExec {
            kind: TypeName::Known(TalkExecType::SaveTalkId),
            params: vec![TALK.0.to_string().into()],
        };

        let talk = TalkRow {
            id: TALK,
            quest_id: MainQuestId(904),
            finish_exec: vec![save_talk],
            ..TalkRow::default()
        };

        quests.talk = TalkTables::new(Table::from_rows("talks", vec![talk]).unwrap());
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables::default());
        pack.set_quest(quests);

        pack
    }

    /// The quest plugin's own world, settled after each op as a world task settles a request.
    struct QuestWorld {
        registry: Arc<Registry>,
        world: World,
        react: Schedule,
        player: Entity,
    }

    impl QuestWorld {
        fn new() -> Self {
            let mut registrar = Registrar::new();
            registrar.add(open_shen_player_quest::PLUGIN);
            let registry = Arc::new(registrar.finish().unwrap());
            let init = WorldInit {
                owner: QUEST_UID,
                kind: WorldKind::Big,
                seed: 1,
                data: Arc::new(quest_pack()),
                now: UnixMillis(1_795_003_200_000),
            };

            let parts = registry.new_world(&init, &|_| {});
            let mut world = parts.world;
            let envelope = SaveEnvelope::default();
            let player = registry
                .restore_player(&mut world, QUEST_UID, &envelope, WorldRole::Owner)
                .unwrap();

            Self { registry, world, react: parts.react, player }
        }

        fn run(&mut self, action: QuestAction, quest: QuestId, force: bool) -> Ran {
            self.run_op(QuestOp {
                action,
                quest_id: quest.0,
                force,
                ..QuestOp::default()
            })
        }

        fn set(&mut self, action: QuestAction, id: u32, index: u32, value: i32) -> Ran {
            self.run_op(QuestOp {
                action,
                quest_id: id,
                index,
                value,
                ..QuestOp::default()
            })
        }

        fn run_op(&mut self, quest: QuestOp) -> Ran {
            let op = op(admin_op::Op::Quest(quest));
            let ran = exec(&mut self.world, self.player, &op, Lang::En);

            let routes = self.registry.routes();
            settle(
                &mut self.world,
                routes,
                &mut self.react,
                SettleLimits::default(),
            );

            ran
        }

        fn state(&self, quest: QuestId) -> QuestState {
            open_shen_player_quest::state(&self.world, self.player, quest)
        }
    }

    type Ran = Result<Vec<String>, ExecError>;

    #[test]
    fn talk_finish_runs_the_talks_execs_and_finishes_the_step_waiting_on_it() {
        let mut quests = QuestWorld::new();
        quests.run(QuestAction::ACCEPT, TALKED_STEP, false).unwrap();
        let player = quests.player;
        let mut run = |line: &str| {
            let mut talk = open_shen_player_quest::commands::commands().into_iter();
            let talk = talk.find(|command| command.name() == "talk").unwrap();
            let talk = talk.map_runs(Handler::World);
            crate::commands::testing::run_on(&mut quests.world, player, talk, line)
        };

        let finished = run("talk finish @s 90401");
        let unknown = run("talk finish @s 4242");

        assert_eq!(finished, Ok("Finished talk 90401.".to_owned()));
        assert_eq!(unknown, Err("No talk has the id 4242.".to_owned()));

        assert_eq!(quests.state(TALKED_STEP), QuestState::Finished);
        assert!(is_talk_finished(&quests.world, player, TALK));
    }

    #[test]
    fn a_quest_op_accepts_and_finishes_into_the_quest_book() {
        let mut quests = QuestWorld::new();

        let accepted = quests.run(QuestAction::ACCEPT, FIRST, false);
        let running = quests.state(FIRST);
        let finished = quests.run(QuestAction::FINISH, FIRST, false);

        assert_eq!(accepted, reply("Accepted quest 90101."));
        assert_eq!(running, QuestState::Unfinished);
        assert_eq!(finished, reply("Finished quest 90101."));
        assert_eq!(quests.state(FIRST), QuestState::Finished);
        assert_eq!(quests.state(NEXT), QuestState::Unfinished);
    }

    #[test]
    fn a_blocked_main_is_accepted_only_when_forced() {
        let mut quests = QuestWorld::new();

        let refused = quests.run(QuestAction::ACCEPT, BLOCKED, false);
        let unstarted = quests.state(BLOCKED);
        let forced = quests.run(QuestAction::ACCEPT, BLOCKED, true);

        let Err(ExecError::QuestRefused(reason)) = refused else {
            panic!("not refused: {refused:?}");
        };

        assert!(
            reason.starts_with("Main quest 902 cannot start on this server ("),
            "{reason}"
        );
        assert!(
            reason.contains("QUEST_CONTENT_FROM_A_LATER_CLIENT"),
            "{reason}"
        );
        assert!(
            reason.ends_with("). Add force to accept it anyway."),
            "{reason}"
        );
        assert_eq!(unstarted, QuestState::None);
        assert_eq!(forced, reply("Accepted quest 90201."));
        assert_eq!(quests.state(BLOCKED), QuestState::Unfinished);
    }

    #[test]
    fn forcing_a_rewind_step_with_no_accept_row_warns_that_a_relog_drops_it() {
        let mut quests = QuestWorld::new();

        let forced = quests.run(QuestAction::ACCEPT, ROWLESS_REWIND, true);

        let lines = [
            "Accepted quest 90301.",
            "Quest 90301 is a rewind step with no accept row, so a relog or rollback drops it.",
        ];
        assert_eq!(forced.unwrap(), lines);
    }

    #[test]
    fn forcing_a_rewind_step_whose_accept_conds_fail_warns_that_a_relog_drops_it() {
        let mut quests = QuestWorld::new();

        let refused = quests.run(QuestAction::ACCEPT, CONDED_REWIND, true);
        let free = quests.run(QuestAction::ACCEPT, FREE_REWIND, true);

        let lines = [
            "Accepted quest 90501.",
            "Quest 90501 is a rewind step whose accept conditions fail, so a relog or rollback drops it.",
        ];
        assert_eq!(refused.unwrap(), lines);
        assert_eq!(free, reply("Accepted quest 90601."));
    }

    #[test]
    fn finishing_a_quest_that_is_not_running_is_refused() {
        let mut quests = QuestWorld::new();

        let refused = quests.run(QuestAction::FINISH, NEXT, false);
        let unstarted = quests.state(NEXT);
        let unset = quests.run(QuestAction::NONE, FIRST, false);
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        quests.run(QuestAction::FINISH, FIRST, false).unwrap();
        let again = quests.run(QuestAction::FINISH, FIRST, false);

        let not_live = |quest| {
            Err(ExecError::QuestRefused(format!(
                "Quest {quest} is not running, so it cannot be finished."
            )))
        };

        assert_eq!(refused, not_live(NEXT));
        assert_eq!(unstarted, QuestState::None);
        let unset_text = "The quest action must be accept, finish, fail, clear, finish-parent, \
                          rollback, var, global, state or content.";
        assert_eq!(unset.unwrap_err().to_string(), unset_text);
        assert_eq!(again, not_live(FIRST));
    }

    #[test]
    fn finishing_a_parent_finishes_its_steps_and_refuses_a_main_never_started() {
        let mut quests = QuestWorld::new();
        let finish_parent = |quests: &mut QuestWorld, main| {
            quests.run(QuestAction::FINISH_PARENT, QuestId(main), false)
        };

        let unstarted = finish_parent(&mut quests, 901);
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        let finished = finish_parent(&mut quests, 901);
        let again = finish_parent(&mut quests, 901);

        let refused = "Main quest 901 was never started.".to_owned();
        assert_eq!(unstarted, Err(ExecError::Custom(refused)));
        assert_eq!(finished, reply("Finished main quest 901."));
        assert_eq!(again, reply("Main quest 901 was already finished."));
        let main = parent_state(&quests.world, quests.player, MainQuestId(901));
        assert_eq!(main, Some(ParentQuestState::Finished));
    }

    #[test]
    fn finishing_a_parent_names_a_main_with_no_row_and_one_no_step_ended() {
        let mut quests = QuestWorld::new();
        let finish_parent = |quests: &mut QuestWorld, main| {
            quests.run(QuestAction::FINISH_PARENT, QuestId(main), false)
        };

        let rowless = finish_parent(&mut quests, 999);
        quests.run(QuestAction::ACCEPT, TALKED_STEP, false).unwrap();
        let unended = finish_parent(&mut quests, 904);

        let refused = "No main quest has the id 999.".to_owned();
        let open = "Main quest 904 did not finish, because a step refused its accept or finish.";
        assert_eq!(rowless, Err(ExecError::QuestRefused(refused)));
        assert_eq!(unended, reply(open));
        assert_eq!(quests.state(TALKED_STEP), QuestState::Finished);
    }

    #[test]
    fn setting_a_quest_state_names_the_state_and_refuses_an_unknown_quest() {
        let mut quests = QuestWorld::new();
        let set = |quests: &mut QuestWorld, quest: QuestId, state| {
            quests.run_op(QuestOp {
                action: QuestAction::STATE,
                quest_id: quest.0,
                state,
                ..QuestOp::default()
            })
        };

        let finished = set(&mut quests, FIRST, QuestStepState::FINISHED);
        let unknown = set(&mut quests, QuestId(99_999), QuestStepState::RUNNING);

        let refused = "No quest has the id 99999.".to_owned();
        assert_eq!(finished, reply("Set quest 90101 to finished."));
        assert_eq!(quests.state(FIRST), QuestState::Finished);
        assert_eq!(quests.state(NEXT), QuestState::Unfinished);
        assert_eq!(unknown, Err(ExecError::QuestRefused(refused)));
    }

    #[test]
    fn setting_a_content_finishes_a_running_step_and_refuses_an_idle_step_or_a_bad_index() {
        let mut quests = QuestWorld::new();
        let set = |quests: &mut QuestWorld, index, value| {
            quests.run_op(QuestOp {
                action: QuestAction::CONTENT,
                quest_id: FIRST.0,
                list: QuestContentList::FINISH,
                index,
                value,
                ..QuestOp::default()
            })
        };

        let idle = set(&mut quests, 0, 1);
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        let past = set(&mut quests, 1, 1);
        let negative = set(&mut quests, 0, -1);
        let still = quests.state(FIRST);
        let reached = set(&mut quests, 0, 9);

        let idle_text = "Quest 90101 is not running, so its progress cannot be set.";
        let past_text = "Quest 90101 has no finish content 1; its finish list holds 1.";
        let negative_text = "The progress must be 0 or more, not -1.";
        assert_eq!(idle, Err(ExecError::Custom(idle_text.to_owned())));
        assert_eq!(past, Err(ExecError::Custom(past_text.to_owned())));
        assert_eq!(negative, Err(ExecError::Custom(negative_text.to_owned())));
        assert_eq!(still, QuestState::Unfinished);
        assert_eq!(reached, reply("Set finish content 0 of quest 90101 to 1."));
        assert_eq!(quests.state(FIRST), QuestState::Finished);
    }

    #[test]
    fn failing_a_quest_fails_only_a_running_one() {
        let mut quests = QuestWorld::new();

        let unstarted = quests.run(QuestAction::FAIL, FIRST, false);
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        let failed = quests.run(QuestAction::FAIL, FIRST, false);

        let not_running = format!("Quest {FIRST} is not running, so it cannot be failed.");
        assert_eq!(unstarted, Err(ExecError::Custom(not_running)));
        assert_eq!(failed, reply("Failed quest 90101."));
        assert_eq!(quests.state(FIRST), QuestState::Failed);
    }

    #[test]
    fn rolling_back_a_main_offers_its_steps_again_from_the_first() {
        let mut quests = QuestWorld::new();

        let unstarted = quests.run(QuestAction::ROLLBACK, QuestId(901), false);
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        quests.run(QuestAction::FINISH, FIRST, false).unwrap();
        let rolled = quests.run(QuestAction::ROLLBACK, QuestId(901), false);

        let never = "Main quest 901 was never started.".to_owned();
        assert_eq!(unstarted, Err(ExecError::Custom(never)));
        assert_eq!(rolled, reply("Rolled back main quest 901."));
        assert_eq!(quests.state(FIRST), QuestState::Unfinished);
        assert_eq!(quests.state(NEXT), QuestState::None);
    }

    #[test]
    fn rolling_back_a_finished_main_points_at_clear_and_keeps_it_finished() {
        let mut quests = QuestWorld::new();
        quests.run(QuestAction::ACCEPT, FIRST, false).unwrap();
        quests
            .run(QuestAction::FINISH_PARENT, QuestId(901), false)
            .unwrap();

        let refused = quests.run(QuestAction::ROLLBACK, QuestId(901), false);

        let ended = "Main quest 901 has ended, so only quest clear restarts it.".to_owned();
        assert_eq!(refused, Err(ExecError::Custom(ended)));
        let main = parent_state(&quests.world, quests.player, MainQuestId(901));
        assert_eq!(main, Some(ParentQuestState::Finished));
    }

    #[test]
    fn rolling_back_a_main_whose_first_step_no_longer_accepts_says_it_was_dropped() {
        let mut quests = QuestWorld::new();
        quests.set(QuestAction::GLOBAL, GLOBAL_KEY, 0, 5).unwrap();
        quests.set(QuestAction::GLOBAL, GLOBAL_KEY, 0, 4).unwrap();

        let rolled = quests.run(QuestAction::ROLLBACK, QuestId(908), false);

        let dropped =
            "Rolled back main quest 908, then dropped it, because no step accepted again.";
        assert_eq!(rolled, reply(dropped));
        assert_eq!(quests.state(GLOBAL_STEP), QuestState::None);
    }

    #[test]
    fn setting_a_quest_var_accepts_the_step_whose_cond_reads_it() {
        let mut quests = QuestWorld::new();

        let unheld = quests.set(QuestAction::VAR, 907, 0, 2);
        quests.run(QuestAction::ACCEPT, VAR_FIRST, false).unwrap();
        let waiting = quests.state(VAR_STEP);
        let set = quests.set(QuestAction::VAR, 907, 0, 2);
        let past_the_last = quests.set(QuestAction::VAR, 907, 40, 1);

        let never = "Main quest 907 was never started.".to_owned();
        let no_var = "Main quest 907 has no quest var 40.".to_owned();
        assert_eq!(unheld, Err(ExecError::Custom(never)));
        assert_eq!(waiting, QuestState::None);
        assert_eq!(set, reply("Set quest var 0 of main quest 907 to 2."));
        assert_eq!(quests.state(VAR_STEP), QuestState::Unfinished);
        assert_eq!(past_the_last, Err(ExecError::Custom(no_var)));
    }

    #[test]
    fn setting_a_global_var_accepts_the_step_whose_cond_reads_it() {
        let mut quests = QuestWorld::new();

        let rowless = quests.set(QuestAction::GLOBAL, 4242, 0, 5);
        let set = quests.set(QuestAction::GLOBAL, GLOBAL_KEY, 0, 5);

        let no_row = "No quest global var has the id 4242.".to_owned();
        assert_eq!(rowless, Err(ExecError::Custom(no_row)));
        assert_eq!(set, reply("Set quest global var 9001 to 5."));
        let value = open_shen_player_quest::quest_global_var(&quests.world, quests.player, 9001);
        assert_eq!(value, 5);
        assert_eq!(quests.state(GLOBAL_STEP), QuestState::Unfinished);
    }

    /// An avatar of `player` with 1000 max HP, alive and full, in the player's view of `scene`.
    fn team_avatar(
        world: &mut World,
        player: Entity,
        scene: Entity,
        seq: u32,
        slot: Option<u8>,
    ) -> Entity {
        let uid = world.get::<PlayerUid>(player).unwrap().0;
        let avatar = spawn_object(world, player, Guid::new(uid, seq)).unwrap();
        world.entity_mut(avatar).insert(PropSources::default());

        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 1000.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        world.entity_mut(avatar).insert((props, Life::ALIVE));
        set_hp_ratio(world, avatar, 1.0);

        let id = EntityId::new(EntityCategory::Avatar, seq).unwrap();
        world.entity_mut(avatar).insert(InScene { scene, id });
        let mut view = world.get_mut::<PlayerView>(player).unwrap();
        view.visible.insert(avatar, id);

        if let Some(slot) = slot {
            let weapon_id = EntityId::new(EntityCategory::Weapon, seq).unwrap();
            world.entity_mut(avatar).insert(OnField { slot, weapon_id });
        }

        avatar
    }

    fn hp(world: &World, avatar: Entity) -> (f32, LifeState) {
        let props = world.get::<FightProps>(avatar).unwrap();
        (props.cur_hp(), world.get::<Life>(avatar).unwrap().state)
    }

    #[test]
    fn heal_restores_every_team_avatar() {
        let (mut world, player) = bag_world();
        world.register_component::<Peer>();
        let scene = world.spawn_empty().id();
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            ..PlayerView::default()
        };

        world.entity_mut(player).insert(view);
        let hurt = team_avatar(&mut world, player, scene, 1, Some(0));
        let dead = team_avatar(&mut world, player, scene, 2, Some(1));
        let benched = team_avatar(&mut world, player, scene, 3, None);
        set_hp_ratio(&mut world, hurt, 0.25);
        set_hp_ratio(&mut world, benched, 0.25);
        set_life_state(&mut world, dead, LifeState::Dead, DieInfo::default()).unwrap();
        world.resource_mut::<Outbox>().take();

        let healed = exec(
            &mut world,
            player,
            &op(admin_op::Op::Heal(HealOp::default())),
            Lang::En,
        );

        assert_eq!(healed, reply("Healed 2 avatars."));
        assert_eq!(hp(&world, hurt), (1000.0, LifeState::Alive));
        assert_eq!(hp(&world, dead), (1000.0, LifeState::Alive));
        assert_eq!(hp(&world, benched), (250.0, LifeState::Alive));

        let mut gm_heals = Vec::new();
        let mut revived = Vec::new();
        for sent in world.resource_mut::<Outbox>().take() {
            match sent.packet {
                Packet::EntityFightPropChangeReasonNotify(notify) => {
                    assert_eq!(notify.change_hp_reason, ChangeHpReason::ADD_GM);
                    gm_heals.push(notify.entity_id);
                }
                Packet::LifeStateChangeNotify(notify) => revived.push(notify.entity_id),
                _ => {}
            }
        }

        let id = |seq| EntityId::new(EntityCategory::Avatar, seq).unwrap().raw();
        gm_heals.sort_unstable();
        assert_eq!(gm_heals, [id(1), id(2)]);
        assert_eq!(revived, [id(2)]);
    }

    fn map_world() -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_player_core::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: QUEST_UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(map_pack()),
            now: UnixMillis(1_795_003_200_000),
        };

        let mut world = registry.new_world(&init, &|_| {}).world;
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, QUEST_UID, &envelope, WorldRole::Owner)
            .unwrap();

        (world, player)
    }

    /// Scenes 3 and 101 with a locked waypoint each, and one closed map area.
    ///
    /// Scene 3 also holds an open waypoint, a statue, a domain and four other locked kinds.
    fn map_pack() -> ResourcePack {
        let point = |kind| ScenePoint { kind, ..ScenePoint::default() };
        let waypoint = |unlocked| ScenePoint { unlocked, ..point(ScenePointKind::SceneTransPoint) };
        let statue = ScenePoint {
            trans_type: TransPointType::Tower,
            ..point(ScenePointKind::SceneTransPoint)
        };

        let teyvat = BTreeMap::from([
            (PointId(10), waypoint(false)),
            (PointId(11), statue),
            (PointId(12), waypoint(true)),
            (PointId(13), point(ScenePointKind::DungeonEntry)),
            (PointId(14), point(ScenePointKind::SceneBuildingPoint)),
            (PointId(15), point(ScenePointKind::VirtualTransPoint)),
            (PointId(16), point(ScenePointKind::PersonalSceneJumpPoint)),
            (PointId(17), point(ScenePointKind::SceneVehicleSummonPoint)),
        ]);
        let other = BTreeMap::from([(PointId(20), waypoint(false))]);
        let points = HashMap::from([
            (SceneId(3), ScenePoints { points: teyvat }),
            (SceneId(101), ScenePoints { points: other }),
        ]);
        let scene = |id| SceneRow {
            id: SceneId(id),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        let area = WorldAreaRow {
            id: 1,
            scene_id: SceneId(3),
            area_type: WorldAreaType::Level1,
            area_id1: 1,
            area_id2: 0,
            ..Default::default()
        };

        let map_area = |id, map_area_state| MapAreaRow { id, scene_id: SceneId(3), map_area_state };
        let map_areas = vec![
            map_area(1, MapAreaState::MistOpen),
            map_area(2, MapAreaState::None),
        ];
        let tables = SceneTables {
            scenes: Table::from_rows("scenes", vec![scene(3), scene(101)]).unwrap(),
            points,
            world_areas: Table::from_rows("areas", vec![area]).unwrap(),
            map_areas: Table::from_rows("map areas", map_areas).unwrap(),
            ..SceneTables::default()
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables::default());
        pack.set_scene(tables);

        pack
    }

    /// `map_pack`'s points that start locked, as scene and point.
    const LOCKED_POINTS: [(u32, u32); 8] = [
        (3, 10),
        (3, 11),
        (3, 13),
        (3, 14),
        (3, 15),
        (3, 16),
        (3, 17),
        (101, 20),
    ];

    fn unlock_map_op(category: UnlockMapCategory) -> AdminOp {
        op(admin_op::Op::UnlockMap(UnlockMapOp {
            category,
            ..UnlockMapOp::default()
        }))
    }

    fn opened(world: &World, player: Entity) -> Vec<(u32, u32)> {
        let unlocked = |&(scene, point): &(u32, u32)| {
            is_point_unlocked(world, player, SceneId(scene), PointId(point))
        };

        LOCKED_POINTS.into_iter().filter(unlocked).collect()
    }

    #[test]
    fn unlock_map_unlocks_every_point_of_the_tables() {
        let (mut world, player) = map_world();
        let unlock = op(admin_op::Op::UnlockMap(UnlockMapOp::default()));

        let first = exec(&mut world, player, &unlock, Lang::En);
        let again = exec(&mut world, player, &unlock, Lang::En);

        assert_eq!(first, reply("Unlocked 8 points, 1 area and 1 map area."));
        assert_eq!(again, reply("Unlocked 0 points, 0 areas and 0 map areas."));
        assert_eq!(opened(&world, player), LOCKED_POINTS);
        assert!(is_point_unlocked(&world, player, SceneId(3), PointId(12)));
        assert!(is_area_unlocked(&world, player, SceneId(3), 1));
    }

    #[test]
    fn unlock_map_waypoints_leaves_the_statues_domains_and_fog_locked() {
        let (mut world, player) = map_world();
        let unlock = unlock_map_op(UnlockMapCategory::WAYPOINTS);

        let unlocked = exec(&mut world, player, &unlock, Lang::En);

        assert_eq!(
            unlocked,
            reply("Unlocked 2 points, 0 areas and 0 map areas.")
        );
        assert_eq!(opened(&world, player), [(3, 10), (101, 20)]);
        assert!(!is_area_unlocked(&world, player, SceneId(3), 1));
    }

    #[test]
    fn unlock_map_statues_opens_the_statues_with_the_areas_and_map_areas() {
        let (mut world, player) = map_world();
        let unlock = unlock_map_op(UnlockMapCategory::STATUES);

        let unlocked = exec(&mut world, player, &unlock, Lang::En);

        assert_eq!(unlocked, reply("Unlocked 1 point, 1 area and 1 map area."));
        assert_eq!(opened(&world, player), [(3, 11)]);
        assert!(is_area_unlocked(&world, player, SceneId(3), 1));
    }

    #[test]
    fn unlock_map_domains_opens_only_the_domain_entries() {
        let (mut world, player) = map_world();
        let unlock = unlock_map_op(UnlockMapCategory::DOMAINS);

        let unlocked = exec(&mut world, player, &unlock, Lang::En);

        assert_eq!(
            unlocked,
            reply("Unlocked 1 point, 0 areas and 0 map areas.")
        );
        assert_eq!(opened(&world, player), [(3, 13)]);
        assert!(!is_area_unlocked(&world, player, SceneId(3), 1));
    }

    #[test]
    fn unlock_map_world_opens_waypoints_statues_domains_and_areas_but_no_building_point() {
        let (mut world, player) = map_world();
        let unlock = unlock_map_op(UnlockMapCategory::WORLD);

        let unlocked = exec(&mut world, player, &unlock, Lang::En);

        assert_eq!(unlocked, reply("Unlocked 4 points, 1 area and 1 map area."));
        assert_eq!(
            opened(&world, player),
            [(3, 10), (3, 11), (3, 13), (101, 20)]
        );
        assert!(is_area_unlocked(&world, player, SceneId(3), 1));
    }

    #[test]
    fn unlock_map_refuses_an_unknown_category() {
        let (mut world, player) = map_world();
        let unlock = unlock_map_op(UnlockMapCategory(99));

        let refused = exec(&mut world, player, &unlock, Lang::En);

        assert!(matches!(refused, Err(ExecError::Custom(_))), "{refused:?}");
        assert!(opened(&world, player).is_empty());
    }

    #[test]
    fn unlock_map_events_go_out_a_batch_per_period() {
        let (mut world, player) = map_world();
        let area = |area_id| PlayerEventKind::AreaUnlocked { scene_id: SceneId(3), area_id };
        queue_map_events(&mut world, player, (0..25).map(area).collect());

        let mut left = Vec::new();
        for _ in 0..3 {
            let now = world.resource::<WallClock>().now();
            world
                .resource_mut::<WallClock>()
                .set(now.saturating_add(MAP_EVENT_PERIOD));
            fire_due(&mut world, &mut |_| {});
            left.push(
                world
                    .get::<PendingMapEvents>(player)
                    .map(|pending| pending.0.len()),
            );
        }

        assert_eq!(left, [Some(15), Some(5), None]);
    }

    #[test]
    fn a_custom_op_runs_the_world_command_it_names() {
        let (mut world, player) = world();

        let ran = exec(&mut world, player, &custom("rain", &["30"]), Lang::En);
        let bare = exec(&mut world, player, &custom("rain", &[]), Lang::En);

        assert_eq!(ran, Ok(vec!["It rains for 30 seconds.".to_owned()]));
        assert!(matches!(bare, Err(ExecError::Custom(_))), "{bare:?}");
    }

    #[test]
    fn a_custom_op_by_alias_or_unknown_name_is_unknown_command() {
        let (mut world, player) = world();
        for name in ["drizzle", "snow"] {
            assert_eq!(
                exec(&mut world, player, &custom(name, &["30"]), Lang::En),
                Err(ExecError::UnknownCommand(name.to_owned()))
            );
        }
    }

    #[test]
    fn teleport_and_spawn_outside_a_scene_are_rejected() {
        let (mut world, player) = world();
        let teleport = op(admin_op::Op::Teleport(TeleportOp::default()));
        let spawn = op(admin_op::Op::Spawn(SpawnOp {
            kind: SpawnKind::MONSTER,
            id: 21010101,
            count: 1,
            level: 1,
            ..SpawnOp::default()
        }));

        for op in [teleport, spawn] {
            assert_eq!(
                exec(&mut world, player, &op, Lang::En),
                Err(ExecError::Rejected(Retcode::CUR_SCENE_IS_NULL))
            );
        }
    }

    #[test]
    fn a_teleport_into_a_home_is_refused_rather_than_reported_done() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let scene =
            |id, scene_type| SceneRow { id: SceneId(id), scene_type, ..SceneRow::default() };
        let scenes = vec![
            scene(3, SceneType::World),
            scene(2001, SceneType::HomeWorld),
        ];
        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let teleport = op(admin_op::Op::Teleport(TeleportOp {
            scene_id: 2001,
            ..TeleportOp::default()
        }));

        let ran = exec(&mut world, player, &teleport, Lang::En);

        assert!(matches!(ran, Err(ExecError::Custom(_))), "{ran:?}");
        assert!(world.get::<LeavingWorld>(player).is_none());
    }

    const EMPTY_DUNGEON_SCENE: u32 = 1002;
    const SINGLE_DUNGEON_SCENE: u32 = 1003;

    /// The host's big world with `uid` in scene 3.
    ///
    /// Dungeons 7 and 8 share scene 1001, 9 has 1003 and none uses 1002.
    fn co_op_world(uid: Uid) -> (World, Entity) {
        use crate::coop::testing::{DUNGEON_SCENE, HOST};

        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, HOST);
        let scene =
            |id, scene_type| SceneRow { id: SceneId(id), scene_type, ..SceneRow::default() };
        let scenes = vec![
            scene(3, SceneType::World),
            scene(DUNGEON_SCENE.0, SceneType::Dungeon),
            scene(EMPTY_DUNGEON_SCENE, SceneType::Dungeon),
            scene(SINGLE_DUNGEON_SCENE, SceneType::Dungeon),
        ];
        let single = SceneId(SINGLE_DUNGEON_SCENE);
        let dungeons = [(7, DUNGEON_SCENE), (8, DUNGEON_SCENE), (9, single)];
        let dungeons = dungeons.map(|(id, scene_id)| DungeonRow {
            id: DungeonId(id),
            scene_id,
            ..DungeonRow::default()
        });
        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons.into()).unwrap(),
            ..DungeonTables::default()
        });
        world.insert_resource(GameData(Arc::new(pack)));

        let layout = SceneLayout {
            begin: Vec2::new(-5000.0, -5000.0),
            size: Vec2::new(10000.0, 10000.0),
            born_pos: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            born_rot: Vec3::ZERO,
            die_y: -1000.0,
        };
        let empty = SceneId(EMPTY_DUNGEON_SCENE);
        let scenes = [SceneId(3), DUNGEON_SCENE, empty, single];
        let layouts = HashMap::from(scenes.map(|scene| (scene, layout)));
        world.insert_resource(SceneLayouts(Arc::new(layouts)));

        if uid != HOST {
            crate::coop::testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        }
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);

        (world, player)
    }

    fn teleport_to(scene_id: u32, born: bool) -> AdminOp {
        op(admin_op::Op::Teleport(TeleportOp {
            scene_id,
            x: 1.0,
            y: 2.0,
            z: 3.0,
            born,
            ..TeleportOp::default()
        }))
    }

    #[test]
    fn a_guest_cannot_teleport_into_a_dungeon_scene_of_the_hosts_world() {
        use crate::coop::testing::{DUNGEON_SCENE, GUEST};

        let (mut world, guest) = co_op_world(GUEST);
        let text = "Player 30001 is a guest in the world of player 20001, so a teleport can only \
                    move them within scene 3.";

        for born in [false, true] {
            let ran = exec(
                &mut world,
                guest,
                &teleport_to(DUNGEON_SCENE.0, born),
                Lang::En,
            );

            assert_eq!(ran, Err(ExecError::Custom(text.to_owned())), "born {born}");
            assert!(world.get::<Entering>(guest).is_none(), "born {born}");
        }
    }

    #[test]
    fn a_teleport_into_a_dungeons_scene_names_the_dungeon_command_instead() {
        use crate::coop::testing::{DUNGEON_SCENE, HOST};

        let (mut world, host) = co_op_world(HOST);
        let shared = "Scene 1001 belongs to several dungeons, which a teleport does not start. \
                      Enter it with dungeon @20001 and one of: 7, 8";
        let single = "Scene 1003 belongs to dungeon 9, which a teleport does not start. Enter it \
                      with: dungeon @20001 9";

        for (scene, text) in [(DUNGEON_SCENE.0, shared), (SINGLE_DUNGEON_SCENE, single)] {
            for born in [false, true] {
                let ran = exec(&mut world, host, &teleport_to(scene, born), Lang::En);

                assert_eq!(ran, Err(ExecError::Custom(text.to_owned())), "born {born}");
                assert!(world.get::<Entering>(host).is_none(), "born {born}");
            }
        }
    }

    #[test]
    fn a_player_in_a_dungeons_scene_can_still_teleport_within_it() {
        use crate::coop::testing::{DUNGEON_SCENE, HOST};

        let (mut world, host) = co_op_world(HOST);
        world.get_mut::<ScenePresence>(host).unwrap().scene_id = DUNGEON_SCENE;

        let ran = exec(
            &mut world,
            host,
            &teleport_to(DUNGEON_SCENE.0, false),
            Lang::En,
        );

        assert!(ran.is_ok(), "{ran:?}");
    }

    #[test]
    fn a_dungeon_scene_no_dungeon_uses_stays_open_to_a_teleport() {
        use crate::coop::testing::HOST;

        let (mut world, host) = co_op_world(HOST);

        let ran = exec(
            &mut world,
            host,
            &teleport_to(EMPTY_DUNGEON_SCENE, true),
            Lang::En,
        );

        assert!(ran.is_ok(), "{ran:?}");
        let dest = world.get::<Entering>(host).unwrap().dest;
        assert_eq!(dest.scene_id, SceneId(EMPTY_DUNGEON_SCENE));
    }

    #[test]
    fn a_guest_can_still_teleport_within_the_scene_they_stand_in() {
        use crate::coop::testing::GUEST;

        let (mut world, guest) = co_op_world(GUEST);

        let ran = exec(&mut world, guest, &teleport_to(0, false), Lang::En);

        assert!(ran.is_ok(), "{ran:?}");
        let dest = world.get::<Entering>(guest).unwrap().dest;
        let spot = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), spot));
    }

    #[test]
    fn a_second_teleport_replaces_an_entry_the_client_never_answered() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let world_scene = SceneRow {
            id: SceneId(3),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![world_scene]).unwrap(),
            ..SceneTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let teleport = |x| {
            op(admin_op::Op::Teleport(TeleportOp {
                scene_id: 3,
                x,
                ..TeleportOp::default()
            }))
        };

        let token = |world: &World| world.get::<Entering>(player).map(|entering| entering.token);

        exec(&mut world, player, &teleport(10.0), Lang::En).unwrap();
        let first = token(&world);
        let again = exec(&mut world, player, &teleport(20.0), Lang::En);

        assert!(again.is_ok(), "{again:?}");
        let entering = world.get::<Entering>(player).unwrap();
        assert_eq!(entering.dest.pos.x, 20.0);
        assert_ne!(Some(entering.token), first);
    }

    /// A teleport to x 20 over one to x 10 the client has readied.
    fn teleport_over_a_ready_entry(refuse_unfinished_entry: bool) -> Result<f32, ExecError> {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let world_scene = SceneRow {
            id: SceneId(3),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![world_scene]).unwrap(),
            ..SceneTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let config = DungeonConfig {
            refuse_unfinished_entry,
            ..DungeonConfig::default()
        };
        world.insert_resource(config);
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let teleport = |x| {
            op(admin_op::Op::Teleport(TeleportOp {
                scene_id: 3,
                x,
                ..TeleportOp::default()
            }))
        };

        exec(&mut world, player, &teleport(10.0), Lang::En).unwrap();
        world.get_mut::<Entering>(player).unwrap().state = EnterState::Ready;
        let again = exec(&mut world, player, &teleport(20.0), Lang::En);

        again.map(|_| world.get::<Entering>(player).unwrap().dest.pos.x)
    }

    #[test]
    fn a_teleport_replaces_a_ready_entry_as_official() {
        assert_eq!(teleport_over_a_ready_entry(false).unwrap(), 20.0);
    }

    #[test]
    fn the_strict_switch_refuses_a_teleport_over_a_ready_entry() {
        let refused = teleport_over_a_ready_entry(true);

        assert!(
            matches!(refused, Err(ExecError::Rejected(Retcode::IN_TRANSFER))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_player_between_scenes_or_at_no_finite_spot_has_no_origin() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        assert!(origin(&world, player).is_ok());

        world.get_mut::<PlayerLocation>(player).unwrap().pos.y = f32::NAN;
        let lost = origin(&world, player);
        world.entity_mut(player).remove::<ScenePresence>();
        let loading = origin(&world, player);

        assert_eq!(
            (lost, loading),
            (Err(Unplaced::NoSpot), Err(Unplaced::Loading))
        );
    }

    #[test]
    fn a_teleport_in_the_current_scene_lands_on_the_spot_facing_the_avatars_way() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let world_scene = SceneRow {
            id: SceneId(3),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![world_scene]).unwrap(),
            ..SceneTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let facing = Vec3 { x: 0.0, y: 123.0, z: 0.0 };
        world.get_mut::<PlayerLocation>(player).unwrap().rot = facing;
        let teleport = op(admin_op::Op::Teleport(TeleportOp {
            x: 494.0,
            y: 613.0,
            z: -1601.0,
            ..TeleportOp::default()
        }));

        exec(&mut world, player, &teleport, Lang::En).unwrap();

        let dest = world.get::<Entering>(player).unwrap().dest;
        let spot = Vec3 { x: 494.0, y: 613.0, z: -1601.0 };
        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (SceneId(3), spot, facing)
        );
    }

    #[test]
    fn a_born_teleport_lands_on_the_scenes_born_point_and_refuses_an_unknown_scene() {
        let uid = Uid(100_000_001);
        let registry = crate::coop::testing::registry();
        let mut world = crate::coop::testing::world(&registry, uid);
        let world_scene = SceneRow {
            id: SceneId(3),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![world_scene]).unwrap(),
            ..SceneTables::default()
        });

        world.insert_resource(GameData(Arc::new(pack)));
        let born_pos = Vec3 { x: 2747.0, y: 194.0, z: -1719.0 };
        let layout = SceneLayout {
            begin: Vec2::new(-5000.0, -5000.0),
            size: Vec2::new(10000.0, 10000.0),
            born_pos,
            born_rot: Vec3::ZERO,
            die_y: -1000.0,
        };
        let layouts = HashMap::from([(SceneId(3), layout)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));
        let player = crate::coop::testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        let born = |scene_id| {
            op(admin_op::Op::Teleport(TeleportOp {
                scene_id,
                born: true,
                ..TeleportOp::default()
            }))
        };

        let unknown = exec(&mut world, player, &born(404), Lang::En);
        let landed = exec(&mut world, player, &born(3), Lang::En);

        let dest = world.get::<Entering>(player).unwrap().dest;
        let text = "Teleported player 100000001 to the born point of scene 3.";
        assert_eq!(unknown, Err(ExecError::Rejected(Retcode::INVALID_SCENE_ID)));
        assert_eq!(landed, reply(text));
        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), born_pos));
    }

    #[cfg(feature = "feature-shop")]
    mod recharge {
        use open_shen_player_core::basic::daily::DailyRules;
        use open_shen_resources::{CardProductType, ProductCardRow, ShopTables};
        use open_shen_transport::admin::ProductKind;

        use super::*;

        fn product(kind: ProductKind, config_id: u32) -> AdminOp {
            op(admin_op::Op::GrantProduct(GrantProductOp {
                kind,
                config_id,
                ..GrantProductOp::default()
            }))
        }

        #[test]
        fn a_card_product_runs_the_shops_grant() {
            let (mut world, player) = bag_world();
            world.insert_resource(DailyRules::default());
            let mut pack = fixture_pack();
            let welkin = ProductCardRow {
                config_id: 101,
                card_product_type: CardProductType::Hcoin,
                hcoin_per_day: 90,
                days: 30,
                total_limit_days: 180,
                ..ProductCardRow::default()
            };

            pack.set_shop(ShopTables {
                card_products: Table::from_rows("cards", vec![welkin]).unwrap(),
                ..ShopTables::default()
            });

            world.insert_resource(GameData(Arc::new(pack)));

            let granted = exec(
                &mut world,
                player,
                &product(ProductKind::CARD, 101),
                Lang::En,
            );

            assert_eq!(
                granted,
                reply("Granted card product 101 to player 100000001.")
            );
            assert_eq!(count(&world, player, ItemId(201)), 90);
        }

        #[test]
        fn a_product_the_shop_refuses_or_an_unset_kind_is_refused() {
            let (mut world, player) = bag_world();

            for refused in [
                product(ProductKind::MCOIN, 1),
                product(ProductKind::CARD, 999),
            ] {
                assert_eq!(
                    exec(&mut world, player, &refused, Lang::En),
                    Err(ExecError::Rejected(Retcode::FAIL))
                );
            }
            assert_eq!(
                exec(
                    &mut world,
                    player,
                    &product(ProductKind::NONE, 101),
                    Lang::En
                ),
                Err(ExecError::Custom(
                    "The product kind must be mcoin, card or battle-pass.".to_owned()
                ))
            );
        }

        #[test]
        fn a_battle_pass_product_reaches_the_paid_track_unlock() {
            let (mut world, player) = bag_world();

            let granted = exec(
                &mut world,
                player,
                &product(ProductKind::BATTLE_PASS, 0),
                Lang::En,
            );

            let no_season = Err(ExecError::Rejected(Retcode::BATTLE_PASS_NO_SCHEDULE));
            assert_eq!(granted, no_season);
        }
    }

    #[test]
    fn an_op_without_a_variant_is_wrong_server() {
        let (mut world, player) = world();
        assert_eq!(
            exec(&mut world, player, &AdminOp::default(), Lang::En),
            Err(ExecError::WrongServer)
        );
    }

    #[test]
    fn exec_errors_reach_the_router_as_admin_errors() {
        let bound = ExecError::OutOfBounds { what: "PLAYER_LEVEL", min: 1, max: 60 };
        let cases = [
            (
                ExecError::Rejected(Retcode::FAIL),
                AdminError::Rejected(Retcode::FAIL),
            ),
            (
                ExecError::UnknownCommand("rain".to_owned()),
                AdminError::UnknownCommand("This game has no command called rain.".to_owned()),
            ),
            (
                bound,
                AdminError::BadArgument("PLAYER_LEVEL must be from 1 to 60.".to_owned()),
            ),
            (
                ExecError::OutOfBounds { what: "admin-bound-count", min: 1, max: 1_000 },
                AdminError::BadArgument("The count must be from 1 to 1,000.".to_owned()),
            ),
        ];
        for (exec, admin) in cases {
            assert_eq!(exec.into_admin(Locale::EnUs), admin);
        }
    }

    #[test]
    fn a_spawn_ahead_lands_that_far_along_the_avatars_yaw() {
        let at = |x, z, yaw| PlayerLocation {
            pos: Vec3 { x, y: 5.0, z },
            rot: Vec3 { x: 0.0, y: yaw, z: 0.0 },
            ..PlayerLocation::default()
        };

        let near = |a: Vec3, b: Vec3| (a.x - b.x).abs() < 1e-3 && (a.z - b.z).abs() < 1e-3;

        assert!(near(ahead(at(1.0, 1.0, 0.0), 4).pos, at(1.0, 5.0, 0.0).pos));
        assert!(near(
            ahead(at(1.0, 1.0, 90.0), 4).pos,
            at(5.0, 1.0, 0.0).pos
        ));
        assert!(near(
            ahead(at(1.0, 1.0, 180.0), 0).pos,
            at(1.0, 1.0, 0.0).pos
        ));
        assert_eq!(ahead(at(1.0, 1.0, 90.0), 4).pos.y, 5.0);
    }
}
