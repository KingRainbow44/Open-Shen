//! With world-play and feature-activity, a bounce conjuring settle's watcher and chapter best.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::bounce_conjuring::{ChapterSettle, gallery_settled, report_score};
use open_shen_feature_match::punish::force_quit;
use open_shen_proto::game::BounceConjuringGallerySettleInfo;
use open_shen_types::Uid;
use open_shen_world_play::gallery::bounce_conjuring::force_quit_match;
use open_shen_world_play::{
    BounceConjuringPlayer, BounceConjuringSettle, GallerySettled, SettleDetail,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::info::InfoHooks;

use crate::coop::Dissolving;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.player_leaving.push(punish_leaver);
    });
    r.on_event(on_gallery_settled);
}

/// A leave hook, so a logout's ban lands before the save snapshot.
fn punish_leaver(world: &mut World, player: Entity) {
    if host_left_first(world, player) {
        return;
    }
    if let Some(match_id) = force_quit_match(world, player) {
        force_quit(world, player, match_id);
    }
}

/// The host's scene leave ahead of its dissolve, as official's host leaves before its guests.
pub(crate) fn punish_host(world: &mut World, host: Uid) {
    if let Some(player) = world.resource::<PlayerIndex>().get(host) {
        punish_leaver(world, player);
    }
}

/// A dissolve's guest in the host's scene: official's host left it first and stopped its runs.
fn host_left_first(world: &World, player: Entity) -> bool {
    if !world.contains_resource::<Dissolving>() {
        return false;
    }
    let host = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid);
    let scene = |player| world.get::<ScenePresence>(player).map(|held| held.scene);

    host.is_some_and(|host| scene(host) == scene(player))
}

/// Official raises the settle event on each gallery player standing in its scene.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::BounceConjuring(settle) = &event.result.detail else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let in_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == event.scene);
    if !in_scene {
        return;
    }

    let gallery_id = event.gallery_id.0;
    report_score(world, player, gallery_id, settle.total_score);
    gallery_settled(world, player, &chapter_settle(gallery_id, settle));
}

/// Official `toSettleInfo` per player; the player card and exhibition cards are not filled.
fn chapter_settle(gallery_id: u32, settle: &BounceConjuringSettle) -> ChapterSettle {
    let settle_info = |held: &BounceConjuringPlayer| BounceConjuringGallerySettleInfo {
        gadget_count_map: held.gadget_counts.clone().into_iter().collect(),
        perfect_hit_count: held.perfect_hit_count,
        damage: held.damage,
        fever_count: held.fever_count,
        normal_hit_count: held.normal_hit_count,
        destroyed_machine_count: held.destroyed_machine_count,
        score: held.score,
        ..BounceConjuringGallerySettleInfo::default()
    };
    let players = settle.players.iter();

    ChapterSettle {
        gallery_id,
        total_score: settle.total_score,
        players: players
            .map(|(uid, held)| (uid.0, settle_info(held)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn each_players_record_becomes_its_settle_info_by_uid() {
        let owner = BounceConjuringPlayer {
            score: 900,
            destroyed_machine_count: 3,
            damage: 12.5,
            normal_hit_count: 4,
            perfect_hit_count: 2,
            fever_count: 1,
            gadget_counts: BTreeMap::from([(70_350_001, 2)]),
        };
        let settle = BounceConjuringSettle {
            total_score: 900,
            total_destroyed_machine_count: 3,
            players: BTreeMap::from([(Uid(1), owner), (Uid(2), BounceConjuringPlayer::default())]),
        };

        let chapter = chapter_settle(7006, &settle);

        assert_eq!((chapter.gallery_id, chapter.total_score), (7006, 900));
        let info = &chapter.players[&1];
        assert_eq!(
            (info.score, info.destroyed_machine_count, info.damage),
            (900, 3, 12.5)
        );
        assert_eq!(
            (
                info.normal_hit_count,
                info.perfect_hit_count,
                info.fever_count
            ),
            (4, 2, 1)
        );
        assert_eq!(info.gadget_count_map.get(&70_350_001), Some(&2));
        assert_eq!(
            chapter.players[&2],
            BounceConjuringGallerySettleInfo::default()
        );
    }

    // The ban reaches the save only through feature-match's persist entry.
    #[cfg(feature = "feature-match")]
    mod leave_order {
        use std::collections::BTreeMap;
        use std::time::Duration;

        use open_shen_data::SealedBlob;
        use open_shen_feature_match::proto::MatchCompBin;
        use open_shen_proto::game::{MpSettingType, PlayerLogoutReq};
        use open_shen_protobuf::Message;
        use open_shen_resources::{DungeonTables, GalleryRow, MatchPunishRow, MatchRow, Table};
        use open_shen_transport::proto::{SavePlayerRsp, SaveResult};
        use open_shen_types::{Retcode, SceneId, Uid};
        use open_shen_world_play::{GalleryId, gallery};
        use tokio::time::timeout;

        use super::*;
        use crate::coop::testing::{Coop, GUEST, HOST};
        use crate::login::born::tests::stock_harness_with;
        use crate::runtime::testing::{fixture_pack, scene_three_preset};
        use crate::save::envelope::open_player;

        const BOUNCE: GalleryId = GalleryId(7006);
        const BOUNCE_MATCH: u32 = 1002;

        /// The host and the guest in the host's scene 3, sharing a running bounce conjuring run.
        async fn shared_run() -> Coop {
            let mut pack = fixture_pack();
            let gallery = GalleryRow {
                id: BOUNCE.0,
                gallery_type: "GALLERY_TYPE_BOUNCE_CONJURING".to_owned(),
                scene_id: SceneId(3),
                duration_secs: 180,
                ..GalleryRow::default()
            };
            let bounce = MatchRow {
                id: BOUNCE_MATCH,
                match_sub_type: "MATCH_SUB_TYPE_BOUNCE_CONJURING".to_owned(),
                ..MatchRow::default()
            };
            let punish = MatchPunishRow {
                times: 1,
                punish_secs: 60,
            };
            pack.set_dungeon(DungeonTables {
                galleries: Table::from_rows("galleries", vec![gallery]).unwrap(),
                matches: Table::from_rows("matches", vec![bounce]).unwrap(),
                match_punishes: Table::from_rows("punishes", vec![punish]).unwrap(),
                ..DungeonTables::default()
            });
            let harness = stock_harness_with(pack, scene_three_preset("")).await;

            let mut coop = Coop::launch_on(harness, false).await;
            coop.born(7, HOST).await;
            coop.born(8, GUEST).await;
            coop.mp_setting(HOST, MpSettingType::ENTER_FREELY).await;
            coop.join().await;

            let started = coop.on(HOST, |world| {
                let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
                let scene = world.get::<ScenePresence>(host).unwrap().scene;
                gallery::start(world, scene, BOUNCE).map(|_| ())
            });
            started.await.unwrap();
            coop
        }

        /// Writes saves until none comes for a while; the matches each last save is banned from.
        async fn bans(coop: &mut Coop) -> BTreeMap<Uid, Vec<u32>> {
            let mut blobs = BTreeMap::new();
            let quiet = Duration::from_secs(4);
            while let Ok(request) = timeout(quiet, coop.harness.dbgate.next_save()).await {
                let uid = Uid(request.message.uid);
                blobs.insert(uid, request.message.blob.clone());
                let reply = SavePlayerRsp {
                    retcode: Retcode::SUCC.0,
                    result: SaveResult::WRITTEN,
                    stored_data_version: request.message.data_version,
                    ..SavePlayerRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }

            let banned = |(uid, blob): (Uid, Vec<u8>)| {
                let envelope = open_player(uid, &SealedBlob::from_stored(blob)).unwrap();
                let part = envelope.components.get("feature-match/match");
                let bin = part.map(|part| MatchCompBin::decode(&part.data).unwrap());
                let punishes = bin.map(|bin| bin.punishes).unwrap_or_default();
                (uid, punishes.iter().map(|punish| punish.match_id).collect())
            };
            blobs.into_iter().map(banned).collect()
        }

        #[tokio::test(start_paused = true)]
        async fn a_host_logout_bans_the_host_and_not_the_guests_it_sends_home() {
            let mut coop = shared_run().await;

            let logout = PlayerLogoutReq::default().into();
            coop.harness.gate.send_packet(7, logout, 10);

            let banned = bans(&mut coop).await;
            let expected = BTreeMap::from([(HOST, vec![BOUNCE_MATCH]), (GUEST, Vec::new())]);
            assert_eq!(banned, expected);
            coop.shutdown().await;
        }

        #[tokio::test(start_paused = true)]
        async fn a_server_shutdown_bans_nobody() {
            let mut coop = shared_run().await;

            coop.harness.env.shutdown.cancel();

            let banned = bans(&mut coop).await;
            let expected = BTreeMap::from([(HOST, Vec::new()), (GUEST, Vec::new())]);
            assert_eq!(banned, expected);
            coop.shutdown().await;
        }
    }
}
