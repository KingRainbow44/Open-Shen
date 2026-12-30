//! Avatar as creature: player fields for the scene entity and team, world fields for `AvatarInfo`.

pub(super) mod equip;
pub(super) mod guns;
pub(super) mod item;
pub(super) mod moon_phase;
pub(super) mod revive;
pub(super) mod team;

use open_shen_ecs::prelude::{Entity, HandlerCtx, PlayerIndex, Registrar, World, owner_of};
use open_shen_player_core::avatar::fetter::{FetterFact, refresh_related};
use open_shen_player_core::avatar::{
    AvatarCore, WorldAvatarView, avatar_info, by_guid, change_element, check_change_element,
    level_prop_pair, notify_skill_info, open_special_prouds, skill_info_notify,
};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    AvatarChangeElementTypeReq, AvatarInfo, SceneEntityInfo, SceneTeamAvatar,
};
use open_shen_types::{EntityId, LifeState, SceneId};
use open_shen_world_ability::{equip_affix_list, notify_affix_cooldowns};
use open_shen_world_combat::{
    DamageHooks, FightProps, InCombat, Life, Satiation, avatar_satiation_data, fill_info_props,
    saved_view, set_hp_ratio, zero_energy,
};
use open_shen_world_scene::enter::{Entering, SameScene};
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::team::on_field;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::warn;

use crate::runtime::defer;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.entity.push(avatar_entity_props);
        hooks.team_avatar.push(team_avatar_info);
        // The 7.2 client ignores the skill map in the login `AvatarDataNotify`.
        hooks.avatar_entered.push(skill_info_on_join);
        hooks.entry_avatar_rows.push(skill_info_row);
        world.insert_resource(WorldAvatarView {
            entity_id: Some(scene_entity_id),
            fill_info: Some(world_avatar_fields),
            scene: Some(avatar_scene),
            life_state: Some(avatar_life_state),
            satiation_data: Some(avatar_satiation_data),
            in_combat: Some(avatar_in_combat),
        });

        world.get_resource_or_init::<DamageHooks>().avatar_level = Some(avatar_level);
    });

    r.on_event(skill_info_after_costume);
    r.on_event(skill_info_after_entry);
    r.on_event(affix_cooldowns_after_entry);
    r.on_event(fetters_after_quest);
    r.on_event(special_prouds_after_quest);
    r.on_event(fetters_after_parent_quest);
    r.on_event(hp_full_after_level_up);
    r.on_notify(change_element_type);
}

/// Changes the avatar's element at a statue.
///
/// The 7.2 statue waits for no reply, so none is sent.
fn change_element_type(world: &mut World, ctx: &HandlerCtx, req: AvatarChangeElementTypeReq) {
    let scene = SceneId(req.scene_id);
    match check_change_element(world, ctx.player, scene, req.area_id) {
        Ok(plan) => {
            zero_energy(world, plan.avatar());
            change_element(world, plan);
        }
        Err(retcode) => warn!(
            "element change of {} at area {} of scene {scene} refused: {retcode:?}",
            ctx.uid, req.area_id
        ),
    }
}

/// Refreshes the fetters tied to a quest once it finishes.
fn fetters_after_quest(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        refresh_related(world, player, FetterFact::Quest(event.quest_id));
    }
}

/// Opens the special proud skills tied to a quest once it finishes.
fn special_prouds_after_quest(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    // A Hexenzirkel passive makes its avatar count for the party at once.
    if open_special_prouds(world, player, event.quest_id) {
        moon_phase::refresh(world, player);
    }
}

/// Refreshes the fetters tied to a parent quest once it finishes.
fn fetters_after_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        refresh_related(world, player, FetterFact::ParentQuest(event.main_id));
    }
}

/// Fills a living avatar's HP on a level up or promotion.
fn hp_full_after_level_up(world: &mut World, event: &PlayerEvent) {
    let (PlayerEventKind::AvatarLevelUp { guid, .. }
    | PlayerEventKind::AvatarPromoted { guid, .. }) = event.kind
    else {
        return;
    };

    // Not yet summed: no max HP to fill, and its first recalc sets the HP.
    let summed = by_guid(world, event.player, guid).filter(|avatar| {
        world
            .get::<FightProps>(*avatar)
            .is_some_and(|props| props.max_hp() > 0.0)
    });

    if let Some(avatar) = summed {
        set_hp_ratio(world, avatar, 1.0);
    }
}

/// Repeats the init rows' notify at `PostEnterScene`: the 7.2 client lost the relog cooldown.
fn skill_info_after_entry(world: &mut World, event: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    for avatar in on_field(world, player) {
        notify_skill_info(world, avatar);
    }
}

/// The 7.2 client arms an affix cooldown only from a start notify after the appear.
fn affix_cooldowns_after_entry(world: &mut World, event: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    for avatar in on_field(world, player) {
        notify_affix_cooldowns(world, avatar);
    }
}

/// Resends the skill info after a costume change, or the 7.2 client loses the cooldown.
fn skill_info_after_costume(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::CostumeChanged { guid } = event.kind else {
        return;
    };

    let player = event.player;
    defer(world, move |cx| {
        if let Some(avatar) = by_guid(cx.world, player, guid) {
            notify_skill_info(cx.world, avatar);
        }
    });
}

/// A team change or same-scene entry sends it at once.
///
/// A full entry's init rows carry it.
fn skill_info_on_join(world: &mut World, avatar: Entity) {
    let full_entry = owner_of(world, avatar)
        .and_then(|(player, _)| world.get::<Entering>(player))
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::No);
    if !full_entry {
        notify_skill_info(world, avatar);
    }
}

/// The skill info row, which goes after the game time and ahead of the team rows.
fn skill_info_row(world: &World, avatar: Entity) -> Option<Packet> {
    skill_info_notify(world, avatar).map(Packet::from)
}

fn avatar_level(world: &World, avatar: Entity) -> Option<u32> {
    world.get::<AvatarCore>(avatar).map(|core| core.level)
}

fn scene_entity_id(world: &World, avatar: Entity) -> Option<EntityId> {
    world.get::<InScene>(avatar).map(|in_scene| in_scene.id)
}

fn avatar_scene(world: &World, avatar: Entity) -> Option<Entity> {
    world.get::<InScene>(avatar).map(|in_scene| in_scene.scene)
}

/// The saved life until world-combat's first recalc, as `world_avatar_fields` shows it.
fn avatar_life_state(world: &World, avatar: Entity) -> Option<LifeState> {
    if let Some((_, life)) = saved_view(world, avatar) {
        return Some(life);
    }
    world.get::<Life>(avatar).map(|life| life.state)
}

/// Stands the avatar's combat mixin in for the player's monster alerts.
fn avatar_in_combat(world: &World, avatar: Entity) -> bool {
    world.get::<InCombat>(avatar).is_some()
}

/// Fills the avatar's info with the saved state until world-combat sums props, then live.
///
/// The live props are unbuffed.
fn world_avatar_fields(world: &World, avatar: Entity, info: &mut AvatarInfo) {
    info.equip_affix_list = equip_affix_list(world, avatar);
    if let Some(satiation) = world.get::<Satiation>(avatar) {
        fill_info_props(satiation, &mut info.prop_map);
    }

    if let Some((props, life)) = saved_view(world, avatar) {
        info.fight_prop_map = props.appear_map();
        info.life_state = life.code();
        return;
    }

    let summed = world
        .get::<FightProps>(avatar)
        .filter(|props| props.max_hp() > 0.0);
    if let Some(props) = summed {
        info.fight_prop_map = props.appear_map();
    }

    if let Some(life) = world.get::<Life>(avatar) {
        info.life_state = life.state.code();
    }
}

/// Fills the level pair.
///
/// world-combat's hook fills the fight props.
fn avatar_entity_props(world: &World, avatar: Entity, info: &mut SceneEntityInfo) {
    let Some(core) = world.get::<AvatarCore>(avatar) else {
        return;
    };
    info.prop_list = vec![level_prop_pair(core)];
}

/// Fills `avatar_info` in multiplayer only.
fn team_avatar_info(world: &World, avatar: Entity, entry: &mut SceneTeamAvatar) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        entry.avatar_info = avatar_info(world, avatar);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_ecs::prelude::{
        Avatar, ClockState, ObjectGuid, PausableClock, PlayerIndex, PropMap, PropSource,
        PropSources, Recipient, SkillCooldown, SkillCooldowns, owner_of,
    };
    use std::time::Duration;

    use open_shen_ecs::seam::{AffixCooldown, AffixCooldowns};
    use open_shen_player_core::avatar::{AddNotify, by_id, obtain};
    use open_shen_player_core::basic::open_state::{self, OpenStateId};
    use open_shen_proto::game::{
        ActionReasonType, AvatarChangeCostumeReq, EnterSceneDoneReq, EnterSceneReadyReq,
        PostEnterSceneReq, PropPair, PropValue, ProtEntityType, SceneInitFinishReq, VisionType,
        prop_value,
    };
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::{
        AvatarId, EntityCategory, FightProp, Guid, LifeState, PlayerDieType, SkillId, Uid,
        UnixMillis,
    };
    use open_shen_world_combat::props::init::SavedCombat;
    use open_shen_world_combat::refresh;
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::enter::{
        LoginEnter, LoginEnterKind, ScenePresence, begin_login_enter,
    };
    use open_shen_world_scene::entity::{
        SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
    };
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, Coop, GUEST, HOST};
    use crate::login::born::tests::HERO;
    use crate::runtime::testing::Sent;

    /// The fixture hero's `isDefaultUnlock` costume, owned from the first login.
    const HERO_SECOND_COSTUME: u32 = 290_101;
    const OPEN_STATE_AVATAR_FASHION: OpenStateId = OpenStateId(54);
    const SESSION: u32 = 7;

    /// The fixture hero's elemental skill, the one with a skill row and two charges.
    const ELEMENTAL_ART: u32 = 90102;

    /// Aquila Favonia's passive at refinement 2.
    const AQUILA_AFFIX: u32 = 111501;
    const AQUILA_CD_MS: u32 = 15_000;

    fn world_with_avatar(mode: WorldMode) -> (World, Entity) {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: Uid(10001),
            mode,
            main_scene: None,
            root,
            owner_pause: ClockState::Running,
        });

        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: UnixMillis(0),
        };

        let avatar = Avatar { avatar_id: AvatarId(10000007) };
        let entity = world.spawn((avatar, core, ObjectGuid(Guid(7)))).id();

        (world, entity)
    }

    fn obtain_hero(world: &mut World, uid: Uid) -> Entity {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        let (hero, reason) = (AvatarId(HERO), ActionReasonType::ADD_AVATAR);
        obtain(world, player, hero, reason, AddNotify::Skip);

        by_id(world, player, hero).unwrap()
    }

    fn start_cooldown(world: &mut World, avatar: Entity) -> SkillId {
        let (player, _) = owner_of(world, avatar).unwrap();
        let now = world.get::<PausableClock>(player).unwrap().now_ms();
        let skill = SkillId(ELEMENTAL_ART);

        let cooling = SkillCooldown {
            start_ms: now,
            full_cd_ms: [6_000].into_iter().collect(),
        };

        let cooldowns = SkillCooldowns([(skill, cooling)].into());
        world.entity_mut(avatar).insert(cooldowns);

        skill
    }

    fn start_affix_cooldown(world: &mut World, avatar: Entity) {
        let (player, _) = owner_of(world, avatar).unwrap();
        let now = world.get::<PausableClock>(player).unwrap().now_ms();

        let cooling = AffixCooldown { start_ms: now, cd_ms: AQUILA_CD_MS };
        let cooldowns = AffixCooldowns([(AQUILA_AFFIX, cooling)].into());
        world.entity_mut(avatar).insert(cooldowns);
    }

    fn enter_field(world: &mut World, avatars: &[(Entity, Uid)]) {
        let scene = world.resource::<PlayerIndex>().get(HOST).unwrap();
        let scene = world.get::<ScenePresence>(scene).unwrap().scene;

        let specs = avatars
            .iter()
            .map(|(avatar, uid)| {
                let spec = SpawnSpec {
                    scene,
                    category: EntityCategory::Avatar,
                    transform: Transform::default(),
                    visibility: Visibility::Hidden,
                    authority: AuthorityRule::Owner(*uid),
                    id: SpawnId::Allocate,
                };
                (Some(*avatar), spec)
            })
            .collect();

        let meet = VisionContext { kind: VisionType::MEET, param: 0 };
        spawn_entities(world, specs, meet).unwrap();
    }

    #[test]
    fn an_avatar_joining_a_field_tells_only_its_own_player_its_cooling_skills() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let host_avatar = obtain_hero(&mut world, HOST);
        let guest_avatar = obtain_hero(&mut world, GUEST);
        let skill = start_cooldown(&mut world, guest_avatar);
        let guid = world.get::<ObjectGuid>(guest_avatar).unwrap().0;
        testing::sent(&mut world);

        enter_field(&mut world, &[(host_avatar, HOST), (guest_avatar, GUEST)]);

        let notifies: Vec<(Recipient, u64, Vec<u32>)> = testing::sent(&mut world)
            .into_iter()
            .filter_map(|(to, packet)| match packet {
                Packet::AvatarSkillInfoNotify(notify) => {
                    let skills = notify.skill_map.keys().copied().collect();
                    Some((to, notify.guid, skills))
                }
                _ => None,
            })
            .collect();
        let expected = [(Recipient::Player(GUEST), guid.0, vec![skill.0])];
        assert_eq!(notifies, expected);
    }

    #[test]
    fn a_full_entry_leaves_the_skill_info_to_the_scene_init_rows() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let avatar = obtain_hero(&mut world, HOST);
        start_cooldown(&mut world, avatar);
        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut world, host, relogin).unwrap();
        testing::sent(&mut world);

        enter_field(&mut world, &[(avatar, HOST)]);

        let skill_infos = testing::sent(&mut world)
            .into_iter()
            .filter(|(_, packet)| packet.kind() == MessageKind::AvatarSkillInfoNotify)
            .count();
        assert_eq!(skill_infos, 0);
        let row = skill_info_row(&world, avatar).map(|packet| packet.kind());
        assert_eq!(row, Some(MessageKind::AvatarSkillInfoNotify));
    }

    #[tokio::test(start_paused = true)]
    async fn a_relogin_tells_the_skill_info_again_after_the_avatar_appears() {
        let mut coop = Coop::start().await;
        coop.born(SESSION, HOST).await;
        let token = coop
            .on(HOST, |world| {
                let player = world.resource::<PlayerIndex>().get(HOST).unwrap();
                let avatar = by_id(world, player, AvatarId(HERO)).unwrap();
                start_cooldown(world, avatar);
                let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
                begin_login_enter(world, player, relogin).unwrap();
                world.get::<Entering>(player).unwrap().token.0
            })
            .await;

        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        let gate = coop.gate(SESSION);
        let steps: [Packet; 4] = [ready.into(), init.into(), done.into(), post.into()];
        for (seq, step) in (20..).zip(steps) {
            gate.send_packet(SESSION, step, seq);
        }

        let packets = gate
            .packets_until(SESSION, MessageKind::PostEnterSceneRsp)
            .await;

        let order: Vec<MessageKind> = packets
            .iter()
            .filter(|packet| match packet {
                Packet::SceneEntityAppearNotify(appear) => appear
                    .entity_list
                    .iter()
                    .any(|entity| entity.entity_type == ProtEntityType::AVATAR),
                packet => [
                    MessageKind::AvatarSkillInfoNotify,
                    MessageKind::PostEnterSceneRsp,
                ]
                .contains(&packet.kind()),
            })
            .map(Packet::kind)
            .collect();
        let expected = [
            MessageKind::AvatarSkillInfoNotify,
            MessageKind::SceneEntityAppearNotify,
            MessageKind::AvatarSkillInfoNotify,
            MessageKind::PostEnterSceneRsp,
        ];
        assert_eq!(order, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_relogin_rearms_the_cooling_affixes_after_the_avatar_appears() {
        let mut coop = Coop::start().await;
        coop.born(SESSION, HOST).await;
        let token = coop
            .on(HOST, |world| {
                let player = world.resource::<PlayerIndex>().get(HOST).unwrap();
                let avatar = by_id(world, player, AvatarId(HERO)).unwrap();
                start_affix_cooldown(world, avatar);
                let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
                begin_login_enter(world, player, relogin).unwrap();
                world.get::<Entering>(player).unwrap().token.0
            })
            .await;

        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        let gate = coop.gate(SESSION);
        let steps: [Packet; 4] = [ready.into(), init.into(), done.into(), post.into()];
        for (seq, step) in (20..).zip(steps) {
            gate.send_packet(SESSION, step, seq);
        }

        let packets = gate
            .packets_until(SESSION, MessageKind::PostEnterSceneRsp)
            .await;

        let mut order = Vec::new();
        let mut left_cd_ms = Vec::new();
        for packet in &packets {
            match packet {
                Packet::SceneEntityAppearNotify(appear)
                    if appear
                        .entity_list
                        .iter()
                        .any(|entity| entity.entity_type == ProtEntityType::AVATAR) => {}
                Packet::AvatarEquipAffixStartNotify(notify) => {
                    let info = notify.equip_affix_info.clone().unwrap_or_default();
                    left_cd_ms.push((info.equip_affix_id, info.left_cd_time));
                }
                Packet::PostEnterSceneRsp(_) => {}
                _ => continue,
            }

            order.push(packet.kind());
        }

        let expected = [
            MessageKind::SceneEntityAppearNotify,
            MessageKind::AvatarEquipAffixStartNotify,
            MessageKind::PostEnterSceneRsp,
        ];
        assert_eq!(order, expected);
        assert_eq!(left_cd_ms.len(), 1);
        let (affix, left_cd_time) = left_cd_ms[0];
        assert_eq!(affix, AQUILA_AFFIX);
        assert!((1..=AQUILA_CD_MS).contains(&left_cd_time));
    }

    #[tokio::test(start_paused = true)]
    async fn a_costume_change_sends_the_skill_info_after_the_costume_notify_and_the_response() {
        let mut coop = Coop::start().await;
        coop.born(SESSION, HOST).await;
        let guid = coop
            .on(HOST, |world| {
                let player = world.resource::<PlayerIndex>().get(HOST).unwrap();
                open_state::set(world, player, OPEN_STATE_AVATAR_FASHION, 1);
                let avatar = by_id(world, player, AvatarId(HERO)).unwrap();
                start_cooldown(world, avatar);
                world.get::<ObjectGuid>(avatar).unwrap().0
            })
            .await;

        let req = AvatarChangeCostumeReq {
            avatar_guid: guid.0,
            costume_id: HERO_SECOND_COSTUME,
            ..AvatarChangeCostumeReq::default()
        };

        coop.gate(SESSION).send_packet(SESSION, req.into(), 10);

        let watched = [
            MessageKind::AvatarChangeCostumeNotify,
            MessageKind::AvatarChangeCostumeRsp,
            MessageKind::AvatarSkillInfoNotify,
        ];
        let mut seen = Vec::new();
        let collect = async {
            while seen.last() != Some(&MessageKind::AvatarSkillInfoNotify) {
                if let Sent::Packet(_, packet, _) = coop.gate(SESSION).next_sent().await
                    && watched.contains(&packet.kind())
                {
                    seen.push(packet.kind());
                }
            }
        };

        let finished = tokio::time::timeout(Duration::from_secs(5), collect).await;
        assert!(finished.is_ok(), "only {seen:?} arrived");
        assert_eq!(seen, watched);
    }

    #[test]
    fn a_field_avatar_carries_only_its_level() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![(FightProp::BaseHp, 912.0)];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let mut info = SceneEntityInfo::default();

        avatar_entity_props(&world, avatar, &mut info);

        let level = PropValue {
            r#type: 4001,
            val: 1,
            value: Some(prop_value::Value::Ival(1)),
            ..PropValue::default()
        };

        let level = PropPair {
            r#type: 4001,
            prop_value: Some(level),
            ..PropPair::default()
        };

        assert_eq!(info.prop_list, [level]);
        assert!(info.fight_prop_list.is_empty());
    }

    #[test]
    fn a_non_avatar_entity_gets_no_props() {
        let mut world = World::new();
        let monster = world.spawn(PropSources::default()).id();
        let mut info = SceneEntityInfo::default();

        avatar_entity_props(&world, monster, &mut info);

        assert!(info.prop_list.is_empty());
        assert!(info.fight_prop_list.is_empty());
    }

    #[test]
    fn the_team_avatar_carries_avatar_info_only_in_multiplayer() {
        let (world, avatar) = world_with_avatar(WorldMode::Single);
        let mut entry = SceneTeamAvatar::default();
        team_avatar_info(&world, avatar, &mut entry);
        assert_eq!(entry.avatar_info, None);

        let (world, avatar) = world_with_avatar(WorldMode::Multi);
        team_avatar_info(&world, avatar, &mut entry);
        let info = entry
            .avatar_info
            .expect("multiplayer sends the avatar info");
        assert_eq!((info.avatar_id, info.guid), (10000007, 7));
    }

    fn snapshot() -> AvatarInfo {
        AvatarInfo {
            fight_prop_map: BTreeMap::from([(FightProp::CurHp.code(), 912.0)]),
            life_state: LifeState::Alive.code(),
            ..AvatarInfo::default()
        }
    }

    #[test]
    fn a_summed_avatar_info_carries_the_live_props_and_life_state() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 500.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        let expected = props.appear_map();
        let dead = Life {
            state: LifeState::Dead,
            die_type: PlayerDieType::Fall,
        };

        world.entity_mut(avatar).insert((props, dead));
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map, expected);
        assert_eq!(info.life_state, LifeState::Dead.code());
    }

    #[test]
    fn avatar_info_leaves_ability_buffs_out_of_the_attack() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![(FightProp::BaseHp, 500.0), (FightProp::BaseAttack, 100.0)];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let buff = vec![(FightProp::AttackPercent, 0.5)];
        PropSources::set(&mut sources, PropSource::Ability, PropMap(buff));
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        world.entity_mut(avatar).insert(props);
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurAttack.code()], 100.0);
    }

    #[test]
    fn an_avatar_not_yet_summed_carries_its_saved_hp_and_life_state() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(PropSources::default());
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 500.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let saved = SavedCombat { cur_hp: 321.0, energy: 0.0, life: LifeState::Alive };
        world.entity_mut(avatar).insert(saved);
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], 321.0);
        assert_eq!(info.fight_prop_map[&FightProp::MaxHp.code()], 500.0);
        assert_eq!(info.life_state, LifeState::Alive.code());

        let dead = SavedCombat { life: LifeState::Dead, ..saved };
        world.entity_mut(avatar).insert(dead);
        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], 321.0);
        assert_eq!(info.life_state, LifeState::Dead.code());
    }

    #[test]
    fn an_avatar_never_summed_keeps_the_player_side_snapshot() {
        let (mut world, avatar) = world_with_avatar(WorldMode::Single);
        world.entity_mut(avatar).insert(FightProps::default());
        let mut info = snapshot();

        world_avatar_fields(&world, avatar, &mut info);

        assert_eq!(info, snapshot());
    }

    fn hurt_hero(world: &mut World, hp_ratio: f32) -> (Entity, Guid) {
        let avatar = obtain_hero(world, HOST);
        world.entity_mut(avatar).insert(PropSources::default());

        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = PropMap(vec![(FightProp::BaseHp, 1000.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        let mut props = FightProps::default();
        refresh(&mut props, world.get::<PropSources>(avatar).unwrap());
        world.entity_mut(avatar).insert((props, Life::ALIVE));
        set_hp_ratio(world, avatar, hp_ratio);

        let guid = world.get::<ObjectGuid>(avatar).unwrap().0;

        (avatar, guid)
    }

    fn cur_hp(world: &World, avatar: Entity) -> f32 {
        world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    #[test]
    fn a_level_up_or_a_promotion_fills_a_living_avatar_s_hp() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let (avatar, guid) = hurt_hero(&mut world, 0.25);
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 1, new_level: 2 };
        let promoted = PlayerEventKind::AvatarPromoted { guid, promote_level: 1 };

        let hurt = cur_hp(&world, avatar);
        let event = |kind| PlayerEvent { uid: HOST, player, kind };
        hp_full_after_level_up(&mut world, &event(level_up));
        let after_level_up = cur_hp(&world, avatar);
        set_hp_ratio(&mut world, avatar, 0.5);
        hp_full_after_level_up(&mut world, &event(promoted));

        assert_eq!(hurt, 250.0);
        assert_eq!(after_level_up, 1000.0);
        assert_eq!(cur_hp(&world, avatar), 1000.0);
    }

    #[test]
    fn a_dead_avatar_s_level_up_leaves_it_at_zero_hp() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let (avatar, guid) = hurt_hero(&mut world, 0.25);
        open_shen_world_combat::set_life_state(
            &mut world,
            avatar,
            LifeState::Dead,
            open_shen_world_combat::DieInfo::default(),
        )
        .unwrap();
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 1, new_level: 2 };

        let event = PlayerEvent { uid: HOST, player, kind: level_up };
        hp_full_after_level_up(&mut world, &event);

        assert_eq!(cur_hp(&world, avatar), 0.0);
    }
}
