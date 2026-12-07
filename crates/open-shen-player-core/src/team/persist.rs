use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::Guid;

use super::{TeamId, TeamPreset, Teams};
use crate::proto::{TeamCompBin, TeamPresetBin};

pub const TEAMS: PersistEntry = PersistEntry {
    tag: "player-core/teams",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<Teams>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let teams = cx.root().get::<Teams>().cloned().unwrap_or_default();
    TeamCompBin {
        presets: teams
            .presets
            .iter()
            .map(|(id, preset)| (id.0, preset_to_bin(preset)))
            .collect(),
        current: teams.current.0,
        backup_order: teams.backup_order.iter().map(|id| id.0).collect(),
        ..Default::default()
    }
    .encode(out);

    Ok(())
}

/// Guids are resolved on `Spawned`, after every tag has loaded its avatars.
fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = TeamCompBin::decode(bytes)?;
    let teams = Teams {
        presets: bin
            .presets
            .into_iter()
            .map(|(id, preset)| (TeamId(id), preset_from_bin(preset)))
            .collect(),
        current: TeamId(bin.current),
        backup_order: bin.backup_order.into_iter().map(TeamId).collect(),
    };

    let root = cx.root();
    cx.world().entity_mut(root).insert(teams);

    Ok(())
}

fn preset_to_bin(preset: &TeamPreset) -> TeamPresetBin {
    TeamPresetBin {
        avatars: preset.avatars.iter().map(|guid| guid.0).collect(),
        name: preset.name.clone(),
        last_current: preset.last_current.map_or(0, |guid| guid.0),
        ..Default::default()
    }
}

fn preset_from_bin(bin: TeamPresetBin) -> TeamPreset {
    TeamPreset {
        avatars: bin.avatars.into_iter().map(Guid).collect(),
        name: bin.name,
        last_current: (bin.last_current != 0).then_some(Guid(bin.last_current)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::avatar::by_id;
    use crate::basic::testing::{AETHER, Harness, NOW, UID};
    use crate::team::tests::born;

    #[test]
    fn team_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x0a\x17\x08\x01\x12\x13".as_slice(),
            b"\x0a\x08\x01\x00\x00\x00\x11\x27\x00\x00",
            b"\x19\x01\x00\x00\x00\x11\x27\x00\x00",
            b"\x10\x01",
        ]
        .concat();
        let guid = Guid::new(UID, 1).0;
        let bin = TeamCompBin::decode(&bytes).unwrap();
        let expected = TeamCompBin {
            presets: BTreeMap::from([(
                1,
                TeamPresetBin {
                    avatars: vec![guid],
                    last_current: guid,
                    ..Default::default()
                },
            )]),
            current: 1,
            ..Default::default()
        };

        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn teams_round_trip_with_their_active_team() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        teams.current = TeamId(3);
        let third = teams.presets.get_mut(&TeamId(3)).unwrap();
        third.avatars.push(guid);
        third.last_current = Some(guid);
        third.name = "Third".to_owned();
        teams.presets.insert(TeamId(5), TeamPreset::default());
        teams.backup_order.push(TeamId(5));
        let saved = harness.world.get::<Teams>(player).unwrap().clone();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        assert_eq!(world.get::<Teams>(player), Some(&saved));
        let traveler = by_id(world, player, AETHER).unwrap();
        let active = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [traveler]);
        assert_eq!(active.current, traveler);
    }

    #[test]
    fn an_empty_blob_spawns_the_empty_default_teams_with_none_selected() {
        let harness = Harness::spawned();
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        let ids: Vec<_> = teams.presets.keys().map(|id| id.0).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert!(
            teams
                .presets
                .values()
                .all(|preset| preset.avatars.is_empty())
        );
        assert_eq!(teams.current, TeamId(0));
    }
}
