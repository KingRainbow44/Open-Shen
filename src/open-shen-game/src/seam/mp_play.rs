//! Official `PlayerMpPlayComp` over 071's records: the groups, the activity execs, the GM.

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::mp_play::{MpPlayChange, MpPlayReads, ToggleMpPlay};
use open_shen_feature_match::play::{
    MpPlayRefusal, PlayRecord, PlayRecords, close_mp_play, open_mp_play,
};
use open_shen_resources::MpPlayGroupRow;
use open_shen_types::GroupId;
use open_shen_world_gadget::play::MpPlayRead;
use tracing::warn;

use super::quest_exec::own_world;
use super::scene_play::{entry, entry_of, load, unload};
use crate::login::{LoginInfo, LoginKind};

/// `[game.groups] mp_play_head_groups`; official 3.4 never registers an entry's head groups.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MpPlayHeadGroups(pub bool);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| world.insert_resource(MpPlayRead(owner_open_play)));
    r.on_player(PlayerPhase::Login, reload_groups);
}

#[cfg(feature = "feature-activity")]
pub(super) fn register_activity(r: &mut Registrar) {
    r.on_intent(toggle_by_activity);
    r.init_world(|world, _| world.insert_resource(MpPlayReads { target_pos }));
}

/// Official `findMpPlayPtrByType` then `findTargetPos`: the first record of the type, even closed.
#[cfg(feature = "feature-activity")]
fn target_pos(world: &World, player: Entity, play_type: u32) -> Option<open_shen_types::Vec3> {
    let records = world.get::<PlayRecords>(player)?;
    let record = records
        .mp_plays
        .values()
        .find(|record| record.play_type == play_type)?;
    let target = entry(world, record.entry_id).and_then(|row| row.target());

    Some(target.unwrap_or_default())
}

/// Official `execAction`'s `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`, which only log a refusal.
#[cfg(feature = "feature-activity")]
fn toggle_by_activity(world: &mut World, intent: ToggleMpPlay) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let done = match intent.change {
        MpPlayChange::Open => open(world, player, intent.play_id),
        MpPlayChange::Close => close(world, player, intent.play_id),
    };
    if let Err(error) = done {
        warn!("{intent:?} refused: {error}");
    }
}

/// Official `openMpPlay`; its groups load only on the player's own main world.
pub(crate) fn open(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let play_type = world
        .resource::<GameData>()
        .0
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .map(|row| row.play_type)
        .ok_or_else(|| format!("no mp play match row {play_id}"))?;
    let entry = entry_of(world, play_id).ok_or_else(|| format!("no entry for {play_id}"))?;

    let record = PlayRecord {
        entry_id: entry.entry_id,
        play_type,
        ..PlayRecord::default()
    };
    open_mp_play(world, player, play_id, record).map_err(refusal_text)?;
    if own_world(world, uid) {
        load(world, uid, &play_groups(world, &entry), entry.revise_id);
    }

    Ok(())
}

/// Official `closeMpPlay`; closed already or outside the own world, no group unloads.
pub(crate) fn close(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let Some(closed) = close_mp_play(world, player, play_id).map_err(refusal_text)? else {
        return Ok(());
    };
    let entry_id = closed.entry_id;
    super::mp_play_battle::on_closed(world, play_id, closed);
    if !own_world(world, uid) {
        return Ok(());
    }

    let entry = entry(world, entry_id).ok_or_else(|| format!("no entry {entry_id}"))?;

    unload(world, uid, &play_groups(world, &entry));
    Ok(())
}

/// The entry's `groupList`, then with the switch on its born, reborn and reward groups.
fn play_groups(world: &World, entry: &MpPlayGroupRow) -> Vec<GroupId> {
    let mut groups = entry.group_list.clone();
    if !world
        .get_resource::<MpPlayHeadGroups>()
        .is_some_and(|heads| heads.0)
    {
        return groups;
    }

    for head in [
        entry.born_group_id,
        entry.reborn_group_id,
        entry.reward_group_id,
    ] {
        if head.0 != 0 && !groups.contains(&head) {
            groups.push(head);
        }
    }
    groups
}

fn refusal_text(refusal: MpPlayRefusal) -> String {
    match refusal {
        MpPlayRefusal::TypeStillOpen(open) => format!("mp play {open} of its type is still open"),
        MpPlayRefusal::NoSuchPlay => "no such mp play".to_owned(),
    }
}

/// Official `BaseMpPlay::onLogin`: groups and an owed reward gadget, none on a relogin or as guest.
fn reload_groups(world: &mut World, player: Entity) {
    let relogin = world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if relogin || !own_world(world, uid) {
        return;
    }

    let open: Vec<(u32, u32, bool)> = world
        .get::<PlayRecords>(player)
        .into_iter()
        .flat_map(|records| records.mp_plays.iter())
        .filter(|(_, record)| !record.closed)
        .map(|(&play_id, record)| {
            let owed = !record.reward_remaining.is_empty();
            (play_id, record.entry_id, owed)
        })
        .collect();

    for (play_id, entry_id, owed) in open {
        if let Some(entry) = entry(world, entry_id) {
            load(world, uid, &play_groups(world, &entry), entry.revise_id);
        }
        if !owed {
            continue;
        }
        if let Err(error) = super::mp_play_battle::create_reward_gadget(world, player, play_id) {
            warn!("mp play {play_id}: reward gadget not recreated at login: {error}");
        }
    }
}

/// The world owner's open play with its prepare end, 0 before any prepare.
fn owner_open_play(world: &World, _scene: Entity, play_id: u32) -> Option<u32> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    let record = world.get::<PlayRecords>(player)?.mp_plays.get(&play_id)?;

    (!record.closed).then_some(record.battle.prepare_end_time)
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_resources::{
        ConstValueRow, ConstValues, DungeonTables, ItemTables, MpPlayGroupRow, MpPlayMatchRow,
        ResourcePack, Table,
    };
    use open_shen_types::{ConfigId, GroupId, SceneId, Uid, UnixMillis};
    use open_shen_world_gadget::play::MpPlayRewardPoint;
    use open_shen_world_group::dynamic::DynamicGroups;
    use open_shen_world_group::load::GroupLoadConfig;
    use open_shen_world_group::scripts::{MemberLevels, SceneScripts, load_scene_scripts};
    use open_shen_world_group::vm::ScriptInputs;
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};

    use super::*;
    use crate::runtime::testing::fixture_pack;

    const HOST: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const MAIN_SCENE: SceneId = SceneId(3);
    pub(in crate::seam) const PLAY: u32 = 1;
    /// A second play with no groups.
    pub(in crate::seam) const BARE_PLAY: u32 = 2;
    pub(in crate::seam) const GROUP: GroupId = GroupId(133_003_549);
    /// Play 1's activate group, which only a scene play loads.
    pub(in crate::seam) const ACTIVATE_GROUP: GroupId = GroupId(133_003_550);
    /// Play 1's born and reborn group, loaded only with `MpPlayHeadGroups` on.
    const HEAD_GROUP: GroupId = GroupId(133_003_551);

    const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

    const BLOCK_1: &str = "groups = { { id = 133003549, dynamic_load = true, \
                           pos = { x = 150, y = 0, z = 150 } }, \
                           { id = 133003550, dynamic_load = true, \
                           pos = { x = 160, y = 0, z = 160 } }, \
                           { id = 133003551, dynamic_load = true, \
                           pos = { x = 170, y = 0, z = 170 } } }";

    const GROUP_SCRIPT: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }\n\
                                points = { { config_id = 3, pos = { x = 150, y = 0, z = 150 }, \
                                rot = { x = 0, y = 0, z = 0 } } }";
    const REWARD_POINT: ConfigId = ConfigId(3);
    /// The fixture's plain gadget.
    const PLAIN_GADGET: u32 = 70_220_001;

    fn scene_scripts(cache: &Arc<ScriptCache>) -> SceneScripts {
        let spec = |grid_width_m, range_m| VisionSpec {
            grid_width_m,
            range_m,
        };
        let vision = VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap();
        let sandbox = SandboxSpec {
            constants: open_shen_world_group::consts::SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();

        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        load_scene_scripts(&mut startup, &[MAIN_SCENE], &levels, &vision, &config)
    }

    pub(in crate::seam) fn pack() -> ResourcePack {
        let matched = |id| MpPlayMatchRow {
            id,
            play_type: id,
            ..MpPlayMatchRow::default()
        };
        let entry = MpPlayGroupRow {
            entry_id: 1,
            play_id: PLAY,
            target_pos_list: vec![2346.0, 238.5, -1735.5],
            group_list: vec![GROUP],
            activate_group_list: vec![ACTIVATE_GROUP],
            born_group_id: HEAD_GROUP,
            reborn_group_id: HEAD_GROUP,
            reward_group_id: GROUP,
            reward_config_id: REWARD_POINT,
            ..MpPlayGroupRow::default()
        };
        let bare = MpPlayGroupRow {
            entry_id: 2,
            play_id: BARE_PLAY,
            ..MpPlayGroupRow::default()
        };

        let mut pack = fixture_pack();
        let matches = vec![matched(PLAY), matched(BARE_PLAY)];
        pack.set_dungeon(DungeonTables {
            mp_play_matches: Table::from_rows("matches", matches).unwrap(),
            mp_play_groups: Table::from_rows("groups", vec![entry, bare]).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    /// `pack` with the mp play reward gadget set to the fixture's plain gadget.
    fn reward_pack() -> ResourcePack {
        let reward_gadget = ConstValueRow {
            name: "CONST_VALUE_MP_PLAY_CONFIG".to_owned(),
            value: vec![PLAIN_GADGET.to_string()],
        };
        let const_values = ConstValues::from_rows("const values", vec![reward_gadget]).unwrap();

        let mut pack = pack();
        pack.set_item(ItemTables {
            const_values,
            ..ItemTables::default()
        });
        pack
    }

    /// The host's big world with a guest in it on a transfer login, play 1's groups scripted.
    pub(in crate::seam) fn world() -> (World, Entity, Entity) {
        world_with(&[], pack())
    }

    /// `world` with `extra` plugins on `data`.
    pub(in crate::seam) fn world_with(
        extra: &[Plugin],
        data: ResourcePack,
    ) -> (World, Entity, Entity) {
        let files = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_block1.lua", BLOCK_1),
            ("Scene/3/scene3_group133003549.lua", GROUP_SCRIPT),
            ("Scene/3/scene3_group133003550.lua", GROUP_SCRIPT),
            ("Scene/3/scene3_group133003551.lua", GROUP_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        let files = files
            .into_iter()
            .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()));
        let cache = ScriptCache::preload(files);
        let scripts = scene_scripts(&cache);
        let inputs = ScriptInputs {
            cache,
            limits: VmLimits::default(),
        };

        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_group::PLUGIN);
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_match::PLUGIN);
        for &plugin in extra {
            registrar.add(plugin);
        }
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: HOST,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(data),
            now: UnixMillis(0),
        };
        let mut world = registry
            .new_world(&init, &|world| {
                world.insert_resource(inputs.clone());
                world.insert_resource(scripts.clone());
                world.insert_resource(GroupLoadConfig::default());
            })
            .world;

        let envelope = SaveEnvelope::default();
        let host = registry
            .restore_player(&mut world, HOST, &envelope, WorldRole::Owner)
            .unwrap();
        let guest = registry
            .restore_player(&mut world, GUEST, &envelope, WorldRole::Guest)
            .unwrap();
        let transfer = LoginInfo {
            kind: LoginKind::Transfer,
            is_new: false,
        };
        world.entity_mut(guest).insert(transfer);
        (world, host, guest)
    }

    fn held(world: &World) -> bool {
        holds(world, GROUP)
    }

    pub(in crate::seam) fn holds(world: &World, group: GroupId) -> bool {
        world.resource::<DynamicGroups>().holds(MAIN_SCENE, group)
    }

    fn is_open(world: &World, player: Entity) -> bool {
        let records = world.get::<PlayRecords>(player);
        records.is_some_and(|records| !records.mp_plays[&PLAY].closed)
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn the_crucible_target_is_its_play_records_entry_target_open_or_closed() {
        use open_shen_types::Vec3;

        let (mut world, host, _) = world();
        let none = target_pos(&world, host, 1);

        open(&mut world, host, PLAY).unwrap();
        let opened = target_pos(&world, host, 1);
        close(&mut world, host, PLAY).unwrap();
        open(&mut world, host, BARE_PLAY).unwrap();

        let target = Vec3::new(2346.0, 238.5, -1735.5);
        assert_eq!((none, opened), (None, Some(target)));
        assert_eq!(target_pos(&world, host, 1), Some(target));
        assert_eq!(target_pos(&world, host, 2), Some(Vec3::default()));
        assert_eq!(target_pos(&world, host, 3), None);
    }

    #[test]
    fn a_guests_open_play_is_recorded_but_loads_no_group_into_the_host_world() {
        let (mut world, _, guest) = world();

        open(&mut world, guest, PLAY).unwrap();

        assert!(is_open(&world, guest));
        assert!(!held(&world));
    }

    #[test]
    fn the_hosts_close_unloads_with_no_stray_guest_owner() {
        let (mut world, host, guest) = world();

        open(&mut world, host, PLAY).unwrap();
        let opened = held(&world);
        open(&mut world, guest, PLAY).unwrap();
        close(&mut world, host, PLAY).unwrap();

        assert!(opened);
        assert!(!held(&world));
    }

    #[test]
    fn the_head_group_loads_and_unloads_with_the_play_only_when_switched_on() {
        let (mut world, host, _) = world();

        open(&mut world, host, PLAY).unwrap();
        let off = holds(&world, HEAD_GROUP);
        close(&mut world, host, PLAY).unwrap();
        world.insert_resource(MpPlayHeadGroups(true));
        open(&mut world, host, PLAY).unwrap();
        let on = (held(&world), holds(&world, HEAD_GROUP));
        close(&mut world, host, PLAY).unwrap();

        assert!(!off);
        assert_eq!(on, (true, true));
        assert!(!holds(&world, HEAD_GROUP));
    }

    #[test]
    fn a_switched_on_login_reloads_the_head_group_of_an_open_play() {
        let (mut world, host, _) = world();
        world.insert_resource(MpPlayHeadGroups(true));
        let open_record = PlayRecord {
            entry_id: 1,
            play_type: 1,
            ..PlayRecord::default()
        };
        let records = PlayRecords {
            mp_plays: [(PLAY, open_record)].into(),
            ..PlayRecords::default()
        };
        world.entity_mut(host).insert(records);

        reload_groups(&mut world, host);

        assert!(holds(&world, HEAD_GROUP));
    }

    #[test]
    fn a_login_reloads_only_the_owners_open_plays() {
        let (mut world, host, guest) = world();
        let open_record = PlayRecord {
            entry_id: 1,
            play_type: 1,
            ..PlayRecord::default()
        };
        let records = PlayRecords {
            mp_plays: [(PLAY, open_record)].into(),
            ..PlayRecords::default()
        };
        world.entity_mut(guest).insert(records.clone());

        reload_groups(&mut world, guest);
        let by_guest = held(&world);
        world.entity_mut(host).insert(records);
        reload_groups(&mut world, host);

        assert!(!by_guest);
        assert!(held(&world));
    }

    #[test]
    fn a_login_but_not_a_relogin_brings_back_the_reward_gadget_of_an_owed_play() {
        let (mut world, host, _) = world();
        world.resource_mut::<GameData>().0 = Arc::new(reward_pack());
        let owed = PlayRecord {
            entry_id: 1,
            play_type: 1,
            reward_remaining: vec![HOST],
            reward_world_levels: [(HOST, 0)].into(),
            ..PlayRecord::default()
        };
        let records = PlayRecords {
            mp_plays: [(PLAY, owed)].into(),
            ..PlayRecords::default()
        };
        let relogin = LoginInfo {
            kind: LoginKind::Relogin,
            is_new: false,
        };
        world.entity_mut(host).insert((records, relogin));
        let reward_gadget = |world: &World| {
            world.get::<PlayRecords>(host).unwrap().mp_plays[&PLAY]
                .battle
                .reward_gadget
        };

        reload_groups(&mut world, host);
        let after_relogin = reward_gadget(&world);
        world.entity_mut(host).remove::<LoginInfo>();
        reload_groups(&mut world, host);

        assert_eq!(after_relogin, None);
        let gadget = reward_gadget(&world).unwrap();
        let point = world.get::<MpPlayRewardPoint>(gadget).unwrap();
        assert_eq!(point.info.remain_uid_list, [HOST.0]);
    }
}
