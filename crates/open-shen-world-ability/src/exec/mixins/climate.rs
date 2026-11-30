use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{
    AvatarStageType, ClimateSourceType, ClimateTrendType, ConfigMixin, MixinParams,
    ResistClimateParams, json_climate_type_code,
};
use open_shen_world_combat::CreatureDied;
use open_shen_world_scene::climate::ResistQuery;
use open_shen_world_scene::team::{current_avatar, on_field};
use tracing::debug;

use crate::exec::mixins::{MixinSlot, hook_eval};
use crate::exec::{ExecCtx, ExecError, MixinHooks};

/// Official adds while the list holds at most this many, so it can reach one more.
const MAX_RESISTS: usize = 100;

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(add_resist),
    on_removed: Some(remove_resist),
    on_owner_killed: Some(remove_on_kill),
};

/// Official `climate_resist_list_` on the player: one entry per held `ResistClimateMixin`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ClimateResists(Vec<ClimateResist>);

/// Official `ClimateResistInfo`, its ratio evaluated once when the mixin is added.
#[derive(Clone, Debug, PartialEq)]
pub struct ClimateResist {
    pub avatar: Entity,
    pub slot: MixinSlot,
    pub climate_types: Vec<u32>,
    pub source: ClimateSourceType,
    pub trend: ClimateTrendType,
    pub ratio: f32,
    pub stage: AvatarStageType,
}

impl ClimateResist {
    /// Official `calcTotalClimateMeterResistRatio`'s filter, `on_stage` for the current avatar.
    pub fn counts(&self, on_stage: bool, query: ResistQuery) -> bool {
        let staged = match self.stage {
            AvatarStageType::Both => true,
            AvatarStageType::Current => on_stage,
            AvatarStageType::OffStage => !on_stage,
        };
        let typed = self.stage != AvatarStageType::OffStage
            || self.climate_types.is_empty()
            || self.climate_types.contains(&query.climate_type);
        let sourced = self.source == ClimateSourceType::All || self.source == query.source;
        let trending = self.trend == ClimateTrendType::All || self.trend == query.trend;

        staged && typed && sourced && trending
    }
}

/// Official `calcTotalClimateMeterResistRatio`: 1 plus the counted ratios, never below 0.
pub(crate) fn climate_resist_ratio(world: &World, player: Entity, query: ResistQuery) -> f32 {
    let Some(resists) = world.get::<ClimateResists>(player) else {
        return 1.0;
    };
    if resists.0.is_empty() {
        return 1.0;
    }

    let current = current_avatar(world, player);
    let team = on_field(world, player);
    let sum: f32 = resists
        .0
        .iter()
        .filter(|resist| team.contains(&resist.avatar))
        .filter(|resist| resist.counts(current == Some(resist.avatar), query))
        .map(|resist| resist.ratio)
        .sum();

    (1.0 + sum).max(0.0)
}

/// Official `AbilityResistClimateMixin::onAdded`, on an avatar of a player only.
fn add_resist(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ResistClimate(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let avatar = ctx.entity;
    if world.get::<Avatar>(avatar).is_none() {
        return Ok(());
    }
    let Some((player, _)) = owner_of(world, avatar) else {
        return Ok(());
    };
    let Some(climate_types) = climate_codes(params) else {
        debug!(
            "{avatar}: resist of climate types {:?} with no known code",
            params.climate_types
        );
        return Ok(());
    };

    let resist = ClimateResist {
        avatar,
        slot,
        climate_types,
        source: params.source,
        trend: params.trend,
        ratio: hook_eval(world, ctx, mixin, &params.ratio),
        stage: params.stage,
    };
    let mut player = world.entity_mut(player);
    let mut resists = player.entry::<ClimateResists>().or_default().into_mut();
    if resists.0.len() > MAX_RESISTS {
        debug!("{avatar}: climate resist list full");
        return Ok(());
    }
    resists.0.push(resist);
    Ok(())
}

fn climate_codes(params: &ResistClimateParams) -> Option<Vec<u32>> {
    params
        .climate_types
        .iter()
        .map(|name| json_climate_type_code(name))
        .collect()
}

/// Official `delResistClimateMixin`.
fn remove_resist(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let avatar = ctx.entity;
    let Some((player, _)) = owner_of(world, avatar) else {
        return Ok(());
    };

    if let Some(mut resists) = world.get_mut::<ClimateResists>(player) {
        resists
            .0
            .retain(|resist| resist.avatar != avatar || resist.slot != slot);
    }
    Ok(())
}

/// Official `onKill` runs `onRemoved`.
fn remove_on_kill(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
    _: &CreatureDied,
) -> Result<(), ExecError> {
    remove_resist(world, ctx, mixin, slot)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ClientAbilityChangeNotify, ClientAbilityInitFinishNotify};
    use open_shen_resources::{DynamicFloat, LocalId, MixinKind};
    use open_shen_types::FightProp;
    use open_shen_world_scene::climate::ResistQuery;

    use super::*;
    use crate::exec::mixins::MixinSource;
    use crate::exec::testing::{Stage, TESTED, mixin};
    use crate::ids::InstancedAbilityId;
    use crate::modifier::{AppliedModifier, apply_modifier};
    use crate::testing::OWNER;

    const COLD: u32 = 1;
    const HOT_MONSTER: u32 = 4;

    const SITE: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn query(climate_type: u32, source: ClimateSourceType, trend: ClimateTrendType) -> ResistQuery {
        ResistQuery {
            climate_type,
            source,
            trend,
        }
    }

    fn resist(stage: AvatarStageType, climate_types: &[u32]) -> ClimateResist {
        ClimateResist {
            avatar: Entity::PLACEHOLDER,
            slot: MixinSlot {
                source: MixinSource::Ability(InstancedAbilityId(1)),
                local_id: 0,
            },
            climate_types: climate_types.to_vec(),
            source: ClimateSourceType::Climate,
            trend: ClimateTrendType::Rise,
            ratio: -0.5,
            stage,
        }
    }

    #[test]
    fn a_resist_counts_for_its_stage_source_and_trend() {
        let cold_rise = query(COLD, ClimateSourceType::Climate, ClimateTrendType::Rise);
        let current = resist(AvatarStageType::Current, &[COLD]);
        let off = resist(AvatarStageType::OffStage, &[COLD]);
        let both = resist(AvatarStageType::Both, &[COLD]);

        assert!(current.counts(true, cold_rise) && !current.counts(false, cold_rise));
        assert!(off.counts(false, cold_rise) && !off.counts(true, cold_rise));
        assert!(both.counts(true, cold_rise) && both.counts(false, cold_rise));
        let ability = query(COLD, ClimateSourceType::Other, ClimateTrendType::Rise);
        let fade = query(COLD, ClimateSourceType::Climate, ClimateTrendType::Fade);
        assert!(!both.counts(true, ability) && !both.counts(true, fade));
        let any = ClimateResist {
            source: ClimateSourceType::All,
            trend: ClimateTrendType::All,
            ..both
        };
        assert!(any.counts(true, ability) && any.counts(true, fade));
    }

    #[test]
    fn only_an_off_stage_resist_checks_the_climate_type_as_3_4_does() {
        let hot = query(
            HOT_MONSTER,
            ClimateSourceType::Climate,
            ClimateTrendType::Rise,
        );

        let current = resist(AvatarStageType::Current, &[COLD]);
        let off = resist(AvatarStageType::OffStage, &[COLD]);
        let any_type = resist(AvatarStageType::OffStage, &[]);

        assert!(current.counts(true, hot));
        assert!(!off.counts(false, hot));
        assert!(any_type.counts(false, hot));
    }

    fn resist_site(stage: AvatarStageType, ratio: f32) -> (LocalId, open_shen_resources::Site) {
        let params = ResistClimateParams {
            climate_types: vec!["Cold".to_owned()],
            source: ClimateSourceType::Climate,
            trend: ClimateTrendType::Rise,
            ratio: DynamicFloat::Const(ratio),
            stage,
        };
        (
            SITE,
            mixin(MixinKind::ResistClimate, MixinParams::ResistClimate(params)),
        )
    }

    fn ratio(stage: &mut Stage) -> f32 {
        let player = stage.harness.player(OWNER);
        let cold = query(COLD, ClimateSourceType::Climate, ClimateTrendType::Rise);
        climate_resist_ratio(&stage.harness.world, player, cold)
    }

    #[test]
    fn an_avatar_resist_mixin_sums_into_the_players_ratio_until_removed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        assert_eq!(ratio(&mut stage), 1.0);

        let id = stage.ability(
            avatar,
            vec![resist_site(AvatarStageType::Current, -0.4)],
            &[],
        );
        assert!((ratio(&mut stage) - 0.6).abs() < 1e-6);
        stage.ability(
            avatar,
            vec![resist_site(AvatarStageType::Both, -999.0)],
            &[],
        );
        assert_eq!(ratio(&mut stage), 0.0);

        crate::exec::mixins::detach_ability(&mut stage.harness.world, avatar, id);
        let player = stage.harness.player(OWNER);
        let held = stage.harness.world.get::<ClimateResists>(player).unwrap();
        assert_eq!(held.0.len(), 1);
    }

    #[test]
    fn a_warmth_the_client_dropped_at_its_revival_reinit_stops_holding_the_meter() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let scene = stage.harness.big_world();
        let level = stage.harness.mp_level(scene);
        let warmth = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let (_, site) = resist_site(AvatarStageType::Current, -999.0);
        let id = stage.ability_with(level, vec![(warmth, site)], &[], 1);
        let warm = AppliedModifier {
            parent_name: TESTED,
            ..crate::testing::modifier(level, id, 24)
        };
        apply_modifier(&mut stage.harness.world, avatar, warm).unwrap();
        assert_eq!(ratio(&mut stage), 0.0);

        let entity_id = stage.harness.entity_id(avatar);
        let ctx = stage.harness.ctx(OWNER);
        let world = &mut stage.harness.world;
        let init = ClientAbilityInitFinishNotify {
            entity_id,
            ..ClientAbilityInitFinishNotify::default()
        };
        crate::init::on_init_finish(world, &ctx, init);
        let reinit = ClientAbilityChangeNotify {
            entity_id,
            is_init_hash: true,
            ..ClientAbilityChangeNotify::default()
        };
        crate::init::on_ability_change(world, &ctx, reinit);

        assert_eq!(ratio(&mut stage), 1.0);
    }

    #[test]
    fn a_resist_mixin_off_an_avatar_is_not_listed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let monster = stage.monster;

        stage.ability(monster, vec![resist_site(AvatarStageType::Both, -0.4)], &[]);

        assert_eq!(ratio(&mut stage), 1.0);
    }

    #[test]
    fn a_resist_of_an_avatar_off_the_team_does_not_count() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        stage.ability(avatar, vec![resist_site(AvatarStageType::Both, -0.4)], &[]);

        let world = &mut stage.harness.world;
        world
            .entity_mut(avatar)
            .remove::<open_shen_world_scene::team::OnField>();

        assert_eq!(ratio(&mut stage), 1.0);
    }
}
