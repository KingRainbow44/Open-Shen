//! Fall damage on every `LAND_SPEED` entry.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{CombatInvokeEntry, MotionState};
use open_shen_resources::ConstValues;
use open_shen_types::EntityId;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};

use crate::events::AvatarFellHurt;
use crate::guard::HpGuards;
use crate::hp::{HpChange, HpReason, change_hp};
use crate::props::FightProps;

const FALL_HURT: &str = "CONST_VALUE_FALL_HURT";

/// `CONST_VALUE_FALL_HURT`: `[-24, 0.1, -1, 0.151]` in 7.2.
///
/// Speeds are the landing's `speed.y`.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct FallHurt {
    pub min_speed: f32,
    pub min_hurt_rate: f32,
    pub add_speed: f32,
    pub add_hurt_rate: f32,
}

impl Default for FallHurt {
    fn default() -> Self {
        Self {
            min_speed: -24.0,
            min_hurt_rate: 0.1,
            add_speed: -1.0,
            add_hurt_rate: 0.151,
        }
    }
}

impl FallHurt {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slot = |index: usize| consts.get(FALL_HURT)?.get(index)?.parse().ok();
        Some(Self {
            min_speed: slot(0)?,
            min_hurt_rate: slot(1)?,
            add_speed: slot(2)?,
            add_hurt_rate: slot(3)?,
        })
    }

    /// Max HP lost per point of max HP.
    ///
    /// None for a landing slower than `min_speed`.
    pub fn hurt_rate(&self, speed_y: f32) -> Option<f32> {
        if self.min_speed <= speed_y || self.add_speed.abs() <= f32::EPSILON {
            return None;
        }
        let over = speed_y - self.min_speed;

        Some(over * self.add_hurt_rate / self.add_speed + self.min_hurt_rate)
    }
}

/// The ability property `Actor_FallingDamageRatio`, a sum world-ability keeps.
///
/// 0 when absent.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct FallingDamageRatio(pub f32);

/// `ENTITY_MOVE` handler.
///
/// Every `LAND_SPEED` entry hurts, with no repeat check.
pub(crate) fn on_entity_move(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    if let Some((avatar, speed_y)) = landed_own_avatar(world, ctx, entry) {
        hurt_by_landing(world, ctx.player, avatar, speed_y);
    }

    InvokeVerdict::Forward { about: None }
}

/// The player's own unguarded avatar that landed, with its vertical landing speed.
fn landed_own_avatar(
    world: &World,
    ctx: &InvokeCtx,
    entry: &CombatInvokeEntry,
) -> Option<(Entity, f32)> {
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return None;
    };

    let motion = info.motion_info.as_ref()?;
    if motion.state != MotionState::LAND_SPEED {
        return None;
    }

    let avatar = entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id))?;
    let owned = world.get::<Avatar>(avatar).is_some()
        && owner_of(world, avatar).is_some_and(|(player, _)| player == ctx.player);
    let guarded = world
        .get::<HpGuards>(avatar)
        .is_some_and(HpGuards::blocks_damage);
    if !owned || guarded {
        return None;
    }

    let speed_y = motion.speed.as_ref().map_or(0.0, |speed| speed.y);

    Some((avatar, speed_y))
}

fn hurt_by_landing(world: &mut World, player: Entity, avatar: Entity, speed_y: f32) {
    let Some(rate) = world.resource::<FallHurt>().hurt_rate(speed_y) else {
        return;
    };

    let max_hp = world
        .get::<FightProps>(avatar)
        .map_or(0.0, FightProps::max_hp);
    let ratio = world
        .get::<FallingDamageRatio>(avatar)
        .map_or(0.0, |ratio| ratio.0);
    let hurt = (1.0 + ratio).max(0.0) * (rate * max_hp);

    change_hp(world, avatar, HpChange::new(-hurt, HpReason::SubFall));
    if hurt > f32::EPSILON {
        emit(world, AvatarFellHurt { player, avatar });
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EntityMoveInfo, MotionInfo, Vector};
    use open_shen_types::{FightProp, PeerId};

    use super::*;
    use crate::guard::PileSlot;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    const SEVEN_TWO: FallHurt = FallHurt {
        min_speed: -24.0,
        min_hurt_rate: 0.1,
        add_speed: -1.0,
        add_hurt_rate: 0.151,
    };

    #[test]
    fn the_default_is_the_7_2_const() {
        assert_eq!(FallHurt::default(), SEVEN_TWO);
    }

    fn land(scene: &mut Scene, avatar: Entity, state: MotionState, speed_y: f32) {
        let motion = MotionInfo {
            state,
            speed: Some(Vector { y: speed_y, ..Vector::default() }),
            ..MotionInfo::default()
        };
        let mut entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: scene.entity_id(avatar),
                motion_info: Some(motion),
                ..EntityMoveInfo::default()
            }),
            ..CombatInvokeEntry::default()
        };
        let ctx = InvokeCtx {
            uid: OWNER,
            player: scene.player,
            scene: scene.scene,
            peer: PeerId(1),
        };
        on_entity_move(&mut scene.world, &ctx, &mut entry);
    }

    fn setup() -> (Scene, Entity) {
        let mut scene = Scene::new();
        scene.world.insert_resource(SEVEN_TWO);
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));

        (scene, avatar)
    }

    fn hp(scene: &Scene, avatar: Entity) -> f32 {
        scene.world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    #[test]
    fn the_fall_hurt_const_reads_its_four_slots() {
        let rows = vec![open_shen_resources::ConstValueRow {
            name: FALL_HURT.to_owned(),
            value: ["-24", "0.1", "-1", "0.151", "", ""]
                .map(str::to_owned)
                .to_vec(),
        }];
        let consts = ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(FallHurt::from_consts(&consts), Some(SEVEN_TWO));
    }

    #[test]
    fn a_landing_faster_than_the_min_speed_hurts_more_per_unit_of_speed() {
        assert_eq!(SEVEN_TWO.hurt_rate(-20.0), None);
        assert_eq!(SEVEN_TWO.hurt_rate(-24.0), None);
        let rate = SEVEN_TWO.hurt_rate(-26.0).unwrap();
        assert!((rate - 0.402).abs() < 1e-5, "{rate}");
    }

    #[test]
    fn landing_hard_takes_the_rate_of_max_hp() {
        let (mut scene, avatar) = setup();

        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);

        assert!((hp(&scene, avatar) - 598.0).abs() < 0.01);
    }

    #[test]
    fn only_a_landing_that_hurts_marks_the_owner_hurt() {
        let (mut scene, avatar) = setup();
        scene
            .world
            .entity_mut(avatar)
            .insert(FallingDamageRatio(-1.0));
        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);
        assert!(scene.events::<AvatarFellHurt>().is_empty());

        scene
            .world
            .entity_mut(avatar)
            .remove::<FallingDamageRatio>();
        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);

        let player = scene.player;
        assert_eq!(
            scene.events::<AvatarFellHurt>(),
            [AvatarFellHurt { player, avatar }]
        );
    }

    #[test]
    fn every_land_speed_entry_hurts_with_no_repeat_check() {
        let (mut scene, avatar) = setup();

        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);
        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);

        assert!((hp(&scene, avatar) - 196.0).abs() < 0.01);
    }

    #[test]
    fn fall_on_ground_or_another_state_takes_nothing() {
        let (mut scene, avatar) = setup();

        land(&mut scene, avatar, MotionState::FALL_ON_GROUND, -40.0);
        land(&mut scene, avatar, MotionState::RUN, -40.0);

        assert_eq!(hp(&scene, avatar), 1000.0);
    }

    #[test]
    fn an_invincible_or_hp_locked_avatar_takes_no_fall_damage() {
        let (mut scene, avatar) = setup();
        scene
            .world
            .get_mut::<HpGuards>(avatar)
            .unwrap()
            .invincible
            .set(PileSlot::Base, true);

        land(&mut scene, avatar, MotionState::LAND_SPEED, -40.0);

        assert_eq!(hp(&scene, avatar), 1000.0);
    }

    #[test]
    fn a_falling_damage_ratio_scales_the_hurt() {
        let (mut scene, avatar) = setup();
        scene
            .world
            .entity_mut(avatar)
            .insert(FallingDamageRatio(-0.5));

        land(&mut scene, avatar, MotionState::LAND_SPEED, -26.0);

        assert!((hp(&scene, avatar) - 799.0).abs() < 0.01);
    }

    #[test]
    fn a_falling_damage_ratio_of_minus_one_or_less_takes_no_hp() {
        let (mut scene, avatar) = setup();
        change_hp(
            &mut scene.world,
            avatar,
            HpChange::new(-500.0, HpReason::SubFall),
        );

        for ratio in [-1.0, -3.0] {
            scene
                .world
                .entity_mut(avatar)
                .insert(FallingDamageRatio(ratio));
            land(&mut scene, avatar, MotionState::LAND_SPEED, -40.0);
        }

        assert_eq!(hp(&scene, avatar), 500.0);
    }

    #[test]
    fn a_fall_hard_enough_kills_as_a_fall() {
        let (mut scene, avatar) = setup();

        land(&mut scene, avatar, MotionState::LAND_SPEED, -40.0);

        let life = scene.world.get::<crate::life::Life>(avatar).unwrap();
        assert_eq!(life.die_type, open_shen_types::PlayerDieType::Fall);
    }
}
