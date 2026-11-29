//! Official `generateElemBallHandler`: an ability's energy balls, one set per scene player.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{ActionReasonType, GadgetBornType, Vector};
use open_shen_resources::{ActionParams, ConfigAction, DropElemBallType, ItemUseOp, MaterialRow};
use open_shen_types::{EntityId, ItemCount, ItemLimitType, Vec3};
use open_shen_world_ability::exec::eval;
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_combat::{EnergyGain, item_energy};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneBigWorld;
use open_shen_world_scene::movement::{valid_pos, valid_rot};
use open_shen_world_scene::scene::players_in_scene;
use tracing::{debug, warn};

use crate::trifle::{DropOrigin, TRIFLE_LIFETIME, spawn_trifle};

/// Official refuses an action that would make more balls than this.
const MAX_BALLS: u32 = 20;

/// `LevelControl` skips nothing until the level entity configs are named.
pub(crate) fn generate_elem_ball(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ElemBall(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(scene) = world.get::<InScene>(ctx.entity).map(|at| at.scene) else {
        return Ok(());
    };
    let AbilityData::AbilityActionGenerateElemBall(payload) = ctx.payload else {
        debug!("{}: element balls without their payload", ctx.entity);
        return Ok(());
    };
    let (pos, rot) = (vec3(payload.pos.as_ref()), vec3(payload.rot.as_ref()));
    if !valid_pos(world, scene, pos) || !valid_rot(rot) {
        debug!(
            "{}: element balls at {pos:?} turned {rot:?} refused",
            ctx.entity
        );
        return Ok(());
    }
    if params.drop_type == DropElemBallType::BigWorldOnly
        && world.get::<SceneBigWorld>(scene).is_none()
    {
        return Ok(());
    }

    let energy = params.base_energy * eval(world, ctx, &action.type_name, &params.ratio);
    if energy <= 0.0 {
        return Ok(());
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(count) = data
        .item()
        .materials
        .get(params.config_id)
        .and_then(|row| ball_count(energy, row))
    else {
        debug!("material {} gives no energy per ball", params.config_id);
        return Ok(());
    };
    if count > MAX_BALLS {
        warn!(
            "{}: {count} balls of {} refused, over {MAX_BALLS}",
            ctx.entity, params.config_id
        );
        return Ok(());
    }

    let ball = ItemCount {
        item: params.config_id,
        count: 1,
    };
    for owner in players_in_scene(world, scene) {
        let origin = DropOrigin {
            scene,
            pos,
            rot,
            source: EntityId::from_raw(0),
            born: GadgetBornType::IN_AIR,
            owner,
            reason: ActionReasonType::ABILITY,
            item_limit: ItemLimitType::NONE,
            room: payload.room_id,
        };
        for _ in 0..count {
            spawn_trifle(world, &origin, ball, false, Some(TRIFLE_LIFETIME));
        }
    }

    Ok(())
}

/// Balls worth `energy` of the material's first item use; None when it gives no energy per ball.
fn ball_count(energy: f32, row: &MaterialRow) -> Option<u32> {
    let item_use = row.item_use.first()?;
    // 7.x, after Starlight (kitkat-multiverse) 7.0: 3.4 has no phlogiston op and refuses it.
    let per_ball = if item_use.use_op == ItemUseOp::AddPhlogiston {
        item_use.use_param.first()?.trim().parse().ok()?
    } else {
        match item_energy(item_use, 1)? {
            EnergyGain::Ball { same, .. } => same,
            EnergyGain::All(amount) | EnergyGain::Flat(amount) => amount,
        }
    };
    if per_ball <= 0.0 {
        return None;
    }

    Some((energy / per_ball).ceil() as u32)
}

fn vec3(vector: Option<&Vector>) -> Vec3 {
    vector.map_or(Vec3::ZERO, |vector| Vec3::new(vector.x, vector.y, vector.z))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::seam::Avatar;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityActionGenerateElemBall, AbilityAppliedAbility, AbilityInvocationsNotify,
        AbilityInvokeArgument, AbilityInvokeEntry, AbilityInvokeEntryHead, AbilityMetaAddAbility,
        AbilityMetaModifierChange, AbilityString, ForwardType, ModifierAction, Vector, VisionType,
        ability_string,
    };
    use open_shen_resources::{
        ActionKind, Area, ConfigTypeName, DropElemBallType, DynamicFloat, ElemBallParams, ItemUse,
        ItemUseOp, LocalId, ResourcePack, ResourcesConfig,
    };
    use open_shen_types::{AvatarId, EntityCategory, ItemId, SkillId, Uid, Vec3};
    use open_shen_world_ability::{AvatarSkillStarted, InstancedAbilityId};
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{
        SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
    };
    use open_shen_world_scene::kind::SceneBigWorld;

    use super::*;
    use crate::testing::{GUEST, Harness, OWNER, PARTICLE};
    use crate::trifle::Trifle;

    const AT: Vec3 = Vec3::new(150.0, 7.0, 150.0);

    fn material(op: ItemUseOp, params: &[&str]) -> MaterialRow {
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: op,
                use_param: params.iter().map(|param| (*param).to_owned()).collect(),
            }],
            ..MaterialRow::default()
        }
    }

    fn pyro_particle() -> MaterialRow {
        material(ItemUseOp::AddElemEnergy, &["1", "3", "1", "", ""])
    }

    #[test]
    fn six_base_energy_makes_two_particles() {
        assert_eq!(ball_count(6.0, &pyro_particle()), Some(2));
    }

    #[test]
    fn twelve_base_energy_makes_four_particles() {
        assert_eq!(ball_count(12.0, &pyro_particle()), Some(4));
        assert_eq!(ball_count(10.0, &pyro_particle()), Some(4));
    }

    #[test]
    fn all_energy_items_read_param_index_zero() {
        let clear = material(ItemUseOp::AddAllEnergy, &["2", "", "", "", ""]);
        assert_eq!(ball_count(6.0, &clear), Some(3));

        let phlogiston = material(ItemUseOp::AddPhlogiston, &["20", "", "", "", ""]);
        assert_eq!(ball_count(6.0, &phlogiston), Some(1));
        let other = material(ItemUseOp::Other, &["20"]);
        assert_eq!(ball_count(6.0, &other), None);
        let empty = material(ItemUseOp::AddAllEnergy, &["0"]);
        assert_eq!(ball_count(6.0, &empty), None);
        assert_eq!(ball_count(6.0, &MaterialRow::default()), None);
    }

    #[test]
    fn forty_base_energy_makes_two_phlogiston_balls() {
        let phlogiston = material(ItemUseOp::AddPhlogiston, &["20", "", "", "", ""]);
        assert_eq!(ball_count(40.0, &phlogiston), Some(2));
        assert_eq!(ball_count(60.0, &phlogiston), Some(3));
    }

    struct Fixture {
        harness: Harness,
        scene: Entity,
        avatar: Entity,
    }

    fn fixture() -> Fixture {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        Fixture {
            harness,
            scene,
            avatar,
        }
    }

    fn action(base_energy: f32, drop_type: DropElemBallType) -> ConfigAction {
        let params = ElemBallParams {
            config_id: PARTICLE,
            base_energy,
            ratio: DynamicFloat::Const(1.0),
            drop_type,
        };
        ConfigAction {
            kind: ActionKind::GenerateElemBall,
            type_name: ConfigTypeName("GenerateElemBall".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::ElemBall(params),
        }
    }

    fn vector(at: Vec3) -> Vector {
        Vector {
            x: at.x,
            y: at.y,
            z: at.z,
            ..Vector::default()
        }
    }

    fn payload(rot: Vec3) -> AbilityData {
        AbilityData::AbilityActionGenerateElemBall(AbilityActionGenerateElemBall {
            pos: Some(vector(AT)),
            rot: Some(vector(rot)),
            ..AbilityActionGenerateElemBall::default()
        })
    }

    impl Fixture {
        fn generate(&mut self, action: &ConfigAction, payload: &AbilityData) {
            let ctx = ExecCtx {
                entity: self.avatar,
                caster: self.avatar,
                target: self.avatar,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload,
                sender: None,
            };
            generate_elem_ball(&mut self.harness.world, &ctx, action).unwrap();
        }

        /// Owner and placement of every particle trifle.
        fn particles(&mut self) -> Vec<(Uid, Transform)> {
            let world = &mut self.harness.world;
            let mut query = world.query::<(&Trifle, &Visibility, &Transform)>();
            let mut found: Vec<(Uid, Transform)> = query
                .iter(world)
                .filter(|(trifle, _, _)| trifle.item.item == PARTICLE)
                .map(|(trifle, visibility, at)| {
                    assert_eq!(trifle.item.count, 1);
                    let Visibility::OwnerOnly { uid, .. } = visibility else {
                        panic!("{visibility:?}");
                    };
                    (*uid, *at)
                })
                .collect();
            found.sort_by_key(|(uid, _)| uid.0);
            found
        }
    }

    #[test]
    fn particles_land_where_the_client_says_for_the_caster() {
        let mut fixture = fixture();
        let rot = Vec3::new(0.0, 90.0, 0.0);

        fixture.generate(&action(6.0, DropElemBallType::LevelControl), &payload(rot));

        let placed = Transform { pos: AT, rot };
        assert_eq!(fixture.particles(), [(OWNER, placed); 3]);
    }

    #[test]
    fn every_scene_player_gets_their_own_particles() {
        let mut fixture = fixture();
        fixture.harness.add_guest();
        let scene = fixture.scene;
        fixture.harness.enter(GUEST, scene, AT);

        fixture.generate(
            &action(6.0, DropElemBallType::ForceDrop),
            &payload(Vec3::ZERO),
        );

        let owners: Vec<Uid> = fixture
            .particles()
            .into_iter()
            .map(|(uid, _)| uid)
            .collect();
        assert_eq!(owners, [OWNER, OWNER, OWNER, GUEST, GUEST, GUEST]);
    }

    #[test]
    fn twenty_one_balls_spawn_nothing() {
        let mut fixture = fixture();

        fixture.generate(
            &action(42.0, DropElemBallType::ForceDrop),
            &payload(Vec3::ZERO),
        );
        assert!(fixture.particles().is_empty());
        fixture.generate(
            &action(40.0, DropElemBallType::ForceDrop),
            &payload(Vec3::ZERO),
        );
        assert_eq!(fixture.particles().len(), 20);
    }

    #[test]
    fn big_world_only_balls_are_not_spawned_in_a_dungeon() {
        let mut fixture = fixture();
        let scene = fixture.scene;
        fixture
            .harness
            .world
            .entity_mut(scene)
            .remove::<SceneBigWorld>();

        let big_world_only = action(6.0, DropElemBallType::BigWorldOnly);
        fixture.generate(&big_world_only, &payload(Vec3::ZERO));
        assert!(fixture.particles().is_empty());
        fixture.generate(
            &action(6.0, DropElemBallType::ForceDrop),
            &payload(Vec3::ZERO),
        );
        assert_eq!(fixture.particles().len(), 3);
    }

    #[test]
    fn an_invalid_rotation_spawns_nothing() {
        let mut fixture = fixture();
        let any = DropElemBallType::LevelControl;

        fixture.generate(&action(6.0, any), &payload(Vec3::new(400.0, 0.0, 0.0)));
        fixture.generate(&action(6.0, any), &AbilityData::default());
        fixture.generate(&action(0.0, any), &payload(Vec3::ZERO));

        assert!(fixture.particles().is_empty());
    }

    #[test]
    fn a_material_id_the_pack_lacks_spawns_nothing() {
        let mut fixture = fixture();
        let mut lost = action(6.0, DropElemBallType::ForceDrop);
        if let ActionParams::ElemBall(params) = &mut lost.params {
            params.config_id = ItemId(2999);
        }

        fixture.generate(&lost, &payload(Vec3::ZERO));

        assert!(fixture.particles().is_empty());
    }

    const TRAVELER: AvatarId = AvatarId(10_000_007);
    const ANEMO_PARTICLE: ItemId = ItemId(2021);

    /// The harness over the real pack's tables; None while `OPEN_SHEN_TEST_PACK` is unset.
    fn real_harness() -> Option<Harness> {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return None;
        };

        let areas = [
            Area::Avatar,
            Area::Weapon,
            Area::Item,
            Area::Scene,
            Area::Monster,
            Area::Gadget,
            Area::Npc,
            Area::Ability,
            Area::Drop,
            Area::Dungeon,
        ];
        let data = ResourcePack::load(&ResourcesConfig { path: path.into() }, &areas).unwrap();

        Some(Harness::with_data(&[], data))
    }

    fn entry(
        entity_id: u32,
        head: AbilityInvokeEntryHead,
        data: AbilityData,
    ) -> AbilityInvokeEntry {
        AbilityInvokeEntry {
            entity_id,
            head: Some(head),
            ability_data: data,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..AbilityInvokeEntry::default()
        }
    }

    fn add_ability(entity_id: u32, name: &str, id: u32) -> AbilityInvokeEntry {
        let ability = AbilityAppliedAbility {
            ability_name: Some(AbilityString {
                r#type: Some(ability_string::Type::Str(name.to_owned())),
                ..AbilityString::default()
            }),
            instanced_ability_id: id,
            ..AbilityAppliedAbility::default()
        };
        let added = AbilityMetaAddAbility {
            ability: Some(ability),
            ..AbilityMetaAddAbility::default()
        };
        let head = AbilityInvokeEntryHead::default();
        entry(
            entity_id,
            head,
            AbilityData::AbilityMetaAddNewAbility(added),
        )
    }

    fn add_modifier(entity_id: u32, head: AbilityInvokeEntryHead) -> AbilityInvokeEntry {
        let change = AbilityMetaModifierChange {
            action: ModifierAction::ADDED,
            modifier_local_id: head.modifier_config_local_id,
            ..AbilityMetaModifierChange::default()
        };
        entry(
            entity_id,
            head,
            AbilityData::AbilityMetaModifierChange(change),
        )
    }

    fn invoke(harness: &mut Harness, invokes: Vec<AbilityInvokeEntry>) {
        let notify = AbilityInvocationsNotify {
            invokes,
            ..AbilityInvocationsNotify::default()
        };
        harness.notify(OWNER, notify);
    }

    #[test]
    fn the_logged_7_2_tap_invoke_starts_the_anemo_traveler_skill_on_the_pack() {
        let Some(mut harness) = real_harness() else {
            return;
        };

        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        harness.world.entity_mut(avatar).insert(Avatar {
            avatar_id: TRAVELER,
        });
        let id = harness.entity_id(avatar).raw();

        let cooldown = AbilityInvokeEntryHead {
            modifier_config_local_id: 2,
            instanced_modifier_id: 22,
            instanced_ability_id: 21,
            ..AbilityInvokeEntryHead::default()
        };
        let logged = AbilityInvokeEntryHead {
            local_id: 131_603,
            ..cooldown.clone()
        };
        let none = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_NONE,
            origin: 0,
            bytes: Vec::new(),
        };

        invoke(
            &mut harness,
            vec![
                add_ability(id, "Avatar_Player_UziExplode", 21),
                add_modifier(id, cooldown),
                entry(id, logged, none),
            ],
        );

        let started = AvatarSkillStarted {
            avatar,
            skill_id: SkillId(10_067),
        };
        assert_eq!(harness.events::<AvatarSkillStarted>(), [started]);
    }

    #[test]
    fn the_strike_drop_ball_modifier_drops_anemo_particles_on_the_pack() {
        let Some(mut harness) = real_harness() else {
            return;
        };

        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);

        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform {
                pos: AT,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: VisionType::MEET,
            param: 0,
        };
        let monster = spawn_entities(&mut harness.world, vec![(None, spec)], meet).unwrap()[0];
        let (avatar_id, monster_id) = (
            harness.entity_id(avatar).raw(),
            harness.entity_id(monster).raw(),
        );

        let drop_ball = AbilityInvokeEntryHead {
            target_id: avatar_id,
            instanced_ability_id: 30,
            instanced_modifier_id: 5,
            modifier_config_local_id: 0,
            ..AbilityInvokeEntryHead::default()
        };
        let generate = AbilityInvokeEntryHead {
            instanced_modifier_id: 5,
            local_id: LocalId::ModifierAction {
                modifier: 0,
                config: 0,
                action: 1,
            }
            .encode(),
            ..AbilityInvokeEntryHead::default()
        };

        invoke(
            &mut harness,
            vec![
                add_ability(avatar_id, "Avatar_Player_UziExplode_Strike_01", 30),
                add_modifier(monster_id, drop_ball),
                entry(monster_id, generate, payload(Vec3::ZERO)),
            ],
        );

        let world = &mut harness.world;
        let mut query = world.query::<(&Trifle, &Visibility)>();
        let owners: Vec<_> = query
            .iter(world)
            .filter(|(trifle, _)| trifle.item.item == ANEMO_PARTICLE)
            .map(|(_, visibility)| *visibility)
            .collect();
        assert_eq!(owners.len(), 2, "{owners:?}");
        assert!(
            owners
                .iter()
                .all(|seen| matches!(seen, Visibility::OwnerOnly { uid, .. } if *uid == OWNER))
        );
    }

    fn anemo_particles(harness: &mut Harness) -> usize {
        let world = &mut harness.world;
        let mut query = world.query::<&Trifle>();
        query
            .iter(world)
            .filter(|trifle| trifle.item.item == ANEMO_PARTICLE)
            .count()
    }

    #[test]
    fn the_logged_7_2_hold_explosion_drop_balls_make_anemo_particles_on_the_pack() {
        let Some(mut harness) = real_harness() else {
            return;
        };

        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let id = harness.entity_id(avatar).raw();
        invoke(
            &mut harness,
            vec![add_ability(id, "Avatar_Player_UziExplode_Strike_01", 22)],
        );

        // Logged 7.2 shape: both ride on the caster avatar, ONLY_SERVER, not on the hit monster.
        let only_server = |entry: AbilityInvokeEntry| AbilityInvokeEntry {
            forward_type: ForwardType::ONLY_SERVER,
            ..entry
        };
        let drop_ball = |modifier_local: i32, instanced: u32, action: i32| {
            let head = AbilityInvokeEntryHead {
                modifier_config_local_id: modifier_local,
                instanced_modifier_id: instanced,
                instanced_ability_id: 22,
                ..AbilityInvokeEntryHead::default()
            };
            let generate = AbilityInvokeEntryHead {
                local_id: action,
                ..head.clone()
            };
            vec![
                only_server(add_modifier(id, head)),
                only_server(entry(id, generate, payload(Vec3::ZERO))),
            ]
        };

        invoke(&mut harness, drop_ball(1, 26, 32_779));
        assert_eq!(anemo_particles(&mut harness), 3);

        invoke(&mut harness, drop_ball(0, 27, 32_771));
        assert_eq!(anemo_particles(&mut harness), 5);
    }
}
