//! The custom `killall`, `kill`, `energy`, `hp` and `serverbuff` commands.

use open_shen_ecs::prelude::{Entity, Has, ObjectGuid, Or, SignalQueue, With, World};
use open_shen_player_core::intent::{AddServerBuff, DelServerBuff};
use open_shen_proto::game::PropChangeReason;
use open_shen_types::{ConfigId, EntityId, GadgetId, GroupId, LifeState, PlayerDieType};
use open_shen_world_combat::{
    Blocked, EnergyGain, FightProps, HpChange, HpOutcome, HpReason, Life, add_energy,
    add_special_energy, all_avatars_dead, change_hp, kill, original_player, set_hp_ratio,
};
use open_shen_world_gadget::{Gadget, Monster, MonsterKind, kill_monster};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::{current_avatar, on_field};

const KILL_ALL_USAGE: &str = "usage: killall [all|group_id] [force]";
const SERVER_BUFF_USAGE: &str = "usage: serverbuff add|del <buff_id>";
const HP_USAGE: &str = "usage: hp <percent from 1 to 100>";
const KILL_USAGE: &str = "usage: kill self|<entity_id>|config <config_id>|gadget <gadget_id>";

/// Which monsters `killall` kills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillScope {
    /// Official GM `GROUP KILL_ALL_MONSTER all`, and `KILL MONSTER ALL` in a dungeon.
    Scene,
    /// Official GM `GROUP KILL_ALL_MONSTER <group_id>`.
    Group(GroupId),
    /// Official GM `KILL MONSTER ALL` outside a dungeon: those in this player's view.
    SeenBy(Entity),
}

/// Official GM `KILL MONSTER ALL`, or `GROUP KILL_ALL_MONSTER` given an argument.
pub(super) fn kill_all(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    // Official `KILL MONSTER ALL FORCE`: limbo stops `SUB_GM` but never a kill-self.
    let (args, reason) = match args {
        [rest @ .., last] if last.eq_ignore_ascii_case("force") => (rest, HpReason::SubKillSelf),
        _ => (args, HpReason::SubGm),
    };
    let chosen = match args {
        [] => None,
        [word] if word.eq_ignore_ascii_case("all") => Some(KillScope::Scene),
        [id] => {
            let id = id.parse().map_err(|_| KILL_ALL_USAGE)?;
            Some(KillScope::Group(GroupId(id)))
        }
        _ => return Err(KILL_ALL_USAGE.to_owned()),
    };
    let presence = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?;
    let (scene, kind) = (presence.scene, presence.kind);

    let scope = chosen.unwrap_or(if kind == SceneKind::Dungeon {
        KillScope::Scene
    } else {
        KillScope::SeenBy(player)
    });
    let killer = current_avatar(world, player);
    let killed = kill_monsters(world, scene, scope, killer, reason);
    Ok(vec![format!("killed {killed} monsters")])
}

/// `killall`'s kill, public for the group test; returns how many died.
pub fn kill_monsters(
    world: &mut World,
    scene: Entity,
    scope: KillScope,
    killer: Option<Entity>,
    reason: HpReason,
) -> usize {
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
    let mut killed = 0;
    for (_, monster) in doomed {
        // A summon leaves with its summoner, so an earlier kill may have despawned it.
        if world.get_entity(monster).is_err() {
            continue;
        }
        match kill(world, monster, reason, killer) {
            HpOutcome::Killed { .. } => killed += 1,
            // No HP to take: world-gadget's script kill runs the pipeline straight away.
            HpOutcome::Unchanged(Blocked::NotACreature) => {
                kill_monster(world, monster, killer_uid);
                killed += 1;
            }
            _ => {}
        }
    }

    killed
}

/// Official `ENERGY INFINITE ON`'s fill, given to the whole field team and not kept full.
pub(super) fn energy(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    if !args.is_empty() {
        return Err("usage: energy".to_owned());
    }

    let team = on_field(world, player);
    for &avatar in &team {
        // Clamped to the avatar's max energy; an avatar has an element's energy or a gauge.
        let fill = EnergyGain::Flat(f32::MAX);
        add_energy(world, avatar, fill, PropChangeReason::GM, &[]);
        add_special_energy(world, avatar, f32::MAX, PropChangeReason::GM);
    }

    Ok(vec![format!("filled the energy of {} avatars", team.len())])
}

/// Sets each living field avatar to `percent` of its max HP, at least 1; the dead stay down.
pub(super) fn hp(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let percent = match args {
        [percent] => percent.parse::<u32>().ok(),
        _ => None,
    };
    let percent = percent
        .filter(|percent| (1..=100).contains(percent))
        .ok_or(HP_USAGE)?;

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

    Ok(vec![format!(
        "set {} avatars to {percent}% of their max HP",
        living.len()
    )])
}

/// What `kill` takes down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KillTarget {
    Team,
    Entity(EntityId),
    OfConfig(ConfigId),
    OfGadget(GadgetId),
}

/// Official GM `KILL SELF`, `KILL ENTITY` or `KILL GADGET`; `config` kills one member of a config.
pub(super) fn kill_creature(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (target, id) = match kill_target(args)? {
        KillTarget::Team => return kill_team(world, player),
        KillTarget::OfGadget(gadget_id) => return kill_first_gadget(world, player, gadget_id),
        KillTarget::Entity(id) => {
            let scene = world
                .get::<ScenePresence>(player)
                .ok_or("the player is in no scene")?
                .scene;
            let target = entity_by_id(world, scene, id)
                .ok_or_else(|| format!("no entity {} in the player's scene", id.raw()))?;
            (target, id)
        }
        KillTarget::OfConfig(config) => member_of_config(world, player, config)?,
    };

    kill_one(world, player, target, id)
}

fn kill_target(args: &[String]) -> Result<KillTarget, String> {
    let target = match args {
        [word] if word.eq_ignore_ascii_case("self") => Some(KillTarget::Team),
        [id] => id
            .parse()
            .ok()
            .map(|id| KillTarget::Entity(EntityId::from_raw(id))),
        [word, id] if word.eq_ignore_ascii_case("config") => {
            id.parse().ok().map(|id| KillTarget::OfConfig(ConfigId(id)))
        }
        [word, id] if word.eq_ignore_ascii_case("gadget") => {
            id.parse().ok().map(|id| KillTarget::OfGadget(GadgetId(id)))
        }
        _ => None,
    };
    target.ok_or_else(|| KILL_USAGE.to_owned())
}

/// The one living monster, or gadget with HP, of group config `config`; several are listed.
fn member_of_config(
    world: &mut World,
    player: Entity,
    config: ConfigId,
) -> Result<(Entity, EntityId), String> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;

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
        [] => Err(format!(
            "no living monster or gadget of config {} in the player's scene",
            config.0
        )),
        [(id, _, target)] => Ok((*target, *id)),
        several => {
            let listed: Vec<String> = several
                .iter()
                .map(|(id, group, _)| format!("{} (group {})", id.raw(), group.0))
                .collect();
            Err(format!(
                "config {} matches entities {}; kill one by its id",
                config.0,
                listed.join(", ")
            ))
        }
    }
}

/// `killall`'s kill for one monster or gadget, with the current avatar as the killer.
fn kill_one(
    world: &mut World,
    player: Entity,
    target: Entity,
    id: EntityId,
) -> Result<Vec<String>, String> {
    let id = id.raw();
    let is_monster = world.get::<Monster>(target).is_some();
    if !is_monster && world.get::<Gadget>(target).is_none() {
        return Err(format!("entity {id} is not a monster or gadget"));
    }

    let killer = current_avatar(world, player);
    match kill(world, target, HpReason::SubGm, killer) {
        HpOutcome::Killed { .. } => {}
        // No HP to take: world-gadget's script kill runs the pipeline straight away.
        HpOutcome::Unchanged(Blocked::NotACreature) if is_monster => {
            let killer_uid = killer.and_then(|killer| original_player(world, killer));
            kill_monster(world, target, killer_uid);
        }
        HpOutcome::Unchanged(Blocked::NotACreature) => {
            return Err(format!("gadget {id} has no HP to take"));
        }
        HpOutcome::Unchanged(Blocked::Dead) => {
            return Err(format!("entity {id} is already dead"));
        }
        HpOutcome::Changed { .. } | HpOutcome::Unchanged(Blocked::ZeroDelta) => {
            return Err(format!("entity {id} stopped at its limbo floor"));
        }
        HpOutcome::Unchanged(blocked) => {
            return Err(format!("entity {id} did not die: {blocked:?}"));
        }
    }

    Ok(vec![format!("killed entity {id}")])
}

/// Official GM `KILL GADGET`: only the first living gadget of `gadget_id`, by entity id.
fn kill_first_gadget(
    world: &mut World,
    player: Entity,
    gadget_id: GadgetId,
) -> Result<Vec<String>, String> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;

    // Official walks an unordered map and stops at its first match; ours is the lowest id.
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
        return Err(format!(
            "no living gadget of gadget id {} in the player's scene",
            gadget_id.0
        ));
    };

    kill_one(world, player, target, id)
}

/// A real wipe at 0 HP; official GM `KILL SELF` keeps HP, so a dungeon team just slips back.
fn kill_team(world: &mut World, player: Entity) -> Result<Vec<String>, String> {
    let current = current_avatar(world, player)
        .filter(|current| world.get::<InScene>(*current).is_some())
        .ok_or("the player has no current avatar in a scene")?;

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
        return Err("godmode kept the field team alive".to_owned());
    }
    Ok(vec!["the field team is down".to_owned()])
}

/// Pushes player-core's `AddServerBuff` or `DelServerBuff` for the current avatar.
pub(super) fn server_buff(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (change, id) = match args {
        [action, id] if action.eq_ignore_ascii_case("add") => (BuffChange::Add, id),
        [action, id] if action.eq_ignore_ascii_case("del") => (BuffChange::Del, id),
        _ => return Err(SERVER_BUFF_USAGE.to_owned()),
    };
    let buff_id: u32 = id.parse().map_err(|_| SERVER_BUFF_USAGE)?;

    let avatar = current_avatar(world, player).ok_or("the player has no current avatar")?;
    let guid = world
        .get::<ObjectGuid>(avatar)
        .ok_or("the current avatar has no guid")?
        .0;

    let mut queue = world.resource_mut::<SignalQueue>();
    let reply = match change {
        BuffChange::Add => {
            // 0 takes the buff row's own time.
            queue.intent(AddServerBuff {
                avatar: guid,
                buff_id,
                secs: 0.0,
            });
            format!("pushed server buff {buff_id} for avatar {guid}")
        }
        BuffChange::Del => {
            queue.intent(DelServerBuff {
                avatar: guid,
                buff_id,
            });
            format!("pushed the removal of server buff {buff_id} from avatar {guid}")
        }
    };

    Ok(vec![reply])
}

#[derive(Clone, Copy, Debug)]
enum BuffChange {
    Add,
    Del,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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
    use open_shen_world_scene::ids::{EntityIndex, InScene, SCENE_ENTITY_ID};
    use open_shen_world_scene::info::InfoHooks;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;
    use open_shen_world_scene::scene::SceneRoot;
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use super::*;

    const UID: Uid = Uid(100_000_001);
    const BURST: f32 = 80.0;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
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

        let filled = energy(&mut world, player, &[]);

        assert_eq!(
            filled,
            Ok(vec!["filled the energy of 2 avatars".to_owned()])
        );
        assert_eq!(charged(&world, current), BURST);
        assert_eq!(charged(&world, off_field), BURST);
        assert_eq!(charged(&world, benched), 0.0);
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

        energy(&mut world, player, &[]).unwrap();

        let props = world.get::<FightProps>(skirk).unwrap();
        assert_eq!(props.special_energy(), Some((100.0, 100.0)));
    }

    #[test]
    fn energy_takes_no_arguments() {
        let (mut world, player, _) = world();

        let refused = energy(&mut world, player, &args(&["all"]));

        assert_eq!(refused, Err("usage: energy".to_owned()));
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
        world.entity_mut(fallen).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });

        let set = hp(&mut world, player, &args(&["5"]));

        assert_eq!(
            set,
            Ok(vec!["set 2 avatars to 5% of their max HP".to_owned()])
        );
        assert_eq!(hp_of(&world, current), 50.0);
        assert_eq!(hp_of(&world, off_field), 50.0);
        assert_eq!(hp_of(&world, fallen), 1000.0);
        assert!(!alive(&world, fallen));
        assert_eq!(hp_of(&world, benched), 1000.0);
    }

    #[test]
    fn hp_takes_one_percent_from_1_to_100() {
        let (mut world, player, scene) = world();
        let current = avatar(&mut world, player, scene, 1, Some(0));
        let usage = Err("usage: hp <percent from 1 to 100>".to_owned());

        for line in [&[][..], &["0"], &["101"], &["-5"], &["half"], &["5", "6"]] {
            assert_eq!(hp(&mut world, player, &args(line)), usage);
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

        let killed = kill_creature(&mut world, player, &args(&["self"]));

        assert_eq!(killed, Ok(vec!["the field team is down".to_owned()]));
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

        kill_creature(&mut world, player, &args(&["self"])).unwrap();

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

        let refused = kill_creature(&mut world, player, &args(&["self"]));

        assert_eq!(refused, Err("godmode kept the field team alive".to_owned()));
        assert!(alive(&world, current));
    }

    #[test]
    fn kill_takes_self_an_entity_id_a_config_or_a_gadget_id_and_self_needs_a_current_avatar() {
        let (mut world, player, scene) = world();
        let usage = Err(KILL_USAGE.to_owned());

        for line in [
            &[][..],
            &["all"],
            &["self", "self"],
            &["config"],
            &["config", "mage"],
            &["gadget"],
            &["gadget", "core"],
            &["7", "8"],
            &["-7"],
        ] {
            assert_eq!(kill_creature(&mut world, player, &args(line)), usage);
        }
        let refused = kill_creature(&mut world, player, &args(&["SELF"]));
        assert_eq!(
            refused,
            Err("the player has no current avatar in a scene".to_owned())
        );

        let current = present(&mut world, player, scene, SceneKind::Dungeon);
        assert!(kill_creature(&mut world, player, &args(&["SELF"])).is_ok());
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

        let killed = kill_creature(&mut world, player, &args(&["GADGET", "70290204"]));
        let spared = alive(&world, second);
        let again = kill_creature(&mut world, player, &args(&["gadget", "70290204"]));
        let stuck = kill_creature(&mut world, player, &args(&["gadget", "70290204"]));
        let none = kill_creature(&mut world, player, &args(&["gadget", "70210102"]));

        let killed_id = |entity| Ok(vec![format!("killed entity {}", entity_id(&world, entity))]);
        assert_eq!((killed, again), (killed_id(first), killed_id(second)));
        assert!(spared);
        let no_hp_id = entity_id(&world, no_hp);
        assert_eq!(stuck, Err(format!("gadget {no_hp_id} has no HP to take")));
        assert_eq!(
            none,
            Err("no living gadget of gadget id 70210102 in the player's scene".to_owned())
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
        world.entity_mut(fallen).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });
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

        let killed = kill_creature(&mut world, player, &args(&["CONFIG", "5"]));
        let none = kill_creature(&mut world, player, &args(&["config", "4"]));

        let id = entity_id(&world, target);
        assert_eq!(killed, Ok(vec![format!("killed entity {id}")]));
        assert!(!alive(&world, target));
        assert!(alive(&world, other_config));
        assert!(alive(&world, other_scene));
        assert_eq!(
            none,
            Err("no living monster or gadget of config 4 in the player's scene".to_owned())
        );
    }

    #[test]
    fn kill_config_lists_several_killable_members_and_kills_none() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        let camp = member(&mut world, scene, 12, (8, 5));
        let other_camp = member(&mut world, scene, 11, (7, 5));

        let refused = kill_creature(&mut world, player, &args(&["config", "5"]));

        let (first, second) = (entity_id(&world, other_camp), entity_id(&world, camp));
        let listed = format!(
            "config 5 matches entities {first} (group 7), {second} (group 8); kill one by its id"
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
        let killed = kill_creature(&mut world, player, &args(&[&mage_id]));
        let box_id = entity_id(&world, crate_box);
        let broken = kill_creature(&mut world, player, &args(&[&box_id]));

        assert_eq!(killed, Ok(vec![format!("killed entity {mage_id}")]));
        assert_eq!(broken, Ok(vec![format!("killed entity {box_id}")]));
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
        world.entity_mut(fallen).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });

        let avatar_id = entity_id(&world, current);
        let avatar = kill_creature(&mut world, player, &args(&[&avatar_id]));
        let unknown = kill_creature(&mut world, player, &args(&["16777300"]));
        let fallen_id = entity_id(&world, fallen);
        let dead = kill_creature(&mut world, player, &args(&[&fallen_id]));

        assert_eq!(
            avatar,
            Err(format!("entity {avatar_id} is not a monster or gadget"))
        );
        assert!(alive(&world, current));
        assert_eq!(
            unknown,
            Err("no entity 16777300 in the player's scene".to_owned())
        );
        assert_eq!(dead, Err(format!("entity {fallen_id} is already dead")));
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
        let the_scene = kill_creature(&mut world, player, &args(&[&scene_id]));
        let chest_id = entity_id(&world, chest);
        let no_hp = kill_creature(&mut world, player, &args(&[&chest_id]));
        let boss_id = entity_id(&world, boss);
        let floored = kill_creature(&mut world, player, &args(&[&boss_id]));
        let again = kill_creature(&mut world, player, &args(&[&boss_id]));

        assert_eq!(
            the_scene,
            Err(format!("entity {scene_id} is not a monster or gadget"))
        );
        assert_eq!(no_hp, Err(format!("gadget {chest_id} has no HP to take")));
        let floor = Err(format!("entity {boss_id} stopped at its limbo floor"));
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
        let killed = kill_creature(&mut world, player, &args(&[&shell_id]));

        assert_eq!(killed, Ok(vec![format!("killed entity {shell_id}")]));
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

        assert_eq!((one_group, rest), (1, 2));
        assert!(camp_dead);
        assert!(!alive(&world, other_camp));
        assert!(!alive(&world, spawned));
        assert!(alive(&world, partner));
        assert!(alive(&world, far));
    }

    #[test]
    fn killall_takes_at_most_one_group_id_or_all() {
        let (mut world, player, _) = world();
        let usage = Err("usage: killall [all|group_id] [force]".to_owned());

        assert_eq!(kill_all(&mut world, player, &args(&["camp"])), usage);
        assert_eq!(kill_all(&mut world, player, &args(&["7", "8"])), usage);
        assert_eq!(kill_all(&mut world, player, &args(&["all", "7"])), usage);
        assert_eq!(kill_all(&mut world, player, &args(&["force", "7"])), usage);
        assert_eq!(
            kill_all(&mut world, player, &args(&["force", "force"])),
            usage
        );
        assert_eq!(
            kill_all(&mut world, player, &args(&["7", "8", "force"])),
            usage
        );
    }

    /// `player` stands in `scene`, of `kind`, with a current avatar on the field.
    fn present(world: &mut World, player: Entity, scene: Entity, kind: SceneKind) -> Entity {
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DieRecords>();
        let presence = ScenePresence {
            scene,
            scene_id: open_shen_types::SceneId(3),
            kind,
        };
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

        let killed = kill_all(&mut world, player, &[]);

        assert_eq!(killed, Ok(vec!["killed 2 monsters".to_owned()]));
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

        let all = kill_all(&mut world, player, &args(&["ALL"]));
        let in_dungeon = kill_all(&mut dungeon, guest, &[]);

        assert_eq!(all, Ok(vec!["killed 1 monsters".to_owned()]));
        assert_eq!(in_dungeon, Ok(vec!["killed 2 monsters".to_owned()]));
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

        let plain = kill_all(&mut world, player, &[]);
        let floor = world.get::<FightProps>(boss).unwrap().cur_hp();
        let forced = kill_all(&mut world, player, &args(&["FORCE"]));

        assert_eq!(plain, Ok(vec!["killed 0 monsters".to_owned()]));
        assert_eq!(floor, 1.0);
        assert_eq!(forced, Ok(vec!["killed 1 monsters".to_owned()]));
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

        let pushed = server_buff(&mut world, player, &args(&["ADD", "500301"]));

        let guid = Guid::new(UID, 1);
        assert_eq!(
            pushed,
            Ok(vec![format!("pushed server buff 500301 for avatar {guid}")])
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

        let pushed = server_buff(&mut world, player, &args(&["DEL", "500301"]));

        let guid = Guid::new(UID, 1);
        assert_eq!(
            pushed,
            Ok(vec![format!(
                "pushed the removal of server buff 500301 from avatar {guid}"
            )])
        );
        assert_eq!(server_buff_removals(&mut world), [(guid, 500301)]);
    }

    #[test]
    fn serverbuff_takes_add_or_del_and_one_buff_id() {
        let (mut world, player, scene) = world();
        present(&mut world, player, scene, SceneKind::BigWorld);
        avatar(&mut world, player, scene, 2, Some(1));
        world.resource_mut::<SignalQueue>().clear();
        let usage = Err("usage: serverbuff add|del <buff_id>".to_owned());

        for line in [
            &[][..],
            &["add"],
            &["del"],
            &["remove", "500301"],
            &["add", "buff"],
            &["del", "buff"],
            &["add", "1", "2"],
        ] {
            assert_eq!(server_buff(&mut world, player, &args(line)), usage);
        }
        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn serverbuff_without_a_current_avatar_is_refused() {
        let (mut world, player, scene) = world();
        avatar(&mut world, player, scene, 1, Some(0));

        let refused = server_buff(&mut world, player, &args(&["add", "500301"]));

        assert_eq!(refused, Err("the player has no current avatar".to_owned()));
        assert!(server_buffs(&mut world).is_empty());
    }

    #[test]
    fn killall_outside_a_scene_is_refused() {
        let (mut world, player, _) = world();

        let refused = kill_all(&mut world, player, &[]);

        assert_eq!(refused, Err("the player is in no scene".to_owned()));
    }
}
