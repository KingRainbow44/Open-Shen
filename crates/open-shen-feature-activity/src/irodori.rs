//! Official `IrodoriActivity`'s flower themes; the flower and poetry requests lack 7.2 ids.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{IrodoriActivityDetailInfo, IrodoriFlowerData};
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use open_shen_types::Retcode;

use crate::dungeon_context::opening_of_type;
use crate::event::IrodoriFlowerThemeFinished;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::IrodoriDetailBin;
use crate::record::{read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::Irodori)
};

/// Official GM `IRODORI FLOWER_FINISH`; `FAIL` for a theme with no row, where official is silent.
pub fn finish_flower_theme_by_gm(
    world: &mut World,
    player: Entity,
    theme_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    if data
        .activity()
        .irodori_flower_themes
        .get(theme_id)
        .is_none()
    {
        return Err(Retcode::FAIL);
    }
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if detail.satisfied_themes.contains(&theme_id) {
        return Ok(());
    }

    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriFlowerThemeFinished { uid, theme_id });
    }
    let kind = WatcherTriggerType::IrodoriFinishFlowerTheme;
    watcher::report_with(world, player, kind, &theme_id, flower_theme_step);
    detail.satisfied_themes.push(theme_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// Official `IrodoriFinishFlowerThemeWatcher`: `param[0]` the theme.
fn flower_theme_step(config: &WatcherConfig, theme_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*theme_id)).then_some(Step::Add(1))
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<IrodoriDetailBin>(world, player, activity)?;
    let flower_data = IrodoriFlowerData {
        finished_theme_list: detail.satisfied_themes,
        ..IrodoriFlowerData::default()
    };
    Some(Detail::IrodoriInfo(IrodoriActivityDetailInfo {
        flower_data: Some(flower_data),
        ..IrodoriActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_protobuf::Message;
    use open_shen_resources::TypeName;

    use super::*;
    use crate::testing::*;

    fn finish(harness: &mut Harness, theme_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let finished = finish_flower_theme_by_gm(&mut harness.world, player, theme_id);
        harness.settle();
        finished
    }

    fn satisfied(harness: &Harness) -> Vec<u32> {
        let record = harness.record(IRODORI);
        let detail = IrodoriDetailBin::decode(&record.detail[..]).unwrap();
        detail.satisfied_themes
    }

    fn theme_watcher(harness: &Harness) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, IRODORI_THEME_WATCHER);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    fn flower_detail(harness: &Harness) -> Option<IrodoriFlowerData> {
        let info = detail(&harness.world, harness.player, ActivityId(IRODORI))?;
        let Detail::IrodoriInfo(info) = info else {
            panic!("not an Irodori detail: {info:?}");
        };
        info.flower_data
    }

    #[test]
    fn a_finished_theme_is_published_and_recorded_once() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 3), Ok(()));
        assert_eq!(finish(&mut harness, 1), Ok(()));
        assert_eq!(finish(&mut harness, 3), Ok(()));

        assert_eq!(satisfied(&harness), [3, 1]);
        let published = &harness.caught().flower_themes;
        let event = |theme_id| IrodoriFlowerThemeFinished { uid: UID, theme_id };
        assert_eq!(published[..], [event(3), event(1)]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 2, "one info per newly satisfied theme");
    }

    #[test]
    fn an_unknown_theme_or_a_closed_activity_changes_nothing() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 5), Err(Retcode::FAIL));
        assert!(harness.record(IRODORI).detail.is_empty());

        let mut closed = Harness::open(FUNGUS);
        assert_eq!(finish(&mut closed, 1), Err(Retcode::ACTIVITY_CLOSE));

        for harness in [&harness, &closed] {
            assert!(harness.caught().flower_themes.is_empty());
        }
    }

    #[test]
    fn a_newly_satisfied_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);

        finish(&mut harness, 1).unwrap();
        assert_eq!(theme_watcher(&harness), 0);
        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 3).unwrap();

        assert_eq!(theme_watcher(&harness), 1);
    }

    #[test]
    fn the_detail_lists_the_satisfied_themes_and_nothing_else() {
        let mut harness = Harness::open(IRODORI);
        let fresh = flower_detail(&harness).unwrap_or_default();

        finish(&mut harness, 2).unwrap();
        finish(&mut harness, 4).unwrap();

        assert!(fresh.finished_theme_list.is_empty());
        let flowers = flower_detail(&harness).unwrap();
        assert_eq!(flowers.finished_theme_list, [2, 4]);
        assert!(flowers.used_flower_list.is_empty());
    }

    #[test]
    fn a_finished_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);
        let watcher_of = |theme: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishFlowerTheme),
            params: [theme, "", "", "", ""].map(Box::from),
            progress: 1,
        };
        let theme_3 = WatcherId::new(WatcherKind::Activity, 12_012_303);
        let unnamed = WatcherId::new(WatcherKind::Activity, 12_012_399);
        let player = harness.player;
        watcher::add(&mut harness.world, player, theme_3, &watcher_of("3"));
        watcher::add(&mut harness.world, player, unnamed, &watcher_of(""));
        harness.settle();

        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 1).unwrap();
        finish(&mut harness, 3).unwrap();

        let cur = |id| watcher::progress(&harness.world, player, id).map(|progress| progress.cur);
        assert_eq!(cur(theme_3), Some(1));
        assert_eq!(cur(unnamed), Some(0));
    }
}
