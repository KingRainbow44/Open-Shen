//! The world commands `killall`, `kill`, `energy`, `hp` and `serverbuff`.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{
    Entity, Has, ObjectGuid, Or, SignalQueue, With, World, WorldCommand, WorldExec,
};
use open_shen_player_core::intent::{AddServerBuff, DelServerBuff};
use open_shen_proto::game::PropChangeReason;
use open_shen_types::{ConfigId, EntityId, GadgetId, GroupId, Guid, LifeState, PlayerDieType};
use open_shen_world_combat::kill as take_hp;
use open_shen_world_combat::{
    Blocked, EnergyGain, FightProps, HpChange, HpOutcome, HpReason, Life, add_energy,
    add_special_energy, all_avatars_dead, change_hp, original_player, set_hp_ratio,
};
use open_shen_world_gadget::{Gadget, Monster, MonsterKind, kill_monster};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::{current_avatar, on_field};

use crate::commands::lookup::GROUP_ARG;
use crate::commands::scene::presence;

const PERCENT_ARG: &str = "percent";
const ENTITY_ARG: &str = "entity_id";
const CONFIG_ARG: &str = "config_id";
const GADGET_ARG: &str = "gadget_id";
const BUFF_ARG: &str = "buff";

pub(crate) fn killall() -> WorldCommand {
    let force = || {
        literal("force")
            .value()
            .summary("Kill through abilities that keep a monster above 0 HP too.")
    };
    let all = literal("all")
        .value()
        .summary("Kill every monster of the scene.")
        .runs(kill_all as WorldExec)
        .optional(force());
    let group = arg(GROUP_ARG, ArgType::lookup(LookupKey::Group))
        .summary("Kill every monster of one group.")
        .runs(kill_all as WorldExec)
        .optional(force());

    command("killall", "command.killall")
        .alias("kill_all_monster")
        .summary("Kill the monsters a player sees, or those of the scene or one group.")
        .target(TargetRule::Online)
        .then(
            player()
                .runs(kill_all as WorldExec)
                .then(all)
                .then(group)
                .optional(force()),
        )
}

pub(crate) fn kill() -> WorldCommand {
    let entity = arg(ENTITY_ARG, ArgType::int(1, u32::MAX.into()))
        .summary("Kill one monster or gadget by its entity id.")
        .runs(kill_entity as WorldExec);
    let config = literal("config")
        .value()
        .summary("Kill the one living monster or gadget of a group config.")
        .then(
            arg(CONFIG_ARG, ArgType::lookup(LookupKey::GroupConfig)).runs(kill_config as WorldExec),
        );
    let gadget = literal("gadget")
        .value()
        .summary("Kill the living gadget of that id with the lowest entity id.")
        .then(arg(GADGET_ARG, ArgType::lookup(LookupKey::Gadget)).runs(kill_gadget as WorldExec));
    let team = literal("self")
        .value()
        .summary("Take the field team down, as if a monster killed it.")
        .runs(kill_self as WorldExec);

    command("kill", "command.kill")
        .summary("Take a player's field team down, or kill one monster or gadget.")
        .target(TargetRule::Online)
        .then(player().then(team).then(entity).then(config).then(gadget))
}

pub(crate) fn energy() -> WorldCommand {
    command("energy", "command.energy")
        .summary("Fill the elemental burst energy of a player's field team.")
        .target(TargetRule::Online)
        .then(player().runs(fill_energy as WorldExec))
}

pub(crate) fn hp() -> WorldCommand {
    command("hp", "command.hp")
        .summary("Set a player's living field team to a percent of its max HP.")
        .target(TargetRule::Online)
        .then(player().then(arg(PERCENT_ARG, ArgType::int(1, 100)).runs(set_hp as WorldExec)))
}

pub(crate) fn serverbuff() -> WorldCommand {
    let buff = |build: WorldExec| arg(BUFF_ARG, ArgType::lookup(LookupKey::ServerBuff)).runs(build);

    command("serverbuff", "command.serverbuff")
        .summary("Add a server buff to a player's current avatar, or remove one.")
        .target(TargetRule::Online)
        .then(
            literal("add")
                .summary("Add a server buff for the buff's own time.")
                .then(player().then(buff(add_server_buff))),
        )
        .then(
            literal("del")
                .summary("Remove a server buff.")
                .then(player().then(buff(del_server_buff))),
        )
}

/// Which monsters `killall` kills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillScope {
    /// Every monster of the scene: `killall <player> all`, and `killall <player>` in a dungeon.
    Scene,
    /// Every monster of one group: `killall <player> <group>`.
    Group(GroupId),
    /// The monsters in this player's view: `killall <player>` outside a dungeon.
    SeenBy(Entity),
}

/// Kills the monsters `killall` selects: the scene's, a group's or those the player sees.
fn kill_all(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    // `force` kills as a kill-self: limbo stops `SubGm` but never that.
    let reason = match args.has("force") {
        true => HpReason::SubKillSelf,
        false => HpReason::SubGm,
    };

    let presence = presence(world, player)?;
    let scope = if args.has("all") {
        KillScope::Scene
    } else if args.has(GROUP_ARG) {
        KillScope::Group(GroupId(args.id(GROUP_ARG)?))
    } else if presence.kind == SceneKind::Dungeon {
        KillScope::Scene
    } else {
        KillScope::SeenBy(player)
    };

    let killer = current_avatar(world, player);
    let Kills { killed, held } = kill_monsters(world, presence.scene, scope, killer, reason);

    let mut reply = Text::new()
        .plain("Killed ")
        .counted(killed, "monster", "monsters")
        .plain(".");
    if held > 0 {
        reply = reply
            .plain(" An ability keeps ")
            .counted(held, "monster", "monsters")
            .plain(" above 0 HP. Run killall with force to kill through it.");
    }

    Ok(Reply::success(reply))
}

/// What a `killall` did, in monsters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kills {
    pub killed: i64,
    /// Hit, but an ability kept it above 0 HP.
    pub held: i64,
}

/// `killall`'s kill, public for the group test.
pub fn kill_monsters(
    world: &mut World,
    scene: Entity,
    scope: KillScope,
    killer: Option<Entity>,
    reason: HpReason,
) -> Kills {
    let mut monsters = world.query::<(Entity, &Monster, &InScene, Option<&FromGroup>)>();
    let in_scope = |entity: Entity, from: Option<&FromGroup>| match scope {
        KillScope::Scene => true,
        KillScope::Group(group) => from.is_some_and(|from| from.group_id == group),
        KillScope::SeenBy(player) => world
            .get::<PlayerView>(player)
            .is_some_and(|view| view.visible.contains_key(&entity)),
    };

    let mut doomed: Vec<(u32, Entity)> = monsters
        .iter(world)
        .filter(|(entity, monster, in_scene, from)| {
            in_scene.scene == scene
                && monster.kind != MonsterKind::Partner
                && in_scope(*entity, *from)
        })
        .map(|(entity, _, in_scene, _)| (in_scene.id.raw(), entity))
        .collect();
    doomed.sort_unstable();

    let killer_uid = killer.and_then(|killer| original_player(world, killer));
    let mut kills = Kills::default();
    for (_, monster) in doomed {
        // A summon leaves with its summoner, so an earlier kill may have despawned it.
        if world.get_entity(monster).is_err() {
            continue;
        }

        match take_hp(world, monster, reason, killer) {
            HpOutcome::Killed { .. } => kills.killed += 1,
            HpOutcome::Changed { .. } | HpOutcome::Unchanged(Blocked::ZeroDelta) => kills.held += 1,
            // No HP to take: world-gadget's script kill runs the pipeline straight away.
            HpOutcome::Unchanged(Blocked::NotACreature) => {
                kill_monster(world, monster, killer_uid);
                kills.killed += 1;
            }
            _ => {}
        }
    }

    kills
}

/// Fills the energy of the whole field team once, without keeping it full.
fn fill_energy(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let team = on_field(world, player);
    for &avatar in &team {
        // Clamped to the avatar's max energy; an avatar has an element's energy or a gauge.
        let fill = EnergyGain::Flat(f32::MAX);
        add_energy(world, avatar, fill, PropChangeReason::GM, &[]);
        add_special_energy(world, avatar, f32::MAX, PropChangeReason::GM);
    }

    let filled = Text::new()
        .plain("Filled the energy of ")
        .counted(
            team.len().try_into().unwrap_or(i64::MAX),
            "avatar",
            "avatars",
        )
        .plain(".");

    Ok(Reply::success(filled))
}

/// Sets each living field avatar to the percent of its max HP, at least 1, leaving the dead down.
fn set_hp(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let percent = args.u32(PERCENT_ARG)?;
    let living: Vec<Entity> = on_field(world, player)
        .into_iter()
        .filter(|avatar| {
            world
                .get::<Life>(*avatar)
                .is_some_and(|life| life.state == LifeState::Alive)
        })
        .collect();
    for &avatar in &living {
        set_hp_ratio(world, avatar, percent as f32 / 100.0);
    }

    let set = Text::new()
        .plain("Set ")
        .counted(
            living.len().try_into().unwrap_or(i64::MAX),
            "avatar",
            "avatars",
        )
        .append(text!(
            " to {percent:value} of their max HP.",
            percent = format!("{percent}%")
        ));

    Ok(Reply::success(set))
}

/// Kills one monster or gadget of the player's scene by its entity id.
fn kill_entity(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = EntityId::from_raw(args.u32(ENTITY_ARG)?);
    let scene = presence(world, player)?.scene;
    let target = entity_by_id(world, scene, id).ok_or_else(|| {
        Failure::not_found(format!("No entity {} is in the player's scene.", id.raw()))
    })?;

    kill_one(world, player, target, id)
}

/// Kills the one living monster, or gadget with HP, of a group config.
///
/// Several are listed for the caller to pick.
fn kill_config(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let config = ConfigId(args.id(CONFIG_ARG)?);
    let scene = presence(world, player)?.scene;

    let mut members = world.query_filtered::<
        (Entity, &InScene, &FromGroup, Option<&Life>, Has<Monster>),
        Or<(With<Monster>, With<Gadget>)>,
    >();
    let mut found: Vec<(EntityId, GroupId, Entity)> = members
        .iter(world)
        .filter(|(_, in_scene, member, life, is_monster)| {
            // A monster with no HP still dies through the script kill.
            let killable = life.map_or(*is_monster, |life| life.state == LifeState::Alive);
            in_scene.scene == scene && member.config_id == config && killable
        })
        .map(|(entity, in_scene, member, _, _)| (in_scene.id, member.group_id, entity))
        .collect();
    found.sort_unstable_by_key(|(id, ..)| *id);

    match found.as_slice() {
        [] => Err(Failure::not_found(format!(
            "No living monster or gadget of config {} is in the player's scene.",
            config.0
        ))),
        [(id, _, target)] => kill_one(world, player, *target, *id),
        several => {
            let listed: Vec<String> = several
                .iter()
                .map(|(id, group, _)| format!("{} (group {})", id.raw(), group.0))
                .collect();
            Err(Failure::invalid(format!(
                "Config {} matches the entities {}. Kill one of them by its entity id.",
                config.0,
                listed.join(", ")
            )))
        }
    }
}

/// `killall`'s kill for one monster or gadget, with the current avatar as the killer.
fn kill_one(
    world: &mut World,
    player: Entity,
    target: Entity,
    id: EntityId,
) -> Result<Reply, Failure> {
    let id = id.raw();
    let is_monster = world.get::<Monster>(target).is_some();
    if !is_monster && world.get::<Gadget>(target).is_none() {
        return Err(Failure::invalid(format!(
            "Entity {id} is not a monster or a gadget."
        )));
    }

    let killer = current_avatar(world, player);
    let refusal = match take_hp(world, target, HpReason::SubGm, killer) {
        HpOutcome::Killed { .. } => None,
        // No HP to take: world-gadget's script kill runs the pipeline straight away.
        HpOutcome::Unchanged(Blocked::NotACreature) if is_monster => {
            let killer_uid = killer.and_then(|killer| original_player(world, killer));
            kill_monster(world, target, killer_uid);
            None
        }
        HpOutcome::Unchanged(Blocked::NotACreature) => {
            Some(format!("Gadget {id} has no HP, so it cannot be killed."))
        }
        HpOutcome::Unchanged(Blocked::Dead) => Some(format!("Entity {id} is already dead.")),
        HpOutcome::Changed { .. } | HpOutcome::Unchanged(Blocked::ZeroDelta) => Some(format!(
            "Entity {id} has an ability that keeps it above 0 HP, so it did not die. \
             Run killall with force to kill through it."
        )),
        HpOutcome::Unchanged(Blocked::GmInvincible) => {
            Some(format!("Entity {id} is invincible and did not die."))
        }
        HpOutcome::Unchanged(Blocked::NotFinite) => Some(format!(
            "Entity {id} has an HP that is not a number, so it did not die."
        )),
    };

    match refusal {
        Some(refusal) => Err(Failure::refused(refusal)),
        None => Ok(Reply::success(text!("Killed entity {id:value}.", id))),
    }
}

/// Kills the living gadget of that gadget id with the lowest entity id, one a call.
fn kill_gadget(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let gadget_id = GadgetId(args.id(GADGET_ARG)?);
    let scene = presence(world, player)?.scene;

    // The lowest entity id, so the pick is the same every call.
    let mut gadgets = world.query::<(Entity, &Gadget, &InScene, Option<&Life>)>();
    let first = gadgets
        .iter(world)
        .filter(|(_, gadget, in_scene, life)| {
            let living = life.is_none_or(|life| life.state != LifeState::Dead);
            in_scene.scene == scene && gadget.gadget_id == gadget_id && living
        })
        .map(|(entity, _, in_scene, _)| (in_scene.id, entity))
        .min_by_key(|(id, _)| *id);
    let Some((id, target)) = first else {
        return Err(Failure::not_found(format!(
            "No living gadget {} is in the player's scene.",
            gadget_id.0
        )));
    };

    kill_one(world, player, target, id)
}

/// A real wipe at 0 HP: a team left with HP would just slip back in a dungeon.
fn kill_self(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let current = current_avatar(world, player)
        .filter(|current| world.get::<InScene>(*current).is_some())
        .ok_or_else(|| Failure::refused("The player has no current avatar in a scene."))?;

    // Last, so the current avatar's death is the one `AvatarDied` marks as the wipe.
    let mut field: Vec<Entity> = on_field(world, player)
        .into_iter()
        .filter(|avatar| *avatar != current)
        .collect();
    field.push(current);

    for avatar in field {
        let hp = world
            .get::<FightProps>(avatar)
            .map_or(0.0, FightProps::cur_hp);
        let change = HpChange {
            die_type: PlayerDieType::KillByMonster,
            ..HpChange::new(-hp, HpReason::SubKillSelf)
        };
        change_hp(world, avatar, change);
    }

    if !all_avatars_dead(world, player) {
        return Err(Failure::refused(
            "Godmode kept the field team alive. Turn godmode off first.",
        ));
    }

    Ok(Reply::success("The field team is down."))
}

fn add_server_buff(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let buff_id = args.id(BUFF_ARG)?;
    let avatar = current_guid(world, player)?;

    // 0 takes the buff row's own time.
    let intent = AddServerBuff { avatar, buff_id, secs: 0.0 };
    world.resource_mut::<SignalQueue>().intent(intent);

    Ok(Reply::success(text!(
        "Asked to add server buff {buff_id:value} for the current avatar.",
        buff_id
    )))
}

fn del_server_buff(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let buff_id = args.id(BUFF_ARG)?;
    let avatar = current_guid(world, player)?;

    let intent = DelServerBuff { avatar, buff_id };
    world.resource_mut::<SignalQueue>().intent(intent);

    Ok(Reply::success(text!(
        "Asked to remove server buff {buff_id:value} from the current avatar.",
        buff_id
    )))
}

fn current_guid(world: &World, player: Entity) -> Result<Guid, Failure> {
    let avatar = current_avatar(world, player)
        .ok_or_else(|| Failure::refused("The player has no current avatar."))?;
    let guid = world
        .get::<ObjectGuid>(avatar)
        .ok_or_else(|| Failure::internal("The current avatar has no guid."))?;

    Ok(guid.0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_commands::CommandDef;
    use open_shen_ecs::prelude::{
        Avatar, Event, GameData, Outbox, PLUGIN_API, PlayerIndex, Plugin, PropMap, PropSource,
        PropSources, Registrar, Resource, Schedule, SettleLimits, SignalQueue, WallClock, settle,
        spawn_object, spawn_player,
    };
    use open_shen_proto::game::{GadgetBornType, MonsterBornType};
    use open_shen_resources::{MonsterTables, ResourcePack};
    use open_shen_types::{
        ConfigId, EntityCategory, EntityId, FightProp, GadgetId, Guid, ItemLimitType, LifeState,
        MonsterId, Uid, UnixMillis,
    };
    use open_shen_world_combat::{
        AvatarDied, CreatureDied, DieRecords, FightProps, GmInvincible, HpGuards, Life, PileSlot,
        ReviveRules, refresh, set_hp_ratio, team_death,
    };
    use open_shen_world_gadget::{GadgetType, Monster, MonsterDieHooks, MonsterDied, MonsterKind};
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_scene::aoi::{PlayerView, ViewState};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::ids::{EntityIndex, InScene, SCENE_ENTITY_ID};
    use open_shen_world_scene::info::InfoHooks;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;
    use open_shen_world_scene::scene::SceneRoot;
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::scene::NOT_IN_A_SCENE;
    use crate::commands::testing::{
        assert_canonical_round_trips, assert_split_as_listed, run_world, run_world_styled,
    };

    const UID: Uid = Uid(100_000_001);
    const BURST: f32 = 80.0;

    fn killall() -> CommandDef<Handler> {
        super::killall().map_runs(Handler::World)
    }

    fn kill() -> CommandDef<Handler> {
        super::kill().map_runs(Handler::World)
    }

    fn energy() -> CommandDef<Handler> {
        super::energy().map_runs(Handler::World)
    }

    fn hp() -> CommandDef<Handler> {
        super::hp().map_runs(Handler::World)
    }

    fn serverbuff() -> CommandDef<Handler> {
        super::serverbuff().map_runs(Handler::World)
    }

    fn combat() -> Vec<CommandDef<Handler>> {
        vec![killall(), kill(), energy(), hp(), serverbuff()]
    }

    /// What `line` did to `player`, through the combat command it names.
    fn ran(world: &mut World, player: Entity, line: &str) -> Result<Vec<String>, String> {
        let command = match line.split(' ').next() {
            Some("killall") => killall(),
            Some("kill") => kill(),
            Some("energy") => energy(),
            Some("hp") => hp(),
            Some("serverbuff") => serverbuff(),
            other => panic!("{other:?} is no combat command"),
        };

        run_world(command, world, player, line)
    }

    fn said(line: &str) -> Result<Vec<String>, String> {
        Ok(vec![line.to_owned()])
    }

    fn a_parse_error(result: Result<Vec<String>, String>) -> bool {
        result.is_err_and(|error| error.starts_with("Error: "))
    }

    #[test]
    fn the_combat_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(combat());
    }

    #[test]
    fn each_combat_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "killall @s",
            "kill_all_monster @s ALL force",
            "killall Lumine 133001275",
            "killall @s force",
            "kill @s self",
            "kill @s 16777300",
            "kill @s CONFIG 5",
            "kill @100000002 gadget 70290204",
            "energy @s",
            "hp Lumine 50",
            "serverbuff ADD @s 500301",
            "serverbuff del @s 500301",
        ];

        assert_canonical_round_trips(combat(), &lines);
    }

    fn world() -> (World, Entity, Entity) {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.init_resource::<EntityIndex>();
        world.register_component::<Peer>();
        let player = spawn_player(&mut world, UID).unwrap();
        let scene = world.spawn_empty().id();
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            ..PlayerView::default()
        };

        world.entity_mut(player).insert(view);

        (world, player, scene)
    }

    /// Alive at full HP on `base` props.
    fn alive_with(world: &mut World, entity: Entity, base: &[(FightProp, f32)]) {
        world.entity_mut(entity).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(entity).unwrap();
        PropSources::set(&mut sources, PropSource::Base, PropMap(base.to_vec()));
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(entity).unwrap());
        world.entity_mut(entity).insert((props, Life::ALIVE));
        set_hp_ratio(world, entity, 1.0);
    }

    /// A pyro avatar of `player` with an 80 energy burst and none charged.
    fn avatar(
        world: &mut World,
        player: Entity,
        scene: Entity,
        seq: u32,
        slot: Option<u8>,
    ) -> Entity {
        let avatar = spawn_object(world, player, Guid::new(UID, seq)).unwrap();
        let base = [
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxFireEnergy, BURST),
        ];
        alive_with(world, avatar, &base);
        let id = EntityId::new(EntityCategory::Avatar, seq).unwrap();
        world.entity_mut(avatar).insert(InScene { scene, id });

        if let Some(slot) = slot {
            let weapon_id = EntityId::new(EntityCategory::Weapon, seq).unwrap();
            world.entity_mut(avatar).insert(OnField { slot, weapon_id });
        }

        avatar
    }

    fn charged(world: &World, avatar: Entity) -> f32 {
        let (_, cur, _) = world.get::<FightProps>(avatar).unwrap().energy().unwrap();
        cur
    }

    #[test]
    fn energy_fills_every_field_avatar_and_leaves_the_bench() {
        let (mut world, player, scene) = world();
        let current = avatar(&mut world, player, scene, 1, Some(0));
        world.entity_mut(current).insert(CurrentAvatar);
        let off_field = avatar(&mut world, player, scene, 2, Some(1));
        let benched = avatar(&mut world, player, scene, 3, None);

        let filled = ran(&mut world, player, "energy @s");

        assert_eq!(filled, said("Filled the energy of 2 avatars."));
        assert_eq!(charged(&world, current), BURST);
        assert_eq!(charged(&world, off_field), BURST);
        assert_eq!(charged(&world, benched), 0.0);
    }

    #[test]
    fn energy_and_hp_replies_style_their_counts_and_percent_as_values() {
        let (mut world, player, scene) = world();
        let current = avatar(&mut world, player, scene, 1, Some(0));
        world.entity_mut(current).insert(CurrentAvatar);

        let filled = run_world_styled(energy(), &mut world, player, "energy @s");
        let set = run_world_styled(hp(), &mut world, player, "hp @s 5");

        let one = Text::new().value(1).plain(" avatar");
        assert_eq!(
            filled,
            Ok(vec![
                Text::from("Filled the energy of ")
                    .append(one.clone())
                    .plain(".")
            ])
        );
        let to = Text::new()
            .plain(" to ")
            .value("5%")
            .plain(" of their max HP.");
        assert_eq!(set, Ok(vec![Text::from("Set ").append(one).append(to)]));
    }

    #[test]
    fn energy_fills_a_special_gauge_to_its_size() {
        let (mut world, player, scene) = world();
        let skirk = spawn_object(&mut world, player, Guid::new(UID, 1)).unwrap();
        let base = [
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxSpecialEnergy, 100.0),
        ];
        alive_with(&mut world, skirk, &base);
        let id = EntityId::new(EntityCategory::Avatar, 1).unwrap();
        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        let field = OnField { slot: 0, weapon_id };
        world
            .entity_mut(skirk)
            .insert((InScene { scene, id }, field, CurrentAvatar));

        ran(&mut world, player, "energy @s").unwrap();

        let props = world.get::<FightProps>(skirk).unwrap();
        assert_eq!(props.special_energy(), Some((100.0, 100.0)));
    }

    #[test]
    fn energy_takes_the_target_alone() {
        let (mut world, player, _) = world();

        assert!(a_parse_error(ran(&mut world, player, "energy @s all")));
        assert!(a_parse_error(ran(&mut world, player, "energy")));
    }

    fn hp_of(world: &World, avatar: Entity) -> f32 {
        world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    #[test]
    fn hp_sets_the_living_field_avatars_and_leaves_the_bench_and_the_drowned() {
        let (mut world, player, scene) = world();
        let current = avatar(&mut world, player, scene, 1, Some(0));
        world.entity_mut(current).insert(CurrentAvatar);
        let off_field = avatar(&mut world, player, scene, 2, Some(1));
        let fallen = avatar(&mut world, player, scene, 3, Some(2));
        let benched = avatar(&mut world, player, scene, 4, None);
        world
            .entity_mut(fallen)
            .insert(Life { state: LifeState::Dead, ..Life::ALIVE });

        let set = ran(&mut world, player, "hp @s 5");

        assert_eq!(set, said("Set 2 avatars to 5% of their max HP."));
        assert_eq!(hp_of(&world, current), 50.0);
        assert_eq!(hp_of(&world, off_field), 50.0);
        assert_eq!(hp_of(&world, fallen), 1000.0);
        assert!(!alive(&world, fallen));
        assert_eq!(hp_of(&world, benched), 1000.0);
    }

    #[test]
    fn hp_takes_the_target_then_one_percent_from_1_to_100() {
        let (mut world, player, scene) = world();
        let current = avatar(&mut world, player, scene, 1, Some(0));

        for line in [
            "hp @s",
            "hp @s 0",
            "hp @s 101",
            "hp @s -5",
            "hp @s half",
            "hp @s 5 6",
            "hp 5",
        ] {
            assert!(a_parse_error(ran(&mut world, player, line)), "{line}");
        }

        assert_eq!(hp_of(&world, current), 1000.0);
    }

    /// Godmode and `AvatarDied` look for the `Avatar` every real avatar carries.
    fn mark_avatars(world: &mut World, avatars: &[Entity]) {
        let avatar_id = open_shen_types::AvatarId(10_000_021);
        for &avatar in avatars {
            world.entity_mut(avatar).insert(Avatar { avatar_id });
        }
    }

    #[test]
    fn kill_self_takes_the_living_field_team_to_zero_hp_as_killed_by_a_monster() {
        let (mut world, player, scene) = world();
        world.init_resource::<ReviveRules>();
        let current = present(&mut world, player, scene, SceneKind::Dungeon);
        let off_field = avatar(&mut world, player, scene, 2, Some(1));
        let benched = avatar(&mut world, player, scene, 3, None);
        mark_avatars(&mut world, &[current, off_field, benched]);

        let killed = ran(&mut world, player, "kill @s self");

        assert_eq!(killed, said("The field team is down."));
        for avatar in [current, off_field] {
            let life = world.get::<Life>(avatar).unwrap();
            assert_eq!(life.state, LifeState::Dead);
            assert_eq!(life.die_type, PlayerDieType::KillByMonster);
            assert_eq!(hp_of(&world, avatar), 0.0);
        }

        assert!(alive(&world, benched));
        assert_eq!(hp_of(&world, benched), 1000.0);
        let death = team_death(&world, player);
        assert_eq!(death.die_type, PlayerDieType::KillByMonster);
        assert!(!death.revivable_after_all_dead);
    }

    #[test]
    fn kill_self_takes_the_current_avatar_last_so_its_death_marks_the_wipe() {
        let (mut world, player, scene) = world();
        let current = present(&mut world, player, scene, SceneKind::Dungeon);
        let off_field = avatar(&mut world, player, scene, 2, Some(1));
        mark_avatars(&mut world, &[current, off_field]);

        ran(&mut world, player, "kill @s self").unwrap();

        let wiped: Vec<(Guid, bool)> = events::<AvatarDied>(&mut world)
            .into_iter()
            .map(|died| (died.avatar, died.team_wiped))
            .collect();
        assert_eq!(
            wiped,
            [(Guid::new(UID, 2), false), (Guid::new(UID, 1), true)]
        );
    }

    #[test]
    fn kill_self_under_godmode_says_the_team_is_still_up() {
        let (mut world, player, scene) = world();
        let current = present(&mut world, player, scene, SceneKind::Dungeon);
        mark_avatars(&mut world, &[current]);
        world.entity_mut(player).insert(GmInvincible);

        let refused = ran(&mut world, player, "kill @s self");

        assert_eq!(
            refused,
            Err("Godmode kept the field team alive. Turn godmode off first.".to_owned())
        );
        assert!(alive(&world, current));
    }

    #[test]
    fn kill_takes_self_an_entity_id_a_config_or_a_gadget_id_and_self_needs_a_current_avatar() {
        let (mut world, player, scene) = world();

        for line in [
            "kill @s",
            "kill @s all",
            "kill @s self self",
            "kill @s config",
            "kill @s config mage",
            "kill @s gadget",
            "kill @s gadget core",
            "kill @s 7 8",
            "kill @s -7",
            "kill self",
        ] {
            assert!(a_parse_error(ran(&mut world, player, line)), "{line}");
        }

        let refused = ran(&mut world, player, "kill @s SELF");
        assert_eq!(
            refused,
            Err("The player has no current avatar in a scene.".to_owned())
        );

        let current = present(&mut world, player, scene, SceneKind::Dungeon);
        assert!(ran(&mut world, player, "kill @s SELF").is_ok());
        assert!(!alive(&world, current));
    }

    /// Group `group`'s member `config`, a monster of `scene`.
    fn member(world: &mut World, scene: Entity, seq: u32, (group, config): (u32, u32)) -> Entity {
        let member = monster(world, scene, seq, MonsterKind::Ordinary, group);
        let mut from = *world.get::<FromGroup>(member).unwrap();
        from.config_id = ConfigId(config);
        world.entity_mut(member).insert(from);

        member
    }

    fn entity_id(world: &World, entity: Entity) -> String {
        world.get::<InScene>(entity).unwrap().id.raw().to_string()
    }

    /// A gadget of `scene` with no HP.
    fn gadget(world: &mut World, scene: Entity, seq: u32) -> Entity {
        let gadget = Gadget {
            gadget_id: GadgetId(70210101),
            kind: GadgetType::Unknown,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };
        let id = EntityId::new(EntityCategory::Gadget, seq).unwrap();

        world.spawn((gadget, InScene { scene, id })).id()
    }

    #[test]
    fn kill_gadget_takes_the_lowest_entity_id_of_that_gadget_id_in_the_scene_and_stops() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let core = GadgetId(70_290_204);
        let of_core = |world: &mut World, scene: Entity, seq: u32| {
            let entity = gadget(world, scene, seq);
            world.get_mut::<Gadget>(entity).unwrap().gadget_id = core;
            alive_with(world, entity, &[(FightProp::BaseHp, 999.0)]);

            entity
        };

        let second = of_core(&mut world, scene, 12);
        let first = of_core(&mut world, scene, 11);
        let elsewhere = world.spawn_empty().id();
        let far = of_core(&mut world, elsewhere, 10);
        let other_kind = gadget(&mut world, scene, 9);
        alive_with(&mut world, other_kind, &[(FightProp::BaseHp, 999.0)]);
        let no_hp = gadget(&mut world, scene, 15);
        world.get_mut::<Gadget>(no_hp).unwrap().gadget_id = core;

        let killed = ran(&mut world, player, "kill @s GADGET 70290204");
        let spared = alive(&world, second);
        let again = ran(&mut world, player, "kill @s gadget 70290204");
        let stuck = ran(&mut world, player, "kill @s gadget 70290204");
        let none = ran(&mut world, player, "kill @s gadget 70210102");

        let killed_id = |entity| said(&format!("Killed entity {}.", entity_id(&world, entity)));
        assert_eq!((killed, again), (killed_id(first), killed_id(second)));
        assert!(spared);
        let no_hp_id = entity_id(&world, no_hp);
        assert_eq!(
            stuck,
            Err(format!(
                "Gadget {no_hp_id} has no HP, so it cannot be killed."
            ))
        );
        assert_eq!(
            none,
            Err("No living gadget 70210102 is in the player's scene.".to_owned())
        );
        assert!(!alive(&world, first));
        assert!(!alive(&world, second));
        assert!(alive(&world, far));
        assert!(alive(&world, other_kind));
        let died = deaths(&mut world);
        let killers: Vec<_> = died.iter().map(|died| (died.reason, died.killer)).collect();
        assert_eq!(killers, [(HpReason::SubGm, Some(UID)); 2]);
    }

    #[test]
    fn kill_config_kills_its_one_killable_member_in_the_scene() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let target = member(&mut world, scene, 11, (8, 5));
        let other_config = member(&mut world, scene, 12, (8, 6));
        let fallen = member(&mut world, scene, 13, (9, 5));
        world
            .entity_mut(fallen)
            .insert(Life { state: LifeState::Dead, ..Life::ALIVE });
        let chest = gadget(&mut world, scene, 14);
        let from = FromGroup {
            group: world.spawn_empty().id(),
            group_id: GroupId(10),
            config_id: ConfigId(5),
            kind: MemberKind::Gadget,
        };

        world.entity_mut(chest).insert(from);
        let elsewhere = world.spawn_empty().id();
        let other_scene = member(&mut world, elsewhere, 15, (7, 5));

        let killed = ran(&mut world, player, "kill @s CONFIG 5");
        let none = ran(&mut world, player, "kill @s config 4");

        let id = entity_id(&world, target);
        assert_eq!(killed, said(&format!("Killed entity {id}.")));
        assert!(!alive(&world, target));
        assert!(alive(&world, other_config));
        assert!(alive(&world, other_scene));
        assert_eq!(
            none,
            Err("No living monster or gadget of config 4 is in the player's scene.".to_owned())
        );
    }

    #[test]
    fn kill_config_lists_several_killable_members_and_kills_none() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let camp = member(&mut world, scene, 12, (8, 5));
        let other_camp = member(&mut world, scene, 11, (7, 5));

        let refused = ran(&mut world, player, "kill @s config 5");

        let (first, second) = (entity_id(&world, other_camp), entity_id(&world, camp));
        let listed = format!(
            "Config 5 matches the entities {first} (group 7), {second} (group 8). Kill one of \
             them by its entity id."
        );
        assert_eq!(refused, Err(listed));
        assert!(alive(&world, camp));
        assert!(alive(&world, other_camp));
    }

    #[test]
    fn kill_an_entity_id_kills_that_monster_or_gadget_alone_as_the_current_avatar() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let mage = monster(&mut world, scene, 11, MonsterKind::Ordinary, 0);
        let cicin = monster(&mut world, scene, 12, MonsterKind::Ordinary, 0);
        let crate_box = gadget(&mut world, scene, 13);
        alive_with(&mut world, crate_box, &[(FightProp::BaseHp, 100.0)]);

        let mage_id = entity_id(&world, mage);
        let killed = ran(&mut world, player, &format!("kill @s {mage_id}"));
        let box_id = entity_id(&world, crate_box);
        let broken = ran(&mut world, player, &format!("kill @s {box_id}"));

        assert_eq!(killed, said(&format!("Killed entity {mage_id}.")));
        assert_eq!(broken, said(&format!("Killed entity {box_id}.")));
        assert!(!alive(&world, mage));
        assert!(!alive(&world, crate_box));
        assert!(alive(&world, cicin));
        let died = deaths(&mut world);
        let killers: Vec<_> = died.iter().map(|died| (died.reason, died.killer)).collect();
        assert_eq!(killers, [(HpReason::SubGm, Some(UID)); 2]);
    }

    #[test]
    fn kill_refuses_an_avatar_an_unknown_id_and_the_dead() {
        let (mut world, player, scene) = world();
        let current = present(&mut world, player, scene, SceneKind::BigWorld);
        let fallen = monster(&mut world, scene, 11, MonsterKind::Ordinary, 0);
        world
            .entity_mut(fallen)
            .insert(Life { state: LifeState::Dead, ..Life::ALIVE });

        let avatar_id = entity_id(&world, current);
        let avatar = ran(&mut world, player, &format!("kill @s {avatar_id}"));
        let unknown = ran(&mut world, player, "kill @s 16777300");
        let fallen_id = entity_id(&world, fallen);
        let dead = ran(&mut world, player, &format!("kill @s {fallen_id}"));

        assert_eq!(
            avatar,
            Err(format!("Entity {avatar_id} is not a monster or a gadget."))
        );
        assert!(alive(&world, current));
        assert_eq!(
            unknown,
            Err("No entity 16777300 is in the player's scene.".to_owned())
        );
        assert_eq!(dead, Err(format!("Entity {fallen_id} is already dead.")));
    }

    #[test]
    fn kill_refuses_the_scene_a_gadget_with_no_hp_and_a_monster_at_its_limbo_floor() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let root = SceneRoot {
            id: open_shen_types::SceneId(3),
            kind: SceneKind::BigWorld,
            owner: UID,
        };

        world.entity_mut(scene).insert(root);
        let chest = gadget(&mut world, scene, 11);
        let boss = monster(&mut world, scene, 12, MonsterKind::Boss, 0);
        let mut guards = HpGuards::default();
        guards.limbo.set(PileSlot::Base, true);
        world.entity_mut(boss).insert(guards);

        let scene_id = SCENE_ENTITY_ID.raw().to_string();
        let the_scene = ran(&mut world, player, &format!("kill @s {scene_id}"));
        let chest_id = entity_id(&world, chest);
        let no_hp = ran(&mut world, player, &format!("kill @s {chest_id}"));
        let boss_id = entity_id(&world, boss);
        let floored = ran(&mut world, player, &format!("kill @s {boss_id}"));
        let again = ran(&mut world, player, &format!("kill @s {boss_id}"));

        assert_eq!(
            the_scene,
            Err(format!("Entity {scene_id} is not a monster or a gadget."))
        );
        assert_eq!(
            no_hp,
            Err(format!(
                "Gadget {chest_id} has no HP, so it cannot be killed."
            ))
        );
        let floor = Err(format!(
            "Entity {boss_id} has an ability that keeps it above 0 HP, so it did not die. \
             Run killall with force to kill through it."
        ));
        assert_eq!((floored, again), (floor.clone(), floor));
        assert!(alive(&world, boss));
    }

    #[test]
    fn kill_an_hp_less_monster_runs_the_script_kill_pipeline() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_monster(MonsterTables::default());
        world.insert_resource(GameData(Arc::new(pack)));
        world.init_resource::<MonsterDieHooks>();
        world.init_resource::<InfoHooks>();
        world.entity_mut(player).remove::<PlayerView>();
        let shell = monster(&mut world, scene, 11, MonsterKind::Ordinary, 0);
        world.entity_mut(shell).remove::<(FightProps, Life)>();

        let shell_id = entity_id(&world, shell);
        let killed = ran(&mut world, player, &format!("kill @s {shell_id}"));

        assert_eq!(killed, said(&format!("Killed entity {shell_id}.")));
        let died: Vec<_> = events::<MonsterDied>(&mut world)
            .iter()
            .map(|died| (died.entity_id.raw().to_string(), died.killer))
            .collect();
        assert_eq!(died, [(shell_id, Some(UID))]);
    }

    /// A monster of `scene` with 500 HP, in group `group` when given.
    fn monster(
        world: &mut World,
        scene: Entity,
        seq: u32,
        kind: MonsterKind,
        group: u32,
    ) -> Entity {
        let state = Monster {
            monster_id: MonsterId(21010101),
            kind,
            born: MonsterBornType::DEFAULT,
            level: 1,
            pose_id: 0,
            init_pose_id: 0,
            affixes: Vec::new(),
            is_elite: false,
            title_id: 0,
            special_name_id: 0,
            ai_config_id: 0,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            weapons: Vec::new(),
        };

        let id = EntityId::new(EntityCategory::Monster, seq).unwrap();
        let monster = world.spawn((state, InScene { scene, id })).id();
        alive_with(world, monster, &[(FightProp::BaseHp, 500.0)]);

        if group != 0 {
            let from = FromGroup {
                group: world.spawn_empty().id(),
                group_id: GroupId(group),
                config_id: ConfigId(seq),
                kind: MemberKind::Monster,
            };
            world.entity_mut(monster).insert(from);
        }

        monster
    }

    fn alive(world: &World, entity: Entity) -> bool {
        world.get::<Life>(entity).unwrap().state == LifeState::Alive
    }

    #[test]
    fn killall_kills_the_scenes_monsters_but_spares_partners_and_other_scenes() {
        let (mut world, _, scene) = world();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DieRecords>();
        let elsewhere = world.spawn_empty().id();
        let camp = monster(&mut world, scene, 1, MonsterKind::Ordinary, 7);
        let other_camp = monster(&mut world, scene, 2, MonsterKind::Boss, 8);
        let spawned = monster(&mut world, scene, 3, MonsterKind::Ordinary, 0);
        let partner = monster(&mut world, scene, 4, MonsterKind::Partner, 7);
        let far = monster(&mut world, elsewhere, 5, MonsterKind::Ordinary, 7);

        let one_group = kill_monsters(
            &mut world,
            scene,
            KillScope::Group(GroupId(7)),
            None,
            HpReason::SubGm,
        );
        let camp_dead = !alive(&world, camp);
        let rest = kill_monsters(&mut world, scene, KillScope::Scene, None, HpReason::SubGm);

        assert_eq!((one_group.killed, rest.killed), (1, 2));
        assert!(camp_dead);
        assert!(!alive(&world, other_camp));
        assert!(!alive(&world, spawned));
        assert!(alive(&world, partner));
        assert!(alive(&world, far));
    }

    #[test]
    fn killall_takes_the_target_then_at_most_one_group_id_or_all() {
        let (mut world, player, _) = world();

        for line in [
            "killall @s camp",
            "killall @s 7 8",
            "killall @s all 7",
            "killall @s force 7",
            "killall @s force force",
            "killall @s 7 8 force",
            "killall all",
            "killall force",
        ] {
            assert!(a_parse_error(ran(&mut world, player, line)), "{line}");
        }
    }

    #[test]
    fn killall_with_a_group_id_kills_that_groups_monsters_alone() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let camp = monster(&mut world, scene, 11, MonsterKind::Ordinary, 7);
        let other_camp = monster(&mut world, scene, 12, MonsterKind::Ordinary, 8);

        let killed = ran(&mut world, player, "killall @s 7");

        assert_eq!(killed, said("Killed 1 monster."));
        assert!(!alive(&world, camp));
        assert!(alive(&world, other_camp));
    }

    /// `player` stands in `scene`, of `kind`, with a current avatar on the field.
    fn present(world: &mut World, player: Entity, scene: Entity, kind: SceneKind) -> Entity {
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DieRecords>();
        let presence = ScenePresence { scene, scene_id: open_shen_types::SceneId(3), kind };
        world.entity_mut(player).insert(presence);

        let current = avatar(world, player, scene, 1, Some(0));
        world.entity_mut(current).insert(CurrentAvatar);

        current
    }

    fn see(world: &mut World, player: Entity, monster: Entity) {
        let id = world.get::<InScene>(monster).unwrap().id;
        let mut view = world.get_mut::<PlayerView>(player).unwrap();
        view.visible.insert(monster, id);
    }

    fn deaths(world: &mut World) -> Vec<CreatureDied> {
        events(world)
    }

    /// Every `E` waiting in the queue.
    fn events<E: Event + Clone>(world: &mut World) -> Vec<E> {
        #[derive(Resource)]
        struct Seen<E: Send + Sync + 'static>(Vec<E>);

        fn record<E: Event + Clone>(world: &mut World, event: &E) {
            world.resource_mut::<Seen<E>>().0.push(event.clone());
        }

        let mut registrar = Registrar::new();
        registrar.add(Plugin {
            name: "events",
            api: PLUGIN_API,
            build: |r| r.on_event(record::<E>),
        });

        let registry = registrar.finish().unwrap();
        world.insert_resource(Seen::<E>(Vec::new()));

        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);

        world.remove_resource::<Seen<E>>().unwrap().0
    }

    #[test]
    fn killall_in_the_big_world_kills_what_the_player_sees_as_the_current_avatar() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let near = monster(&mut world, scene, 11, MonsterKind::Ordinary, 7);
        let nearer = monster(&mut world, scene, 12, MonsterKind::Ordinary, 0);
        let unseen = monster(&mut world, scene, 13, MonsterKind::Ordinary, 7);
        see(&mut world, player, near);
        see(&mut world, player, nearer);

        let killed = ran(&mut world, player, "killall @s");

        assert_eq!(killed, said("Killed 2 monsters."));
        assert!(!alive(&world, near));
        assert!(!alive(&world, nearer));
        assert!(alive(&world, unseen));
        let id = world.get::<InScene>(near).unwrap().id;
        let now = world.resource::<WallClock>().now();
        assert!(
            world
                .resource::<DieRecords>()
                .find(scene, id, now)
                .is_some()
        );
        let killers: Vec<_> = deaths(&mut world).iter().map(|died| died.killer).collect();
        assert_eq!(killers, [Some(UID), Some(UID)]);
    }

    #[test]
    fn killall_all_and_killall_in_a_dungeon_kill_the_whole_scene() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        monster(&mut world, scene, 11, MonsterKind::Ordinary, 7);
        let (mut dungeon, guest, room) = self::world();
        present(&mut dungeon, guest, room, SceneKind::Dungeon);
        monster(&mut dungeon, room, 11, MonsterKind::Ordinary, 7);
        monster(&mut dungeon, room, 12, MonsterKind::Ordinary, 0);

        let all = ran(&mut world, player, "killall @s ALL");
        let in_dungeon = ran(&mut dungeon, guest, "killall @s");

        assert_eq!(all, said("Killed 1 monster."));
        assert_eq!(in_dungeon, said("Killed 2 monsters."));
    }

    #[test]
    fn killall_force_kills_through_limbo_where_a_plain_killall_stops_at_the_floor() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let boss = monster(&mut world, scene, 11, MonsterKind::Boss, 133003482);
        let mut guards = HpGuards::default();
        guards.limbo.set(PileSlot::Base, true);
        world.entity_mut(boss).insert(guards);
        see(&mut world, player, boss);

        let plain = ran(&mut world, player, "killall @s");
        let floor = world.get::<FightProps>(boss).unwrap().cur_hp();
        let forced = ran(&mut world, player, "killall @s FORCE");

        assert_eq!(
            plain,
            said(
                "Killed 0 monsters. An ability keeps 1 monster above 0 HP. \
                 Run killall with force to kill through it."
            )
        );
        assert_eq!(floor, 1.0);
        assert_eq!(forced, said("Killed 1 monster."));
        assert!(!alive(&world, boss));
        let died = deaths(&mut world);
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].reason, died[0].killer),
            (HpReason::SubKillSelf, Some(UID))
        );
    }

    /// Every `AddServerBuff` waiting in the queue, as (avatar, buff, seconds).
    fn server_buffs(world: &mut World) -> Vec<(Guid, u32, f32)> {
        #[derive(Resource, Default)]
        struct Seen(Vec<(Guid, u32, f32)>);

        fn record(world: &mut World, intent: AddServerBuff) {
            let seen = (intent.avatar, intent.buff_id, intent.secs);
            world.resource_mut::<Seen>().0.push(seen);
        }

        let mut registrar = Registrar::new();
        registrar.add(Plugin {
            name: "server buffs",
            api: PLUGIN_API,
            build: |r| r.on_intent(record),
        });

        let registry = registrar.finish().unwrap();
        world.init_resource::<Seen>();

        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);

        world.remove_resource::<Seen>().unwrap().0
    }

    #[test]
    fn serverbuff_add_pushes_add_server_buff_for_the_current_avatar() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        avatar(&mut world, player, scene, 2, Some(1));

        let pushed = ran(&mut world, player, "serverbuff ADD @s 500301");

        let guid = Guid::new(UID, 1);
        assert_eq!(
            pushed,
            said("Asked to add server buff 500301 for the current avatar.")
        );
        assert_eq!(server_buffs(&mut world), [(guid, 500301, 0.0)]);
    }

    /// Every `DelServerBuff` waiting in the queue, as (avatar, buff).
    fn server_buff_removals(world: &mut World) -> Vec<(Guid, u32)> {
        #[derive(Resource, Default)]
        struct Seen(Vec<(Guid, u32)>);

        fn record(world: &mut World, intent: DelServerBuff) {
            let seen = (intent.avatar, intent.buff_id);
            world.resource_mut::<Seen>().0.push(seen);
        }

        let mut registrar = Registrar::new();
        registrar.add(Plugin {
            name: "server buff removals",
            api: PLUGIN_API,
            build: |r| r.on_intent(record),
        });

        let registry = registrar.finish().unwrap();
        world.init_resource::<Seen>();

        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);

        world.remove_resource::<Seen>().unwrap().0
    }

    #[test]
    fn serverbuff_del_pushes_del_server_buff_for_the_current_avatar() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        avatar(&mut world, player, scene, 2, Some(1));

        let pushed = ran(&mut world, player, "serverbuff DEL @s 500301");

        let guid = Guid::new(UID, 1);
        assert_eq!(
            pushed,
            said("Asked to remove server buff 500301 from the current avatar.")
        );
        assert_eq!(server_buff_removals(&mut world), [(guid, 500301)]);
    }

    #[test]
    fn serverbuff_takes_add_or_del_then_the_target_and_one_buff_id() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        avatar(&mut world, player, scene, 2, Some(1));
        world.resource_mut::<SignalQueue>().clear();

        for line in [
            "serverbuff",
            "serverbuff add @s",
            "serverbuff del @s",
            "serverbuff remove @s 500301",
            "serverbuff add @s buff",
            "serverbuff del @s buff",
            "serverbuff add @s 1 2",
            "serverbuff @s add 500301",
            "serverbuff add 500301",
        ] {
            assert!(a_parse_error(ran(&mut world, player, line)), "{line}");
        }

        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn serverbuff_without_a_current_avatar_is_refused() {
        let (mut world, player, scene) = world();
        avatar(&mut world, player, scene, 1, Some(0));

        let refused = ran(&mut world, player, "serverbuff add @s 500301");

        assert_eq!(refused, Err("The player has no current avatar.".to_owned()));
        assert!(server_buffs(&mut world).is_empty());
    }

    #[test]
    fn killall_outside_a_scene_is_refused() {
        let (mut world, player, _) = world();

        let refused = ran(&mut world, player, "killall @s");

        assert_eq!(refused, Err(NOT_IN_A_SCENE.to_owned()));
    }
}
