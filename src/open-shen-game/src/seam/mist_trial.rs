//! With world-play and feature-activity, the mist trial's lent team, floor level, stats and settle.

use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::mist_trial::{
    self as activity, MistTrialLend, MistTrialSettle, StatDelta, gallery_settled, level,
    opening_schedule,
};
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::avatar::{avatar_info, by_guid_with_trials};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::{AvatarType, MistTrialBestAvatar};
use open_shen_types::{Guid, SceneId, Uid};
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_combat::{MistTrialStatRaised, MistTrialStats, WatchedReaction, mist_trial};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled};
use open_shen_world_gadget::state::GadgetStateChanged;
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, GallerySettled, StopReason, register_gallery_kind,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::{debug, warn};

const KIND: SnapshotKind = SnapshotKind::MIST_TRIAL_ACTIVITY;

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::MistTrial,
    init: |_, _| Ok(()),
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: None,
    settle_detail: None,
    update_score: None,
    on_avatar_died: None,
};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        register_gallery_kind(world, DEF);
        world.init_resource::<DespawnedTrials>();
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.joining.push(on_joining);
        // Ahead of world-dungeon's hook, whose settle event arrives once the scene is gone.
        hooks.despawning.insert(0, keep_despawned_trial);
    });
    r.on_event(on_left_scene);
    r.on_player(PlayerPhase::Leaving, recall);
    r.on_event(on_gallery_settled);
    r.on_event(on_stat_raised);
    r.on_event(on_reaction);
    r.on_event(on_gadget_state);
    r.on_event(on_challenge_finished);
    r.on_event(on_dungeon_settled);
}

/// Levels of trials whose scene despawned mid-run, a teleport or logout out, kept for their settle.
#[derive(Resource, Default)]
struct DespawnedTrials(HashMap<Entity, u32>);

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    let Some(ActivityDungeon::MistTrial { level_id, lends }) = context.cloned() else {
        return;
    };
    lend(world, player, &lends);
    if let Some(scene) = scene {
        enable_stats(world, scene, level_id);
    }
}

/// Official `enableMistTrialStat` on the dungeon's first entry, with the level's stat list.
fn enable_stats(world: &mut World, scene: Entity, level_id: u32) {
    if world.get::<MistTrialStats>(scene).is_some() {
        return;
    }
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let (dungeon, owner) = (instance.def.id, instance.creator);
    let data = world.resource::<GameData>().0.clone();
    let Some(level) = data.activity().mist_trial_levels.get(level_id) else {
        return;
    };

    mist_trial::enable(world, scene, dungeon, owner, &level.statistics_id_list);
}

/// Official `checkGrantDungeonAvatars`: what is lent already is kept, the rest lent now.
fn lend(world: &mut World, player: Entity, lends: &[MistTrialLend]) {
    let mut guids = Vec::with_capacity(lends.len());
    for lend in lends {
        let Some(guid) = lend_one(world, player, *lend) else {
            warn!("the mist trial keeps the player's team: {lend:?} was not lent");
            recall(world, player);
            return;
        };
        guids.push(guid);
    }

    set_entry_team(world, player, &guids);
}

/// A trial avatar of reason 4, or official `createMistTrialMirrorAvatar`'s snapshot.
fn lend_one(world: &mut World, player: Entity, lend: MistTrialLend) -> Option<Guid> {
    match lend {
        MistTrialLend::Trial(trial_id) => {
            let lent = TrialAvatar {
                trial_id,
                grant: TrialGrant::MistTrial,
            };
            let held = trial::trial_avatars(world, player)
                .into_iter()
                .find(|(_, avatar)| world.get::<TrialAvatar>(*avatar) == Some(&lent));
            if let Some((guid, _)) = held {
                return Some(guid);
            }
            let mode = GrantMode::Force;
            trial::grant(world, player, trial_id, TrialGrant::MistTrial, mode).ok()?
        }
        MistTrialLend::Formal(source) => mirror::mirror_of(world, player, source, KIND)
            .or_else(|| mirror::snapshot(world, player, source, KIND).ok()),
    }
}

/// Official `onLeaveSceneEvent`'s `checkRecallDungeonAvatars`: the player's own team comes back.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        recall(world, player);
    }
}

fn recall(world: &mut World, player: Entity) {
    let trials = trial::remove_by_grant(world, player, TrialGrant::MistTrial, DelNotify::Send);
    let mirrors = mirror::remove_kind(world, player, KIND);
    if trials > 0 || mirrors > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// Official `onGallerySettleEvent` of a mist trial gallery to its dungeon's creator.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().galleries.get(event.gallery_id.0);
    let is_mist_trial =
        row.is_some_and(|row| GalleryKind::from_name(&row.gallery_type) == GalleryKind::MistTrial);
    let instance = world.get::<DungeonScene>(event.scene);
    let instance = instance.filter(|instance| instance.creator == event.uid);
    let Some(dungeon) = instance.map(|instance| instance.def.id) else {
        return;
    };
    let player = world.resource::<PlayerIndex>().get(event.uid);
    let Some(player) = player.filter(|_| is_mist_trial) else {
        return;
    };

    let result = &event.result;
    let duration_s = u32::try_from(result.duration.as_secs()).unwrap_or(u32::MAX);
    let stats = world.get::<MistTrialStats>(event.scene);
    let strongest = stats.map(|stats| (stats.strongest_blow, stats.strongest_blow_avatar));
    let (strongest_blow, blow_guid) = strongest.unwrap_or_default();
    let blow_avatar = by_guid_with_trials(world, player, blow_guid);
    let settle = MistTrialSettle {
        success: result.reason == StopReason::LuaSuccess,
        duration_s,
        team: lent_team(world, player),
        strongest_blow,
        best_hit: blow_avatar.and_then(|avatar| best_avatar(world, avatar)),
    };
    gallery_settled(world, player, dungeon, &settle);
}

/// Official `updatePlayerStat`: the watcher moves only while the player is in the dungeon.
fn on_stat_raised(world: &mut World, event: &MistTrialStatRaised) {
    if !players_in_scene(world, event.scene).contains(&event.uid) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let delta = StatDelta {
        dungeon: event.dungeon,
        stat_id: event.stat_id,
        delta: event.delta,
    };
    activity::report_stat(world, player, delta);
}

/// The 7.2 client's reaction meta carries no type, so the server's own reactions stand in.
fn on_reaction(world: &mut World, event: &WatchedReaction) {
    mist_trial::on_reaction(world, event.target, event.uid, event.reaction);
}

fn on_gadget_state(world: &mut World, event: &GadgetStateChanged) {
    let Some(scene) = world.get::<InScene>(event.gadget).map(|at| at.scene) else {
        return;
    };
    mist_trial::on_gadget_state(world, scene, event.gadget_id.0, event.new);
}

fn on_challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let success = event.result == ChallengeResult::Success;
    mist_trial::on_challenge_finished(world, scene, event.index.0, success);
}

fn keep_despawned_trial(world: &mut World, scene: Entity) {
    let running = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.phase == DungeonPhase::Running);
    let context = world.get::<ActivityDungeon>(scene).filter(|_| running);
    let Some(&ActivityDungeon::MistTrial { level_id, .. }) = context else {
        return;
    };

    world
        .resource_mut::<DespawnedTrials>()
        .0
        .insert(scene, level_id);
}

/// Official `onMistTrialDungeonSettle`, for each player the dungeon settles.
fn on_dungeon_settled(world: &mut World, event: &DungeonSettled) {
    let kept = world
        .resource_mut::<DespawnedTrials>()
        .0
        .remove(&event.scene);
    let level_id = match world.get::<ActivityDungeon>(event.scene) {
        Some(ActivityDungeon::MistTrial { level_id, .. }) => Some(*level_id),
        _ => kept,
    };
    let Some(level_id) = level_id else {
        return;
    };
    mist_trial::settle(world, event.scene);
    let stats = world.get::<MistTrialStats>(event.scene);
    let values: Vec<_> = event
        .players
        .iter()
        .map(|settle| {
            let values = stats.map(|stats| stats.player_values(settle.uid));
            (settle.uid, values.unwrap_or_default())
        })
        .collect();

    let success = event.result.outcome == DungeonOutcome::Success;
    for (uid, values) in values {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        activity::dungeon_settled(world, player, level_id, success, values);
    }
}

/// Official `informal_avatar_guid_vec_`: the scene team as lent, in order.
fn lent_team(world: &World, player: Entity) -> Vec<MistTrialBestAvatar> {
    let Some(team) = world.get::<ActiveTeam>(player) else {
        return Vec::new();
    };
    let best = |avatar: &Entity| best_avatar(world, *avatar);

    team.avatars.iter().filter_map(best).collect()
}

fn best_avatar(world: &World, avatar: Entity) -> Option<MistTrialBestAvatar> {
    let info = avatar_info(world, avatar)?;
    Some(MistTrialBestAvatar {
        avatar_id: info.avatar_id,
        avatar_type: AvatarType(i32::try_from(info.avatar_type).ok()?),
        costume_id: info.costume_id,
        ..MistTrialBestAvatar::default()
    })
}

fn on_start(world: &mut World, gallery: Entity) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let (owner, scene) = (held.owner, held.scene);
    start_floor_level(world, owner, scene);
}

/// Official `MistTrialGallery::onStart`: the level row's key at 1 on the owner's team entity.
fn start_floor_level(world: &mut World, owner: Uid, scene: Entity) -> bool {
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };
    let Some(dungeon) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id)
    else {
        debug!("mist trial gallery started off a dungeon, no floor level");
        return false;
    };
    let Some(schedule) = opening_schedule(world, player) else {
        debug!("{owner} has no opening mist trial, no floor level in dungeon {dungeon}");
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = level(&data, schedule, dungeon) else {
        debug!("no mist trial level for schedule {schedule:?} and dungeon {dungeon}");
        return false;
    };
    let Some(team) = team_entity(world, owner, scene) else {
        debug!("{owner} has no team entity in the mist trial dungeon, no floor level");
        return false;
    };

    set_server_global_value(world, team, &row.server_global_value_key, 1.0)
}

pub(super) fn team_entity(world: &World, owner: Uid, scene: Entity) -> Option<Entity> {
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    teams
        .iter(world)
        .find(|(_, team, held)| team.owner == owner && held.scene == scene)
        .map(|(team, _, _)| team)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::proto::MistTrialDetailBin;
    use open_shen_feature_activity::record::Activities;
    use open_shen_feature_activity::{ActivityId, RawActivityEntry, apply_calendar};
    use open_shen_player_core::avatar::TrialId;
    use open_shen_player_core::team::specified::is_specified;
    use open_shen_protobuf::Message;
    use open_shen_resources::{
        ActivityMistTrialLevelRow, ActivityTables, DungeonRow, DungeonTables, NewActivityRow,
        NewActivityType, ResourcePack, Table, TypeName, key_hash,
    };
    use open_shen_types::{DungeonId, EntityId, UnixMillis};
    use open_shen_world_ability::ServerGlobalValues;
    use open_shen_world_dungeon::DungeonDef;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::runtime::testing::{
        LEVEL, avatar_changes, first_team, fixture_pack, record_avatar_changes,
    };

    const OWNER: Uid = Uid(1);
    const MIST_TRIAL: u32 = 5114;
    const SCHEDULE: u32 = 5_114_001;
    const DUNGEON: DungeonId = DungeonId(8301);
    const OTHER_DUNGEON: DungeonId = DungeonId(8302);
    const KEY: &str = "SGV_ABILITY_Mist_Level";
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;
    /// The minimal pack's only trial row.
    const TRIAL: TrialId = TrialId(1);
    const LEVEL_ID: u32 = 16;

    struct Fixture {
        world: World,
        registry: Arc<Registry>,
        react: Schedule,
        scene: Entity,
        team: Entity,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let mist_trial = NewActivityRow {
            activity_id: MIST_TRIAL,
            activity_type: TypeName::Known(NewActivityType::Misttrial),
            ..NewActivityRow::default()
        };
        let level = ActivityMistTrialLevelRow {
            id: LEVEL_ID,
            schedule_id: SCHEDULE,
            dungeon_id: DUNGEON,
            server_global_value_key: KEY.to_owned(),
            ..ActivityMistTrialLevelRow::default()
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![mist_trial]).unwrap(),
            mist_trial_levels: Table::from_rows("levels", vec![level]).unwrap(),
            ..ActivityTables::default()
        });
        let dungeon = |id| DungeonRow {
            id,
            ..DungeonRow::default()
        };
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![dungeon(DUNGEON), dungeon(OTHER_DUNGEON)])
                .unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    /// The owner restored, its team entity in a scene that is an instance of `dungeon`, if any.
    fn fixture(dungeon: Option<DungeonId>) -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        record_avatar_changes(&mut registrar);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let parts = registry.new_world(&init, &|_| {});
        let (mut world, react) = (parts.world, parts.react);
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        let scene = world.spawn_empty().id();
        if let Some(dungeon) = dungeon {
            let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon).unwrap();
            world
                .entity_mut(scene)
                .insert(DungeonScene::new(def, OWNER, None));
        }
        let in_scene = InScene {
            scene,
            id: EntityId::from_raw(0x0400_0001),
        };
        let team = world.spawn((TeamEntity { owner: OWNER }, in_scene)).id();

        Fixture {
            world,
            registry,
            react,
            scene,
            team,
        }
    }

    fn changes(fixture: &mut Fixture) -> Vec<(Guid, Guid)> {
        avatar_changes(&mut fixture.world, &fixture.registry, &mut fixture.react)
    }

    fn open_mist_trial(world: &mut World) {
        let entry = RawActivityEntry {
            id: SCHEDULE,
            ref_id: MIST_TRIAL,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(world, 1, [entry]);
    }

    fn floor_level(fixture: &Fixture) -> Option<f32> {
        let values = fixture.world.get::<ServerGlobalValues>(fixture.team)?;
        values.get(key_hash(KEY))
    }

    fn try_times(fixture: &Fixture) -> u32 {
        let player = fixture.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let activities = fixture.world.get::<Activities>(player).unwrap();
        let record = activities.get(ActivityId(MIST_TRIAL)).unwrap();
        let detail = MistTrialDetailBin::decode(&record.detail[..]).unwrap();

        detail
            .levels
            .get(&LEVEL_ID)
            .map_or(0, |level| level.try_times)
    }

    #[test]
    fn a_trial_whose_scene_goes_with_its_last_player_still_counts_a_try() {
        let mut fixture = fixture(Some(DUNGEON));
        open_mist_trial(&mut fixture.world);
        let context = ActivityDungeon::MistTrial {
            level_id: LEVEL_ID,
            lends: Vec::new(),
        };
        fixture.world.entity_mut(fixture.scene).insert(context);
        let mut instance = fixture
            .world
            .get_mut::<DungeonScene>(fixture.scene)
            .unwrap();
        instance.phase = DungeonPhase::Running;
        instance.players = vec![OWNER];

        despawn_scene(&mut fixture.world, fixture.scene);
        let routes = fixture.registry.routes();
        settle(
            &mut fixture.world,
            routes,
            &mut fixture.react,
            SettleLimits::default(),
        );

        assert_eq!(try_times(&fixture), 1);
    }

    #[test]
    fn the_start_sets_the_floor_level_on_the_owners_team() {
        let mut fixture = fixture(Some(DUNGEON));
        open_mist_trial(&mut fixture.world);

        assert!(start_floor_level(&mut fixture.world, OWNER, fixture.scene));
        assert_eq!(floor_level(&fixture), Some(1.0));
    }

    #[test]
    fn the_start_sets_nothing_without_the_activity_or_off_a_dungeon() {
        let mut fixture = fixture(Some(DUNGEON));
        assert!(!start_floor_level(&mut fixture.world, OWNER, fixture.scene));

        let mut off_dungeon = self::fixture(None);
        open_mist_trial(&mut off_dungeon.world);
        let scene = off_dungeon.scene;
        assert!(!start_floor_level(&mut off_dungeon.world, OWNER, scene));

        let mut no_row = self::fixture(Some(OTHER_DUNGEON));
        open_mist_trial(&mut no_row.world);
        let scene = no_row.scene;
        assert!(!start_floor_level(&mut no_row.world, OWNER, scene));

        assert_eq!(floor_level(&fixture), None);
        assert_eq!(floor_level(&off_dungeon), None);
        assert_eq!(floor_level(&no_row), None);
    }

    #[test]
    fn the_entry_lends_the_team_without_a_current_avatar_change() {
        let mut fixture = fixture(Some(DUNGEON));
        let player = fixture.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        first_team(&mut fixture.world, player);

        lend(&mut fixture.world, player, &[MistTrialLend::Trial(TRIAL)]);
        let specified = is_specified(&fixture.world, player);
        let entered = changes(&mut fixture);
        recall(&mut fixture.world, player);

        assert!(specified);
        assert!(entered.is_empty());
        assert_eq!(changes(&mut fixture).len(), 1);
    }
}
