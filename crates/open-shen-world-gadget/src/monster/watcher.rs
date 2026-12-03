//! `ServerFinishWatcherMixin`: a monster's death steps a watcher of each player it engaged.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ConfigMixin, KillSelfType, MixinParams};
use open_shen_types::{ElementType, Uid};
use open_shen_world_ability::{ExecCtx, ExecError, MixinSlot, PredicateCtx, run_predicates};
use open_shen_world_combat::{AttackConfig, CreatureDied, HitCalc};
use tracing::debug;

use crate::monster::Monster;
use crate::monster::death::hated_by;

/// Official `tryAddWatcherProgress(watcher_id, 1)`; the seam hands it to player-watcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatcherProgressAdded {
    pub uid: Uid,
    pub watcher_id: u32,
}

impl Event for WatcherProgressAdded {}

/// Official `AbilityServerFinishWatcherMixin::onKill`; despite the name it adds one step.
pub(crate) fn finish_watcher_on_kill(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
    died: &CreatureDied,
) -> Result<(), ExecError> {
    let MixinParams::FinishWatcher(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let monster = ctx.entity;
    if world.get::<Monster>(monster).is_none() || died.kill_self_type == KillSelfType::Disappear {
        return Ok(());
    }

    let watcher_id = params.watcher_id;
    if !killer_passes(world, ctx, mixin, died) {
        debug!("{monster}: watcher {watcher_id} predicates not met by the kill");
        return Ok(());
    }

    for uid in hated_by(world, monster, died.killer) {
        emit(world, WatcherProgressAdded { uid, watcher_id });
    }

    Ok(())
}

/// Official fills only the attack tag of the `AttackResult` the predicates read.
fn killer_passes(world: &World, ctx: &ExecCtx, mixin: &ConfigMixin, died: &CreatureDied) -> bool {
    let attack = AttackConfig {
        attack_tag: died.attack_tag.clone().unwrap_or_default(),
        ..AttackConfig::default()
    };
    let hit = HitCalc {
        attacker: died.killer_entity.unwrap_or(ctx.entity),
        defender: ctx.entity,
        element: ElementType::None,
        anim_event_id: String::new(),
        attack,
        clamp: None,
        client_damage: 0.0,
        damage: 0.0,
        force_angle: 0.0,
        entity_angle: 0.0,
        unresolved: None,
    };
    let predicate_ctx = PredicateCtx {
        exec: ctx,
        target: died.killer_entity,
        attack_angle: None,
        hit: Some(&hit),
        heal_tag: None,
    };
    run_predicates(world, &predicate_ctx, &mixin.predicates)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use open_shen_resources::{
        AbilityConfigs, AbilityTables, ActionTarget, ConfigAbility, ConfigPredicate,
        ConfigTypeName, FinishWatcherParams, KillSelfType, LocalId, MixinKind, MixinParams,
        PredicateKind, PredicateParams, Site,
    };
    use open_shen_types::{AbilityHash, Vec3};
    use open_shen_world_ability::{DEFAULT_OVERRIDE, Origin, add_ability};
    use open_shen_world_combat::HpReason;

    use super::*;
    use crate::ability::on_creature_died;
    use crate::monster::alert::MonsterAlert;
    use crate::testing::{GUEST, HILI, Harness, OWNER, pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const ON_KILL: AbilityHash = AbilityHash::of("Test_FinishWatcher");
    const WATCHER: u32 = 82274;
    const SELF_DAMAGE: &str = "Monster_Natsaurus_Hookwalker_Primo_SelfDamage";

    fn camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn tables(predicates: Vec<ConfigPredicate>) -> AbilityTables {
        let mixin = Site::Mixin(ConfigMixin {
            kind: MixinKind::ServerFinishWatcher,
            type_name: ConfigTypeName("ServerFinishWatcherMixin".into()),
            predicates,
            params: MixinParams::FinishWatcher(FinishWatcherParams {
                watcher_id: WATCHER,
            }),
        });
        let site = LocalId::AbilityMixin {
            mixin: 0,
            config: 0,
            action: 0,
        };
        let config = ConfigAbility {
            name: "Test_FinishWatcher".to_owned(),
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

    /// A hilichurl holding the mixin, `OWNER` beside it and `GUEST` on its alert list.
    fn fixture(predicates: Vec<ConfigPredicate>) -> (Harness, Entity, Entity) {
        let mut data = pack();
        data.set_ability(tables(predicates));
        let source = camp();
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let guest_avatar = harness.enter(GUEST, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        let world = &mut harness.world;
        world
            .entity_mut(monster)
            .insert(MonsterAlert(BTreeSet::from([guest_avatar])));
        add_ability(world, monster, ON_KILL, DEFAULT_OVERRIDE, Origin::Config).unwrap();

        (harness, scene, monster)
    }

    fn died(
        scene: Entity,
        entity: Entity,
        tag: &str,
        kill_self_type: KillSelfType,
    ) -> CreatureDied {
        CreatureDied {
            entity,
            scene,
            killer: Some(OWNER),
            killer_entity: None,
            reason: HpReason::SubAbility,
            attack_tag: Some(tag.to_owned()),
            kill_self_type,
            ban_drop: false,
            hit_element: None,
            ability: None,
        }
    }

    fn added(harness: &mut Harness, died: &CreatureDied) -> Vec<WatcherProgressAdded> {
        on_creature_died(&mut harness.world, died);
        harness.settle();
        harness.events::<WatcherProgressAdded>()
    }

    fn step(uid: Uid) -> WatcherProgressAdded {
        WatcherProgressAdded {
            uid,
            watcher_id: WATCHER,
        }
    }

    #[test]
    fn a_killed_monster_steps_the_watcher_of_the_killer_and_each_engaged_player() {
        let (mut harness, scene, monster) = fixture(Vec::new());
        let died = died(scene, monster, "Normal", KillSelfType::None);

        let added = added(&mut harness, &died);

        assert_eq!(added, [step(OWNER), step(GUEST)]);
    }

    #[test]
    fn a_disappear_kill_steps_no_watcher() {
        let (mut harness, scene, monster) = fixture(Vec::new());
        let died = died(scene, monster, "Normal", KillSelfType::Disappear);
        assert!(added(&mut harness, &died).is_empty());
    }

    #[test]
    fn the_predicates_read_the_kills_attack_tag() {
        let tags = ConfigPredicate {
            kind: PredicateKind::AttackTags,
            type_name: ConfigTypeName("ByAttackTags".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Names(vec![SELF_DAMAGE.to_owned()]),
        };
        let (mut harness, scene, monster) = fixture(vec![tags.clone()]);
        let missed = died(scene, monster, "Normal", KillSelfType::None);
        assert!(added(&mut harness, &missed).is_empty());

        let (mut harness, scene, monster) = fixture(vec![tags]);
        let hit = died(scene, monster, SELF_DAMAGE, KillSelfType::None);
        assert_eq!(added(&mut harness, &hit), [step(OWNER), step(GUEST)]);
    }
}
