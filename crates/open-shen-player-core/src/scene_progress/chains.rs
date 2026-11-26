use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GadgetChainLevelChangeNotify, GadgetChainLevelUpdateNotify, SceneOwnerGadgetChainLevelNotify,
};
use open_shen_types::Uid;
use tracing::debug;

use crate::event::{PlayerEventKind, emit_player};

/// Official `PlayerSceneComp::gadget_chain_level_map_`: chain id to level.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GadgetChains(pub BTreeMap<u32, u32>);

/// Whether a set sends the player `GadgetChainLevelChangeNotify`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainNotify {
    Send,
    Silent,
}

/// Official `findGadgetChainLevel`; `None` for a chain without a record.
pub fn chain_level(world: &World, player: Entity, chain_id: u32) -> Option<u32> {
    let chains = world.get::<GadgetChains>(player)?;
    chains.0.get(&chain_id).copied()
}

/// Official `setGadgetChainLevel`: clamped to `maxLevel`; `None` without a record or row.
pub fn set_chain_level(
    world: &mut World,
    player: Entity,
    chain_id: u32,
    level: u32,
    notify: ChainNotify,
) -> Option<u32> {
    let Some(old_level) = chain_level(world, player, chain_id) else {
        debug!("gadget chain {chain_id} has no record, level {level} ignored");
        return None;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().chains.get(chain_id) else {
        debug!("gadget chain {chain_id} has no row, level {level} ignored");
        return None;
    };
    let level = level.min(row.max_level);

    let mut chains = world.get_mut::<GadgetChains>(player)?;
    chains.0.insert(chain_id, level);
    let all = chains.0.clone();
    if notify == ChainNotify::Send
        && let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0)
    {
        let notify = GadgetChainLevelChangeNotify {
            gadget_chain_level_map: all,
            ..GadgetChainLevelChangeNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    let change = PlayerEventKind::GadgetChainLevelChanged {
        chain_id,
        old_level,
        level,
    };
    emit_player(world, player, change);
    Some(level)
}

/// Official `INTERACT_ACTION_SET_GADGET_CHAIN_BUFF`: `buffList[level - 1]`, none at 0 or past it.
pub fn chain_buff(world: &World, owner: Entity, chain_id: u32) -> Option<u32> {
    let level = chain_level(world, owner, chain_id)?;
    let data = &world.resource::<GameData>().0;
    let row = data.try_gadget()?.chains.get(chain_id)?;
    let index = usize::try_from(level.checked_sub(1)?).ok()?;

    row.buff_list.get(index).copied()
}

/// Official `initGagdetChain`: a record per row at its init level, none for a removed row.
pub(crate) fn init_chains(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let saved = world.get::<GadgetChains>(player);
    let level = |chain_id| saved.and_then(|saved| saved.0.get(&chain_id).copied());
    let Some(gadget) = data.try_gadget() else {
        return;
    };
    let chains: BTreeMap<u32, u32> = gadget
        .chains
        .iter()
        .map(|row| (row.chain_id, level(row.chain_id).unwrap_or(row.init_level)))
        .collect();

    // Left alone when unchanged, so a login does not dirty the save.
    if saved.map(|saved| &saved.0) != Some(&chains) {
        world.entity_mut(player).insert(GadgetChains(chains));
    }
}

/// Official `notifyAllGadgetChainData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let chains = world.get::<GadgetChains>(player);
    let notify = GadgetChainLevelUpdateNotify {
        gadget_chain_level_map: chains.map(|chains| chains.0.clone()).unwrap_or_default(),
        ..GadgetChainLevelUpdateNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// 7.2 only: a guest entering the world gets the owner's levels, flagged so it fires no change.
pub fn send_owner_levels(world: &mut World, owner: Entity, guest: Uid) {
    let chains = world.get::<GadgetChains>(owner);
    let notify = SceneOwnerGadgetChainLevelNotify {
        gadget_chain_level_map: chains.map(|chains| chains.0.clone()).unwrap_or_default(),
        is_enter_world: true,
        ..SceneOwnerGadgetChainLevelNotify::default()
    };
    send(world, Recipient::Player(guest), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GadgetChainRow, Table};

    use super::*;
    use crate::basic::testing::{Harness, NOW, test_pack};
    use crate::event::PlayerEventKind;

    const SEEDED: u32 = 100001;
    const REVISABLE: u32 = 100004;
    const REMOVED: u32 = 100099;
    const SEEDED_BUFFS: [u32; 2] = [500301, 500302];

    fn chain_rows() -> Table<GadgetChainRow> {
        let row = |chain_id, init_level, max_level| GadgetChainRow {
            chain_id,
            init_level,
            max_level,
            is_allow_lua_revise: chain_id == REVISABLE,
            ..GadgetChainRow::default()
        };
        let seeded = GadgetChainRow {
            buff_list: SEEDED_BUFFS.to_vec(),
            ..row(SEEDED, 2, 5)
        };
        Table::from_rows("chains", vec![seeded, row(REVISABLE, 0, 5)]).unwrap()
    }

    /// A first login with the chain rows, `Login` run once.
    fn logged_in(saved: Option<GadgetChains>) -> Harness {
        let mut pack = test_pack();
        let mut gadget = crate::scene_progress::tests::gadget_tables();
        gadget.chains = chain_rows();
        pack.set_gadget(gadget);
        let mut harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
        if let Some(saved) = saved {
            harness.world.entity_mut(harness.player).insert(saved);
        }
        harness.login();
        harness.sent();
        harness
    }

    fn levels(harness: &Harness) -> BTreeMap<u32, u32> {
        let chains = harness.world.get::<GadgetChains>(harness.player);
        chains.map(|chains| chains.0.clone()).unwrap_or_default()
    }

    #[test]
    fn login_seeds_every_row_at_its_init_level_and_drops_removed_chains() {
        let saved = GadgetChains(BTreeMap::from([(REVISABLE, 3), (REMOVED, 1)]));
        let harness = logged_in(Some(saved));

        assert_eq!(
            levels(&harness),
            BTreeMap::from([(SEEDED, 2), (REVISABLE, 3)])
        );
        assert_eq!(chain_level(&harness.world, harness.player, SEEDED), Some(2));
        assert_eq!(chain_level(&harness.world, harness.player, REMOVED), None);
    }

    #[test]
    fn set_chain_level_clamps_notifies_and_emits_the_change() {
        let mut harness = logged_in(None);
        let player = harness.player;

        let set = set_chain_level(&mut harness.world, player, REVISABLE, 9, ChainNotify::Send);
        harness.settle();

        assert_eq!(set, Some(5));
        assert_eq!(chain_level(&harness.world, player, REVISABLE), Some(5));
        let sent: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| GadgetChainLevelChangeNotify::try_from(packet).ok())
            .collect();
        let all = BTreeMap::from([(SEEDED, 2), (REVISABLE, 5)]);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].gadget_chain_level_map, all);
        let change = PlayerEventKind::GadgetChainLevelChanged {
            chain_id: REVISABLE,
            old_level: 0,
            level: 5,
        };
        assert!(harness.events().contains(&change));

        set_chain_level(&mut harness.world, player, SEEDED, 1, ChainNotify::Silent);
        harness.settle();
        assert_eq!(chain_level(&harness.world, player, SEEDED), Some(1));
        let silent = harness.sent().into_iter();
        assert_eq!(
            silent
                .filter(|packet| GadgetChainLevelChangeNotify::try_from(packet.clone()).is_ok())
                .count(),
            0
        );
    }

    #[test]
    fn set_chain_level_without_a_record_or_row_changes_nothing() {
        let mut harness = logged_in(None);
        let player = harness.player;
        harness
            .world
            .get_mut::<GadgetChains>(player)
            .unwrap()
            .0
            .insert(REMOVED, 1);

        let no_row = set_chain_level(&mut harness.world, player, REMOVED, 2, ChainNotify::Send);
        let no_record = set_chain_level(&mut harness.world, player, 7, 2, ChainNotify::Send);
        harness.settle();

        assert_eq!((no_row, no_record), (None, None));
        assert_eq!(chain_level(&harness.world, player, REMOVED), Some(1));
        assert!(harness.sent().is_empty());
        let changed = harness
            .events()
            .into_iter()
            .any(|kind| matches!(kind, PlayerEventKind::GadgetChainLevelChanged { .. }));
        assert!(!changed);
    }

    #[test]
    fn the_chain_buff_is_the_levels_entry_and_none_at_0_or_past_the_list() {
        let mut harness = logged_in(None);
        let player = harness.player;
        let buff = |harness: &Harness| chain_buff(&harness.world, player, SEEDED);

        assert_eq!(buff(&harness), Some(500302));
        set_chain_level(&mut harness.world, player, SEEDED, 1, ChainNotify::Silent);
        assert_eq!(buff(&harness), Some(500301));
        set_chain_level(&mut harness.world, player, SEEDED, 0, ChainNotify::Silent);
        assert_eq!(buff(&harness), None);
        set_chain_level(&mut harness.world, player, SEEDED, 3, ChainNotify::Silent);
        assert_eq!(buff(&harness), None);
        assert_eq!(chain_buff(&harness.world, player, REMOVED), None);
    }

    #[test]
    fn login_on_a_pack_without_gadget_tables_seeds_nothing() {
        let mut world = World::new();
        let pack = open_shen_resources::ResourcePack::for_tests("7.2.0");
        world.insert_resource(GameData(std::sync::Arc::new(pack)));
        let player = world.spawn_empty().id();

        init_chains(&mut world, player);

        assert!(world.get::<GadgetChains>(player).is_none());
    }

    #[test]
    fn the_login_burst_sends_every_chain_level() {
        let mut harness = logged_in(None);
        let player = harness.player;

        harness.registry.run_login_burst(&mut harness.world, player);
        let sent: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| GadgetChainLevelUpdateNotify::try_from(packet).ok())
            .collect();

        let all = BTreeMap::from([(SEEDED, 2), (REVISABLE, 0)]);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].gadget_chain_level_map, all);
    }

    #[test]
    fn a_guest_entering_gets_the_owner_s_levels_flagged_as_the_world_enter() {
        let mut harness = logged_in(None);
        let owner = harness.player;
        let guest = Uid(30001);

        send_owner_levels(&mut harness.world, owner, guest);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let expected = SceneOwnerGadgetChainLevelNotify {
            gadget_chain_level_map: BTreeMap::from([(SEEDED, 2), (REVISABLE, 0)]),
            is_enter_world: true,
            ..SceneOwnerGadgetChainLevelNotify::default()
        };
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::Player(guest));
        let notify = SceneOwnerGadgetChainLevelNotify::try_from(sent[0].packet.clone());
        assert_eq!(notify.ok(), Some(expected));
    }

    #[test]
    fn the_burst_rank_matches_the_game_s_scene_rank() {
        let burst = include_str!("../../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_SCENE: LoginRank = LoginRank(600);"));
        assert_eq!(super::super::CHAIN_RANK, LoginRank(600));
    }
}
