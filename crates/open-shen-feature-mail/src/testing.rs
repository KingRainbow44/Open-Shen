//! Test-only `Harness`: one restored player, every intent the crate pushes captured.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::intent::SendMail;
use open_shen_proto::Packet;
use open_shen_proto::game::MailData;
use open_shen_resources::{
    AvatarTables, ItemLimitKey, ItemLimits, ItemTables, MaterialRow, NameIndex, OutputLimit,
    ResourcePack, SceneTables, Table, WeaponTables,
};
use open_shen_types::{ClientSeq, ItemId, ItemLimitType, ItemType, Uid};

use crate::cache::tests::{NOW, cached};
use crate::cache::{CachedMail, MailboxCache};
use crate::intent::{ClaimMails, FetchMailbox, UpdateMails};
use crate::reply::{self, MailClaimed};

pub(crate) const UID: Uid = Uid(10001);
/// Stacks up to 10.
pub(crate) const ORE: ItemId = ItemId(104_001);
/// Caps `ORE` at 1 and forbids past twice that.
pub(crate) const CAPPED: ItemLimitType = ItemLimitType::BLOSSOM_CHEST_DROP;

#[derive(Resource, Default)]
pub(crate) struct Pushed {
    pub fetches: Vec<FetchMailbox>,
    pub updates: Vec<UpdateMails>,
    pub claims: Vec<ClaimMails>,
    pub sends: Vec<SendMail>,
    pub claimed: Vec<MailClaimed>,
}

fn pushed(world: &mut World) -> Mut<'_, Pushed> {
    world.get_resource_or_init::<Pushed>()
}

const CAPTURE: Plugin = Plugin {
    name: "test-mail-capture",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_intent::<FetchMailbox>(|world, intent| pushed(world).fetches.push(intent));
        r.on_intent::<UpdateMails>(|world, intent| pushed(world).updates.push(intent));
        r.on_intent::<ClaimMails>(|world, intent| pushed(world).claims.push(intent));
        r.on_intent::<SendMail>(|world, intent| pushed(world).sends.push(intent));
        r.on_event::<MailClaimed>(|world, event| pushed(world).claimed.push(event.clone()));
    },
};

fn test_pack() -> ResourcePack {
    let ore = MaterialRow {
        id: ORE,
        item_type: ItemType::Material,
        stack_limit: 10,
        ..MaterialRow::default()
    };

    let ore_key = ItemLimitKey { item_type: ItemType::Material, index: ORE.0 };
    let capped = OutputLimit {
        caps: [(ore_key, 1)].into(),
        forbiddable: [ore_key].into(),
        ..OutputLimit::default()
    };

    let items = ItemTables {
        materials: Table::from_rows("materials", vec![ore]).unwrap(),
        item_limits: ItemLimits([(CAPPED, capped)].into()),
        ..ItemTables::default()
    };

    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_item(items);
    pack.set_weapon(WeaponTables::default());
    pack.set_scene(SceneTables::default());
    pack.set_names(NameIndex::default());

    pack
}

pub(crate) struct Harness {
    registry: Arc<Registry>,
    pub world: World,
    react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A spawned player whose first fetch is in flight, nothing sent yet.
    pub(crate) fn new() -> Self {
        Self::with_preset(|_| {})
    }

    pub(crate) fn with_preset(preset: impl Fn(&mut World)) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(CAPTURE);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack()),
            now: NOW,
        };

        let parts = registry.new_world(&init, &preset);
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        harness.settle();
        harness.sent();

        harness
    }

    pub(crate) fn first_login(&mut self) {
        let registry = Arc::clone(&self.registry);
        registry.run_player_hooks(&mut self.world, PlayerPhase::FirstLogin, self.player);
        self.settle();
    }

    pub(crate) fn ctx(&self, seq: u32) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(seq),
            sent_ms: None,
        }
    }

    pub(crate) fn settle(&mut self) {
        let registry = Arc::clone(&self.registry);
        settle(
            &mut self.world,
            registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }

    /// Runs `step` on the world, settles, and returns what it sent, client seqs included.
    pub(crate) fn run(&mut self, step: impl FnOnce(&mut World, Entity)) -> Vec<Outbound> {
        step(&mut self.world, self.player);
        self.settle();

        self.sent()
    }

    pub(crate) fn sent(&mut self) -> Vec<Outbound> {
        self.world.resource_mut::<Outbox>().take()
    }

    pub(crate) fn pushed(&mut self) -> Pushed {
        std::mem::take(&mut *pushed(&mut self.world))
    }

    /// The generation of the latest fetch, which its reply has to carry.
    pub(crate) fn generation(&self) -> u32 {
        self.world
            .get::<MailboxCache>(self.player)
            .map_or(0, |cache| cache.fetch_gen)
    }

    /// Answers the first fetch with `mails`, dropping what that sends.
    pub(crate) fn ready(&mut self, mails: Vec<MailData>) {
        self.ready_cached(cached(mails));
    }

    pub(crate) fn ready_cached(&mut self, mails: Vec<CachedMail>) {
        let generation = self.generation();
        self.run(|world, player| reply::on_mailbox_fetched(world, player, generation, Ok(mails)));
        self.pushed();
    }
}

pub(crate) fn packets(sent: &[Outbound]) -> Vec<&Packet> {
    sent.iter().map(|outbound| &outbound.packet).collect()
}
