//! The avatar roster: obtaining avatars, the `Roster` index, the avatar save part and notifies.

mod anim;
pub mod expedition;
pub mod fetter;
mod focus;
pub mod force;
pub(crate) mod info;
mod level;
pub mod mirror;
mod obtain;
mod persist;
pub mod props;
mod recommend;
pub mod rename;
pub mod shooter;
pub(crate) mod skill;
mod skin;
mod training;
pub mod trial;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::AvatarTables;
use open_shen_types::{AvatarId, Guid, SkillDepotId, UnixMillis};
use tracing::warn;

use crate::event::PlayerEvent;

pub use fetter::AvatarFetter;
pub use force::strengthen::strengthen_point_data;
pub use info::{
    WorldAvatarView, avatar_data_notify, avatar_info, level_prop_pair, life_state, notify_all,
    notify_skill_info, skill_info_notify,
};
pub(crate) use info::{scene_relic, scene_weapon, write_scene_info};
pub(crate) use level::inherent_proud;
pub use level::{
    AvatarExpOutcome, ExtraLevelPlan, GmLevelError, PromotePlan, TakenPromoteRewards, UpgradePlan,
    add_exp, check_extra_level, check_promote, check_upgrade, extra_level, max_level,
    open_special_prouds, promote, set_level_by_gm, take_promote_reward, upgrade, upgrade_in_order,
};
pub(crate) use obtain::gain_from_card;
pub use obtain::{
    AddNotify, ObtainOutcome, add_talent_material, constellation_count, constellation_item,
    duplicate_items, obtain,
};
pub use persist::{AVATARS, CooldownRestore};
pub(crate) use props::extra::add_extra_prop;
pub use props::extra::{AvatarExtraProps, extra_props};
pub use shooter::ShooterAvatar;
pub use skill::depot::{
    DepotPlan, change_element, check_change_element, check_change_element_to,
    check_change_trial_depot, element,
};
pub use skill::{
    ConstellationError, DepotState, ProudSkillId, SkillPlan, TalentId, TalentPlan,
    check_skill_upgrade, check_unlock_talent, constellation_talents, extra_levels,
    unlock_constellations, unlock_talent, upgrade_skill,
};
pub(crate) use skill::{GmSkillError, SkillLevels, set_skill_levels_by_gm};
pub use skin::fashion::{
    CostumeId, CostumePlan, FlycloakId, FlycloakPlan, change_costume, check_change_costume,
    check_wear_flycloak, unlock_costume, unlock_flycloak, wear_by_quest, wear_flycloak,
};
pub(crate) use skin::fashion::{owned_costumes, owned_flycloaks, worn_costume, worn_flycloak};
pub use skin::{
    AvatarFashion, PhotographPoseId, SkinPlan, TraceEffectId, TracePlan, Wardrobe, WeaponSkinId,
    check_trace, check_wear_skin, set_trace, unlock_trace_effect, unlock_weapon_skins, wear_skin,
};
pub use trial::{DelNotify, GrantMode, TrialAvatar, TrialGrant, TrialId};

/// The game's `RANK_AVATAR`, which a test pins to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(500);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarCore {
    pub level: u32,
    pub exp: u32,
    pub promote_level: u32,
    pub born: UnixMillis,
}

/// Every depot the avatar has used, so each traveler element keeps its own levels.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AvatarDepots {
    pub current: SkillDepotId,
    pub depots: BTreeMap<SkillDepotId, DepotState>,
}

impl AvatarDepots {
    pub fn current_state(&self) -> Option<&DepotState> {
        self.depots.get(&self.current)
    }

    /// Opens the avatar's current rows.
    ///
    /// Runs on every login, so new rows reach old saves.
    pub(crate) fn open_current(&mut self, tables: &AvatarTables, promote_level: u32) {
        let state = self.depots.entry(self.current).or_default();
        skill::open_depot(tables, self.current, promote_level, state);
    }
}

/// Player entity, runtime only: formal avatars the pack knows, by id, rebuilt on `Spawned`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster(BTreeMap<AvatarId, Entity>);

/// The born avatar decides a player's gender, and only 10000005 is male.
const MALE_TRAVELER: AvatarId = AvatarId(10_000_005);

/// Player entity: set once at born, and again on load for a save that lost it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChooseAvatar(pub Guid);

pub fn by_id(world: &World, player: Entity, avatar_id: AvatarId) -> Option<Entity> {
    world.get::<Roster>(player)?.0.get(&avatar_id).copied()
}

/// `None` for another player's avatar or one `Roster` hides.
pub fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let avatar = world.get_resource::<GuidIndex>()?.get(guid)?;
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;

    by_id(world, player, avatar_id).filter(|found| *found == avatar)
}

/// `by_guid`, or one of this player's trial avatars, mirrors or the shooter.
///
/// These are the avatars a team can field.
pub fn by_guid_with_trials(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    by_guid(world, player, guid)
        .or_else(|| trial::by_guid(world, player, guid))
        .or_else(|| mirror::by_guid(world, player, guid))
        .or_else(|| shooter::by_guid(world, player, guid))
}

/// Formal avatars, 0 meaning the born screen has not been passed yet.
pub fn count(world: &World, player: Entity) -> usize {
    world
        .get::<Roster>(player)
        .map_or(0, |roster| roster.0.len())
}

pub fn ids(world: &World, player: Entity) -> Vec<AvatarId> {
    world
        .get::<Roster>(player)
        .map(|roster| roster.0.keys().copied().collect())
        .unwrap_or_default()
}

/// The formal avatars the pack knows, in avatar id order.
pub(crate) fn avatars(world: &World, player: Entity) -> Vec<Entity> {
    world
        .get::<Roster>(player)
        .map(|roster| roster.0.values().copied().collect())
        .unwrap_or_default()
}

/// Unlocked constellations of the current depot.
pub fn talent_count(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarDepots>(avatar)
        .and_then(AvatarDepots::current_state)
        .map_or(0, |state| state.talents.len() as u32)
}

/// Neither a trial nor a mirror avatar, ones `Roster` hides included.
pub(crate) fn is_formal(world: &World, avatar: Entity) -> bool {
    world.get::<AvatarCore>(avatar).is_some()
        && world.get::<TrialAvatar>(avatar).is_none()
        && world.get::<mirror::MirrorAvatar>(avatar).is_none()
}

pub fn choose_avatar(world: &World, player: Entity) -> Option<Guid> {
    world.get::<ChooseAvatar>(player).map(|choose| choose.0)
}

/// `None` before the born avatar is chosen.
pub fn born_male(world: &World, player: Entity) -> Option<bool> {
    let born = by_guid(world, player, choose_avatar(world, player)?)?;
    world
        .get::<Avatar>(born)
        .map(|born| born.avatar_id == MALE_TRAVELER)
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(AVATARS);
    registrar.on_player(PlayerPhase::Spawned, on_spawned);
    registrar.on_player(PlayerPhase::Login, skin::fashion::unlock_default_costumes);
    registrar.on_player(
        PlayerPhase::Login,
        skin::fashion::take_off_exclusive_flycloaks,
    );
    registrar.on_player(PlayerPhase::Login, props::refresh_weapon_affixes);
    registrar.on_player(PlayerPhase::Login, fetter::remember_shown);
    registrar.on_player(PlayerPhase::Login, rename::audit::on_login);
    registrar.on_event::<PlayerEvent>(fetter::on_player_event);
    registrar.on_event::<WallClockRewound>(expedition::on_clock_rewound);
    registrar.login_notify(BURST_RANK, notify_all);
    registrar.on_request(level::on_avatar_promote);
    registrar.on_request(level::on_avatar_promote_get_reward);
    registrar.on_request(level::on_avatar_extra_level_upgrade);
    registrar.on_request(skill::on_avatar_skill_upgrade);
    registrar.on_request(skill::on_unlock_avatar_talent);
    registrar.on_request(expedition::on_all_data);
    registrar.on_request(expedition::on_call_back);
    registrar.on_request(expedition::on_get_reward);
    registrar.on_request(expedition::on_start);
    registrar.on_request(anim::on_change_anim_hash);
    registrar.on_request(anim::on_entity_change_anim_hash);
    registrar.on_request(skin::fashion::on_avatar_change_costume);
    registrar.on_request(skin::fashion::on_avatar_wear_flycloak);
    registrar.on_request(skin::fashion::on_beyond_del_costume_set);
    registrar.on_request(skin::fashion::on_beyond_rename_costume_set);
    registrar.on_request(fetter::on_avatar_fetter_level_reward);
    registrar.on_request(focus::on_focus_avatar);
    registrar.on_request(recommend::on_batch_get_gameplay_recommendation);
    registrar.on_request(recommend::on_get_gameplay_recommendation);
    registrar.on_request(recommend::on_get_avatar_recommendation);
    registrar.on_request(recommend::on_get_reliquary_recommendation);
    registrar.on_request(rename::on_item_rename);
    registrar.on_request(training::on_add_plan);
    registrar.on_request(training::on_remove_plan);
    registrar.on_request(training::on_set_plan);
    registrar.on_request(skin::on_avatar_change_trace_effect);
    registrar.on_request(skin::on_avatar_change_weapon_skin);
    registrar.react(|schedule| {
        schedule.add_systems(trial::despawn_removed.in_set(Phase::Player));
        schedule.add_systems(mirror::despawn_removed.in_set(Phase::Player));
    });
}

/// A repeated avatar id keeps its lowest guid.
///
/// Ids the pack lacks stay saved but hidden.
fn on_spawned(world: &mut World, player: Entity) {
    crate::item::write_summaries(world, player);
    let data = world.resource::<GameData>().0.clone();
    let mut loaded = loaded_avatars(world, player);
    loaded.sort_unstable_by_key(|(guid, ..)| *guid);
    let mut roster = Roster::default();
    let mut shooters = Vec::new();
    for (guid, avatar_id, avatar) in loaded {
        if !data.avatar().avatars.contains(avatar_id) {
            warn!("avatar {guid} has id {}, which the pack lacks", avatar_id.0);
            continue;
        }

        if roster.0.contains_key(&avatar_id) {
            warn!("avatar {guid} repeats avatar id {}", avatar_id.0);
            continue;
        }

        if shooter::is_shooter_id(&data, avatar_id) {
            shooters.push((avatar_id, avatar));
        } else {
            roster.0.insert(avatar_id, avatar);
        }

        if world.get::<AvatarFetter>(avatar).is_none() {
            world.entity_mut(avatar).insert(AvatarFetter::default());
        }

        expedition::resume(world, avatar);
        open_depots(world, avatar, data.avatar());
        props::rebuild_base(world, avatar);
        props::rebuild_equip(world, avatar);
        props::rebuild_talent(world, avatar);
        props::rebuild_depot(world, avatar);
        props::extra::rebuild_extra(world, avatar);
        info::write_scene_info(world, avatar);
    }

    world.entity_mut(player).insert(roster);
    restore_choice(world, player);
    shooter::keep_own(world, player, &shooters);
    trial::rebuild_loaded(world, player);
    mirror::rebuild_loaded(world, player);
}

/// Chooses the first Traveler the player owns if the save names none of theirs.
///
/// Without one the client never starts a talk that casts the Traveler.
fn restore_choice(world: &mut World, player: Entity) {
    let chosen = choose_avatar(world, player);
    if chosen.is_some_and(|guid| by_guid(world, player, guid).is_some()) {
        return;
    }

    let heroes = &world.resource::<GameData>().0.avatar().hero_entities;
    let owned = ids(world, player).into_iter();
    let first = owned
        .filter(|avatar_id| heroes.contains(*avatar_id))
        .filter_map(|avatar_id| by_id(world, player, avatar_id))
        .filter_map(|avatar| world.get::<ObjectGuid>(avatar))
        .map(|guid| guid.0)
        .min();

    if let Some(guid) = first {
        warn!("the save's chosen Traveler {chosen:?} is not the player's, taking {guid}");
        world.entity_mut(player).insert(ChooseAvatar(guid));
    }
}

pub(super) fn open_depots(world: &mut World, avatar: Entity, tables: &AvatarTables) {
    let (Some(depots), Some(core)) = (
        world.get::<AvatarDepots>(avatar),
        world.get::<AvatarCore>(avatar),
    ) else {
        return;
    };

    let mut opened = depots.clone();
    opened.open_current(tables, core.promote_level);
    let lent = world.get::<TrialAvatar>(avatar).is_some();
    // A lent avatar keeps its trial row's skills, whatever its player finished.
    if let Some((player, _)) = owner_of(world, avatar).filter(|_| !lent) {
        let special = skill::finished_special_prouds(world, player, tables, opened.current);
        let state = opened.depots.entry(opened.current).or_default();
        state.inherent_proud.extend(special);
    }

    if world.get::<AvatarDepots>(avatar) != Some(&opened) {
        world.entity_mut(avatar).insert(opened);
    }
}

fn loaded_avatars(world: &World, player: Entity) -> Vec<(Guid, AvatarId, Entity)> {
    let Some(children) = world.get::<Children>(player) else {
        return Vec::new();
    };

    let mut loaded = Vec::new();
    for child in children.iter().copied() {
        let object = world.entity(child);
        let (Some(avatar), Some(guid), true, false, false) = (
            object.get::<Avatar>(),
            object.get::<ObjectGuid>(),
            object.contains::<AvatarCore>(),
            object.contains::<TrialAvatar>(),
            object.contains::<mirror::MirrorAvatar>(),
        ) else {
            continue;
        };
        loaded.push((guid.0, avatar.avatar_id, child));
    }

    loaded
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::basic::testing::{AETHER, Harness, LUMINE, NOW, OTHER_AVATAR, UID};

    #[test]
    fn the_burst_rank_matches_the_game_s_avatar_rank() {
        let burst = include_str!("../../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_AVATAR: LoginRank = LoginRank(500);"));
        assert_eq!(BURST_RANK, LoginRank(500));
    }

    #[test]
    fn a_repeated_avatar_id_keeps_the_lower_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [OTHER_AVATAR, AETHER] {
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }

        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let repeat = Avatar { avatar_id: OTHER_AVATAR };
        harness.world.entity_mut(aether).insert(repeat);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(count(world, restored.player), 1);
        let kept = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        let guid = world.get::<ObjectGuid>(kept).unwrap().0;
        assert_eq!(guid, Guid::new(UID, 1));
    }

    #[test]
    fn a_save_without_a_valid_chosen_traveler_loads_with_its_first_one() {
        for saved in [None, Some(Guid::new(UID, 99))] {
            let mut harness = Harness::spawned();
            let player = harness.player;
            let reason = ActionReasonType::ADD_AVATAR;
            for avatar_id in [OTHER_AVATAR, LUMINE, AETHER] {
                let world = &mut harness.world;
                obtain(world, player, avatar_id, reason, AddNotify::Skip);
            }

            if let Some(guid) = saved {
                harness.world.entity_mut(player).insert(ChooseAvatar(guid));
            }

            let lumine = by_id(&harness.world, player, LUMINE).unwrap();
            let lumine_guid = harness.world.get::<ObjectGuid>(lumine).unwrap().0;

            let restored = Harness::restored(&harness.snapshot(), NOW, false);
            let chosen = choose_avatar(&restored.world, restored.player);
            assert_eq!(chosen, Some(lumine_guid), "saved as {saved:?}");
        }
    }

    #[test]
    fn a_save_keeps_the_traveler_it_names_as_chosen() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [AETHER, LUMINE] {
            let world = &mut harness.world;
            obtain(world, player, avatar_id, reason, AddNotify::Skip);
        }

        let lumine = by_id(&harness.world, player, LUMINE).unwrap();
        let choice = ChooseAvatar(harness.world.get::<ObjectGuid>(lumine).unwrap().0);
        harness.world.entity_mut(player).insert(choice);

        let restored = Harness::restored(&harness.snapshot(), NOW, false);
        let kept = restored.world.get::<ChooseAvatar>(restored.player);
        assert_eq!(kept, Some(&choice));
    }

    #[test]
    fn a_save_without_a_traveler_loads_without_a_chosen_one() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let world = &mut harness.world;
        obtain(world, player, OTHER_AVATAR, reason, AddNotify::Skip);

        let restored = Harness::restored(&harness.snapshot(), NOW, false);
        assert_eq!(choose_avatar(&restored.world, restored.player), None);
    }

    #[test]
    fn talent_count_counts_only_the_current_depot() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let mut depots = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
        let current = depots.current;
        let other = DepotState {
            talents: [TalentId(1), TalentId(2)].into(),
            ..DepotState::default()
        };

        depots.depots.insert(SkillDepotId(current.0 + 1), other);
        let state = depots.depots.get_mut(&current).unwrap();
        state.talents.insert(TalentId(9));
        harness.world.entity_mut(avatar).insert(depots);

        assert_eq!(talent_count(&harness.world, avatar), 1);
    }

    #[test]
    fn by_guid_finds_only_this_player_s_shown_avatars() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        let aether = by_id(&harness.world, player, AETHER);
        assert_eq!(by_guid(&harness.world, player, guid), aether);
        assert_eq!(by_guid(&harness.world, player, Guid::new(UID, 9)), None);

        let other = harness
            .registry
            .restore_player(
                &mut harness.world,
                open_shen_types::Uid(10002),
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        assert_eq!(by_guid(&harness.world, other, guid), None);
    }
}
