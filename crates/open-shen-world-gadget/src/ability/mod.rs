//! Ability executors for gadgets: server-created gadgets, moving platforms and on-kill gadgets.

pub(crate) mod elem_ball;
pub mod equip_parts;
pub(crate) mod kill_self;
pub(crate) mod reborn;
pub(crate) mod set_down;
pub(crate) mod system_value;

use std::collections::BTreeMap;

use bevy_ecs::bundle::Bundle;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{
    AbilityGadgetInfo, GadgetBornType, SceneEntityInfo, Vector, VisionType, scene_entity_info,
    scene_gadget_info,
};
use open_shen_resources::{
    ActionParams, CampTargetType, ConfigAction, ConfigMixin, CreateGadgetParams, DynamicFloat,
    MixinParams,
};
use open_shen_types::{EntityCategory, EntityId, GadgetId, LifeState, PeerId, Vec3};
use open_shen_world_ability::exec::{eval, owner_killed, try_eval};
use open_shen_world_ability::{
    ExecCtx, ExecError, MixinSlot, ServerGlobalValues, dynamic_value, init_gadget_abilities,
};
use open_shen_world_combat::{CreatureDied, HpOutcome, HpReason, Life, init_gadget_props, kill};
use open_shen_world_scene::aoi::{GroupVisionType, SpawnRoom, room_of};
use open_shen_world_scene::authority::{Authority, AuthorityRule, AuthoritySeed};
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::ids::{InScene, sort_by_entity_id};
use open_shen_world_scene::movement::{valid_pos, valid_rot};
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::client::sight_visibility;
use crate::error::SpawnError;
use crate::gadget::consts::GadgetType;
use crate::gadget::{
    Gadget, GadgetStateComp, StateBeginTime, insert_authority_prefs, leave_dead, now_s,
    vision_level,
};
use crate::platform::{Platform, PlatformOffset};

/// Fills `SceneGadgetInfo.ability_gadget`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityGadget {
    pub camp_id: u32,
    pub camp_target_type: u32,
    pub target_entity_id: EntityId,
}

/// In its owner's (`Gadget::owner`) sub creature set.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubCreature {
    /// It dies with its owner.
    pub alive_by_owner: bool,
}

/// Creates the gadget an ability action names, only when the config says `byServer`.
pub(crate) fn create_gadget(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let params = params(action)?;
    if !params.by_server {
        return Ok(());
    }

    let Some(scene) = world.get::<InScene>(ctx.entity).map(|at| at.scene) else {
        return Ok(());
    };

    let Some((pos, rot, room)) = payload_place(ctx.payload) else {
        debug!("{}: CreateGadget without its payload", ctx.entity);
        return Ok(());
    };

    if !valid_pos(world, scene, pos) || !valid_rot(rot) {
        debug!(
            "{}: CreateGadget at {pos:?} turned {rot:?} refused",
            ctx.entity
        );
        return Ok(());
    }

    let owner = if params.owner_is_target {
        ctx.target
    } else {
        ctx.entity
    };

    let created = Created {
        scene,
        gadget_id: params.gadget_id,
        pos,
        rot,
        born: GadgetBornType::NONE,
        owner: Some(owner),
        seed: owner_peer(world, owner),
        room,
        sight_owner: params.sight_group_with_owner.then_some(owner),
        group_vision: owner_group_vision(world, owner),
    };

    let ability = AbilityGadget {
        camp_id: params.camp_id,
        camp_target_type: camp_code(params.camp_target_type),
        target_entity_id: entity_id(world, ctx.target),
    };

    let sub = SubCreature {
        alive_by_owner: params.life_by_owner_is_alive || params.life_by_owner_v2,
    };

    let values = handed_values(world, ctx, action, &params.start_values);

    if let Err(error) = create(world, created, (ability, sub, values)) {
        debug!("{}: CreateGadget failed: {error}", ctx.entity);
    }

    Ok(())
}

/// What the creator hands its creation, a value nothing holds being left to that one's config.
pub(crate) fn handed_values(
    world: &World,
    ctx: &ExecCtx,
    action: &ConfigAction,
    values: &BTreeMap<String, DynamicFloat>,
) -> ServerGlobalValues {
    let read = |value: &DynamicFloat| match value {
        DynamicFloat::Key(key) => dynamic_value(world, ctx.caster, *key)
            .or_else(|| try_eval(world, ctx, &action.type_name, value)),
        _ => Some(eval(world, ctx, &action.type_name, value)),
    };
    let handed = values
        .iter()
        .filter_map(|(name, value)| Some((name.clone(), read(value)?)));

    ServerGlobalValues::of_names(handed)
}

/// Creates a moving platform at the source: an `Ability` platform with camp info.
pub(crate) fn create_moving_platform(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let params = params(action)?;
    let (Some(scene), Some(at)) = (
        world.get::<InScene>(ctx.entity).map(|at| at.scene),
        world.get::<Transform>(ctx.entity).copied(),
    ) else {
        return Ok(());
    };

    let owner = if params.owner_is_target {
        ctx.target
    } else {
        ctx.entity
    };

    let created = Created {
        scene,
        gadget_id: params.gadget_id,
        pos: at.pos,
        rot: at.rot,
        born: GadgetBornType::NONE,
        owner: Some(owner),
        seed: owner_peer(world, owner),
        room: 0,
        sight_owner: params.sight_group_with_owner.then_some(owner),
        group_vision: owner_group_vision(world, owner),
    };

    let ability = AbilityGadget {
        camp_id: params.camp_id,
        camp_target_type: camp_code(params.camp_target_type),
        target_entity_id: entity_id(world, ctx.target),
    };

    let offset = PlatformOffset {
        pos: at.pos,
        rot: params.enable_rotation_offset.then_some(at.rot),
    };

    let sub = SubCreature {
        alive_by_owner: params.life_by_owner_is_alive || params.life_by_owner_v2,
    };

    let platform = Platform::ability(at.pos, at.rot);
    if let Err(error) = create(world, created, (ability, platform, offset, sub)) {
        debug!("{}: CreateMovingPlatform failed: {error}", ctx.entity);
    }

    Ok(())
}

/// Kills the target's sub creatures.
pub(crate) fn kill_server_gadget(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::KillServerGadget(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let doomed = sub_creatures(world, ctx.target, |gadget, _| {
        gadget.gadget_id == params.gadget_id
    });

    for gadget in doomed {
        kill_or_leave(world, gadget, HpReason::SubAbility);
    }

    Ok(())
}

/// Creates the on-kill gadget, without 7.2's `lifeByOwnerIsAlive`.
pub(crate) fn create_on_kill(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
    _: &CreatureDied,
) -> Result<(), ExecError> {
    let MixinParams::CreateGadgetOnKill(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let actor = ctx.entity;
    let (Some(scene), Some(at)) = (
        world.get::<InScene>(actor).map(|at| at.scene),
        world.get::<Transform>(actor).copied(),
    ) else {
        return Ok(());
    };

    let ids = if params.random_create && !params.gadget_ids.is_empty() {
        let roll = world.resource_mut::<WorldRng>().next_u32() as usize;
        vec![params.gadget_ids[roll % params.gadget_ids.len()]]
    } else {
        params.gadget_ids.clone()
    };

    let ability = AbilityGadget {
        camp_id: params.camp_id,
        camp_target_type: camp_code(params.camp_target_type),
        target_entity_id: entity_id(world, actor),
    };

    let room = room_of(world, actor);
    for gadget_id in ids {
        let created = Created {
            scene,
            gadget_id,
            pos: at.pos,
            rot: at.rot,
            born: GadgetBornType::NONE,
            owner: Some(actor),
            seed: None,
            room,
            sight_owner: None,
            group_vision: None,
        };
        if let Err(error) = create(world, created, ability) {
            debug!("{actor}: on-kill gadget failed: {error}");
        }
    }

    Ok(())
}

/// The sub creature kill and the kill mixin, before the actor leaves.
pub(crate) fn on_creature_died(world: &mut World, died: &CreatureDied) {
    kill_companions(world, died.entity);
    owner_killed(world, died);
}

/// Kills the gadgets that live only as long as `owner` does.
pub(crate) fn kill_companions(world: &mut World, owner: Entity) {
    let doomed = sub_creatures(world, owner, |_, sub| sub.alive_by_owner);
    for gadget in doomed {
        kill_or_leave(world, gadget, HpReason::SubSummon);
    }
}

/// The owner's sub creatures leave with it.
pub(crate) fn leaving_with_owner(world: &World, owner: Entity) -> Vec<Entity> {
    let Some(mut query) = world.try_query::<(Entity, &Gadget, &SubCreature)>() else {
        return Vec::new();
    };

    // A dying one leaves through its own death, which runs before the owner's leave.
    let dying = |gadget: Entity| {
        world
            .get::<Life>(gadget)
            .is_some_and(|life| life.state != LifeState::Alive)
    };

    let mut leaving: Vec<Entity> = query
        .iter(world)
        .filter(|(_, gadget, sub)| gadget.owner == Some(owner) && sub.alive_by_owner)
        .map(|(entity, _, _)| entity)
        .filter(|entity| !dying(*entity))
        .collect();
    sort_by_entity_id(world, &mut leaving);

    leaving
}

/// A metre ahead of the player's current avatar.
pub fn spawn_at_avatar(
    world: &mut World,
    player: Entity,
    gadget_id: GadgetId,
) -> Result<Entity, SpawnError> {
    let not_in_scene = || SpawnError::Scene(SceneError::NotInScene(player));
    let avatar = current_avatar(world, player).ok_or_else(not_in_scene)?;
    let (Some(scene), Some(at)) = (
        world.get::<InScene>(avatar).map(|at| at.scene),
        world.get::<Transform>(avatar).copied(),
    ) else {
        return Err(not_in_scene());
    };

    let created = Created {
        scene,
        gadget_id,
        pos: at.pos + forward(at.rot),
        rot: at.rot,
        born: GadgetBornType::GROUND,
        owner: None,
        seed: None,
        room: 0,
        sight_owner: None,
        group_vision: None,
    };

    create(world, created, ())
}

pub(crate) const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };

/// The parts every ability-made gadget shares, at level 1.
struct Created {
    scene: Entity,
    gadget_id: GadgetId,
    pos: Vec3,
    rot: Vec3,
    born: GadgetBornType,
    owner: Option<Entity>,
    /// The first holder only, so it moves on when that peer leaves.
    seed: Option<PeerId>,
    room: u32,
    /// The owner whose sight group the gadget joins.
    sight_owner: Option<Entity>,
    group_vision: Option<GroupVisionType>,
}

/// Creates the gadget, then enters the scene with `VISION_MEET`.
fn create(world: &mut World, created: Created, extra: impl Bundle) -> Result<Entity, SpawnError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .gadget()
        .gadgets
        .get(created.gadget_id)
        .ok_or(SpawnError::UnknownGadget(created.gadget_id))?;

    let gadget = Gadget {
        gadget_id: created.gadget_id,
        kind: GadgetType::from_name(&row.gadget_type),
        born: created.born,
        owner: created.owner,
        mark_flag: 0,
        interact_id: None,
    };

    let begin = StateBeginTime(now_s(world));
    let room = SpawnRoom(created.room);
    let entity = world
        .spawn((gadget, GadgetStateComp(0), begin, room, extra))
        .id();
    if let Some(vision) = created.group_vision {
        world.entity_mut(entity).insert(vision);
    }

    if let Some(peer) = created.seed {
        world.entity_mut(entity).insert(AuthoritySeed(peer));
    }

    init_gadget_props(world, entity, row, 1, created.owner);
    init_gadget_abilities(world, entity, created.gadget_id);
    if let Some(config) = data.ability().gadgets.get(&row.json_name) {
        insert_authority_prefs(world, entity, &config.common);
    }

    let spec = SpawnSpec {
        scene: created.scene,
        category: EntityCategory::Gadget,
        transform: Transform { pos: created.pos, rot: created.rot },
        visibility: sight_visibility(
            world,
            created.sight_owner,
            vision_level(world, &row.vision_level),
        ),
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };

    if let Err(error) = spawn_entities(world, vec![(Some(entity), spec)], MEET) {
        world.despawn(entity);
        return Err(error.into());
    }

    Ok(entity)
}

/// Reads the owner's group vision, to copy before the created entity enters.
pub(crate) fn owner_group_vision(world: &World, owner: Entity) -> Option<GroupVisionType> {
    world.get::<GroupVisionType>(owner).copied()
}

/// The owner's authority peer, an avatar's own peer.
fn owner_peer(world: &World, owner: Entity) -> Option<PeerId> {
    world.get::<Authority>(owner).map(|authority| authority.0)
}

fn sub_creatures(
    world: &mut World,
    owner: Entity,
    wanted: impl Fn(&Gadget, &SubCreature) -> bool,
) -> Vec<Entity> {
    let mut query = world.query::<(Entity, &Gadget, &SubCreature)>();
    let mut found: Vec<Entity> = query
        .iter(world)
        .filter(|(_, gadget, sub)| gadget.owner == Some(owner) && wanted(gadget, sub))
        .map(|(entity, _, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut found);

    found
}

/// A gadget without HP leaves with `VISION_DIE` instead.
fn kill_or_leave(world: &mut World, gadget: Entity, reason: HpReason) {
    let Some(life) = world.get::<Life>(gadget) else {
        leave_dead(world, gadget);
        return;
    };

    if life.state != LifeState::Alive {
        return;
    }

    if !matches!(kill(world, gadget, reason, None), HpOutcome::Killed { .. }) {
        leave_dead(world, gadget);
    }
}

fn entity_id(world: &World, entity: Entity) -> EntityId {
    world
        .get::<InScene>(entity)
        .map_or(EntityId::from_raw(0), |at| at.id)
}

/// The declaration order of the target types.
fn camp_code(camp: CampTargetType) -> u32 {
    camp as u32
}

/// Turns a rotation into a forward vector in Unity's `y * x * z` order.
fn forward(rot: Vec3) -> Vec3 {
    let (sin_x, cos_x) = rot.x.to_radians().sin_cos();
    let (sin_y, cos_y) = rot.y.to_radians().sin_cos();

    Vec3::new(cos_x * sin_y, -sin_x, cos_x * cos_y)
}

/// Runs after the gadget's own info: the ability content.
pub(crate) fn ability_gadget_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(ability) = world.get::<AbilityGadget>(entity) else {
        return;
    };

    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };

    let content = AbilityGadgetInfo {
        camp_id: ability.camp_id,
        camp_target_type: ability.camp_target_type,
        target_entity_id: ability.target_entity_id.raw(),
        ..AbilityGadgetInfo::default()
    };

    gadget.content = Some(scene_gadget_info::Content::AbilityGadget(content));
}

fn vec3(vector: Option<&Vector>) -> Vec3 {
    vector.map_or(Vec3::ZERO, |vector| Vec3::new(vector.x, vector.y, vector.z))
}

fn params(action: &ConfigAction) -> Result<&CreateGadgetParams, ExecError> {
    match &action.params {
        ActionParams::CreateGadget(params) => Ok(params),
        _ => Err(ExecError::Invalid(action.type_name.clone())),
    }
}

/// The position, rotation and room the client put in the action.
fn payload_place(payload: &AbilityData) -> Option<(Vec3, Vec3, u32)> {
    let AbilityData::AbilityActionCreateGadget(created) = payload else {
        return None;
    };
    let (pos, rot) = (vec3(created.pos.as_ref()), vec3(created.rot.as_ref()));

    Some((pos, rot, created.room_id))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        AbilityActionCreateGadget, AbilityGadgetInfo, EntityAuthorityChangeNotify,
        LifeStateChangeNotify, MathQuaternion, MovingPlatformType, SceneEntityAppearNotify,
        SceneEntityDisappearNotify, VisionType, scene_entity_info, scene_gadget_info,
    };
    use open_shen_resources::{
        AbilityConfigs, AbilityTables, ActionKind, ActionTarget, CampTargetType, ConfigAbility,
        ConfigCommon, ConfigEntity, ConfigGlobalValue, ConfigTypeName, CreateGadgetOnKillParams,
        KillSelfParams, KillServerGadgetParams, LocalId, MixinKind, MixinParams, Site, key_hash,
    };
    use open_shen_types::{AbilityHash, AvatarId, Vec3};
    use open_shen_world_ability::{
        DEFAULT_OVERRIDE, InstancedAbilityId, Origin, add_ability, set_server_global_value,
    };
    use open_shen_world_combat::{FightProps, HpReason, kill};
    use open_shen_world_group::spawn::RemoveMode;
    use open_shen_world_scene::aoi::{SceneSight, Visibility};
    use open_shen_world_scene::authority::{Authority, AuthorityPrefs};
    use open_shen_world_scene::enter::leave_world;
    use open_shen_world_scene::entity::{Transform, despawn_entities};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::peer::peer_of;

    use super::*;
    use crate::ability::kill_self::{kill_now, kill_self};
    use crate::gadget::{Gadget, remove_member};
    use crate::platform::{Platform, PlatformKind, platform_info, quaternion};
    use crate::testing::{CRATE, GUEST, HILI, Harness, OWNER, PLAIN, pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const AHEAD: Vec3 = Vec3::new(153.0, 1.0, 151.0);
    const ON_KILL: AbilityHash = AbilityHash::of("Test_OnKill");

    fn camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, rot = {{ x = 0, y = 90, z = 0 }}, \
               level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    struct Fixture {
        harness: Harness,
        avatar: Entity,
        monster: Entity,
    }

    fn fixture() -> Fixture {
        let mut data = pack();
        data.set_ability(on_kill_tables(vec![PLAIN], false));

        fixture_with(data)
    }

    fn fixture_with(data: open_shen_resources::ResourcePack) -> Fixture {
        let source = camp();
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.give_hp(monster, 100.0);
        harness.sent::<SceneEntityAppearNotify>();

        Fixture { harness, avatar, monster }
    }

    fn on_kill_tables(gadget_ids: Vec<GadgetId>, random_create: bool) -> AbilityTables {
        let params = CreateGadgetOnKillParams {
            gadget_ids,
            camp_id: 4,
            camp_target_type: CampTargetType::Enemy,
            random_create,
        };
        let mixin = Site::Mixin(ConfigMixin {
            kind: MixinKind::ServerCreateGadgetOnKill,
            type_name: ConfigTypeName("ServerCreateGadgetOnKillMixin".into()),
            predicates: Vec::new(),
            params: MixinParams::CreateGadgetOnKill(params),
        });
        let site = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
        let config = ConfigAbility {
            name: "Test_OnKill".to_owned(),
            hash: ON_KILL,
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: [(site, mixin)].into_iter().collect(),
        };

        AbilityTables {
            configs: AbilityConfigs::from_configs("test", [config]).unwrap(),
            ..AbilityTables::default()
        }
    }

    fn create(gadget_id: GadgetId, edit: impl FnOnce(&mut CreateGadgetParams)) -> ConfigAction {
        let mut params = CreateGadgetParams {
            gadget_id,
            camp_id: 7,
            camp_target_type: CampTargetType::AllExceptSelf,
            by_server: true,
            ..CreateGadgetParams::default()
        };
        edit(&mut params);

        ConfigAction {
            kind: ActionKind::CreateGadget,
            type_name: ConfigTypeName("CreateGadget".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::CreateGadget(Box::new(params)),
        }
    }

    fn vector(at: Vec3) -> Vector {
        Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }
    }

    fn payload(pos: Vec3, rot: Vec3) -> AbilityData {
        AbilityData::AbilityActionCreateGadget(AbilityActionCreateGadget {
            pos: Some(vector(pos)),
            rot: Some(vector(rot)),
            ..AbilityActionCreateGadget::default()
        })
    }

    impl Fixture {
        fn run(
            &mut self,
            run: fn(&mut World, &ExecCtx, &ConfigAction) -> Result<(), ExecError>,
            (source, target): (Entity, Entity),
            action: &ConfigAction,
            payload: &AbilityData,
        ) {
            let ctx = ExecCtx {
                entity: source,
                caster: source,
                target,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload,
                sender: None,
            };
            run(&mut self.harness.world, &ctx, action).unwrap();
            self.harness.settle();
        }

        fn id(&self, entity: Entity) -> EntityId {
            self.harness.entity_id(entity)
        }

        /// Every gadget this suite created, with its `Gadget` row.
        fn created(&mut self) -> Vec<(Entity, Gadget)> {
            let world = &mut self.harness.world;
            let mut query = world.query::<(Entity, &Gadget, &InScene)>();

            query
                .iter(world)
                .map(|(entity, gadget, _)| (entity, gadget.clone()))
                .collect()
        }

        fn appeared(&mut self) -> Vec<SceneEntityAppearNotify> {
            let sent = self.harness.sent::<SceneEntityAppearNotify>();
            sent.into_iter().map(|(_, appear)| appear).collect()
        }
    }

    fn gadget_info(appear: &SceneEntityAppearNotify) -> open_shen_proto::game::SceneGadgetInfo {
        match &appear.entity_list[0].entity {
            Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn create_gadget_spawns_the_configured_gadget_at_the_target() {
        let mut fixture = fixture();
        let (avatar, monster) = (fixture.avatar, fixture.monster);
        let rot = Vec3::new(0.0, 45.0, 0.0);

        let action = create(PLAIN, |_| {});
        fixture.run(
            create_gadget,
            (avatar, monster),
            &action,
            &payload(AHEAD, rot),
        );

        let created = fixture.created();
        assert_eq!(created.len(), 1);
        let (entity, gadget) = created[0].clone();
        assert_eq!(gadget.gadget_id, PLAIN);
        assert_eq!(gadget.owner, Some(avatar));
        let at = fixture.harness.world.get::<Transform>(entity).unwrap();
        assert_eq!((at.pos, at.rot), (AHEAD, rot));
        let appeared = fixture.appeared();
        assert_eq!(appeared.len(), 1);
        assert_eq!(appeared[0].appear_type, VisionType::MEET);
        let info = gadget_info(&appeared[0]);
        assert_eq!(info.owner_entity_id, fixture.id(avatar).raw());
        let ability = AbilityGadgetInfo {
            camp_id: 7,
            camp_target_type: 6,
            target_entity_id: fixture.id(monster).raw(),
            ..AbilityGadgetInfo::default()
        };

        assert_eq!(
            info.content,
            Some(scene_gadget_info::Content::AbilityGadget(ability))
        );
    }

    #[test]
    fn create_gadget_not_run_by_server_spawns_nothing() {
        let mut fixture = fixture();
        let avatar = fixture.avatar;

        let action = create(PLAIN, |params| params.by_server = false);
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );

        assert!(fixture.created().is_empty());
    }

    #[test]
    fn create_gadget_owned_by_its_target_names_the_target_as_owner() {
        let mut fixture = fixture();
        let (avatar, monster) = (fixture.avatar, fixture.monster);

        let action = create(PLAIN, |params| params.owner_is_target = true);
        fixture.run(
            create_gadget,
            (avatar, monster),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );

        let created = fixture.created();
        assert_eq!(created[0].1.owner, Some(monster));
    }

    #[test]
    fn create_gadget_takes_its_configs_authority_flags() {
        let mut ability = on_kill_tables(vec![PLAIN], false);
        let common = ConfigCommon {
            is_refresh_auth_when_auth_out_sight: true,
            ..ConfigCommon::default()
        };

        let config = ConfigEntity { common, ..ConfigEntity::default() };
        ability.gadgets.insert("Crate".to_owned(), config);
        let mut data = pack();
        data.set_ability(ability);
        let mut fixture = fixture_with(data);
        let avatar = fixture.avatar;

        let action = create(CRATE, |_| {});
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );

        let created = fixture.created();
        let prefs = fixture.harness.world.get::<AuthorityPrefs>(created[0].0);
        let closest = AuthorityPrefs { to_scene_owner: false, closest: true };
        assert_eq!(prefs, Some(&closest));
    }

    #[test]
    fn create_gadget_hands_its_values_over_the_configs_and_skips_what_nothing_holds() {
        let mut ability = on_kill_tables(vec![PLAIN], false);
        let start = ["SGV_Door", "SGV_Size", "SGV_Left"].map(|name| (name.to_owned(), 1.0));
        let global_value = ConfigGlobalValue { init_server_global_values: start.into() };
        let config = ConfigEntity { global_value, ..ConfigEntity::default() };
        ability.gadgets.insert("Crate".to_owned(), config);
        let mut data = pack();
        data.set_ability(ability);
        let mut fixture = fixture_with(data);
        let avatar = fixture.avatar;
        set_server_global_value(&mut fixture.harness.world, avatar, "SGV_Own_Size", 3.0);

        let action = create(CRATE, |params| {
            params.start_values = [
                ("SGV_Door".to_owned(), DynamicFloat::Const(31.0)),
                (
                    "SGV_Size".to_owned(),
                    DynamicFloat::Key(key_hash("SGV_Own_Size")),
                ),
                (
                    "SGV_Left".to_owned(),
                    DynamicFloat::Key(key_hash("SGV_Nowhere")),
                ),
            ]
            .into();
        });
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );

        let gadget = fixture.created()[0].0;
        let values = fixture
            .harness
            .world
            .get::<ServerGlobalValues>(gadget)
            .unwrap();
        let held = ["SGV_Door", "SGV_Size", "SGV_Left"].map(|name| values.get(key_hash(name)));
        assert_eq!(held, [Some(31.0), Some(3.0), Some(1.0)]);
    }

    #[test]
    fn create_gadget_at_an_invalid_position_spawns_nothing() {
        let mut fixture = fixture();
        let avatar = fixture.avatar;
        let action = create(PLAIN, |_| {});

        let outside = Vec3::new(-5000.0, 0.0, 0.0);
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(outside, Vec3::ZERO),
        );
        let turned = Vec3::new(400.0, 0.0, 0.0);
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(AHEAD, turned),
        );
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &AbilityData::default(),
        );
        let unknown = create(GadgetId(1), |_| {});
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &unknown,
            &payload(AHEAD, Vec3::ZERO),
        );

        assert!(fixture.created().is_empty());
    }

    #[test]
    fn a_created_gadget_takes_its_owners_authority() {
        let mut fixture = fixture();
        let avatar = fixture.avatar;

        let action = create(PLAIN, |_| {});
        fixture.run(
            create_gadget,
            (avatar, avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );

        let gadget = fixture.created()[0].0;
        let world = &fixture.harness.world;
        assert_eq!(
            world.get::<Authority>(gadget),
            world.get::<Authority>(avatar)
        );
        assert!(world.get::<Authority>(gadget).is_some());
    }

    #[test]
    fn a_guest_created_gadget_appears_held_by_the_guest_unannounced() {
        let mut fixture = fixture();
        fixture.harness.add_guest();
        let scene = fixture.harness.big_world();
        let farther = Vec3::new(140.0, 0.0, 150.0);
        let guest_avatar = fixture.harness.enter(GUEST, scene, farther);
        let guest_peer = peer_of(&fixture.harness.world, GUEST).unwrap();
        fixture.appeared();

        let action = create(PLAIN, |_| {});
        fixture.run(
            create_gadget,
            (guest_avatar, guest_avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );
        fixture.harness.tick();

        let shown: Vec<u32> = fixture
            .appeared()
            .iter()
            .map(|appear| gadget_info(appear).authority_peer_id)
            .collect();
        assert_eq!(shown, [guest_peer.0, guest_peer.0]);
        let changes = fixture.harness.sent::<EntityAuthorityChangeNotify>();
        assert!(changes.is_empty());
    }

    #[test]
    fn a_guest_created_gadget_moves_to_another_peer_when_the_guest_leaves() {
        let mut fixture = fixture();
        fixture.harness.add_guest();
        let scene = fixture.harness.big_world();
        let farther = Vec3::new(140.0, 0.0, 150.0);
        let guest_avatar = fixture.harness.enter(GUEST, scene, farther);
        let guest_peer = peer_of(&fixture.harness.world, GUEST).unwrap();
        let host_peer = peer_of(&fixture.harness.world, OWNER).unwrap();

        let action = create(PLAIN, |_| {});
        fixture.run(
            create_gadget,
            (guest_avatar, guest_avatar),
            &action,
            &payload(AHEAD, Vec3::ZERO),
        );
        let gadget = fixture.created()[0].0;
        fixture.harness.tick();
        let held = fixture.harness.world.get::<Authority>(gadget).copied();
        assert_eq!(held, Some(Authority(guest_peer)));

        let guest = fixture.harness.player(GUEST);
        let world = &mut fixture.harness.world;
        let real_avatar = Avatar { avatar_id: AvatarId(10000007) };
        world.entity_mut(guest_avatar).insert(real_avatar);
        leave_world(world, guest);
        fixture.harness.tick();

        let held = fixture.harness.world.get::<Authority>(gadget).copied();
        assert_eq!(held, Some(Authority(host_peer)));
    }

    #[test]
    fn a_created_gadget_alive_by_its_owner_dies_with_it() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let alive_by_owner = create(CRATE, |params| params.life_by_owner_is_alive = true);
        let independent = create(PLAIN, |_| {});
        let at = payload(AHEAD, Vec3::ZERO);
        fixture.run(create_gadget, (monster, monster), &alive_by_owner, &at);
        fixture.run(create_gadget, (monster, monster), &independent, &at);
        let created = fixture.created();
        let doomed = created
            .iter()
            .find(|(_, gadget)| gadget.gadget_id == CRATE)
            .unwrap();
        let crate_id = fixture.id(doomed.0);
        fixture.harness.sent::<SceneEntityDisappearNotify>();

        kill(
            &mut fixture.harness.world,
            monster,
            HpReason::SubAbility,
            None,
        );
        fixture.harness.settle();

        let left: Vec<GadgetId> = fixture.created().iter().map(|(_, g)| g.gadget_id).collect();
        assert_eq!(left, [PLAIN]);
        let gone = fixture.harness.sent::<SceneEntityDisappearNotify>();
        assert!(gone.iter().any(|(_, disappear)| {
            disappear.entity_list == [crate_id.raw()] && disappear.disappear_type == VisionType::DIE
        }));
    }

    #[test]
    fn a_created_gadget_alive_by_its_owner_leaves_the_scene_with_it() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let alive_by_owner = create(CRATE, |params| params.life_by_owner_v2 = true);
        let independent = create(PLAIN, |_| {});
        let at = payload(AHEAD, Vec3::ZERO);
        fixture.run(create_gadget, (monster, monster), &alive_by_owner, &at);
        fixture.run(create_gadget, (monster, monster), &independent, &at);
        let created = fixture.created();
        let companion = created.iter().find(|(_, gadget)| gadget.gadget_id == CRATE);
        let ids = [monster, companion.unwrap().0].map(|entity| fixture.id(entity).raw());
        fixture.harness.sent::<SceneEntityDisappearNotify>();

        let miss = VisionContext { kind: VisionType::MISS, param: 0 };
        despawn_entities(&mut fixture.harness.world, &[monster], miss);
        fixture.harness.settle();

        let left: Vec<GadgetId> = fixture.created().iter().map(|(_, g)| g.gadget_id).collect();
        assert_eq!(left, [PLAIN]);
        let gone = fixture.harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, ids);
        assert_eq!(gone[0].1.disappear_type, VisionType::MISS);
    }

    #[test]
    fn a_created_gadget_with_its_owners_props_dies_before_it_leaves_on_kill_self() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let (plain, at) = (create(PLAIN, |_| {}), payload(AHEAD, Vec3::ZERO));
        fixture.run(create_gadget, (monster, monster), &plain, &at);

        let (gadget, _) = fixture.created()[0].clone();
        let world = &fixture.harness.world;
        assert_eq!(world.get::<FightProps>(gadget).unwrap().max_hp(), 100.0);
        assert_eq!(world.get::<Life>(gadget), Some(&Life::ALIVE));
        fixture.harness.sent_kinds();

        let action = ConfigAction {
            kind: ActionKind::KillSelf,
            type_name: ConfigTypeName("KillSelf".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::KillSelf(KillSelfParams::default()),
        };

        let none = AbilityData::default();
        fixture.run(kill_self, (monster, gadget), &action, &none);

        assert!(fixture.created().is_empty());
        let kinds = fixture.harness.sent_kinds();
        let position = |kind: MessageKind| kinds.iter().position(|sent| *sent == kind);
        let died = position(MessageKind::LifeStateChangeNotify);
        let left = position(MessageKind::SceneEntityDisappearNotify);
        assert!(died.is_some() && died < left, "{kinds:?}");
    }

    #[test]
    fn create_moving_platform_spawns_an_ability_platform_at_the_source() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let mut action = create(PLAIN, |params| params.by_server = false);
        action.kind = ActionKind::CreateMovingPlatform;
        let mut turned = create(PLAIN, |params| params.enable_rotation_offset = true);
        turned.kind = ActionKind::CreateMovingPlatform;

        let none = AbilityData::default();
        fixture.run(create_moving_platform, (monster, monster), &action, &none);
        fixture.run(create_moving_platform, (monster, monster), &turned, &none);

        let created = fixture.created();
        assert_eq!(created.len(), 2);
        let appeared = fixture.appeared();
        assert_eq!(appeared.len(), 2);
        let ability = AbilityGadgetInfo {
            camp_id: 7,
            camp_target_type: 6,
            target_entity_id: fixture.id(monster).raw(),
            ..AbilityGadgetInfo::default()
        };

        for appear in &appeared {
            let info = gadget_info(appear);
            let content = Some(scene_gadget_info::Content::AbilityGadget(ability.clone()));
            assert_eq!(info.content, content);
            assert!(info.platform.is_some());
        }

        let world = &fixture.harness.world;
        let rot = Vec3::new(0.0, 90.0, 0.0);
        let identity = MathQuaternion { w: 1.0, ..MathQuaternion::default() };
        for ((entity, gadget), rot_offset) in created.iter().zip([identity, quaternion(rot)]) {
            assert_eq!(gadget.owner, Some(monster));
            let at = world.get::<Transform>(*entity).unwrap();
            assert_eq!((at.pos, at.rot), (AT, rot));
            let platform = world.get::<Platform>(*entity).unwrap();
            assert_eq!(platform.kind, PlatformKind::Ability);
            let info = platform_info(world, *entity).unwrap();
            assert_eq!(info.moving_platform_type, MovingPlatformType::ABILITY);
            assert!(!info.is_active && !info.is_started);
            assert_eq!(info.pos_offset, Some(vector(AT)));
            assert_eq!(info.rot_offset, Some(rot_offset));
        }
    }

    #[test]
    fn create_gadget_with_its_owners_sight_group_is_seen_exactly_with_the_owner() {
        let mut fixture = fixture();
        let (avatar, monster) = (fixture.avatar, fixture.monster);
        let grouped = create(PLAIN, |params| {
            params.sight_group_with_owner = true;
            params.owner_is_target = true;
        });

        fixture.run(
            create_gadget,
            (avatar, monster),
            &grouped,
            &payload(AHEAD, Vec3::ZERO),
        );

        let (gadget, _) = fixture.created()[0].clone();
        assert_eq!(
            fixture.harness.world.get::<Visibility>(gadget),
            Some(&Visibility::WithOwner(monster))
        );
    }

    #[test]
    fn a_moving_platform_with_its_owners_sight_group_is_seen_exactly_with_the_owner() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let mut grouped = create(PLAIN, |params| params.sight_group_with_owner = true);
        grouped.kind = ActionKind::CreateMovingPlatform;
        let mut ranged = create(CRATE, |_| {});
        ranged.kind = ActionKind::CreateMovingPlatform;

        let none = AbilityData::default();
        fixture.run(create_moving_platform, (monster, monster), &grouped, &none);
        fixture.run(create_moving_platform, (monster, monster), &ranged, &none);

        let created = fixture.created();
        assert_eq!(created.len(), 2);
        let world = &fixture.harness.world;
        for (entity, gadget) in created {
            let seen = world.get::<Visibility>(entity);
            if gadget.gadget_id == PLAIN {
                assert_eq!(seen, Some(&Visibility::WithOwner(monster)));
            } else {
                assert!(matches!(seen, Some(Visibility::Range(_))), "{seen:?}");
            }
        }
    }

    #[test]
    fn created_gadgets_and_moving_platforms_take_their_owners_group_vision_type() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let world = &mut fixture.harness.world;
        world.entity_mut(monster).insert(GroupVisionType(9));
        let mut platform = create(CRATE, |_| {});
        platform.kind = ActionKind::CreateMovingPlatform;

        let at = payload(AHEAD, Vec3::ZERO);
        fixture.run(
            create_gadget,
            (monster, monster),
            &create(PLAIN, |_| {}),
            &at,
        );
        let none = AbilityData::default();
        fixture.run(create_moving_platform, (monster, monster), &platform, &none);

        let created = fixture.created();
        assert_eq!(created.len(), 2);
        let scene = fixture.harness.big_world();
        let sight = fixture.harness.world.get::<SceneSight>(scene).unwrap();
        for (entity, gadget) in created {
            let vision_type = sight.group_vision_type(entity);
            assert_eq!(vision_type, 9, "{:?}", gadget.gadget_id);
        }
    }

    #[test]
    fn kill_server_gadget_kills_only_the_targets_created_gadgets_of_that_id() {
        let mut fixture = fixture();
        let (avatar, monster) = (fixture.avatar, fixture.monster);
        let at = payload(AHEAD, Vec3::ZERO);
        fixture.run(
            create_gadget,
            (monster, monster),
            &create(PLAIN, |_| {}),
            &at,
        );
        fixture.run(
            create_gadget,
            (monster, monster),
            &create(CRATE, |_| {}),
            &at,
        );
        fixture.run(create_gadget, (avatar, avatar), &create(PLAIN, |_| {}), &at);

        let kill_plain = ConfigAction {
            kind: ActionKind::KillServerGadget,
            type_name: ConfigTypeName("KillServerGadget".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::KillServerGadget(KillServerGadgetParams { gadget_id: PLAIN }),
        };

        let none = AbilityData::default();
        fixture.run(kill_server_gadget, (avatar, monster), &kill_plain, &none);

        let mut left: Vec<(GadgetId, Option<Entity>)> = fixture
            .created()
            .iter()
            .map(|(_, gadget)| (gadget.gadget_id, gadget.owner))
            .collect();
        left.sort_by_key(|(id, _)| id.0);
        assert_eq!(left, [(PLAIN, Some(avatar)), (CRATE, Some(monster))]);
    }

    #[test]
    fn a_created_gadget_without_hp_is_shown_dead_before_it_leaves() {
        let strips: [fn(&mut World, Entity); 2] = [
            |world, gadget| {
                world.entity_mut(gadget).remove::<(Life, FightProps)>();
            },
            // Still alive, but its kill is refused.
            |world, gadget| {
                world.entity_mut(gadget).remove::<FightProps>();
            },
        ];

        for strip in strips {
            let mut fixture = fixture();
            let monster = fixture.monster;
            let (action, at) = (create(CRATE, |_| {}), payload(AHEAD, Vec3::ZERO));
            fixture.run(create_gadget, (monster, monster), &action, &at);
            let gadget = fixture.created()[0].0;
            let id = fixture.id(gadget);
            let world = &mut fixture.harness.world;
            assert_eq!(world.get::<Life>(gadget), Some(&Life::ALIVE));
            strip(world, gadget);

            kill_or_leave(world, gadget, HpReason::SubAbility);

            fixture.harness.assert_died_then_left(id);
        }
    }

    #[test]
    fn what_lives_by_a_gadget_without_hp_is_shown_dead_with_it() {
        let deaths: [fn(&mut World, Entity); 2] = [
            |world, owner| kill_now(world, owner, &KillSelfParams::default()),
            |world, owner| remove_member(world, owner, RemoveMode::KillIfAlive),
        ];

        for (death, companion) in deaths
            .into_iter()
            .flat_map(|death| [(death, PLAIN), (death, CRATE)])
        {
            let mut fixture = fixture();
            let (monster, at) = (fixture.monster, payload(AHEAD, Vec3::ZERO));
            let created_first = create(PLAIN, |_| {});
            fixture.run(create_gadget, (monster, monster), &created_first, &at);
            let owner = fixture.created()[0].0;
            let world = &mut fixture.harness.world;
            world.entity_mut(owner).remove::<(Life, FightProps)>();

            let alive_by_owner = create(companion, |params| params.life_by_owner_is_alive = true);
            fixture.run(create_gadget, (owner, owner), &alive_by_owner, &at);
            let ids: BTreeSet<u32> = fixture
                .created()
                .iter()
                .map(|(gadget, _)| fixture.id(*gadget).raw())
                .collect();
            assert_eq!(ids.len(), 2);

            death(&mut fixture.harness.world, owner);
            fixture.harness.settle();

            let told = fixture.harness.sent::<LifeStateChangeNotify>();
            assert_eq!(told.len(), 2);
            let dead: BTreeSet<u32> = told.iter().map(|(_, told)| told.entity_id).collect();
            assert_eq!(dead, ids);
            assert!(fixture.created().is_empty());
        }
    }

    #[test]
    fn a_dying_creature_creates_its_on_kill_gadgets_where_it_died() {
        let mut fixture = fixture();
        let monster = fixture.monster;
        let monster_id = fixture.id(monster);
        let world = &mut fixture.harness.world;
        add_ability(world, monster, ON_KILL, DEFAULT_OVERRIDE, Origin::Config).unwrap();

        kill(world, monster, HpReason::SubAbility, None);
        fixture.harness.settle();

        let created = fixture.created();
        assert_eq!(created.len(), 1);
        let (entity, gadget) = created[0].clone();
        assert_eq!(gadget.gadget_id, PLAIN);
        let world = &fixture.harness.world;
        let at = world.get::<Transform>(entity).unwrap();
        assert_eq!((at.pos, at.rot), (AT, Vec3::new(0.0, 90.0, 0.0)));
        let ability = AbilityGadget {
            camp_id: 4,
            camp_target_type: 2,
            target_entity_id: monster_id,
        };

        assert_eq!(world.get::<AbilityGadget>(entity), Some(&ability));
        assert!(world.get::<SubCreature>(entity).is_none());
        let appeared = fixture.appeared();
        let gadget_appear = appeared
            .iter()
            .find(|appear| appear.entity_list[0].entity_id == fixture.id(entity).raw())
            .expect("the on-kill gadget appears");
        assert_eq!(gadget_appear.appear_type, VisionType::MEET);
    }

    #[test]
    fn random_create_makes_one_gadget_of_the_list() {
        let mut data = pack();
        data.set_ability(on_kill_tables(vec![PLAIN, CRATE], true));
        let mut fixture = fixture_with(data);
        let monster = fixture.monster;
        let world = &mut fixture.harness.world;
        add_ability(world, monster, ON_KILL, DEFAULT_OVERRIDE, Origin::Config).unwrap();

        kill(world, monster, HpReason::SubAbility, None);
        fixture.harness.settle();

        let created = fixture.created();
        assert_eq!(created.len(), 1);
        assert!([PLAIN, CRATE].contains(&created[0].1.gadget_id));
    }

    #[test]
    fn spawn_at_avatar_places_the_gadget_a_metre_ahead_of_the_current_avatar() {
        let mut fixture = fixture();
        let avatar = fixture.avatar;
        let rot = Vec3::new(0.0, 90.0, 0.0);
        fixture
            .harness
            .world
            .get_mut::<Transform>(avatar)
            .unwrap()
            .rot = rot;
        let player = fixture.harness.player(OWNER);

        let gadget = spawn_at_avatar(&mut fixture.harness.world, player, PLAIN).unwrap();
        fixture.harness.settle();

        let world = &fixture.harness.world;
        let at = world.get::<Transform>(gadget).unwrap();
        assert!(
            (at.pos - Vec3::new(151.0, 0.0, 150.0)).length() < 1e-4,
            "{:?}",
            at.pos
        );
        assert_eq!(at.rot, rot);
        let placed = world.get::<Gadget>(gadget).unwrap();
        assert_eq!(placed.born, GadgetBornType::GROUND);
        assert_eq!(placed.owner, None);
        let appeared = fixture.appeared();
        assert_eq!(appeared[0].appear_type, VisionType::MEET);
        assert_eq!(gadget_info(&appeared[0]).content, None);
    }

    #[test]
    fn create_gadget_places_the_gadget_in_the_actions_room() {
        let mut harness = Harness::new(&[]);
        let room = harness.room();
        let avatar = harness.enter(OWNER, room, AT);
        let mut fixture = Fixture { harness, avatar, monster: avatar };
        let in_room = AbilityData::AbilityActionCreateGadget(AbilityActionCreateGadget {
            pos: Some(vector(AHEAD)),
            rot: Some(vector(Vec3::ZERO)),
            room_id: 2,
            ..AbilityActionCreateGadget::default()
        });

        let action = create(PLAIN, |_| {});
        fixture.run(create_gadget, (avatar, avatar), &action, &in_room);

        let created = fixture.created();
        let gadget = created
            .iter()
            .find(|(_, gadget)| gadget.gadget_id == PLAIN)
            .map(|(entity, _)| *entity)
            .unwrap();
        assert_eq!(room_of(&fixture.harness.world, gadget), 2);
    }
}
