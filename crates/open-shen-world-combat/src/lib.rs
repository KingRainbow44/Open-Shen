//! Creature combat state: fight props, HP, life, energy and in-scene stamina.

pub mod buff;
pub mod config;
pub mod element;
pub mod error;
pub mod events;
pub mod hazard;
pub mod hit;
pub mod hp;
pub mod invoke;
pub mod life;
pub mod persist;
pub mod props;
pub mod proto;
pub mod share_cd;
pub mod stats;
pub mod vitals;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{CombatTypeArgument, PropPair, PropValue, SceneEntityInfo, prop_value};
use open_shen_types::EntityCategory;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::invoke::CombatInvokeRoutes;
use open_shen_world_scene::world::WorldState;
use tracing::error;

pub use buff::creature::{CreatureBuff, CreatureBuffs, add_creature_buff, del_creature_buff};
pub use buff::{
    AvatarBuff, BuffId, BuffSource, BuffTime, ServerBuffUid, ServerBuffs, TeamBuff, TeamBuffs,
    add_avatar_buff, add_server_buff, add_team_buff, buff_modifier_id, del_all_buffs,
    del_avatar_buff, del_team_buff_id, record_modifier_added, server_buff_list,
};
pub use config::CombatConfig;
pub use element::reaction::{ReactionSite, ShockSource, WatchedReaction, reaction_by_attack_tag};
pub use element::{
    AuraEntry, ElementAura, ElementReactionTriggered, ReactionReport, ReactionType, record_reaction,
};
pub use error::CombatError;
pub use events::{
    AvatarFellHurt, AvatarHpChanged, AvatarMotionChanged, AvatarSatDown, AvatarSatiationFull,
    ElementEnergyItemUsed, HpRatioChanged, LifeStateChanged, SkillSucceeded,
};
pub use hazard::fall::FallingDamageRatio;
pub use hit::recompute::{
    AttackConfig, DAMAGE_PROPS, DamageClamp, DamageHooks, DamageProps, HitCalc, MasteryCurve,
    MixinHook, OVERGROW_VARIATION, OVERGROW_VARIATION_EXTRA, Recomputed, creature_level,
    mastery_bonus, reaction_add_hurt_prop, server_damage,
};
pub use hit::{
    AcceptedHit, AvatarBeaten, CombatLimits, CreatureDamaged, CreatureHurt, DropHit, HitSource,
    HitSourceFn, HitVerdict, NoDamage, ShieldAbsorbed, validate_hit,
};
pub use hp::debt::{
    DebtHeal, HpDebtChange, HpDebtLimit, change_hp_debts, clear_hp_debt_limit, heal_paying_debts,
    set_hp_debt_limit, split_heal,
};
pub use hp::guard::{GmInvincible, HpGuards, Pile, PileSlot};
pub use hp::healed::{being_healed_entry, notify_being_healed};
pub use hp::{
    Blocked, HealAmount, HpChange, HpOutcome, HpReason, PropChangeParam, change_hp, heal,
    set_hp_ratio,
};
pub use invoke::forward::AiSyncAlerts;
pub use invoke::{AttackTarget, SkillAnchor};
pub use life::kill::{
    AvatarDied, CreatureDied, DeadModifier, DieInvincible, DieInvincibleWindow, DieRecord,
    DieRecords, KillHooks, LastDeath, all_avatar_die, all_avatars_dead, is_die_invincible, kill,
    original_player, start_die_invincible,
};
pub use life::team::{
    AfterDie, ReviveAfterDie, ReviveHooks, ReviveRules, after_die_animation, mark_revive_after_die,
    take_all_died_entry, team_death,
};
pub use life::{DieInfo, Life, ReviveHp, revive, revive_by, set_life_state};
pub use props::gadget::{GadgetCombat, gadget_combat, init_gadget_props};
pub use props::init::{
    CreatureLevel, MpScale, adjust_monster_level, init_avatar_combat, init_monster_props,
    refresh_mp_props, saved_view,
};
pub use props::notify::{PropDiff, diff, fight_prop_pairs, send_diff, send_full_avatar_props};
pub use props::recalc::{CombatSet, InCombat, Refresh, recalc_fight_props, refresh};
pub use props::{CUR, DERIVED, FightProps, Layer, PropTable};
pub use share_cd::{
    ShareCdBuffer, ShareCdError, ShareCdId, ShareCharge, ShareCooldowns, check_share_cd,
    clear_share_cd, update_share_cd,
};
pub use stats::fight::DungeonFightStatistic;
pub use stats::mist_trial::{MistTrialStatRaised, MistTrialStats};
pub use vitals::dive::change_dive_stamina;
pub use vitals::energy::{
    EnergyGain, EnergyRatios, FieldPosition, add_energy, add_special_energy, ball_energy,
    clear_energy, clear_special_energy, energy_element, item_energy, zero_energy,
};
pub use vitals::satiation::{
    Satiation, SatiationParams, add_satiation, avatar_satiation_data, fill_info_props,
    reset_satiation, satiation_full,
};
pub use vitals::stamina::{
    StaminaCosts, StaminaHooks, StaminaReason, StaminaRecovery, VehicleStaminaHooks,
    change_avatar_stamina, change_stamina, set_limit, set_temporary_stamina,
};

/// The game's `RANK_COMBAT`.
///
/// A test pins it to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(550);

pub const PLUGIN: Plugin = Plugin { name: "world-combat", api: 1, build };

fn build(registrar: &mut Registrar) {
    registrar.add(open_shen_world_scene::PLUGIN);
    registrar.init_world(init);
    registrar.react(|schedule| {
        schedule.configure_sets(
            (CombatSet::Recalc, CombatSet::Notify)
                .chain()
                .in_set(Phase::World),
        );
        schedule.add_systems(
            (init_avatar_combat, recalc_fight_props)
                .chain()
                .in_set(CombatSet::Recalc),
        );
        schedule.add_systems(
            hit::apply_pending_hits
                .in_set(Phase::World)
                .before(CombatSet::Recalc),
        );
    });

    registrar.on_request(vitals::stamina::on_stamina_step);
    registrar.on_request(hazard::drown::on_drown);
    registrar.on_notify(hit::evt::on_being_hit);
    registrar.on_notify(hit::evt::on_being_hits_combine);
    invoke::chair::register(registrar);
    invoke::forward::register(registrar);
    registrar.on_event(buff::on_team_changed);
    registrar.on_event(buff::on_left_scene);
    registrar.on_event(buff::creature::on_clock_rewound);
    registrar.on_event(life::kill::on_avatar_out_of_bounds);
    registrar.on_event(life::kill::on_monster_out_of_bounds);
    registrar.on_event(stats::mist_trial::on_reaction);
    registrar.on_event(life::team::on_scene_init_finished);
    registrar.on_player(PlayerPhase::Spawned, vitals::satiation::start_decay_on_load);
    registrar.login_notify(BURST_RANK, props::notify::notify_all);
    registrar.persist(persist::AVATAR_COMBAT_STATE);
    registrar.persist(persist::STAMINA);
    registrar.persist(persist::SHARE_CD);
    registrar.persist(persist::GM_INVINCIBLE);
}

fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<CombatConfig>();
    insert_pack_resources(world);
    world.init_resource::<CombatLimits>();
    world.init_resource::<DamageHooks>();
    world.init_resource::<DieRecords>();
    world.init_resource::<KillHooks>();
    world.init_resource::<ReviveHooks>();
    world.init_resource::<vitals::stamina::StaminaHooks>();
    world.init_resource::<hit::PendingHits>();

    register_info_hooks(world);
    register_invoke_routes(world);
    schedule_stamina_tick(world);
}

/// Inserts the constants the pack carries, falling back to the 7.2 ones.
fn insert_pack_resources(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    let consts = &data.item().const_values;
    let ratios = EnergyRatios::from_consts(consts).unwrap_or_else(|| {
        error!("the pack has no usable CONST_VALUE_ENERGY_RECHANGE_RATIO, using the 7.2 one");
        EnergyRatios::default()
    });
    let costs = StaminaCosts::from_consts(consts).unwrap_or_else(|| {
        error!("the pack lacks a stamina cost constant, using the 7.2 costs");
        StaminaCosts::default()
    });
    let dive_costs = vitals::dive::DiveCosts::from_consts(consts).unwrap_or_else(|| {
        error!("the pack lacks a dive stamina constant, using the 7.3 ones");
        vitals::dive::DiveCosts::default()
    });
    let fall_hurt = hazard::fall::FallHurt::from_consts(consts).unwrap_or_else(|| {
        error!("the pack has no usable CONST_VALUE_FALL_HURT, using the 7.2 one");
        hazard::fall::FallHurt::default()
    });
    let window = DieInvincibleWindow::from_consts(consts).unwrap_or_else(|| {
        error!("the pack has no usable CONST_VALUE_DIE_INVINCIBLE_CONFIG, using the 7.2 one");
        DieInvincibleWindow::default()
    });
    let revive_rules = ReviveRules::from_consts(consts).unwrap_or_else(|| {
        error!("the pack lacks a revive HP percent constant, using the 7.2 ones");
        ReviveRules::default()
    });
    let satiation = SatiationParams::from_consts(consts).unwrap_or_else(|| {
        error!("the pack has no usable CONST_VALUE_SATIATION_PARAM, using the 7.2 one");
        SatiationParams::default()
    });
    let share_cd_buffer = ShareCdBuffer::from_consts(consts).unwrap_or_else(|| {
        error!("the pack has no usable CONST_VALUE_SHARECD_SERVER_BUFFER_TIME, using the 7.2 one");
        ShareCdBuffer::default()
    });

    world.insert_resource(ratios);
    world.insert_resource(costs);
    world.insert_resource(dive_costs);
    world.insert_resource(window);
    world.insert_resource(revive_rules);
    world.insert_resource(satiation);
    world.insert_resource(fall_hurt);
    world.insert_resource(share_cd_buffer);
}

fn register_info_hooks(world: &mut World) {
    let mut hooks = world.resource_mut::<InfoHooks>();
    hooks.entity.push(entity_info);
    hooks.entity.push(buff::fill_entity_info);
    hooks.entity.push(buff::creature::fill_entity_info);
    hooks.entity.push(invoke::anchor_info);
    hooks.avatar_enter.push(buff::fill_enter_info);
    hooks.team_avatar.push(buff::fill_team_avatar);
    hooks.joined.push(life::team::revive_on_entry);
    hooks.joined.push(buff::recover_on_entry);
    hooks.avatar_entered.push(vitals::stamina::restart_timer);
    hooks.avatar_left.push(invoke::chair::on_avatar_left);
    hooks.avatar_left.push(vitals::stamina::clear_motion_state);
    hooks.dead.push(life::is_dead);
}

fn register_invoke_routes(world: &mut World) {
    let mut routes = world.resource_mut::<CombatInvokeRoutes>();
    routes.add(
        CombatTypeArgument::ENTITY_MOVE,
        hazard::fall::on_entity_move,
    );
    routes.add(
        CombatTypeArgument::ENTITY_MOVE,
        vitals::stamina::on_entity_move,
    );
    routes.add(CombatTypeArgument::EVT_BEING_HIT, hit::on_being_hit);
    routes.add(
        CombatTypeArgument::SET_ATTACK_TARGET,
        invoke::on_set_attack_target,
    );
    routes.add(
        CombatTypeArgument::SKILL_ANCHOR_POSITION_NTF,
        invoke::on_skill_anchor,
    );
}

fn schedule_stamina_tick(world: &mut World) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: vitals::stamina::STAMINA_TICK,
        repeat: Repeat::Every(vitals::stamina::STAMINA_TICK),
        owner: world.resource::<WorldState>().root,
        callback: vitals::stamina::stamina_tick,
        payload: 0,
    };
    schedule(world, spec).expect("a wall timer with a non-zero period");
}

/// The client's `PROP_LEVEL`, sent for every creature.
const PROP_LEVEL: u32 = 4001;

/// Fills the fight props, level and life state of a combat entity.
///
/// An HP-less gadget or an NPC has no `Life`, so it shows `LIFE_NONE`.
fn entity_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    if let Some(props) = world.get::<FightProps>(entity) {
        info.fight_prop_list = fight_prop_pairs(props);
    }

    if let Some(level) = world.get::<CreatureLevel>(entity) {
        info.prop_list.push(level_prop(level.0));
    }

    match world.get::<Life>(entity) {
        Some(life) => info.life_state = life.state.code(),
        None if !is_creature(world, entity) => info.life_state = 0,
        None => {}
    }
}

fn level_prop(level: u32) -> PropPair {
    let value = PropValue {
        r#type: PROP_LEVEL,
        val: level.into(),
        value: Some(prop_value::Value::Ival(level.into())),
        ..PropValue::default()
    };
    PropPair {
        r#type: PROP_LEVEL,
        prop_value: Some(value),
        ..PropPair::default()
    }
}

/// An avatar before its first react pass, or a monster whose init failed, stays shown alive.
fn is_creature(world: &World, entity: Entity) -> bool {
    world
        .get::<EntityKind>(entity)
        .is_some_and(|kind| matches!(kind.0, EntityCategory::Avatar | EntityCategory::Monster))
}

#[cfg(test)]
mod tests {
    use open_shen_types::{FightProp, LifeState};

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::Scene;

    #[test]
    fn the_burst_rank_matches_the_game_s_combat_rank() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_COMBAT: LoginRank = LoginRank(550);"));
    }

    #[test]
    fn appear_info_carries_live_hp_and_life_state() {
        let mut scene = Scene::new();
        let mut props = with_base(&[(FightProp::BaseHp, 1000.0)]);
        props.set_cur(FightProp::CurHp, 250.0);
        let monster = scene.monster(props);
        let mut info = SceneEntityInfo {
            life_state: LifeState::Alive.code(),
            ..SceneEntityInfo::default()
        };
        scene.world.get_mut::<Life>(monster).unwrap().state = LifeState::Dead;

        entity_info(&scene.world, monster, &mut info);

        assert_eq!(info.life_state, LifeState::Dead.code());
        let hp = info
            .fight_prop_list
            .iter()
            .find(|pair| pair.prop_type == FightProp::CurHp.code())
            .map(|pair| pair.prop_value);
        assert_eq!(hp, Some(250.0));
    }

    #[test]
    fn an_entity_with_a_creature_level_shows_it_as_prop_level() {
        let mut scene = Scene::new();
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene.world.entity_mut(monster).insert(CreatureLevel(36));
        let mut info = SceneEntityInfo::default();

        entity_info(&scene.world, monster, &mut info);

        let level = PropValue {
            r#type: 4001,
            val: 36,
            value: Some(prop_value::Value::Ival(36)),
            ..PropValue::default()
        };
        let pair = PropPair {
            r#type: 4001,
            prop_value: Some(level),
            ..PropPair::default()
        };
        assert_eq!(info.prop_list, [pair]);
    }

    #[test]
    fn a_gadget_or_npc_without_life_appears_with_life_none() {
        let mut scene = Scene::new();
        for category in [EntityCategory::Gadget, EntityCategory::Npc] {
            let entity = scene.world.spawn(EntityKind(category)).id();
            let mut info = SceneEntityInfo {
                life_state: LifeState::Alive.code(),
                ..SceneEntityInfo::default()
            };

            entity_info(&scene.world, entity, &mut info);

            assert_eq!(info.life_state, 0, "{category:?}");
            assert!(info.fight_prop_list.is_empty());
        }
    }

    #[test]
    fn an_avatar_or_monster_without_life_keeps_the_default_life_state() {
        let mut scene = Scene::new();
        for category in [EntityCategory::Avatar, EntityCategory::Monster] {
            let entity = scene.world.spawn(EntityKind(category)).id();
            let mut info = SceneEntityInfo {
                life_state: LifeState::Alive.code(),
                ..SceneEntityInfo::default()
            };

            entity_info(&scene.world, entity, &mut info);

            assert_eq!(info.life_state, LifeState::Alive.code(), "{category:?}");
        }
    }
}
