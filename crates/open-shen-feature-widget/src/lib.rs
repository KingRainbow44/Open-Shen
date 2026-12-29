//! Gadgets in the bag, player side: slots, cooldown groups, per-kind state and use plans.

pub mod config;
pub mod cooldown;
pub mod handlers;
pub mod kind;
mod persist;
pub mod proto;
pub mod report;
pub mod slot;
pub mod state;
#[cfg(test)]
mod testing;
pub mod use_plan;
pub mod widgets;

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::WidgetSlotData;
use open_shen_types::{ItemId, Uid};

use crate::use_plan::WidgetEffect;

/// Login burst ranks, pinned to the rank table by a test.
const RANK_WIDGET: LoginRank = LoginRank(4000);
const RANK_FIREWORKS: LoginRank = LoginRank(6000);

pub const PLUGIN: Plugin = Plugin { name: "feature-widget", api: 1, build };

/// The seam sends the other players their copy.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSlotsChanged {
    pub uid: Uid,
    pub slots: Vec<WidgetSlotData>,
}

impl Event for WidgetSlotsChanged {}

/// Light stone set or clear of the action panel, which the seam finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightStoneSlotChanged {
    pub uid: Uid,
    pub material: ItemId,
    pub slotted: bool,
}

impl Event for LightStoneSlotChanged {}

/// A side-local request that still touches the world, run by the seam's executor.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplyWidgetEffect {
    pub uid: Uid,
    pub effect: WidgetEffect,
}

impl Intent for ApplyWidgetEffect {}

/// The expiry timer dropped some of the player's anchor points.
///
/// The seam takes their gadgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorPointsExpired {
    pub uid: Uid,
}

impl Event for AnchorPointsExpired {}

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(persist::WIDGET);
    r.persist(persist::FIREWORKS);
    r.persist(persist::MIRACLE_RING);
    r.persist(persist::WISP_CAGE);
    r.permission(cooldown::IGNORE_CD_NODE);
    r.on_player(PlayerPhase::Spawned, widgets::anchor::on_spawned);
    r.on_player(PlayerPhase::Spawned, slot::on_spawned);
    r.on_player(PlayerPhase::Spawned, slot::active::arm);
    r.on_player(PlayerPhase::Login, cooldown::settle_player);
    r.on_player(PlayerPhase::Login, widgets::anchor::on_login);
    r.on_request(handlers::on_get_slot);
    r.on_request(handlers::on_set_slot);
    r.on_request(handlers::on_get_quick_slot_list);
    r.on_request(handlers::on_set_quick_slot_list);
    r.on_request(handlers::on_set_up_lunch_box);
    r.on_request(handlers::on_report);
    r.on_request(handlers::on_change_background);
    r.on_request(handlers::on_set_widget_setting);
    r.on_request(widgets::fireworks::on_reform);
    r.on_request(widgets::fireworks::on_launch);
    r.on_request(widgets::attach_group::on_update_extra_cd);
    r.on_request(widgets::seeker::on_remove_marks);
    r.on_event(widgets::anchor::on_clock_rewound);
    r.on_event(cooldown::on_clock_rewound);
    r.on_event(widgets::weather_wizard::on_player_event);
    r.on_event(widgets::attach_group::on_player_event);
    r.on_event(widgets::miracle_ring::on_player_event);
    r.login_notify(RANK_WIDGET, notify_all);
    r.login_notify(RANK_FIREWORKS, widgets::fireworks::notify_all);
}

/// `AllWidgetDataNotify`, then the miracle ring's all-data notify.
fn notify_all(world: &mut World, player: Entity) {
    handlers::notify_all(world, player);
    widgets::miracle_ring::notify_all(world, player);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        for (name, rank) in [
            ("RANK_WIDGET", RANK_WIDGET),
            ("RANK_FIREWORKS", RANK_FIREWORKS),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
