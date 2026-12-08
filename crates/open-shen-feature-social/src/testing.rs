//! Test-only helpers: the calls a handler pushed, a filled cache, briefs and the packets sent.

use std::sync::Arc;

use open_shen_common::proto::PlayerBrief;
use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarRow, AvatarTables, ItemTables, PathHash, ResourcePack, Table, WeaponRow, WeaponTables,
};
use open_shen_types::{AvatarId, ClientSeq, ItemId, Uid, UnixMillis};

use crate::call::{BriefEntry, SocialCall};
use crate::chat::contact::ContactMessage;
use crate::chat::contact::tests::UID;
use crate::friends::cache::{CacheState, SocialCache};

#[derive(Resource, Default)]
struct Captured {
    calls: Vec<SocialCall>,
    messages: Vec<ContactMessage>,
}

const CAPTURE: Plugin = Plugin {
    name: "test-capture",
    api: 1,
    build: |r| {
        r.on_intent::<SocialCall>(|world, call| {
            world.get_resource_or_init::<Captured>().calls.push(call);
        });
        r.on_intent::<ContactMessage>(|world, message| {
            world
                .get_resource_or_init::<Captured>()
                .messages
                .push(message);
        });
    },
};

fn settled(world: &mut World) -> Captured {
    let mut registrar = Registrar::new();
    registrar.add(CAPTURE);
    let registry = registrar.finish().unwrap();
    let limits = SettleLimits::default();
    settle(world, registry.routes(), &mut Schedule::default(), limits);

    world.remove_resource::<Captured>().unwrap_or_default()
}

/// The `SocialCall`s pushed since the last settle, in order.
pub(crate) fn calls(world: &mut World) -> Vec<SocialCall> {
    settled(world).calls
}

/// The `SocialCall`s and `ContactMessage`s pushed since the last settle.
pub(crate) fn calls_and_messages(world: &mut World) -> (Vec<SocialCall>, Vec<ContactMessage>) {
    let captured = settled(world);
    (captured.calls, captured.messages)
}

pub(crate) fn ctx(player: Entity) -> HandlerCtx {
    HandlerCtx {
        uid: UID,
        player,
        client_seq: ClientSeq(7),
        sent_ms: None,
    }
}

pub(crate) fn ready(world: &mut World, player: Entity, friends: &[u32], asks: &[u32]) {
    let cache = SocialCache {
        state: CacheState::Ready,
        friends: friends.iter().copied().map(Uid).collect(),
        asks: asks.iter().copied().map(Uid).collect(),
        ..SocialCache::default()
    };
    world.entity_mut(player).insert(cache);
}

pub(crate) fn packets(world: &mut World) -> Vec<Packet> {
    let sent = world.resource_mut::<Outbox>().take();
    sent.into_iter().map(|sent| sent.packet).collect()
}

pub(crate) fn player_brief(uid: u32, nickname: &str) -> PlayerBrief {
    PlayerBrief {
        uid,
        nickname: nickname.to_owned(),
        level: 30,
        ..PlayerBrief::default()
    }
}

pub(crate) fn entry(uid: u32, nickname: &str, friend: bool) -> BriefEntry {
    BriefEntry {
        brief: player_brief(uid, nickname),
        online: true,
        friend,
        ..BriefEntry::default()
    }
}

/// The one packet sent since the last take.
pub(crate) fn only(world: &mut World) -> Packet {
    only_of(packets(world))
}

pub(crate) fn only_of(packets: Vec<Packet>) -> Packet {
    let [packet] = <[Packet; 1]>::try_from(packets).expect("exactly one packet");
    packet
}

/// A restored player of `UID` owning `avatars`, each with weapon 11101 and its id as prefab hash.
pub(crate) fn world_with_avatars(avatars: &[AvatarId]) -> (World, Entity) {
    let blade = ItemId(11_101);
    let avatar_row = |&id: &AvatarId| AvatarRow {
        id,
        initial_weapon: blade,
        prefab_path_hash: PathHash(u64::from(id.0)),
        ..AvatarRow::default()
    };

    let weapon_row = WeaponRow { id: blade, ..WeaponRow::default() };
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables {
        avatars: Table::from_rows("avatars", avatars.iter().map(avatar_row).collect()).unwrap(),
        ..AvatarTables::default()
    });

    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![weapon_row]).unwrap(),
        ..WeaponTables::default()
    });

    let mut registrar = Registrar::new();
    registrar.add(crate::PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());
    let init = WorldInit {
        owner: UID,
        kind: WorldKind::Big,
        seed: 1,
        data: Arc::new(pack),
        now: UnixMillis(1_795_003_200_000),
    };

    let mut world = registry.new_world(&init, &|_| {}).world;
    let save = SaveEnvelope::default();
    let player = registry
        .restore_player(&mut world, UID, &save, WorldRole::Owner)
        .unwrap();
    for &avatar_id in avatars {
        let reason = ActionReasonType::GM;
        avatar::obtain(&mut world, player, avatar_id, reason, AddNotify::Skip);
    }

    world.resource_mut::<Outbox>().take();

    (world, player)
}
