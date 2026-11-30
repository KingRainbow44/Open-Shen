//! With world-play and feature-activity, the fungus fighter capture gallery's score update.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::fungus_fighter::capture;
use open_shen_types::{ConfigId, GroupId, MonsterId, Retcode, Uid};
use open_shen_world_gadget::Monster;
use open_shen_world_group::api::{find_active_group, member};
use open_shen_world_group::group::MemberKind;
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, ScoreUpdate, register_gallery_kind,
};

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::FungusFightingCapture,
    init: |_, _| Ok(()),
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: None,
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| register_gallery_kind(world, DEF));
}

/// Official `FungusFighterCaptureGallery::updatePlayerScore`, for the gallery owner.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let (owner, scene) = (held.owner, held.scene);
    let (group, config) = named(update).ok_or(Retcode::FAIL)?;
    let group = find_active_group(world, scene, group).ok_or(Retcode::FAIL)?;
    let monster = member(world, group, MemberKind::Monster, config);
    let monster = monster.and_then(|monster| world.get::<Monster>(monster));
    let monster_id = monster.ok_or(Retcode::FAIL)?.monster_id;

    capture_for(world, owner, monster_id)
}

/// The update's `group_id` and `config_id`; official refuses the update without either.
fn named(update: &ScoreUpdate) -> Option<(GroupId, ConfigId)> {
    let id = |key| {
        update
            .numbers
            .get(key)
            .and_then(|&value| u32::try_from(value).ok())
    };
    Some((GroupId(id("group_id")?), ConfigId(id("config_id")?)))
}

fn capture_for(world: &mut World, owner: Uid, monster_id: MonsterId) -> Result<(), Retcode> {
    let player = world.resource::<PlayerIndex>().get(owner);
    let player = player.ok_or(Retcode::FAIL)?;
    capture(world, player, monster_id)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_feature_activity::fungus_fighter::is_captured;
    use open_shen_feature_activity::{ActivityId, RawActivityEntry, apply_calendar};
    use open_shen_resources::{
        ActivityTables, FungusCampRow, FungusRow, FungusTables, NewActivityRow, NewActivityType,
        ResourcePack, Table, TypeName,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const FUNGUS: u32 = 2017;
    const MONSTER: MonsterId = MonsterId(26_090_491);
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = NewActivityRow {
            activity_id: FUNGUS,
            activity_type: TypeName::Known(NewActivityType::FungusFighter),
            ..NewActivityRow::default()
        };
        let fungus = FungusRow {
            id: 4,
            camp_id: 5,
            capture_monster_id: MONSTER,
            config_id: 10_001_026,
            ..FungusRow::default()
        };
        let camp = FungusCampRow {
            camp_id: 5,
            unlock_day: 1,
            ..FungusCampRow::default()
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            fungus: FungusTables {
                fungus: Table::from_rows("fungus", vec![fungus]).unwrap(),
                camps: Table::from_rows("camps", vec![camp]).unwrap(),
                ..FungusTables::default()
            },
            ..ActivityTables::default()
        });
        pack
    }

    fn fixture() -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        (world, player)
    }

    fn open(world: &mut World) {
        let entry = RawActivityEntry {
            id: FUNGUS * 1000 + 1,
            ref_id: FUNGUS,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(world, 1, [entry]);
    }

    #[test]
    fn the_owner_captures_the_monster_while_the_activity_is_open() {
        let (mut world, player) = fixture();
        assert_eq!(
            capture_for(&mut world, OWNER, MONSTER),
            Err(Retcode::ACTIVITY_CLOSE)
        );

        open(&mut world);
        assert_eq!(capture_for(&mut world, Uid(2), MONSTER), Err(Retcode::FAIL));
        assert_eq!(capture_for(&mut world, OWNER, MONSTER), Ok(()));

        let activity = ActivityId(FUNGUS);
        assert_eq!(is_captured(&world, player, activity, MONSTER), Some(true));
    }

    #[test]
    fn a_score_update_names_its_group_and_config_or_nothing() {
        let update = |pairs: &[(&str, i64)]| {
            let pairs = pairs.iter().map(|(key, value)| ((*key).to_owned(), *value));
            ScoreUpdate {
                numbers: pairs.collect::<BTreeMap<_, _>>(),
                ..ScoreUpdate::default()
            }
        };

        let both = update(&[("group_id", 133_301_512), ("config_id", 512_001)]);
        assert_eq!(
            named(&both),
            Some((GroupId(133_301_512), ConfigId(512_001)))
        );
        assert_eq!(named(&update(&[("group_id", 133_301_512)])), None);
        assert_eq!(named(&update(&[("config_id", 512_001)])), None);
        assert_eq!(named(&update(&[("group_id", -1), ("config_id", 1)])), None);
    }
}
