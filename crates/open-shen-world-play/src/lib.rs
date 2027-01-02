//! Scene-bound minigames: galleries, their kinds and progress, seal battles and multistage plays.

mod commands;
pub mod error;
pub mod events;
pub mod gallery;
mod handlers;
pub mod multistage;
pub mod scene_play;
pub mod seal;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_world_dungeon::CandidateChecks;
use open_shen_world_group::load::GroupLoadHooks;
use open_shen_world_scene::info::InfoHooks;

pub use error::PlayError;
pub use events::{
    CharAmusementEnded, CharAmusementTeamSwitch, ChessDungeonSettled, Disappearance,
    FleurFairDungeonFinished, FleurFairDungeonWon, GallerySettled, GalleryStarted,
    HideAndSeekDisappeared, HideAndSeekEnded, HideAndSeekEntered, MechanicusDungeonSettled,
    ScenePlayBattleSettled, ScenePlayBattleToggled, SealBattleEnded, SettledPlayer,
};
pub use gallery::kinds::bounce_conjuring::{BounceConjuringPlayer, BounceConjuringSettle};
pub use gallery::kinds::coin_collect::CoinCollectResult;
pub use gallery::kinds::electrohercules::ElectroherculesSettle;
pub use gallery::kinds::{
    GalleryKind, GalleryKindDef, GalleryKinds, ScoreUpdate, register_gallery_kind,
};
pub use gallery::progress::{GalleryProgress, ScoreType};
pub use gallery::{
    Gallery, GalleryId, GalleryResult, GalleryStage, PlayerScores, SceneGalleries, SettleDetail,
    StopReason,
};
pub use seal::{SealBattle, SealBattles, SealKind, SealParams};

pub const PLUGIN: Plugin = Plugin { name: "world-play", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_dungeon::PLUGIN);
    r.command(commands::gallery());
    r.init_world(init);
    r.react(|schedule| {
        schedule.add_systems(gallery::send_info_notifies.in_set(Phase::World));
    });

    r.on_event(gallery::on_avatar_died);
    r.on_event(gallery::on_entered_scene);
    // Before the base, whose owner stop despawns the gallery the skill groups are read from.
    r.on_event(gallery::kinds::coin_collect::on_left_scene);
    r.on_event(gallery::on_left_scene);
    r.on_event(multistage::char_amusement::on_left_scene);
    r.on_event(multistage::char_amusement::on_transfer_finished);
    r.on_event(multistage::chess::on_dungeon_settled);
    r.on_event(multistage::chess::on_entered_scene);
    r.on_event(multistage::chess::on_monster_died);
    r.on_event(multistage::fleur_fair::on_dungeon_settled);
    r.on_event(multistage::fleur_fair::on_transfer_finished);
    r.on_event(multistage::foundation::on_gear_died);
    r.on_event(multistage::hide_and_seek::on_transfer_finished);
    r.on_event(multistage::irodori_chess::on_dungeon_settled);
    r.on_event(multistage::irodori_chess::on_monster_died);
    r.on_event(multistage::mechanicus::on_dungeon_settled);
    r.on_event(multistage::mechanicus::on_entered_scene);
    r.on_event(multistage::mechanicus::on_monster_died);
    r.on_event(scene_play::on_avatar_died);
    r.on_event(scene_play::on_clear_queued);
    r.on_player(PlayerPhase::Leaving, scene_play::on_player_leaving);
    r.on_player(PlayerPhase::Spawned, scene_play::on_player_spawned);
    r.on_event(seal::on_avatar_died);
    r.on_event(seal::on_clock_rewound);
    r.on_event(seal::on_left_scene);
    r.on_event(seal::on_monster_died);
    r.on_notify(handlers::on_back_reborn);
    r.on_request(handlers::on_get_all);
    r.on_request(handlers::on_interrupt);
    r.on_request(multistage::chess::on_pick_card_req);
    r.on_request(multistage::foundation::on_foundation_req);
    r.on_request(multistage::on_finish_stage_req);
}

fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<GalleryKinds>();
    world.init_resource::<gallery::kinds::coin_collect::CoinCollectChoice>();
    world.init_resource::<scene_play::BattleWatchers>();
    world.init_resource::<scene_play::BattleRewards>();
    world.init_resource::<SealBattles>();
    world.init_resource::<gallery::TransactionCounter>();
    register_gallery_kind(world, gallery::kinds::balloon::DEF);
    register_gallery_kind(world, gallery::kinds::bounce_conjuring::DEF);
    register_gallery_kind(world, gallery::kinds::buoyant_combat::DEF);
    for kind in gallery::kinds::char_amusement::KINDS {
        register_gallery_kind(world, gallery::kinds::char_amusement::def(kind));
    }

    register_gallery_kind(world, gallery::kinds::coin_collect::DEF);
    register_gallery_kind(world, gallery::kinds::counts::BROKEN_FLOOR_DEF);
    register_gallery_kind(world, gallery::kinds::counts::BULLET_DEF);
    register_gallery_kind(world, gallery::kinds::electrohercules::DEF);
    register_gallery_kind(world, gallery::kinds::fall::DEF);
    register_gallery_kind(world, gallery::kinds::flower::DEF);
    register_gallery_kind(world, gallery::kinds::handball::DEF);
    register_gallery_kind(world, gallery::kinds::hide_and_seek::DEF);
    register_gallery_kind(world, gallery::kinds::irodori_master::DEF);
    register_gallery_kind(world, gallery::kinds::luminance::DEF);
    register_gallery_kind(world, gallery::kinds::musket::DEF);
    register_gallery_kind(world, gallery::kinds::robot_sniper::DEF);
    register_gallery_kind(world, gallery::kinds::vintage_hunting::DEF);

    let mut hooks = world.resource_mut::<InfoHooks>();
    hooks
        .entity
        .push(multistage::foundation::foundation_content);
    hooks.despawning.push(gallery::on_scene_despawning);
    hooks.despawning.push(multistage::on_scene_despawning);
    // Before world-group's hook, so a direct despawn's end trigger still finds the seal listed.
    hooks.leaving.insert(0, seal::on_leaving);
    hooks
        .player_leaving
        .push(multistage::fleur_fair::on_player_leaving);
    hooks
        .player_leaving
        .push(multistage::chess::on_player_leaving);

    let mut checks = world.resource_mut::<CandidateChecks>();
    checks.gallery_started.push(gallery::any_running);

    let mut loads = world.resource_mut::<GroupLoadHooks>();
    loads.unload_holds.push(multistage::holds_group);
}
