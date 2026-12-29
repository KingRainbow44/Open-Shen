//! The `feature-craft/cook`, `/forge` and `/combine` save parts.

use std::collections::VecDeque;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, UnixMillis};

use crate::combine::UnlockedCombines;
use crate::cook::compound::CompoundQueues;
use crate::cook::{Cooking, EscoffierCooks};
use crate::forge::{ForgeQueue, ForgeQueues};
use crate::proto::{CombineCompBin, CompoundQueueBin, CookCompBin, ForgeCompBin, ForgeQueueBin};

pub const COOK: PersistEntry = PersistEntry {
    tag: "feature-craft/cook",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| {
        changed_on_root::<Cooking>(cx)
            || changed_on_root::<CompoundQueues>(cx)
            || changed_on_root::<EscoffierCooks>(cx)
    },
    save: save_cook,
    load: load_cook,
};

pub const FORGE: PersistEntry = PersistEntry {
    tag: "feature-craft/forge",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<ForgeQueues>(cx),
    save: save_forge,
    load: load_forge,
};

pub const COMBINE: PersistEntry = PersistEntry {
    tag: "feature-craft/combine",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<UnlockedCombines>(cx),
    save: save_combine,
    load: load_combine,
};

fn save_cook(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let cooking = root.get::<Cooking>().cloned().unwrap_or_default();
    let compounds = root.get::<CompoundQueues>().cloned().unwrap_or_default();
    let escoffier = root.get::<EscoffierCooks>().copied().unwrap_or_default();
    cook_to_bin(&cooking, &compounds, escoffier).encode(out);

    Ok(())
}

fn load_cook(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = CookCompBin::decode(bytes)?;
    cx.world().entity_mut(root).insert(cook_from_bin(bin));

    Ok(())
}

fn save_forge(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let forging = cx.root().get::<ForgeQueues>().cloned().unwrap_or_default();
    forge_to_bin(&forging).encode(out);

    Ok(())
}

fn load_forge(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let forging = forge_from_bin(ForgeCompBin::decode(bytes)?)?;
    cx.world().entity_mut(root).insert(forging);

    Ok(())
}

fn save_combine(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let unlocked = cx
        .root()
        .get::<UnlockedCombines>()
        .cloned()
        .unwrap_or_default();
    let bin = CombineCompBin {
        unlocked_combines: unlocked.0.into_iter().collect(),
        ..CombineCompBin::default()
    };
    bin.encode(out);

    Ok(())
}

fn load_combine(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = CombineCompBin::decode(bytes)?;
    let unlocked = UnlockedCombines(bin.unlocked_combines.into_iter().collect());
    cx.world().entity_mut(root).insert(unlocked);

    Ok(())
}

fn cook_to_bin(
    cooking: &Cooking,
    compounds: &CompoundQueues,
    escoffier: EscoffierCooks,
) -> CookCompBin {
    let compound_queues = compounds
        .queues
        .iter()
        .filter(|(_, queue)| !queue.is_empty())
        .map(|(&id, queue)| {
            let bin = CompoundQueueBin {
                output_secs: queue.iter().copied().collect(),
                ..CompoundQueueBin::default()
            };
            (id, bin)
        })
        .collect();
    CookCompBin {
        grade: cooking.grade,
        recipe_proficiency: cooking.recipes.iter().map(|(&id, &p)| (id, p)).collect(),
        unlocked_compounds: compounds.unlocked.iter().copied().collect(),
        compound_queues,
        escoffier_last_refresh_ms: escoffier.last_refresh.0,
        escoffier_week_cooks: escoffier.cooks,
        ..CookCompBin::default()
    }
}

fn cook_from_bin(bin: CookCompBin) -> (Cooking, CompoundQueues, EscoffierCooks) {
    let cooking = Cooking {
        grade: bin.grade,
        recipes: bin.recipe_proficiency.into_iter().collect(),
    };

    let queues = bin
        .compound_queues
        .into_iter()
        .map(|(id, queue)| (id, VecDeque::from(queue.output_secs)))
        .collect();
    let compounds = CompoundQueues {
        unlocked: bin.unlocked_compounds.into_iter().collect(),
        queues,
    };

    let escoffier = EscoffierCooks {
        last_refresh: UnixMillis(bin.escoffier_last_refresh_ms),
        cooks: bin.escoffier_week_cooks,
    };

    (cooking, compounds, escoffier)
}

fn forge_to_bin(forging: &ForgeQueues) -> ForgeCompBin {
    let queues = forging
        .queues
        .iter()
        .map(|(&id, queue)| {
            let bin = ForgeQueueBin {
                forge_id: queue.forge_id,
                avatar_id: queue.avatar_id.0,
                count: queue.count,
                taken: queue.taken,
                start_secs: queue.start_secs,
                single_secs: queue.single_secs,
                finished: queue.finished,
                ..ForgeQueueBin::default()
            };
            (id, bin)
        })
        .collect();
    ForgeCompBin {
        queues,
        unlocked_forges: forging.unlocked.iter().copied().collect(),
        last_point_refresh_ms: forging.last_point_refresh.0,
        ..ForgeCompBin::default()
    }
}

/// A zero item time would never finish, so the save is refused rather than stalled.
fn forge_from_bin(bin: ForgeCompBin) -> Result<ForgeQueues, PartError> {
    let mut forging = ForgeQueues {
        unlocked: bin.unlocked_forges.into_iter().collect(),
        last_point_refresh: UnixMillis(bin.last_point_refresh_ms),
        ..ForgeQueues::default()
    };

    for (id, saved) in bin.queues {
        if saved.single_secs == 0 {
            return Err(PartError::Invalid("forge queue saved with zero item time"));
        }
        let queue = ForgeQueue {
            forge_id: saved.forge_id,
            avatar_id: AvatarId(saved.avatar_id),
            count: saved.count,
            finished: saved.finished.min(saved.count),
            taken: saved.taken.min(saved.finished),
            start_secs: saved.start_secs,
            single_secs: saved.single_secs,
        };
        forging.queues.insert(id, queue);
    }

    Ok(forging)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    #[test]
    fn cook_and_compound_state_round_trip() {
        let cooking = Cooking {
            grade: 2,
            recipes: BTreeMap::from([(1003, 5), (901, 0)]),
        };

        let compounds = CompoundQueues {
            unlocked: BTreeSet::from([4]),
            queues: BTreeMap::from([(1, VecDeque::from([100, 160]))]),
        };

        let escoffier = EscoffierCooks {
            last_refresh: UnixMillis(1_795_003_200_000),
            cooks: 3,
        };

        let mut bytes = Vec::new();
        cook_to_bin(&cooking, &compounds, escoffier).encode(&mut bytes);
        let loaded = cook_from_bin(CookCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, (cooking, compounds, escoffier));
    }

    #[test]
    fn forge_queues_round_trip_without_the_runtime_timer() {
        let queue = ForgeQueue {
            forge_id: 11001,
            avatar_id: AvatarId(10000007),
            count: 3,
            finished: 2,
            taken: 1,
            start_secs: 1_800_000_000,
            single_secs: 14_400,
        };

        let forging = ForgeQueues {
            unlocked: BTreeSet::from([11002]),
            queues: BTreeMap::from([(4, queue)]),
            last_point_refresh: UnixMillis(1_795_003_200_000),
            timer: None,
        };

        let mut bytes = Vec::new();
        forge_to_bin(&forging).encode(&mut bytes);
        let loaded = forge_from_bin(ForgeCompBin::decode(&bytes[..]).unwrap()).unwrap();

        assert_eq!(loaded.queues, forging.queues);
        assert_eq!(loaded.unlocked, forging.unlocked);
        assert_eq!(loaded.last_point_refresh, forging.last_point_refresh);
    }

    #[test]
    fn a_forge_queue_with_zero_item_time_is_invalid() {
        let mut bin = forge_to_bin(&ForgeQueues::default());
        bin.queues.insert(1, ForgeQueueBin::default());

        assert!(matches!(forge_from_bin(bin), Err(PartError::Invalid(_))));
    }
}
