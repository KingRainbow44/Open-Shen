//! Test harness: a world with one scene, its owner viewing it, and creatures placed by hand.

use open_shen_ecs::prelude::*;
use open_shen_proto::{Command, MessageKind};
use open_shen_types::{
    AvatarId, EntityCategory, EntityId, Guid, LifeState, PlayerDieType, SceneId,
};
use open_shen_types::{Uid, UnixMillis};
use open_shen_world_scene::aoi::{PlayerView, ViewState};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::{EntityIndex, InScene};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::peer::Peer;
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use crate::config::CombatConfig;
use crate::guard::HpGuards;
use crate::hit::{CombatLimits, PendingHits};
use crate::kill::{DieInvincibleWindow, DieRecords};
use crate::life::Life;
use crate::props::FightProps;
use crate::revive::ReviveRules;

pub(crate) const OWNER: Uid = Uid(10001);
pub(crate) const GUEST: Uid = Uid(10002);
pub(crate) const GUID: Guid = Guid::new(OWNER, 7);
pub(crate) const START: UnixMillis = UnixMillis(1_700_000_000_000);
pub(crate) const AVATAR_ID: AvatarId = AvatarId(10000002);

/// The resources every function here reads, without any plugin.
pub(crate) fn world() -> World {
    let mut world = World::new();
    world.init_resource::<Outbox>();
    world.init_resource::<SignalQueue>();
    world.init_resource::<EntityIndex>();
    world.init_resource::<Timers>();
    world.init_resource::<CombatConfig>();
    world.init_resource::<CombatLimits>();
    world.init_resource::<crate::recompute::DamageHooks>();
    world.init_resource::<DieRecords>();
    world.init_resource::<DieInvincibleWindow>();
    world.init_resource::<PendingHits>();
    world.init_resource::<ReviveRules>();
    world.init_resource::<crate::satiation::SatiationParams>();
    world.insert_resource(WallClock::new(START));
    // `viewers_of` and `players_in_scene` find nobody until `Peer` is registered.
    world.register_component::<Peer>();
    world
}

pub(crate) struct Scene {
    pub world: World,
    pub scene: Entity,
    pub player: Entity,
    next_index: u32,
    unread: Vec<Outbound>,
}

impl Scene {
    pub fn new() -> Self {
        let mut world = world();
        let scene = world.spawn_empty().id();
        let player = spawn_player(&mut world, OWNER).unwrap();
        world.entity_mut(player).insert(viewer(scene));
        Self {
            world,
            scene,
            player,
            next_index: 1,
            unread: Vec::new(),
        }
    }

    pub fn guest(&mut self) -> Entity {
        let guest = spawn_player(&mut self.world, GUEST).unwrap();
        self.world.entity_mut(guest).insert(viewer(self.scene));
        guest
    }

    /// The owner's avatar `GUID` on the field, alive, not yet in anyone's view.
    pub fn avatar(&mut self, props: FightProps) -> Entity {
        self.avatar_with(GUID, props)
    }

    pub fn avatar_with(&mut self, guid: Guid, props: FightProps) -> Entity {
        let owner = self
            .world
            .resource::<PlayerIndex>()
            .get(guid.owner())
            .unwrap();
        let avatar = spawn_object(&mut self.world, owner, guid).unwrap();
        let id = self.next_id(EntityCategory::Avatar);
        self.world.entity_mut(avatar).insert((
            Avatar {
                avatar_id: AVATAR_ID,
            },
            props,
            alive(),
            HpGuards::default(),
            EntityKind(EntityCategory::Avatar),
            InScene {
                scene: self.scene,
                id,
            },
        ));
        avatar
    }

    pub fn monster(&mut self, props: FightProps) -> Entity {
        let id = self.next_id(EntityCategory::Monster);
        let in_scene = InScene {
            scene: self.scene,
            id,
        };
        let kind = EntityKind(EntityCategory::Monster);
        let guards = HpGuards::default();
        self.world
            .spawn((props, alive(), guards, kind, in_scene))
            .id()
    }

    pub fn gadget(&mut self) -> Entity {
        let id = self.next_id(EntityCategory::Gadget);
        let in_scene = InScene {
            scene: self.scene,
            id,
        };
        let kind = EntityKind(EntityCategory::Gadget);
        self.world.spawn((kind, in_scene)).id()
    }

    /// Puts the avatar on its owner's field at `slot`; the first one placed is the current one.
    pub fn field(&mut self, avatar: Entity, slot: u8) {
        let weapon_id = EntityId::new(EntityCategory::Weapon, 1000 + u32::from(slot)).unwrap();
        let mut avatar = self.world.entity_mut(avatar);
        avatar.insert(OnField { slot, weapon_id });
        if slot == 0 {
            avatar.insert(CurrentAvatar);
        }
    }

    /// Puts `entity` in the view of every player.
    pub fn show(&mut self, entity: Entity) {
        let id = self.world.get::<InScene>(entity).unwrap().id;
        let mut views = self.world.query::<&mut PlayerView>();
        for mut view in views.iter_mut(&mut self.world) {
            view.visible.insert(entity, id);
        }
    }

    pub fn entity_id(&self, entity: Entity) -> u32 {
        self.world.get::<InScene>(entity).unwrap().id.raw()
    }

    pub fn kinds(&mut self) -> Vec<MessageKind> {
        self.pull();
        self.unread
            .iter()
            .map(|entry| entry.packet.kind())
            .collect()
    }

    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        self.pull();
        let (wanted, rest): (Vec<Outbound>, Vec<Outbound>) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|entry| entry.packet.kind() == M::KIND);
        self.unread = rest;
        wanted
            .into_iter()
            .map(|entry| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.pull();
        self.unread.clear();
    }

    pub fn events<E: Event + Clone>(&mut self) -> Vec<E> {
        crate::testing::drain_events(&mut self.world)
    }

    fn pull(&mut self) {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
    }

    fn next_id(&mut self, category: EntityCategory) -> EntityId {
        let id = EntityId::new(category, self.next_index).unwrap();
        self.next_index += 1;
        id
    }
}

fn viewer(scene: Entity) -> (PlayerView, ScenePresence) {
    let view = PlayerView {
        scene: Some(scene),
        state: ViewState::Active,
        ..PlayerView::default()
    };
    let presence = ScenePresence {
        scene,
        scene_id: SceneId(3),
        kind: SceneKind::BigWorld,
    };
    (view, presence)
}

fn alive() -> Life {
    Life {
        state: LifeState::Alive,
        die_type: PlayerDieType::None,
    }
}

/// Every pending event of type `E`, by routing the queue through a one-subscriber registry.
pub(crate) fn drain_events<E: Event + Clone>(world: &mut World) -> Vec<E> {
    #[derive(Resource)]
    struct Seen<E: Send + Sync + 'static>(Vec<E>);

    fn record<E: Event + Clone>(world: &mut World, event: &E) {
        world.resource_mut::<Seen<E>>().0.push(event.clone());
    }

    let mut registrar = Registrar::new();
    registrar.add(Plugin {
        name: "test-events",
        api: PLUGIN_API,
        build: |r| r.on_event(record::<E>),
    });
    let registry = registrar.finish().unwrap();
    world.insert_resource(Seen::<E>(Vec::new()));
    let mut react = Schedule::default();
    settle(
        world,
        registry.routes(),
        &mut react,
        SettleLimits::default(),
    );
    world.remove_resource::<Seen<E>>().unwrap().0
}
