use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityInvocationFailNotify, AbilityInvocationFixedNotify, AbilityInvocationsNotify,
    AbilityInvokeEntry, ForwardType,
};
use open_shen_types::{EntityCategory, EntityId, PeerId, Uid};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::{
    InvokeCtx, controls, forward_rule, group_receivers, recipients,
};
use open_shen_world_scene::peer::Peer;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};
use open_shen_world_scene::team::current_avatar;
use tracing::{debug, trace, warn};

use crate::error::AbilityError;
use crate::exec::{self, ExecError};
use crate::meta;

/// Official `onAbilityInvocationsNotify` refuses a notify of more entries, whole.
pub(crate) const MAX_INVOKES: usize = 49;

pub(crate) fn on_ability_invocations(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: AbilityInvocationsNotify,
) {
    handle_invokes(world, ctx, msg.invokes);
}

/// The six named entries in field order, forwarded as one `AbilityInvocationsNotify`.
pub(crate) fn on_ability_invocation_fixed(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: AbilityInvocationFixedNotify,
) {
    let invokes = [
        msg.invoke1st,
        msg.invoke2nd,
        msg.invoke3rd,
        msg.invoke4th,
        msg.invoke5th,
        msg.invoke6th,
    ];
    handle_invokes(world, ctx, invokes.into_iter().flatten().collect());
}

fn handle_invokes(world: &mut World, ctx: &HandlerCtx, invokes: Vec<AbilityInvokeEntry>) {
    let Some(sender) = invoke_ctx(world, ctx) else {
        trace!(
            "ability invocations from {} outside any scene, dropped",
            ctx.uid
        );
        return;
    };
    if invokes.len() > MAX_INVOKES {
        static TOO_MANY: AtomicU32 = AtomicU32::new(0);
        let count = TOO_MANY.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!(
                "{} sent {} ability invokes in one notify, dropped ({count} so far)",
                ctx.uid,
                invokes.len()
            );
        }
        return;
    }

    let targets: Vec<Option<Entity>> = invokes
        .iter()
        .map(|entry| resolve(world, sender.scene, entry.entity_id))
        .collect();
    forward(world, &sender, &invokes, &targets);
    for (entry, target) in invokes.iter().zip(targets) {
        let Some(entity) = target else {
            trace!(
                "ability invoke for unknown entity {:#x} from {}, not dispatched",
                entry.entity_id, sender.uid
            );
            continue;
        };
        if entry.is_ignore_auth || can_handle(world, &sender, entity) {
            dispatch(world, &sender, entity, entry);
        }
    }
}

pub(crate) fn invoke_ctx(world: &World, ctx: &HandlerCtx) -> Option<InvokeCtx> {
    let presence = world.get::<ScenePresence>(ctx.player)?;
    let Peer(peer) = *world.get::<Peer>(ctx.player)?;
    Some(InvokeCtx {
        uid: ctx.uid,
        player: ctx.player,
        scene: presence.scene,
        peer,
    })
}

pub(crate) fn resolve(world: &World, scene: Entity, raw: u32) -> Option<Entity> {
    entity_by_id(world, scene, EntityId::from_raw(raw))
}

/// One `AbilityInvocationsNotify` per group of receivers owed the same entries, before dispatch.
fn forward(
    world: &mut World,
    sender: &InvokeCtx,
    invokes: &[AbilityInvokeEntry],
    targets: &[Option<Entity>],
) {
    let lists: Vec<Vec<Uid>> = invokes
        .iter()
        .zip(targets)
        .map(|(entry, target)| {
            if matches!(
                entry.forward_type,
                ForwardType::TO_PEER | ForwardType::TO_PEERS
            ) {
                let peers: Vec<PeerId> = (entry.forward_peer != 0)
                    .then_some(PeerId(entry.forward_peer))
                    .into_iter()
                    .collect();
                return recipients(world, sender.uid, None, entry.forward_type, &peers);
            }

            let players = notify_players(world, sender, *target, !entry.is_ignore_auth);
            forward_rule(entry.forward_type, sender.uid, &players, &[])
        })
        .collect();
    for (receivers, indexes) in group_receivers(&lists) {
        let notify = AbilityInvocationsNotify {
            invokes: indexes
                .iter()
                .map(|index| invokes[*index].clone())
                .collect(),
            ..AbilityInvocationsNotify::default()
        };
        send(world, Recipient::Players(receivers), notify);
    }
}

/// Official `getCreatureNotifyPlayerUid`: avatars and unknown ids use the sender's current avatar.
pub(crate) fn notify_players(
    world: &World,
    sender: &InvokeCtx,
    target: Option<Entity>,
    should_be_authority: bool,
) -> Vec<Uid> {
    if should_be_authority && target.is_some_and(|entity| !controls(world, sender, entity)) {
        return Vec::new();
    }

    let category = target.and_then(|entity| category_of(world, entity));
    let about = match category {
        Some(EntityCategory::Team | EntityCategory::MpLevel | EntityCategory::PlayTeamEntity) => {
            return players_in_scene(world, sender.scene);
        }
        Some(EntityCategory::Avatar | EntityCategory::MassiveEntity) | None => {
            current_avatar(world, sender.player)
        }
        Some(_) => target,
    };
    about.map_or_else(Vec::new, |entity| viewers_of(world, entity))
}

/// Official `canHandleAbilityInvoke`: weather, scene and team entities for anyone, else authority.
pub(crate) fn can_handle(world: &World, sender: &InvokeCtx, entity: Entity) -> bool {
    if matches!(
        category_of(world, entity),
        Some(EntityCategory::Weather | EntityCategory::Scene | EntityCategory::Team)
    ) {
        return true;
    }
    controls(world, sender, entity)
}

/// The scene root is official's `SceneEntity`, never in sight, so nobody views it.
fn category_of(world: &World, entity: Entity) -> Option<EntityCategory> {
    if world.get::<SceneRoot>(entity).is_some() {
        return Some(EntityCategory::Scene);
    }
    world.get::<EntityKind>(entity).map(|kind| kind.0)
}

/// Official `dispatchSingleAbilityInvoke`; a failure answers `AbilityInvocationFailNotify`.
pub(crate) fn dispatch(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    entry: &AbilityInvokeEntry,
) {
    if world.get::<SceneRoot>(entity).is_some() {
        trace!(
            "scene ability invoke {:?} from {} dispatched",
            entry.ability_data.argument(),
            sender.uid
        );
    }

    // Official `serverCommonInvokeHandler` takes every entry with a non-zero `local_id`.
    let result = if entry.head.as_ref().is_some_and(|head| head.local_id != 0) {
        exec::run_site(world, sender, entity, entry)
    } else {
        meta::handle(world, sender, entity, entry)
    };
    let error = match result {
        Ok(()) => return,
        Err(unseen @ ExecError::Ability(AbilityError::Unseen(..))) => {
            debug!(
                "{:?} from {}: {unseen}",
                entry.ability_data.argument(),
                sender.uid
            );
            return;
        }
        Err(error) => error,
    };

    debug!(
        "{:?} from {} on {entity} failed: {error}",
        entry.ability_data.argument(),
        sender.uid
    );
    let notify = AbilityInvocationFailNotify {
        invoke: Some(entry.clone()),
        reason: error.to_string(),
        entity_id: entry.entity_id,
        ..AbilityInvocationFailNotify::default()
    };
    send(world, Recipient::Player(sender.uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityFloatValue, AbilityInvokeArgument, AbilityInvokeEntryHead,
        AbilityMetaModifierChange, AbilityMetaModifierDurabilityChange, AbilityScalarValueEntry,
        AbilityString, ForwardType, ModifierAction, ability_invoke_entry::AbilityData,
        ability_scalar_value_entry, ability_string,
    };
    use open_shen_proto::{Command, Packet, Version};
    use open_shen_resources::{AbilityState, key_hash};
    use open_shen_types::Vec3;
    use open_shen_world_scene::ids::{InScene, SCENE_ENTITY_ID};

    use super::*;
    use crate::ids::InstancedAbilityId;
    use crate::instance::Abilities;
    use crate::modifier::Modifiers;
    use crate::state::AbilityStates;
    use crate::testing::{GUEST, Harness, OWNER, SWORD};
    use crate::values::GlobalValues;

    fn global(entity_id: u32, name: &str, forward: ForwardType) -> AbilityInvokeEntry {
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
            forward_type: forward,
            ability_data: AbilityData::AbilityMetaGlobalFloatValue(value),
            ..AbilityInvokeEntry::default()
        }
    }

    fn raw(entity_id: u32, argument: AbilityInvokeArgument) -> AbilityInvokeEntry {
        AbilityInvokeEntry {
            entity_id,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ability_data: AbilityData::Raw {
                argument,
                origin: 72,
                bytes: vec![8, 1],
            },
            ..AbilityInvokeEntry::default()
        }
    }

    /// A meta entry on unseen instance 40, modifier 4.
    fn on_unseen(entity_id: u32, ability_data: AbilityData) -> AbilityInvokeEntry {
        AbilityInvokeEntry {
            entity_id,
            head: Some(AbilityInvokeEntryHead {
                instanced_ability_id: 40,
                instanced_modifier_id: 4,
                ..AbilityInvokeEntryHead::default()
            }),
            ability_data,
            ..AbilityInvokeEntry::default()
        }
    }

    fn notify(invokes: Vec<AbilityInvokeEntry>) -> AbilityInvocationsNotify {
        AbilityInvocationsNotify {
            invokes,
            ..AbilityInvocationsNotify::default()
        }
    }

    fn has_global(harness: &Harness, entity: Entity, name: &str) -> bool {
        harness
            .world
            .get::<GlobalValues>(entity)
            .is_some_and(|values| values.get(key_hash(name)).is_some())
    }

    #[test]
    fn a_notify_of_more_than_49_entries_is_dropped_whole() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let id = harness.entity_id(avatar);
        harness.clear_sent();

        let entries = |count| {
            (0..count)
                .map(|_| global(id, "Charge", ForwardType::TO_ALL))
                .collect()
        };
        harness.ability_invoke(OWNER, notify(entries(50)));
        assert!(harness.sent::<AbilityInvocationsNotify>().is_empty());
        assert!(!has_global(&harness, avatar, "Charge"));

        harness.ability_invoke(OWNER, notify(entries(49)));
        assert_eq!(
            harness.sent::<AbilityInvocationsNotify>()[0]
                .1
                .invokes
                .len(),
            49
        );
        assert!(has_global(&harness, avatar, "Charge"));
    }

    #[test]
    fn a_non_authority_invoke_is_neither_forwarded_nor_dispatched() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let monster = harness.monster(scene, OWNER);
        let id = harness.entity_id(monster);
        harness.clear_sent();

        harness.ability_invoke(
            GUEST,
            notify(vec![global(id, "Guest", ForwardType::TO_ALL_EXCEPT_CUR)]),
        );
        assert!(harness.sent::<AbilityInvocationsNotify>().is_empty());
        assert!(!has_global(&harness, monster, "Guest"));

        harness.ability_invoke(
            OWNER,
            notify(vec![global(id, "Owner", ForwardType::TO_ALL_EXCEPT_CUR)]),
        );
        assert!(has_global(&harness, monster, "Owner"));
    }

    #[test]
    fn an_ignore_auth_invoke_is_forwarded_and_dispatched_for_any_sender() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let monster = harness.monster(scene, OWNER);
        harness.clear_sent();
        let mut entry = global(
            harness.entity_id(monster),
            "Guest",
            ForwardType::TO_ALL_EXCEPT_CUR,
        );
        entry.is_ignore_auth = true;

        harness.ability_invoke(GUEST, notify(vec![entry.clone()]));

        assert!(has_global(&harness, monster, "Guest"));
        assert_eq!(
            harness.sent::<AbilityInvocationsNotify>(),
            [(Recipient::Players(vec![OWNER]), notify(vec![entry]))]
        );
    }

    #[test]
    fn team_entity_invokes_are_dispatched_for_any_sender() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);

        let entry = global(harness.entity_id(team), "Team", ForwardType::TO_ALL);
        harness.ability_invoke(GUEST, notify(vec![entry]));

        assert!(has_global(&harness, team, "Team"));
    }

    #[test]
    fn the_category_comes_from_the_entity_kind_not_the_id_bits() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let in_scene = InScene {
            scene,
            id: EntityId::from_raw(0xA030_0444),
        };
        let arrow = harness
            .world
            .spawn((in_scene, EntityKind(EntityCategory::Gadget)))
            .id();

        assert_eq!(
            category_of(&harness.world, arrow),
            Some(EntityCategory::Gadget)
        );
    }

    #[test]
    fn a_team_entity_invoke_reaches_every_player_in_the_scene() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        harness.clear_sent();

        let entry = global(harness.entity_id(team), "Team", ForwardType::TO_ALL);
        harness.ability_invoke(OWNER, notify(vec![entry.clone()]));

        assert_eq!(
            harness.sent::<AbilityInvocationsNotify>(),
            [(Recipient::Players(vec![OWNER, GUEST]), notify(vec![entry]))]
        );
    }

    #[test]
    fn an_off_field_avatar_invoke_reaches_the_current_avatar_viewers() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let benched = harness.off_field_avatar(OWNER, scene);
        harness.clear_sent();

        let entry = global(harness.entity_id(benched), "Bench", ForwardType::TO_ALL);
        harness.ability_invoke(OWNER, notify(vec![entry.clone()]));

        assert_eq!(
            harness.sent::<AbilityInvocationsNotify>(),
            [(Recipient::Players(vec![OWNER, GUEST]), notify(vec![entry]))]
        );
    }

    #[test]
    fn a_scene_entity_invoke_is_dispatched_and_forwarded_to_nobody() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let id = SCENE_ENTITY_ID.raw();
        let mut ignored = global(id, "Ignored", ForwardType::TO_ALL);
        ignored.is_ignore_auth = true;

        let entries = vec![global(id, "Guest", ForwardType::TO_ALL), ignored];
        harness.ability_invoke(GUEST, notify(entries));

        assert!(has_global(&harness, scene, "Guest"));
        assert!(has_global(&harness, scene, "Ignored"));
        assert!(harness.sent::<AbilityInvocationsNotify>().is_empty());
    }

    #[test]
    fn a_guest_mp_level_invoke_is_not_dispatched() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let level = harness.mp_level(scene);
        let id = harness.entity_id(level);

        harness.ability_invoke(
            GUEST,
            notify(vec![global(id, "Guest", ForwardType::TO_ALL)]),
        );
        harness.ability_invoke(OWNER, notify(vec![global(id, "Host", ForwardType::TO_ALL)]));

        assert!(!has_global(&harness, level, "Guest"));
        assert!(has_global(&harness, level, "Host"));
    }

    #[test]
    fn forward_peer_reaches_that_peer() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let guest_peer = harness.peer(GUEST);

        let mut entry = raw(
            harness.entity_id(avatar),
            AbilityInvokeArgument::ABILITY_MIXIN_COST_STAMINA,
        );
        entry.forward_type = ForwardType::TO_PEER;
        entry.forward_peer = guest_peer.0;
        harness.ability_invoke(OWNER, notify(vec![entry]));

        let sent = harness.sent::<AbilityInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![GUEST]));
    }

    #[test]
    fn entries_are_grouped_per_receiver_and_forwarded_unchanged() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let id = harness.entity_id(avatar);
        harness.clear_sent();
        let all = raw(id, AbilityInvokeArgument::ABILITY_ACTION_TRIGGER_ABILITY);
        let mut others = raw(id, AbilityInvokeArgument::ABILITY_ACTION_EFFECT);
        others.head = Some(AbilityInvokeEntryHead {
            local_id: 513,
            ..AbilityInvokeEntryHead::default()
        });
        let mut everyone = all.clone();
        everyone.forward_type = ForwardType::TO_ALL;

        harness.ability_invoke(OWNER, notify(vec![everyone.clone(), others.clone()]));

        let sent = harness.sent::<AbilityInvocationsNotify>();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[0],
            (
                Recipient::Players(vec![OWNER]),
                notify(vec![everyone.clone()])
            )
        );
        assert_eq!(
            sent[1],
            (
                Recipient::Players(vec![GUEST]),
                notify(vec![everyone, others])
            )
        );
    }

    #[test]
    fn a_failed_meta_sends_an_invocation_fail_notify_to_the_sender() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();
        let mut entry = raw(
            harness.entity_id(avatar),
            AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
        );
        entry.head = Some(AbilityInvokeEntryHead {
            instanced_ability_id: 99,
            ..AbilityInvokeEntryHead::default()
        });

        harness.ability_invoke(OWNER, notify(vec![entry.clone()]));

        let failed = harness.sent::<AbilityInvocationFailNotify>();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, Recipient::Player(OWNER));
        assert_eq!(failed[0].1.invoke, Some(entry));
        assert_eq!(failed[0].1.entity_id, harness.entity_id(avatar));
        assert!(
            failed[0].1.reason.contains("no ability instance"),
            "{}",
            failed[0].1.reason
        );
    }

    fn varint(mut value: u32, out: &mut Vec<u8>) {
        while value >= 0x80 {
            out.push((value as u8) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    /// 7.2 bytes: one `ABILITY_META_ADD_NEW_ABILITY` of `Test_Sword` as id 42, to all but the sender.
    fn v72_add_new_ability(entity_id: u32) -> Vec<u8> {
        let mut applied = vec![0x0A, 0x0C, 0x0A, 0x0A];
        applied.extend(b"Test_Sword");
        applied.extend([0x20, 0x2A]);
        let mut entry = vec![0x08, 13, 0x12, 0x12, 0x7A, 0x10];
        entry.extend(applied);
        entry.extend([0x58, 0x02, 0x38]);
        varint(entity_id, &mut entry);
        let mut body = vec![0x72];
        varint(entry.len() as u32, &mut body);
        body.extend(entry);
        body
    }

    #[test]
    fn a_7_2_added_ability_is_stored_under_its_client_id() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let id = harness.entity_id(avatar);
        let cmd_id = Version::V72.cmd_id(AbilityInvocationsNotify::KIND).unwrap();
        let packet = Version::V72
            .decode(cmd_id, &v72_add_new_ability(id))
            .unwrap();
        let added = AbilityInvocationsNotify::try_from(packet).unwrap();
        assert!(matches!(
            added.invokes[0].ability_data,
            AbilityData::AbilityMetaAddNewAbility(_)
        ));

        harness.ability_invoke(OWNER, added);

        let abilities = harness.world.get::<Abilities>(avatar).unwrap();
        let instance = abilities.get(InstancedAbilityId(42)).unwrap();
        assert_eq!(instance.config.hash, SWORD);
        assert_eq!(harness.sent::<AbilityInvocationsNotify>().len(), 1);
        assert!(harness.sent::<AbilityInvocationFailNotify>().is_empty());
    }

    /// A constellation 2 Zhongli burst as the 7.2 host sent it, one entry per notify body.
    const C2_BURST: [(&str, ForwardType); 13] = [
        (
            "72210801120e20b4818080c0a1f8fa05600170072a061007481d700838888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "72450801122c20b4818080c0a1f8fa0532190a174176617461725f5a686f6e676c695f47656f4f726465\
             72700b78888080402a0b100b40888080404806700838828080c0045802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "722c083412150a004a0f0d00b0274515171644431dca29cdc452002a0a1007481d60bb800c70083888\
             8080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "723b083412240a004a0f0d00b02745152d5f45431dca89ccc4520f0da3e3b24315015be5b21d78b2f2\
             402a0a1007481d60bb801a700838888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "72132a0a1007481d60bb801e700838888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "721b0810120a2d0000c8424dc0a1ac422a041007481d38888080405807",
            ForwardType::ONLY_SERVER,
        ),
        (
            "721d0801120c20b4818080c0a1f8fa0568012a044801700738888080405807",
            ForwardType::ONLY_SERVER,
        ),
        (
            "72192a10100140918380c004481d608b8002700838888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "723f080712320a2b0a295f4142494c4954595f5a686f6e676c695f47656f4f7264657241534d617853\
             6869656c645f4d61726b1d0000803f2a0038888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "721508322a0a1001481d608b8008700838888080405802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "72490801123020b4818080c0a1f8fa05321b0a194176617461725f5a686f6e676c695f526f636b5368\
             69656c646001700b78888080402a0b100b40888080404806700738828080c0045802",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
        (
            "72400801122920b4818080c0a1f8fa05321b0a194176617461725f5a686f6e676c695f526f636b5368\
             69656c6468012a0940888080404807700738828080c0045807",
            ForwardType::ONLY_SERVER,
        ),
        (
            "72162a0b40918380c0046091207007388880804058027002",
            ForwardType::TO_ALL_EXCEPT_CUR,
        ),
    ];

    fn unhex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    /// The gate-to-game hop or back: base bytes, as the tunnel carries them.
    fn tunnel(packet: Packet) -> Packet {
        let mut base = Vec::new();
        packet.encode_base(&mut base);
        Packet::decode_base(packet.kind(), &base).unwrap()
    }

    #[test]
    fn a_captured_c2_burst_reaches_the_guest_unchanged() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.clear_sent();
        let cmd_id = Version::V72.cmd_id(AbilityInvocationsNotify::KIND).unwrap();
        let decode = |body: &[u8]| {
            let packet = tunnel(Version::V72.decode(cmd_id, body).unwrap());
            AbilityInvocationsNotify::try_from(packet).unwrap()
        };

        let mut expected = Vec::new();
        for (hex, forward) in C2_BURST {
            let received = decode(&unhex(hex));
            assert_eq!(received.invokes[0].forward_type, forward);
            if forward != ForwardType::ONLY_SERVER {
                expected.push(received.clone());
            }
            harness.ability_invoke(OWNER, received);
        }

        // Field order differs from the client's, so compare what the guest decodes.
        let mut echoed = Vec::new();
        for (to, sent) in harness.sent::<AbilityInvocationsNotify>() {
            assert_eq!(to, Recipient::Players(vec![GUEST]));
            let mut out = Vec::new();
            Version::V72.encode(&tunnel(sent.into()), &mut out).unwrap();
            echoed.push(decode(&out));
        }
        assert_eq!(echoed, expected);
    }

    #[test]
    fn a_modifier_of_an_unseen_ability_fails_nothing_when_changed_or_removed() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let id = harness.entity_id(avatar);
        harness.clear_sent();
        let added = AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
            modifier_local_id: 1,
            ..AbilityMetaModifierChange::default()
        });
        let durability =
            AbilityData::AbilityMetaModifierDurabilityChange(AbilityMetaModifierDurabilityChange {
                remain_durability: 1.0,
                ..AbilityMetaModifierDurabilityChange::default()
            });
        let removed = AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
            action: ModifierAction::REMOVED,
            ..AbilityMetaModifierChange::default()
        });

        harness.ability_invoke(
            OWNER,
            notify(vec![
                raw(id, AbilityInvokeArgument::ABILITY_META_ADD_NEW_ABILITY),
                on_unseen(id, added),
                on_unseen(id, durability),
                on_unseen(id, removed),
            ]),
        );

        assert!(harness.sent::<AbilityInvocationFailNotify>().is_empty());
    }

    #[test]
    fn removing_an_unseen_ability_removes_its_modifiers_and_their_states() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let id = harness.entity_id(avatar);
        harness.clear_sent();
        let added = AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
            parent_ability_name: Some(AbilityString {
                r#type: Some(ability_string::Type::Str("Test_Guarded".to_owned())),
                ..AbilityString::default()
            }),
            modifier_local_id: 1,
            ..AbilityMetaModifierChange::default()
        });
        let invincible = |harness: &Harness| {
            harness
                .world
                .get::<AbilityStates>(avatar)
                .is_some_and(|states| states.has(AbilityState::Invincible))
        };

        harness.ability_invoke(
            OWNER,
            notify(vec![
                raw(id, AbilityInvokeArgument::ABILITY_META_ADD_NEW_ABILITY),
                on_unseen(id, added),
            ]),
        );
        assert!(invincible(&harness));
        let mut remove = raw(id, AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY);
        remove.head = Some(AbilityInvokeEntryHead {
            instanced_ability_id: 40,
            ..AbilityInvokeEntryHead::default()
        });
        harness.ability_invoke(OWNER, notify(vec![remove]));

        let modifiers = harness.world.get::<Modifiers>(avatar).unwrap();
        assert_eq!(modifiers.iter().count(), 0);
        assert!(!invincible(&harness));
        assert!(harness.sent::<AbilityInvocationFailNotify>().is_empty());
    }

    #[test]
    fn forward_only_arguments_change_no_state() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let before = crate::sync::ability_sync_state(&harness.world, avatar);
        harness.clear_sent();
        let entries = [
            AbilityInvokeArgument::ABILITY_META_ADD_OR_GET_ABILITY_AND_TRIGGER,
            AbilityInvokeArgument::ABILITY_ACTION_TRIGGER_ABILITY,
            AbilityInvokeArgument::ABILITY_MIXIN_COST_STAMINA,
        ]
        .map(|argument| raw(harness.entity_id(avatar), argument));
        let strength = AbilityInvokeEntry {
            entity_id: harness.entity_id(avatar),
            head: Some(AbilityInvokeEntryHead {
                instanced_ability_id: 1,
                ..AbilityInvokeEntryHead::default()
            }),
            ability_data: AbilityData::AbilityMetaAbilityElementStrength(AbilityFloatValue {
                value: 2.0,
                ..AbilityFloatValue::default()
            }),
            ..AbilityInvokeEntry::default()
        };

        harness.ability_invoke(OWNER, notify([&entries[..], &[strength]].concat()));

        assert_eq!(
            crate::sync::ability_sync_state(&harness.world, avatar),
            before
        );
        assert!(harness.sent::<AbilityInvocationFailNotify>().is_empty());
    }

    #[test]
    fn an_entry_with_a_local_id_is_not_read_as_a_meta() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();
        let mut entry = global(harness.entity_id(avatar), "Charge", ForwardType::TO_ALL);
        entry.head = Some(AbilityInvokeEntryHead {
            local_id: 513,
            ..AbilityInvokeEntryHead::default()
        });

        harness.ability_invoke(OWNER, notify(vec![entry]));

        assert!(!has_global(&harness, avatar, "Charge"));
        assert_eq!(harness.sent::<AbilityInvocationsNotify>().len(), 1);
    }

    #[test]
    fn the_fixed_notify_is_handled_in_field_order() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let id = harness.entity_id(avatar);
        harness.clear_sent();
        let fixed = AbilityInvocationFixedNotify {
            invoke1st: Some(global(id, "First", ForwardType::TO_ALL_EXCEPT_CUR)),
            invoke6th: Some(global(id, "Sixth", ForwardType::TO_ALL_EXCEPT_CUR)),
            invoke2nd: Some(global(id, "Second", ForwardType::TO_ALL_EXCEPT_CUR)),
            ..AbilityInvocationFixedNotify::default()
        };

        let ctx = harness.ctx(OWNER);
        on_ability_invocation_fixed(&mut harness.world, &ctx, fixed);

        let sent = harness.sent::<AbilityInvocationsNotify>();
        let names: Vec<_> = sent[0]
            .1
            .invokes
            .iter()
            .map(|entry| match &entry.ability_data {
                AbilityData::AbilityMetaGlobalFloatValue(value) => value.key.clone().unwrap(),
                other => panic!("{other:?}"),
            })
            .collect();
        let expected: Vec<_> = ["First", "Second", "Sixth"]
            .map(|name| AbilityString {
                r#type: Some(ability_string::Type::Str(name.to_owned())),
                ..AbilityString::default()
            })
            .to_vec();
        assert_eq!(names, expected);
        assert!(has_global(&harness, avatar, "Sixth"));
    }
}
