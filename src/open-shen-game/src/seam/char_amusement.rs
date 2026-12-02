//! With world-play, the char amusement dungeon's trial avatars, and its won stages for 062.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::punish::force_quit;
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_types::{Guid, SceneId};
use open_shen_world_play::CharAmusementTeamSwitch;
use open_shen_world_play::multistage::char_amusement::{CharAmusementContext, force_quit_match};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

/// Official `initEnterSceneAvatar` re-lends with no `changeCurAvatar`; a switch skips a lent slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lending {
    Entry,
    Switch,
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.joining.push(on_joining);
        hooks.player_leaving.push(punish_leaver);
    });
    r.on_event(on_team_switch);
    r.on_event(on_left_scene);
}

/// A leave hook, so a logout's ban lands before the save snapshot.
fn punish_leaver(world: &mut World, player: Entity) {
    if let Some(match_id) = force_quit_match(world, player) {
        force_quit(world, player, match_id);
    }
}

/// With feature-activity, 062 records a won stage.
#[cfg(feature = "feature-activity")]
pub(super) fn register_activity(r: &mut Registrar) {
    r.on_event(on_ended);
}

/// Official `checkGeneralMatch`'s char amusement case: the activity's checks, then the scene's.
#[cfg(feature = "feature-activity")]
pub(super) fn check_general_match(
    world: &World,
    player: Entity,
    params: &[u32],
) -> Result<(), open_shen_types::Retcode> {
    use open_shen_types::Retcode;
    use open_shen_world_scene::kind::SceneKind;

    open_shen_feature_activity::char_amusement::check_match(world, player, params)?;
    let presence = world.get::<ScenePresence>(player);
    let presence = presence.ok_or(Retcode::NOT_IN_WORLD_SCENE)?;
    if presence.kind == SceneKind::Dungeon {
        return Err(Retcode::MATCH_INCORRECT_SCENE);
    }

    Ok(())
}

/// Official `onGeneralMatchSucc`'s char amusement case: the host enters the stage for the team.
#[cfg(feature = "feature-activity")]
pub(super) fn start_by_match(
    world: &mut World,
    host: open_shen_types::Uid,
    match_id: u32,
    stage_id: u32,
    team: std::collections::BTreeSet<open_shen_types::Uid>,
) -> Result<(), open_shen_types::Retcode> {
    use open_shen_feature_activity::dungeon_context::start_char_amusement;
    use open_shen_types::Retcode;
    use open_shen_world_scene::world::{WorldMode, WorldState, notify_mp_mode, set_mode};

    let player = world.resource::<PlayerIndex>().get(host);
    let player = player.ok_or(Retcode::FAIL)?;
    let start = start_char_amusement(world, player, stage_id)?;

    if world.resource::<WorldState>().mode == WorldMode::Single {
        set_mode(world, WorldMode::Multi);
        notify_mp_mode(world, Recipient::World { except: None });
        crate::seam::refresh_facts(world);
    }

    let scene = super::dungeon::enter_matched_dungeon(world, player, start, team)?;
    if let Some(mut context) = world.get_mut::<CharAmusementContext>(scene) {
        context.match_id = match_id;
    }
    Ok(())
}

/// Official `onMultistagePlayEnd`; a loss's settle notify has no 7.2 command id.
#[cfg(feature = "feature-activity")]
fn on_ended(world: &mut World, event: &open_shen_world_play::CharAmusementEnded) {
    if !event.success {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let (stage_id, cost_time_s) = (event.stage_id, event.cost_time_s);
    open_shen_feature_activity::char_amusement::finish_stage(world, player, stage_id, cost_time_s);
}

/// Official `createAvatarsAndSetToScene`: each listed uid standing in the scene.
fn on_team_switch(world: &mut World, event: &CharAmusementTeamSwitch) {
    for uid in &event.uids {
        let Some(player) = world.resource::<PlayerIndex>().get(*uid) else {
            continue;
        };
        let present = world.get::<ScenePresence>(player);
        if !present.is_some_and(|presence| presence.scene == event.scene) {
            continue;
        }
        lend(world, player, event.scene, Lending::Switch);
    }
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    if let Some(scene) = scene_entity(world, scene_id) {
        enter(world, player, scene);
    }
}

/// Official `initEnterSceneAvatar`: the lent avatars again, else the current level's.
fn enter(world: &mut World, player: Entity, scene: Entity) {
    if world.get::<CharAmusementContext>(scene).is_none() {
        return;
    }
    let lent = activity_guids(world, player);
    if !lent.is_empty() {
        set_entry_team(world, player, &lent);
        return;
    }
    lend(world, player, scene, Lending::Entry);
}

/// Official `recallInDungeonAvatars`: the player's own team comes back.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if activity_guids(world, player).is_empty() {
        return;
    }
    trial::remove_by_grant(world, player, TrialGrant::Activity, DelNotify::Send);
    set_scene_team(world, player, &[]);
}

/// One uid's slot; a trial avatar that cannot be lent takes the slot's others back.
fn lend(world: &mut World, player: Entity, scene: Entity, lending: Lending) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let context = world.get::<CharAmusementContext>(scene);
    let Some(slot) = context.and_then(|context| context.slots.get(&uid)).cloned() else {
        return;
    };
    if lending == Lending::Switch && slot.created {
        return;
    }

    let mut guids = Vec::new();
    let mut made = Vec::new();
    for trial_id in slot.trial_ids.iter().copied().map(TrialId) {
        match lend_one(world, player, trial_id) {
            Some((guid, Made::Now)) => {
                guids.push(guid);
                made.push(trial_id);
            }
            Some((guid, Made::Before)) => guids.push(guid),
            None => {
                warn!(
                    "{uid} keeps its team: char amusement trial {} was not lent",
                    trial_id.0
                );
                for trial_id in made {
                    trial::remove(world, player, trial_id, DelNotify::Send);
                }
                return;
            }
        }
    }

    if let Some(mut context) = world.get_mut::<CharAmusementContext>(scene)
        && let Some(slot) = context.slots.get_mut(&uid)
    {
        slot.created = true;
    }
    if guids.is_empty() {
        return;
    }
    match lending {
        Lending::Entry => set_entry_team(world, player, &guids),
        Lending::Switch => set_scene_team(world, player, &guids),
    }
    recall_others(world, player, &guids);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Made {
    Now,
    Before,
}

/// Official `findTrialAvatarByAvatarId` first, any grant's, else a reason 13 grant.
fn lend_one(world: &mut World, player: Entity, trial_id: TrialId) -> Option<(Guid, Made)> {
    let data = world.resource::<GameData>().0.clone();
    let avatar_id = data.avatar().trials.get(trial_id.0)?.avatar_id();
    let held = trial::trial_avatars(world, player)
        .into_iter()
        .find(|(_, avatar)| {
            world
                .get::<Avatar>(*avatar)
                .is_some_and(|held| held.avatar_id == avatar_id)
        });
    if let Some((guid, _)) = held {
        return Some((guid, Made::Before));
    }

    let mode = GrantMode::Force;
    let guid = trial::grant(world, player, trial_id, TrialGrant::Activity, mode).ok()??;
    Some((guid, Made::Now))
}

/// Official `setInDungeonAvatarsAndRecallOld`: the last level's lent avatars not kept go.
fn recall_others(world: &mut World, player: Entity, kept: &[Guid]) {
    for (guid, avatar) in trial::trial_avatars(world, player) {
        let Some(held) = world.get::<TrialAvatar>(avatar).copied() else {
            continue;
        };
        if held.grant == TrialGrant::Activity && !kept.contains(&guid) {
            trial::remove(world, player, held.trial_id, DelNotify::Send);
        }
    }
}

fn activity_guids(world: &World, player: Entity) -> Vec<Guid> {
    trial::trial_avatars(world, player)
        .into_iter()
        .filter(|(_, avatar)| {
            world
                .get::<TrialAvatar>(*avatar)
                .is_some_and(|held| held.grant == TrialGrant::Activity)
        })
        .map(|(guid, _)| guid)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use open_shen_player_core::team::specified::is_specified;
    use open_shen_resources::{
        ActivityTables, CharAmusementLevelRow, CharAmusementStageRow, CharAmusementTables, Table,
    };
    use open_shen_types::{Uid, UnixMillis};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::runtime::testing::{
        LEVEL, avatar_changes, first_team, fixture_pack, record_avatar_changes,
    };

    const OWNER: Uid = Uid(1);
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    /// The minimal pack's only trial row, avatar 10000901.
    const TRIAL: u32 = 1;
    const SCENE_ID: SceneId = SceneId(51008);

    struct Fixture {
        world: World,
        registry: Arc<Registry>,
        react: Schedule,
        player: Entity,
        scene: Entity,
    }

    /// Stage 1's two levels both lend `TRIAL`.
    fn tables() -> CharAmusementTables {
        let level = |level_id| CharAmusementLevelRow {
            level_id,
            gallery_id: 28000 + level_id,
            trial_avatar_list: vec![TRIAL],
            ..CharAmusementLevelRow::default()
        };
        let stage = CharAmusementStageRow {
            stage_id: 1,
            level_list: vec![9, 11],
            ..CharAmusementStageRow::default()
        };
        CharAmusementTables {
            levels: Table::from_rows("levels", vec![level(9), level(11)]).unwrap(),
            stages: Table::from_rows("stages", vec![stage]).unwrap(),
            ..CharAmusementTables::default()
        }
    }

    /// The owner standing in a scene whose context assigned level 9.
    fn fixture() -> Fixture {
        let mut pack = fixture_pack();
        pack.set_activity(ActivityTables {
            char_amusement: tables(),
            ..ActivityTables::default()
        });
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        record_avatar_changes(&mut registrar);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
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
        let player = world.resource::<PlayerIndex>().get(OWNER).unwrap();

        let team = BTreeSet::from([OWNER]);
        let mut context = CharAmusementContext::new(&tables(), 1, &team).unwrap();
        context.assign_trial_avatars(&tables(), &mut WorldRng::from_seed(1));
        let scene = world.spawn(context).id();
        let presence = ScenePresence {
            scene,
            scene_id: SCENE_ID,
            kind: SceneKind::Dungeon,
        };
        world.entity_mut(player).insert(presence);

        Fixture {
            world,
            registry,
            react,
            player,
            scene,
        }
    }

    fn changes(fixture: &mut Fixture) -> Vec<(Guid, Guid)> {
        avatar_changes(&mut fixture.world, &fixture.registry, &mut fixture.react)
    }

    fn switch(fixture: &mut Fixture) {
        let event = CharAmusementTeamSwitch {
            scene: fixture.scene,
            uids: vec![OWNER],
        };
        on_team_switch(&mut fixture.world, &event);
    }

    fn slot_created(fixture: &Fixture) -> bool {
        let context = fixture.world.get::<CharAmusementContext>(fixture.scene);
        context.unwrap().slots[&OWNER].created
    }

    fn next_level(fixture: &mut Fixture) {
        let mut context = fixture
            .world
            .get_mut::<CharAmusementContext>(fixture.scene)
            .unwrap();
        assert!(context.next_level());
        assert!(context.assign_trial_avatars(&tables(), &mut WorldRng::from_seed(1)));
    }

    #[test]
    fn a_switch_lends_the_slot_as_the_scene_team_once() {
        let mut fixture = fixture();

        switch(&mut fixture);
        let lent = activity_guids(&fixture.world, fixture.player);
        switch(&mut fixture);

        assert_eq!(lent.len(), 1);
        assert_eq!(activity_guids(&fixture.world, fixture.player), lent);
        assert!(is_specified(&fixture.world, fixture.player));
        assert!(slot_created(&fixture));
        let avatar = trial::by_guid(&fixture.world, fixture.player, lent[0]).unwrap();
        let held = fixture.world.get::<TrialAvatar>(avatar).unwrap();
        assert_eq!(
            (held.trial_id, held.grant),
            (TrialId(TRIAL), TrialGrant::Activity)
        );
    }

    #[test]
    fn the_next_level_reuses_a_held_trial_avatar_of_the_same_avatar() {
        let mut fixture = fixture();
        switch(&mut fixture);
        let first = activity_guids(&fixture.world, fixture.player);
        next_level(&mut fixture);

        switch(&mut fixture);

        assert_eq!(activity_guids(&fixture.world, fixture.player), first);
        assert!(slot_created(&fixture));
    }

    #[test]
    fn a_refused_grant_takes_back_the_rest_and_leaves_the_slot() {
        let mut fixture = fixture();
        let mut context = fixture
            .world
            .get_mut::<CharAmusementContext>(fixture.scene)
            .unwrap();
        context.slots.get_mut(&OWNER).unwrap().trial_ids = vec![TRIAL, 42];

        switch(&mut fixture);

        assert!(activity_guids(&fixture.world, fixture.player).is_empty());
        assert!(!is_specified(&fixture.world, fixture.player));
        assert!(!slot_created(&fixture));
    }

    #[test]
    fn a_player_outside_the_scene_is_not_lent_anything() {
        let mut fixture = fixture();
        fixture
            .world
            .entity_mut(fixture.player)
            .remove::<ScenePresence>();

        switch(&mut fixture);

        assert!(activity_guids(&fixture.world, fixture.player).is_empty());
        assert!(!slot_created(&fixture));
    }

    #[test]
    fn entry_lends_the_level_and_fields_lent_avatars_again() {
        let mut fixture = fixture();
        let (player, scene) = (fixture.player, fixture.scene);

        enter(&mut fixture.world, player, scene);
        let lent = activity_guids(&fixture.world, player);
        set_scene_team(&mut fixture.world, player, &[]);
        enter(&mut fixture.world, player, scene);

        assert_eq!(lent.len(), 1);
        assert_eq!(activity_guids(&fixture.world, player), lent);
        assert!(is_specified(&fixture.world, player));
    }

    #[test]
    fn entry_fields_the_lent_team_without_a_current_avatar_change() {
        let mut fixture = fixture();
        let (player, scene) = (fixture.player, fixture.scene);
        first_team(&mut fixture.world, player);

        enter(&mut fixture.world, player, scene);

        assert_eq!(activity_guids(&fixture.world, player).len(), 1);
        assert!(changes(&mut fixture).is_empty());
    }

    #[test]
    fn a_switch_raises_a_current_avatar_change_to_the_lent_lead() {
        let mut fixture = fixture();
        let own = first_team(&mut fixture.world, fixture.player);

        switch(&mut fixture);

        let lent = activity_guids(&fixture.world, fixture.player);
        assert_eq!(changes(&mut fixture), [(own, lent[0])]);
    }

    #[test]
    fn entry_into_a_scene_without_a_context_lends_nothing() {
        let mut fixture = fixture();
        let plain = fixture.world.spawn_empty().id();

        enter(&mut fixture.world, fixture.player, plain);

        assert!(activity_guids(&fixture.world, fixture.player).is_empty());
    }

    #[test]
    fn leaving_the_scene_recalls_the_lent_avatars() {
        let mut fixture = fixture();
        switch(&mut fixture);
        let left = LeftScene {
            uid: OWNER,
            scene_id: SCENE_ID,
        };

        on_left_scene(&mut fixture.world, &left);

        assert!(activity_guids(&fixture.world, fixture.player).is_empty());
        assert!(!is_specified(&fixture.world, fixture.player));
    }

    #[test]
    fn re_entry_after_leaving_lends_again() {
        let mut fixture = fixture();
        let (player, scene) = (fixture.player, fixture.scene);
        switch(&mut fixture);
        let left = LeftScene {
            uid: OWNER,
            scene_id: SCENE_ID,
        };
        on_left_scene(&mut fixture.world, &left);

        enter(&mut fixture.world, player, scene);

        assert_eq!(activity_guids(&fixture.world, player).len(), 1);
    }
}
