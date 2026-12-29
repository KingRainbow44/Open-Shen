use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityInvokeEntry, ClientAbilitiesInitFinishCombineNotify, ClientAbilityChangeNotify,
    ClientAbilityInitFinishNotify,
};
use open_shen_types::Uid;
use open_shen_world_scene::enter::{EnterState, Entering};
use open_shen_world_scene::invoke::InvokeCtx;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::{debug, trace, warn};

use crate::exec::mixins::detach_ability;
use crate::grant::{avatar_wanted, insert_avatar_inputs, reconcile};
use crate::instance::ids::InstancedAbilityId;
use crate::instance::{Abilities, InitState};
use crate::invoke::{can_handle, dispatch, invoke_ctx, notify_players, resolve};
use crate::modifier::{AppliedModifier, ModifierKey, ModifierScope, Modifiers, remove_modifier};
use crate::sync::PoseParameters;

/// Caps one entity's init finish, combined or not.
///
/// 3.4 keeps 200 for bosses and takes 50 from the rest, but Nod-Krai gadgets send 57.
const INIT_INVOKES: usize = 200;
const TEAM_INIT_INVOKES: usize = 500;
const COMBINED_ENTITIES: usize = 50;
/// A change notify stops at index 499 and still forwards the whole notify.
const CHANGE_INVOKES: usize = 500;

pub(crate) fn on_init_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: ClientAbilityInitFinishNotify,
) {
    let Some((sender, entity)) = handled_entity(world, ctx, msg.entity_id) else {
        return;
    };

    let cap = if world.get::<TeamEntity>(entity).is_some() {
        TEAM_INIT_INVOKES
    } else {
        INIT_INVOKES
    };

    if msg.invokes.len() > cap {
        warn!(
            "{} init of {entity} has {} invokes, only {cap} handled",
            ctx.uid,
            msg.invokes.len()
        );
    }

    for entry in msg.invokes.iter().take(cap) {
        let Some(target) = resolve(world, sender.scene, entry.entity_id) else {
            continue;
        };
        if can_handle(world, &sender, target) {
            dispatch(world, &sender, target, entry);
        }
    }

    finish_init(world, entity);

    let receivers = others(notify_players(world, &sender, Some(entity), true), ctx.uid);
    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

/// Each entity's invokes dispatch into that entity.
///
/// The notify is forwarded once, whole.
pub(crate) fn on_init_finish_combine(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: ClientAbilitiesInitFinishCombineNotify,
) {
    if msg.entity_invoke_list.len() > COMBINED_ENTITIES {
        warn!(
            "{} combined init names {} entities, only {COMBINED_ENTITIES} handled",
            ctx.uid,
            msg.entity_invoke_list.len()
        );
    }

    let mut receivers: Vec<Uid> = Vec::new();
    for combined in msg.entity_invoke_list.iter().take(COMBINED_ENTITIES) {
        let Some((sender, entity)) = handled_entity(world, ctx, combined.entity_id) else {
            continue;
        };

        dispatch_into(
            world,
            &sender,
            entity,
            combined.invokes.iter().take(INIT_INVOKES),
        );
        finish_init(world, entity);
        for uid in others(notify_players(world, &sender, Some(entity), true), ctx.uid) {
            if !receivers.contains(&uid) {
                receivers.push(uid);
            }
        }
    }

    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

/// Avatars and team entities only.
pub(crate) fn on_ability_change(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: ClientAbilityChangeNotify,
) {
    let Some((sender, entity)) = handled_entity(world, ctx, msg.entity_id) else {
        return;
    };

    if world.get::<Avatar>(entity).is_none() && world.get::<TeamEntity>(entity).is_none() {
        debug!(
            "{} sent an ability change for {entity}, neither avatar nor team",
            ctx.uid
        );
        return;
    }

    if msg.invokes.len() > CHANGE_INVOKES {
        warn!(
            "{} ability change of {entity} has {} invokes, only {CHANGE_INVOKES} handled",
            ctx.uid,
            msg.invokes.len()
        );
    }

    let inited = world
        .get::<Abilities>(entity)
        .is_some_and(|abilities| abilities.init == InitState::Finished);
    if msg.is_init_hash && inited && world.get::<Avatar>(entity).is_some() {
        forget_client_modifiers(world, entity);
    }

    for entry in msg.invokes.iter().take(CHANGE_INVOKES) {
        let Some(target) = resolve(world, sender.scene, entry.entity_id) else {
            continue;
        };
        if can_handle(world, &sender, target) {
            dispatch(world, &sender, target, entry);
        }
    }

    finish_init(world, entity);

    let receivers = others(players_in_scene(world, sender.scene), ctx.uid);
    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

/// The 7.2 client drops a re-inited avatar's modifiers, any parent's, and re-adds what applies.
fn forget_client_modifiers(world: &mut World, entity: Entity) {
    for key in held_modifiers(world, entity) {
        if key.0 == ModifierScope::Ability {
            remove_modifier(world, entity, key);
        }
    }
}

fn held_modifiers(world: &World, entity: Entity) -> Vec<ModifierKey> {
    world
        .get::<Modifiers>(entity)
        .map(|modifiers| modifiers.iter().map(AppliedModifier::key).collect())
        .unwrap_or_default()
}

fn others(mut players: Vec<Uid>, sender: Uid) -> Vec<Uid> {
    players.retain(|uid| *uid != sender);
    players
}

fn handled_entity(world: &World, ctx: &HandlerCtx, entity_id: u32) -> Option<(InvokeCtx, Entity)> {
    let Some(sender) = invoke_ctx(world, ctx) else {
        trace!("ability init from {} outside any scene, dropped", ctx.uid);
        return None;
    };

    let Some(entity) = resolve(world, sender.scene, entity_id) else {
        debug!(
            "ability init from {} for unknown entity {entity_id}",
            ctx.uid
        );
        return None;
    };

    if reloading_own(world, &sender, entity) {
        debug!(
            "ability init from {} for its own {entity} while its entry begins, dropped",
            ctx.uid
        );
        return None;
    }

    if !can_handle(world, &sender, entity) {
        debug!(
            "ability init from {} for {entity} it has no authority over",
            ctx.uid
        );
        return None;
    }

    Some((sender, entity))
}

/// The client unloads its own avatars when an entry begins, so they are out of the scene.
fn reloading_own(world: &World, sender: &InvokeCtx, entity: Entity) -> bool {
    let notified = world
        .get::<Entering>(sender.player)
        .is_some_and(|entering| entering.state == EnterState::Notified);
    notified && owner_of(world, entity).is_some_and(|(owner, _)| owner == sender.player)
}

fn dispatch_into<'a>(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    invokes: impl Iterator<Item = &'a AbilityInvokeEntry>,
) {
    for entry in invokes {
        dispatch(world, sender, entity, entry);
    }
}

/// Run on leave and before each rebuild.
///
/// Global values survive.
pub(crate) fn clear_abilities(world: &mut World, avatar: Entity) {
    for key in held_modifiers(world, avatar) {
        remove_modifier(world, avatar, key);
    }

    let held: Vec<InstancedAbilityId> = world
        .get::<Abilities>(avatar)
        .map(|abilities| abilities.iter().map(|instance| instance.id).collect())
        .unwrap_or_default();
    for id in held {
        detach_ability(world, avatar, id);
    }

    world
        .entity_mut(avatar)
        .remove::<PoseParameters>()
        .insert(Abilities::default());
}

/// On scene entry: cleared, then the embryos of the new scene.
pub(crate) fn rebuild_abilities(world: &mut World, avatar: Entity) {
    clear_abilities(world, avatar);
    insert_avatar_inputs(world, avatar);

    let wanted = avatar_wanted(world, avatar);
    reconcile(world, avatar, &wanted);
}

/// An invoke in the same notify may have killed and despawned the entity.
fn finish_init(world: &mut World, entity: Entity) {
    let Ok(mut entity) = world.get_entity_mut(entity) else {
        return;
    };
    entity.entry::<Abilities>().or_default().into_mut().init = InitState::Finished;
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeArgument, AbilityInvokeEntryHead,
        AbilityMetaBatchGlobalFloatValue, AbilityScalarValueEntry, AbilityString,
        AbilitySyncStateInfo, EntityAbilityInvokeEntry, ForwardType, SceneEntityAppearNotify,
        SceneEntityInfo, VisionType, ability_invoke_entry::AbilityData, ability_scalar_value_entry,
        ability_string,
    };
    use open_shen_resources::{AbilityState, key_hash};
    use open_shen_types::Vec3;
    use open_shen_world_scene::entity::{VisionContext, despawn_entities};
    use open_shen_world_scene::info::build_entity_info;

    use super::*;
    use crate::instance::ids::InstancedModifierId;
    use crate::instance::{DEFAULT_OVERRIDE, Origin, add_ability};
    use crate::invoke::meta::MAX_BATCH_VALUES;
    use crate::modifier::apply_modifier;
    use crate::modifier::state::{AbilityStateChanged, AbilityStates, StateChange};
    use crate::testing::{self, GUARDED, GUEST, Harness, OWNER};
    use crate::values::GlobalValues;

    const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

    fn global(entity_id: u32, name: &str) -> AbilityInvokeEntry {
        let value = AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Str(name.to_owned())),
                ..AbilityString::default()
            }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(1.0)),
            ..AbilityScalarValueEntry::default()
        };
        AbilityInvokeEntry {
            entity_id,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ability_data: AbilityData::AbilityMetaGlobalFloatValue(value),
            ..AbilityInvokeEntry::default()
        }
    }

    fn globals(harness: &Harness, entity: Entity) -> usize {
        harness
            .world
            .get::<GlobalValues>(entity)
            .map_or(0, |values| values.iter().count())
    }

    fn init_state(harness: &Harness, entity: Entity) -> InitState {
        harness
            .world
            .get::<Abilities>(entity)
            .map_or(InitState::Pending, |abilities| abilities.init)
    }

    #[test]
    fn finishing_an_entity_an_invoke_despawned_is_a_no_op() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        world.despawn(entity);

        finish_init(&mut world, entity);
    }

    #[test]
    fn init_finish_dispatches_then_forwards_once() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let id = harness.entity_id(avatar);
        let msg = ClientAbilityInitFinishNotify {
            entity_id: id,
            invokes: vec![global(id, "A"), global(id, "B")],
            ..ClientAbilityInitFinishNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_init_finish(&mut harness.world, &ctx, msg.clone());

        assert_eq!(globals(&harness, avatar), 2);
        assert_eq!(init_state(&harness, avatar), InitState::Finished);
        let sent = harness.sent::<ClientAbilityInitFinishNotify>();
        assert_eq!(sent, [(Recipient::Players(vec![GUEST]), msg)]);
        assert!(harness.sent::<AbilityInvocationsNotify>().is_empty());
    }

    fn scalar(key: &str, value: f32) -> AbilityScalarValueEntry {
        // The client sends hashes and leaves a zero out.
        let sent = (value != 0.0).then_some(ability_scalar_value_entry::Value::FloatValue(value));
        AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Hash(key_hash(key).0.0)),
                ..AbilityString::default()
            }),
            value: sent,
            ..AbilityScalarValueEntry::default()
        }
    }

    fn batch(entity_id: u32, values: &[(&str, f32)]) -> AbilityInvokeEntry {
        let values = AbilityMetaBatchGlobalFloatValue {
            value_list: values
                .iter()
                .map(|&(key, value)| scalar(key, value))
                .collect(),
            ..AbilityMetaBatchGlobalFloatValue::default()
        };
        AbilityInvokeEntry {
            entity_id,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ability_data: AbilityData::AbilityMetaBatchGlobalFloatValue(values),
            ..AbilityInvokeEntry::default()
        }
    }

    const POLE: &str = "GV_NK_SingleMag_Pole_1";
    const FIELD_TYPE: &str = "GV_NK_SingleMag_FieldType_1";
    const SCALE_LENGTH: &str = "GV_NK_SingleMag_ScaleLength_1";
    const HOST_ONLY: &str = "GV_NK_SingleMag_HostOnly";
    const IS_RUIN: &str = "_Is_MagneticRuin";

    /// What a client reports of a blue magnetic ruin, gadget 73045045, at first sight.
    fn ruin_init(entity_id: u32) -> ClientAbilityInitFinishNotify {
        let host_only = AbilityInvokeEntry {
            entity_id,
            ability_data: AbilityData::AbilityMetaGlobalFloatValue(scalar(HOST_ONLY, 0.0)),
            ..AbilityInvokeEntry::default()
        };

        ClientAbilityInitFinishNotify {
            entity_id,
            invokes: vec![
                batch(entity_id, &[(POLE, 2.0), (FIELD_TYPE, 0.0)]),
                batch(entity_id, &[(SCALE_LENGTH, 1.0)]),
                host_only,
                global(entity_id, IS_RUIN),
            ],
            ..ClientAbilityInitFinishNotify::default()
        }
    }

    /// The host's world with a ruin its client has initialised.
    fn seen_ruin() -> (Harness, Entity, Entity) {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let ruin = harness.gadget(scene, OWNER);
        let msg = ruin_init(harness.entity_id(ruin));
        let ctx = harness.ctx(OWNER);
        on_init_finish(&mut harness.world, &ctx, msg);
        harness.clear_sent();

        (harness, scene, ruin)
    }

    /// The value the state gives a client that sees the entity again.
    fn synced(state: &AbilitySyncStateInfo, name: &str) -> Option<f32> {
        let key = Some(ability_string::Type::Hash(key_hash(name).0.0));
        let mut entries = state.dynamic_value_map.iter();
        let entry = entries.find(|entry| entry.key.as_ref().is_some_and(|k| k.r#type == key))?;
        match entry.value {
            Some(ability_scalar_value_entry::Value::FloatValue(value)) => Some(value),
            _ => None,
        }
    }

    fn appear_state(info: SceneEntityInfo) -> AbilitySyncStateInfo {
        info.entity_authority_info.unwrap().ability_info.unwrap()
    }

    #[test]
    fn a_ruin_seen_again_carries_every_value_its_abilities_copied() {
        let (harness, _, ruin) = seen_ruin();

        let state = appear_state(build_entity_info(&harness.world, ruin));

        assert!(state.is_inited);
        let expected = [
            (POLE, 2.0),
            (FIELD_TYPE, 0.0),
            (SCALE_LENGTH, 1.0),
            (HOST_ONLY, 0.0),
            (IS_RUIN, 1.0),
        ];
        for (name, value) in expected {
            assert_eq!(synced(&state, name), Some(value), "{name}");
        }
        assert_eq!(state.dynamic_value_map.len(), expected.len());
    }

    #[test]
    fn a_copied_value_changed_since_is_seen_again_as_changed() {
        let (mut harness, _, ruin) = seen_ruin();
        let mut switched = global(harness.entity_id(ruin), POLE);
        switched.ability_data = AbilityData::AbilityMetaGlobalFloatValue(scalar(POLE, 1.0));
        let msg = AbilityInvocationsNotify {
            invokes: vec![switched],
            ..AbilityInvocationsNotify::default()
        };

        harness.ability_invoke(OWNER, msg);

        let state = appear_state(build_entity_info(&harness.world, ruin));
        assert_eq!(synced(&state, POLE), Some(1.0));
        assert_eq!(synced(&state, SCALE_LENGTH), Some(1.0));
    }

    #[test]
    fn a_guest_who_comes_later_sees_the_ruin_as_the_host_does() {
        let (mut harness, scene, ruin) = seen_ruin();
        let host = appear_state(build_entity_info(&harness.world, ruin));

        harness.enter(GUEST, scene, Vec3::ZERO);

        let id = harness.entity_id(ruin);
        let appears = harness.sent::<SceneEntityAppearNotify>();
        let guest = appears
            .into_iter()
            .filter(|(to, _)| *to == Recipient::Player(GUEST))
            .flat_map(|(_, notify)| notify.entity_list)
            .find(|info| info.entity_id == id)
            .map(appear_state)
            .unwrap();
        assert_eq!(guest, host);
        assert_eq!(synced(&guest, FIELD_TYPE), Some(0.0));
    }

    #[test]
    fn a_batch_far_past_any_list_of_the_configs_writes_nothing() {
        let (mut harness, _, ruin) = seen_ruin();
        let id = harness.entity_id(ruin);
        let names: Vec<String> = (0..=MAX_BATCH_VALUES).map(|n| format!("GV_{n}")).collect();
        let values: Vec<(&str, f32)> = names.iter().map(|name| (name.as_str(), 1.0)).collect();
        let (full, last) = (&values[..MAX_BATCH_VALUES], &values[MAX_BATCH_VALUES]);

        for sent in [&values[..], full] {
            let msg = AbilityInvocationsNotify {
                invokes: vec![batch(id, sent)],
                ..AbilityInvocationsNotify::default()
            };
            harness.ability_invoke(OWNER, msg);
        }

        let state = appear_state(build_entity_info(&harness.world, ruin));
        assert_eq!(synced(&state, last.0), None);
        assert_eq!(synced(&state, full[0].0), Some(1.0));
    }

    #[test]
    fn a_batch_never_writes_a_server_value() {
        let (mut harness, _, ruin) = seen_ruin();
        let id = harness.entity_id(ruin);
        let key = "SGV_Test";
        let mut named = scalar(key, 5.0);
        named.key = Some(AbilityString {
            r#type: Some(ability_string::Type::Str(key.to_owned())),
            ..AbilityString::default()
        });
        let values = AbilityMetaBatchGlobalFloatValue {
            value_list: vec![named, scalar(SCALE_LENGTH, 3.0)],
            ..AbilityMetaBatchGlobalFloatValue::default()
        };
        let mut entry = batch(id, &[]);
        entry.ability_data = AbilityData::AbilityMetaBatchGlobalFloatValue(values);

        harness.ability_invoke(
            OWNER,
            AbilityInvocationsNotify {
                invokes: vec![entry],
                ..AbilityInvocationsNotify::default()
            },
        );

        let state = appear_state(build_entity_info(&harness.world, ruin));
        assert_eq!(synced(&state, key), None);
        assert_eq!(synced(&state, SCALE_LENGTH), Some(3.0));
    }

    #[test]
    fn init_finish_caps_invokes_by_entity_kind() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        let ctx = harness.ctx(OWNER);
        for (entity, cap) in [(avatar, INIT_INVOKES), (team, TEAM_INIT_INVOKES)] {
            let id = harness.entity_id(entity);
            let invokes = (0..=cap)
                .map(|index| global(id, &format!("K{index}")))
                .collect();
            let msg = ClientAbilityInitFinishNotify {
                entity_id: id,
                invokes,
                ..ClientAbilityInitFinishNotify::default()
            };

            on_init_finish(&mut harness.world, &ctx, msg);

            assert_eq!(globals(&harness, entity), cap);
        }
    }

    #[test]
    fn init_finish_from_a_non_authority_is_ignored() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let id = harness.entity_id(avatar);
        let msg = ClientAbilityInitFinishNotify {
            entity_id: id,
            invokes: vec![global(id, "A")],
            ..ClientAbilityInitFinishNotify::default()
        };

        let ctx = harness.ctx(GUEST);
        on_init_finish(&mut harness.world, &ctx, msg);

        assert_eq!(globals(&harness, avatar), 0);
        assert_eq!(init_state(&harness, avatar), InitState::Pending);
        assert!(harness.sent::<ClientAbilityInitFinishNotify>().is_empty());
    }

    #[test]
    fn combined_init_finishes_every_entity_and_forwards_once() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let monster = harness.monster(scene, OWNER);
        harness.clear_sent();
        let combined = |entity: Entity, harness: &Harness| {
            let id = harness.entity_id(entity);
            EntityAbilityInvokeEntry {
                entity_id: id,
                invokes: vec![global(id, "A")],
                ..EntityAbilityInvokeEntry::default()
            }
        };

        let msg = ClientAbilitiesInitFinishCombineNotify {
            entity_invoke_list: vec![combined(avatar, &harness), combined(monster, &harness)],
            ..ClientAbilitiesInitFinishCombineNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_init_finish_combine(&mut harness.world, &ctx, msg.clone());

        for entity in [avatar, monster] {
            assert_eq!(globals(&harness, entity), 1);
            assert_eq!(init_state(&harness, entity), InitState::Finished);
        }

        let sent = harness.sent::<ClientAbilitiesInitFinishCombineNotify>();
        assert_eq!(sent, [(Recipient::Players(vec![GUEST]), msg)]);
    }

    #[test]
    fn a_team_entity_init_finish_reaches_the_other_players() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(GUEST, scene);
        harness.clear_sent();
        let msg = ClientAbilityInitFinishNotify {
            entity_id: harness.entity_id(team),
            ..ClientAbilityInitFinishNotify::default()
        };

        let ctx = harness.ctx(GUEST);
        on_init_finish(&mut harness.world, &ctx, msg.clone());

        assert_eq!(
            harness.sent::<ClientAbilityInitFinishNotify>(),
            [(Recipient::Players(vec![OWNER]), msg)]
        );
    }

    #[test]
    fn a_team_entity_change_notify_reaches_every_other_scene_player() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        harness.clear_sent();
        let msg = ClientAbilityChangeNotify {
            entity_id: harness.entity_id(team),
            ..ClientAbilityChangeNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_ability_change(&mut harness.world, &ctx, msg.clone());

        assert_eq!(
            harness.sent::<ClientAbilityChangeNotify>(),
            [(Recipient::Players(vec![GUEST]), msg)]
        );
    }

    #[test]
    fn a_change_notify_handles_its_first_500_invokes_and_finishes_init() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        harness.clear_sent();
        let id = harness.entity_id(team);
        let msg = ClientAbilityChangeNotify {
            entity_id: id,
            invokes: (0..=CHANGE_INVOKES)
                .map(|index| global(id, &format!("K{index}")))
                .collect(),
            ..ClientAbilityChangeNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_ability_change(&mut harness.world, &ctx, msg.clone());

        assert_eq!(globals(&harness, team), CHANGE_INVOKES);
        assert_eq!(init_state(&harness, team), InitState::Finished);
        assert_eq!(
            harness.sent::<ClientAbilityChangeNotify>(),
            [(Recipient::Players(vec![GUEST]), msg)]
        );
    }

    /// Gives `holder` client modifier 7 and server buff modifier 8.
    fn hold_modifiers(harness: &mut Harness, holder: Entity) {
        let client = add_ability(
            &mut harness.world,
            holder,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let own = testing::modifier(holder, client, 7);
        let buff = AppliedModifier {
            scope: ModifierScope::ServerBuff,
            ..testing::modifier(holder, client, 8)
        };

        apply_modifier(&mut harness.world, holder, own).unwrap();
        apply_modifier(&mut harness.world, holder, buff).unwrap();
    }

    fn avatar_with_modifiers(harness: &mut Harness) -> Entity {
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        hold_modifiers(harness, avatar);

        avatar
    }

    fn reinit(harness: &mut Harness, entity: Entity) {
        let msg = ClientAbilityChangeNotify {
            entity_id: harness.entity_id(entity),
            is_init_hash: true,
            ..ClientAbilityChangeNotify::default()
        };
        let ctx = harness.ctx(OWNER);
        on_ability_change(&mut harness.world, &ctx, msg);
    }

    #[test]
    fn a_reinit_of_an_inited_avatar_drops_its_client_modifiers_but_not_server_buffs() {
        let mut harness = Harness::new();
        let avatar = avatar_with_modifiers(&mut harness);
        finish_init(&mut harness.world, avatar);

        reinit(&mut harness, avatar);

        let buff = (ModifierScope::ServerBuff, InstancedModifierId(8));
        assert_eq!(held_modifiers(&harness.world, avatar), [buff]);
    }

    #[test]
    fn a_first_init_hash_or_a_plain_change_keeps_the_modifiers() {
        let mut harness = Harness::new();
        let avatar = avatar_with_modifiers(&mut harness);

        reinit(&mut harness, avatar);
        assert_eq!(held_modifiers(&harness.world, avatar).len(), 2);
        let plain = ClientAbilityChangeNotify {
            entity_id: harness.entity_id(avatar),
            ..ClientAbilityChangeNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_ability_change(&mut harness.world, &ctx, plain);

        assert_eq!(held_modifiers(&harness.world, avatar).len(), 2);
    }

    #[test]
    fn a_reinit_of_an_inited_team_entity_keeps_its_modifiers() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        hold_modifiers(&mut harness, team);
        finish_init(&mut harness.world, team);

        reinit(&mut harness, team);

        assert_eq!(held_modifiers(&harness.world, team).len(), 2);
    }

    #[test]
    fn removals_sent_while_a_reload_begins_leave_the_avatar_whole() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let held: Vec<InstancedAbilityId> = harness
            .world
            .get::<Abilities>(avatar)
            .unwrap()
            .iter()
            .map(|instance| instance.id)
            .collect();
        assert!(!held.is_empty());
        let player = harness.player(OWNER);
        open_shen_world_scene::enter::jump_in_place(&mut harness.world, player)
            .unwrap()
            .unwrap();
        let id = harness.entity_id(avatar);
        let removals = held
            .iter()
            .map(|ability| AbilityInvokeEntry {
                entity_id: id,
                forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
                head: Some(AbilityInvokeEntryHead {
                    instanced_ability_id: ability.0,
                    ..AbilityInvokeEntryHead::default()
                }),
                ability_data: AbilityData::Raw {
                    argument: AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
                    origin: 0,
                    bytes: Vec::new(),
                },
                ..AbilityInvokeEntry::default()
            })
            .collect();
        let msg = ClientAbilityChangeNotify {
            entity_id: id,
            invokes: removals,
            ..ClientAbilityChangeNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_ability_change(&mut harness.world, &ctx, msg);

        let abilities = harness.world.get::<Abilities>(avatar).unwrap();
        assert_eq!(abilities.iter().count(), held.len());
    }

    #[test]
    fn an_avatar_leaving_its_scene_drops_its_ability_state_but_keeps_global_values() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let client = add_ability(
            &mut harness.world,
            avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let guard = AppliedModifier {
            state: Some(AbilityState::Invincible),
            ..testing::modifier(avatar, client, 7)
        };

        apply_modifier(&mut harness.world, avatar, guard).unwrap();
        let id = harness.entity_id(avatar);
        let ctx = harness.ctx(OWNER);
        let msg = ClientAbilityInitFinishNotify {
            entity_id: id,
            invokes: vec![global(id, "Kept")],
            ..ClientAbilityInitFinishNotify::default()
        };

        on_init_finish(&mut harness.world, &ctx, msg);
        harness
            .world
            .entity_mut(avatar)
            .insert(PoseParameters::default());

        despawn_entities(&mut harness.world, &[avatar], MISS);
        harness.settle();

        let states = harness.world.get::<AbilityStates>(avatar).unwrap();
        assert!(!states.has(AbilityState::Invincible));
        let removed = harness.events::<AbilityStateChanged>();
        assert_eq!(removed.last().unwrap().change, StateChange::Removed);
        let sync = crate::sync::ability_sync_state(&harness.world, avatar);
        assert!(sync.applied_modifiers.is_empty() && !sync.is_inited);
        assert_eq!(sync.dynamic_value_map.len(), 1);
        let block = crate::sync::ability_control_block(&harness.world, avatar);
        assert!(
            block.ability_embryo_list.is_empty(),
            "rebuilt on the next entry"
        );
        assert!(harness.world.get::<PoseParameters>(avatar).is_none());
        let abilities = harness.world.get::<Abilities>(avatar).unwrap();
        assert!(abilities.get(client).is_none());
    }

    #[test]
    fn a_change_notify_for_a_monster_is_ignored() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let monster = harness.monster(scene, OWNER);
        harness.clear_sent();
        let ctx = harness.ctx(OWNER);
        let change = |entity: Entity, harness: &Harness| {
            let id = harness.entity_id(entity);
            ClientAbilityChangeNotify {
                entity_id: id,
                invokes: vec![global(id, "A")],
                ..ClientAbilityChangeNotify::default()
            }
        };

        let ignored = change(monster, &harness);
        on_ability_change(&mut harness.world, &ctx, ignored);
        assert_eq!(globals(&harness, monster), 0);
        assert!(harness.sent::<ClientAbilityChangeNotify>().is_empty());

        let msg = change(avatar, &harness);
        on_ability_change(&mut harness.world, &ctx, msg.clone());
        assert_eq!(globals(&harness, avatar), 1);
        assert_eq!(
            harness.sent::<ClientAbilityChangeNotify>(),
            [(Recipient::Players(vec![GUEST]), msg)]
        );
    }
}
