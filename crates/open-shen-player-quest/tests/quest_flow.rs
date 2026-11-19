use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_quest::state::{ParentQuestState, QuestBook, QuestState};
use open_shen_player_quest::{
    AcceptSource, Gate, PLUGIN, QuestError, force_accept, force_finish, notify,
};
use open_shen_proto::Packet;
use open_shen_proto::game::{FinishedParentQuestNotify, QuestListNotify};
use open_shen_resources::{
    AcceptData, AvatarTables, ItemTables, LogicType, MainQuestRow, OverlaySource, QuestCond,
    QuestCondType, QuestContent, QuestContentType, QuestTables, ResourcePack, SubQuestRow, Table,
    TypeName, WeaponTables,
};
use open_shen_types::{MainQuestId, QuestId, Uid, UnixMillis};

const UID: Uid = Uid(10001);
const MAIN: MainQuestId = MainQuestId(901);
const FIRST: QuestId = QuestId(90101);
const LAST: QuestId = QuestId(90102);

fn sub(id: QuestId, order: u32, conds: Vec<QuestCond>) -> SubQuestRow {
    SubQuestRow {
        id,
        main: MAIN,
        order,
        accept: Some(AcceptData {
            cond_comb: LogicType::None,
            conds,
            begin_exec: Vec::new(),
            source: OverlaySource::Curated,
        }),
        finish_cond: vec![QuestContent {
            kind: TypeName::Known(QuestContentType::FinishPlot),
            ..QuestContent::default()
        }],
        ..SubQuestRow::default()
    }
}

/// Two steps, the second waiting on the first and finishing the parent.
fn pack() -> ResourcePack {
    let after_first = QuestCond {
        kind: TypeName::Known(QuestCondType::StateEqual),
        params: vec![i64::from(FIRST.0), 3],
        ..QuestCond::default()
    };
    let mut last = sub(LAST, 2, vec![after_first]);
    last.finish_parent = true;
    let main = MainQuestRow {
        id: MAIN,
        ..MainQuestRow::default()
    };
    let quests = QuestTables::new(
        Table::from_rows("mains", vec![main]).unwrap(),
        Table::from_rows("subs", vec![sub(FIRST, 1, Vec::new()), last]).unwrap(),
        Table::default(),
        Table::default(),
    );
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_item(ItemTables::default());
    pack.set_quest(quests);
    pack
}

struct Server {
    registry: Arc<Registry>,
    world: World,
    react: Schedule,
}

impl Server {
    fn new(data: Arc<ResourcePack>) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data,
            now: UnixMillis(1_795_003_200_000),
        };
        let parts = registry.new_world(&init, &|_| {});
        Self {
            registry,
            world: parts.world,
            react: parts.react,
        }
    }

    fn restore(&mut self, envelope: &SaveEnvelope) -> Entity {
        let player = self
            .registry
            .restore_player(&mut self.world, UID, envelope, WorldRole::Owner)
            .unwrap();
        self.settle();
        player
    }

    fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    fn sent(&mut self) -> Vec<Packet> {
        let outbox = self.world.resource_mut::<Outbox>().take();
        outbox.into_iter().map(|outbound| outbound.packet).collect()
    }

    fn book(&self, player: Entity) -> &QuestBook {
        self.world.get::<QuestBook>(player).unwrap()
    }
}

#[test]
fn a_gm_walks_a_main_quest_to_its_end_and_the_save_keeps_it() {
    let data = Arc::new(pack());
    let mut server = Server::new(data.clone());
    let player = server.restore(&SaveEnvelope::default());

    let gated =
        open_shen_player_quest::accept(&mut server.world, player, FIRST, AcceptSource::Cond);
    assert!(matches!(gated, Err(QuestError::Blocked(MAIN, _))));

    force_accept(&mut server.world, player, FIRST, Gate::Skip).unwrap();
    force_finish(&mut server.world, player, FIRST).unwrap();
    server.settle();
    assert!(
        server.book(player).quest(LAST).is_none(),
        "the post quest honours the gate"
    );

    force_accept(&mut server.world, player, LAST, Gate::Skip).unwrap();
    force_finish(&mut server.world, player, LAST).unwrap();
    server.settle();
    let parent = server.book(player).parent(MAIN).unwrap().clone();
    assert_eq!(parent.state, ParentQuestState::Finished);
    assert_eq!(parent.children[&FIRST], QuestState::Finished);
    assert_eq!(parent.children[&LAST], QuestState::Finished);
    assert!(server.book(player).quests().next().is_none());

    let saved = server
        .registry
        .extract_player(&mut server.world, UID)
        .unwrap();
    let mut later = Server::new(data);
    let player = later.restore(&saved);
    assert_eq!(later.book(player).parent(MAIN), Some(&parent));
    later.sent();

    notify::notify_all(&mut later.world, player);
    let sent = later.sent();
    let parents = FinishedParentQuestNotify::try_from(sent[0].clone()).unwrap();
    assert_eq!(parents.parent_quest_list.len(), 1);
    assert!(parents.parent_quest_list[0].is_finished);
    let quests = QuestListNotify::try_from(sent[1].clone()).unwrap();
    assert!(quests.quest_list.is_empty());
}
