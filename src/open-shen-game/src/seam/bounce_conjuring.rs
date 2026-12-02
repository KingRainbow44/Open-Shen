//! With world-play and feature-activity, a bounce conjuring settle's watcher and chapter best.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::bounce_conjuring::{ChapterSettle, gallery_settled, report_score};
use open_shen_feature_match::punish::force_quit;
use open_shen_proto::game::BounceConjuringGallerySettleInfo;
use open_shen_world_play::gallery::bounce_conjuring::force_quit_match;
use open_shen_world_play::{
    BounceConjuringPlayer, BounceConjuringSettle, GallerySettled, SettleDetail,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::info::InfoHooks;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.player_leaving.push(punish_leaver);
    });
    r.on_event(on_gallery_settled);
}

/// A leave hook, so a logout's ban lands before the save snapshot.
fn punish_leaver(world: &mut World, player: Entity) {
    if let Some(match_id) = force_quit_match(world, player) {
        force_quit(world, player, match_id);
    }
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

    use open_shen_types::Uid;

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
}
