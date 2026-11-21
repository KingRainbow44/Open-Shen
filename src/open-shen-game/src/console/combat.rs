//! The custom `killall` and `energy` commands.

use open_shen_ecs::prelude::{Entity, World};
use open_shen_proto::game::PropChangeReason;
use open_shen_types::GroupId;
use open_shen_world_combat::{EnergyGain, HpOutcome, HpReason, add_energy, kill};
use open_shen_world_gadget::{Monster, MonsterKind};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::{current_avatar, on_field};

const KILL_ALL_USAGE: &str = "usage: killall [group_id]";

/// Official GM `GROUP KILL_ALL_MONSTER all|<group_id>`, killed by the current avatar.
pub(super) fn kill_all(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let group = match args {
        [] => None,
        [id] => Some(GroupId(id.parse().map_err(|_| KILL_ALL_USAGE)?)),
        _ => return Err(KILL_ALL_USAGE.to_owned()),
    };
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;

    let killer = current_avatar(world, player);
    let killed = kill_monsters(world, scene, group, killer);
    Ok(vec![format!("killed {killed} monsters")])
}

/// `killall`'s kill, public for the group test; returns how many died.
pub fn kill_monsters(
    world: &mut World,
    scene: Entity,
    group: Option<GroupId>,
    killer: Option<Entity>,
) -> usize {
    let mut monsters = world.query::<(Entity, &Monster, &InScene, Option<&FromGroup>)>();
    let doomed: Vec<Entity> = monsters
        .iter(world)
        .filter(|(_, monster, in_scene, from)| {
            in_scene.scene == scene
                && monster.kind != MonsterKind::Partner
                && group.is_none_or(|group| from.is_some_and(|from| from.group_id == group))
        })
        .map(|(entity, ..)| entity)
        .collect();

    doomed
        .into_iter()
        .filter(|&monster| {
            let outcome = kill(world, monster, HpReason::SubGm, killer);
            matches!(outcome, HpOutcome::Killed { .. })
        })
        .count()
}

/// The fill official GM `ENERGY INFINITE ON` runs, without keeping it full.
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
        // Clamped to the avatar's max energy.
        let fill = EnergyGain::Flat(f32::MAX);
        add_energy(world, avatar, fill, PropChangeReason::GM, &[]);
    }

    Ok(vec![format!("filled the energy of {} avatars", team.len())])
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{
        Outbox, PlayerIndex, PropMap, PropSource, PropSources, SignalQueue, WallClock,
        spawn_object, spawn_player,
    };
    use open_shen_proto::game::MonsterBornType;
    use open_shen_types::{
        ConfigId, EntityCategory, EntityId, FightProp, Guid, LifeState, MonsterId, Uid, UnixMillis,
    };
    use open_shen_world_combat::{DieRecords, FightProps, Life, refresh, set_hp_ratio};
    use open_shen_world_gadget::{Monster, MonsterKind};
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_scene::aoi::{PlayerView, ViewState};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::peer::Peer;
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
    fn energy_takes_no_arguments() {
        let (mut world, player, _) = world();

        let refused = energy(&mut world, player, &args(&["all"]));

        assert_eq!(refused, Err("usage: energy".to_owned()));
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

        let one_group = kill_monsters(&mut world, scene, Some(GroupId(7)), None);
        let camp_dead = !alive(&world, camp);
        let rest = kill_monsters(&mut world, scene, None, None);

        assert_eq!((one_group, rest), (1, 2));
        assert!(camp_dead);
        assert!(!alive(&world, other_camp));
        assert!(!alive(&world, spawned));
        assert!(alive(&world, partner));
        assert!(alive(&world, far));
    }

    #[test]
    fn killall_takes_at_most_one_group_id() {
        let (mut world, player, _) = world();
        let usage = Err("usage: killall [group_id]".to_owned());

        assert_eq!(kill_all(&mut world, player, &args(&["camp"])), usage);
        assert_eq!(kill_all(&mut world, player, &args(&["7", "8"])), usage);
    }

    #[test]
    fn killall_outside_a_scene_is_refused() {
        let (mut world, player, _) = world();

        let refused = kill_all(&mut world, player, &[]);

        assert_eq!(refused, Err("the player is in no scene".to_owned()));
    }
}
