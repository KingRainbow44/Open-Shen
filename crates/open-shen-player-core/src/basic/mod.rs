//! The player entity's own components: profile, props, open states, resin, clocks and guids.

pub mod born;
pub mod cond;
pub mod daily;
pub mod guid;
pub mod level;
pub mod notify;
pub mod open_state;
mod persist;
pub mod profile;
pub mod props;
pub mod red_point;
pub mod resin;
#[cfg(test)]
pub(crate) mod testing;
pub mod time;
mod video;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::game::ClientLockGameTimeNotify;
use tracing::warn;

use crate::event::{PlayerEvent, PlayerEventKind};

pub use born::{check_born_data, set_born_data};
pub use notify::notify_all;
pub use persist::BASIC;
pub use props::{
    add_stamina_limit, all_props, is_open, level, prop, set_prop, set_prop_and_notify,
};

use cond::{CondKind, CondTable};
use daily::DailyRules;
use level::WorldLevelAdjustRules;
use open_state::OpenStateRules;
use profile::audit::AuditRules;
use profile::{DefaultNameCard, NameLimits, Profile};
use props::{PlayerProp, StaminaRules};
use resin::ResinRules;

/// Runtime only: this login's `PlayerLoginReq.platform_type`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoginPlatform(pub u32);

/// Saved: chat ban end in Unix seconds, which the console's `chatban` sets.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatBlock {
    pub end_secs: u32,
}

impl ChatBlock {
    /// The end time while it is still ahead of `now_secs`, when both chats answer 798.
    pub fn until(self, now_secs: u32) -> Option<u32> {
        (self.end_secs > now_secs).then_some(self.end_secs)
    }
}

/// The columns promoted onto the player row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileSummary {
    pub nickname: String,
    pub level: u32,
    /// Left empty here: player-quest owns it, so the game's save fills it.
    pub finished_res_collections: Vec<u32>,
}

pub fn summary(world: &World, player: Entity) -> ProfileSummary {
    ProfileSummary {
        nickname: world
            .get::<Profile>(player)
            .map(|profile| profile.nickname.clone())
            .unwrap_or_default(),
        level: level(world, player),
        finished_res_collections: Vec::new(),
    }
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.init_world(init_world);
    registrar.persist(BASIC);
    registrar.react(|schedule| {
        schedule.add_systems(props::send_prop_notifies.in_set(Phase::Player));
        schedule.add_systems(time::follow_world_facts.in_set(Phase::Player));
    });

    registrar.on_player(PlayerPhase::Spawned, on_spawned);
    registrar.on_player(PlayerPhase::FirstLogin, time::on_first_login);
    registrar.on_player(PlayerPhase::Login, on_login);
    registrar.login_notify(LoginRank(100), notify_all);
    profile::register(registrar);
    profile::birthday::register(registrar);
    registrar.on_request(props::on_set_player_prop);
    registrar.on_request(open_state::on_set_open_state);
    registrar.on_request(time::on_set_pause);
    registrar.on_notify::<ClientLockGameTimeNotify>(time::on_client_lock_game_time);
    registrar.on_request(level::on_adjust_world_level);
    registrar.on_request(level::on_take_level_reward);
    registrar.on_request(red_point::on_mark_seen);
    registrar.on_request(resin::on_buy_resin);
    registrar.on_request(video::on_get_streaming_url);
    registrar.on_event::<PlayerEvent>(resin::on_player_event);
    registrar.on_event::<WallClockRewound>(resin::on_clock_rewound);
    registrar.on_event::<WallClockShifted>(time::on_clock_shifted);
}

/// The world preset inserts the config-backed rules first.
///
/// These defaults fill a bare world.
fn init_world(world: &mut World, _: &WorldInit) {
    world.init_resource::<CondTable>();
    cond::register_cond(world, CondKind::PlayerLevel, props::player_level_at_least);
    world.init_resource::<DailyRules>();
    world.init_resource::<AuditRules>();
    world.init_resource::<OpenStateRules>();
    world.init_resource::<notify::RegionId>();
    if !world.contains_resource::<ResinRules>()
        || !world.contains_resource::<NameLimits>()
        || !world.contains_resource::<StaminaRules>()
        || !world.contains_resource::<DefaultNameCard>()
        || !world.contains_resource::<WorldLevelAdjustRules>()
    {
        let data = world.resource::<GameData>().0.clone();
        let consts = &data.item().const_values;
        let resin = ResinRules::from_consts(consts);
        let names = NameLimits::from_consts(consts);
        let stamina = StaminaRules::from_consts(consts);
        let name_card = DefaultNameCard::from_consts(consts);
        let adjust = WorldLevelAdjustRules::from_consts(consts);
        if resin.is_none()
            || names.is_none()
            || stamina.is_none()
            || name_card.is_none()
            || adjust.is_none()
        {
            warn!("the pack lacks a player const value; its 7.2 default fills in");
        }

        insert_missing(world, resin.unwrap_or_default());
        insert_missing(world, names.unwrap_or_default());
        insert_missing(world, stamina.unwrap_or_default());
        insert_missing(world, name_card.unwrap_or_default());
        insert_missing(world, adjust.unwrap_or_default());
    }
}

fn insert_missing<R: Resource>(world: &mut World, resource: R) {
    if !world.contains_resource::<R>() {
        world.insert_resource(resource);
    }
}

fn on_spawned(world: &mut World, player: Entity) {
    guid::raise_past_objects(world, player);
    profile::rebuild_shared(world, player);
    let limit = StaminaValue(prop(world, player, PlayerProp::MaxStamina).max(0) as u32);
    crate::event::emit_player(
        world,
        player,
        PlayerEventKind::StaminaLimitChanged { limit },
    );
    fill_missing_stamina(world, player, limit);
    daily::on_spawned(world, player);
    resin::on_spawned(world, player);
}

/// First login starts current stamina at the limit, world-combat's saved part winning.
fn fill_missing_stamina(world: &mut World, player: Entity, limit: StaminaValue) {
    world
        .entity_mut(player)
        .entry::<Stamina>()
        .or_insert(Stamina { cur_persist: limit, cur_temporary: StaminaValue(0) });
}

fn on_login(world: &mut World, player: Entity) {
    time::stamp_login(world, player);
    time::clear_client_lock(world, player);
    time::start_time_resend(world, player);
    level::refresh(world, player);
    open_state::recheck_all(world, player);
    let now = world.resource::<WallClock>().now();
    profile::audit::auto_pass(world, player, now);
    profile::grant_default_name_card(world, player);
    profile::backfill_pictures(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::PropChangeReason;

    use super::*;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn a_first_login_starts_with_full_stamina() {
        let harness = Harness::spawned();
        let world = &harness.world;
        let player = harness.player;
        assert_eq!(prop(world, player, PlayerProp::CurPersistStamina), 10_000);
        assert_eq!(prop(world, player, PlayerProp::CurTemporaryStamina), 0);
    }

    #[test]
    fn a_save_without_current_stamina_logs_in_full_at_its_raised_limit() {
        let mut harness = Harness::spawned();
        add_stamina_limit(
            &mut harness.world,
            harness.player,
            StaminaValue(5_000),
            PropChangeReason::CITY_LEVELUP,
        );
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let props = all_props(&restored.world, restored.player);
        assert_eq!(props[&PlayerProp::MaxStamina], 15_000);
        assert_eq!(props[&PlayerProp::CurPersistStamina], 15_000);
    }

    #[test]
    fn spawning_keeps_a_current_stamina_already_loaded() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let loaded = Stamina {
            cur_persist: StaminaValue(4_000),
            cur_temporary: StaminaValue(0),
        };

        harness.world.entity_mut(player).insert(loaded);

        let registry = harness.registry.clone();
        registry.run_player_hooks(&mut harness.world, PlayerPhase::Spawned, player);
        assert_eq!(harness.world.get::<Stamina>(player), Some(&loaded));
    }
}
