//! Official `PlayerH5ActivityComp`'s client red dot timestamp; the web activities are not built.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SetH5ActivityRedDotTimestampReq;
use open_shen_protobuf::Message;

use crate::proto::H5ActivitiesCompBin;

/// Official `client_red_dot_timestamp_`: whatever the client sends, kept unchecked.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct H5RedDot(pub u32);

pub(crate) fn register(r: &mut Registrar) {
    r.persist(H5_ACTIVITIES);
    r.on_notify(on_set_red_dot_timestamp);
}

/// Unanswered: no version maps `SetH5ActivityRedDotTimestampRsp`, sent by official with retcode 0.
fn on_set_red_dot_timestamp(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetH5ActivityRedDotTimestampReq,
) {
    let red_dot = H5RedDot(req.client_red_dot_timestamp);
    world.entity_mut(ctx.player).insert(red_dot);
}

pub(crate) const H5_ACTIVITIES: PersistEntry = PersistEntry {
    tag: "feature-activity/h5-activities",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<H5RedDot>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let red_dot = cx.root().get::<H5RedDot>().copied().unwrap_or_default();
    to_bin(red_dot).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let red_dot = from_bin(H5ActivitiesCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(red_dot);
    Ok(())
}

fn to_bin(red_dot: H5RedDot) -> H5ActivitiesCompBin {
    H5ActivitiesCompBin {
        client_red_dot_timestamp: red_dot.0,
        ..H5ActivitiesCompBin::default()
    }
}

fn from_bin(bin: H5ActivitiesCompBin) -> H5RedDot {
    H5RedDot(bin.client_red_dot_timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const GOLDEN: &[u8] = b"\x08\xd2\x09";

    fn set_red_dot(harness: &mut Harness, client_red_dot_timestamp: u32) {
        let req = SetH5ActivityRedDotTimestampReq {
            client_red_dot_timestamp,
            ..SetH5ActivityRedDotTimestampReq::default()
        };
        harness.deliver(req.into());
    }

    fn red_dot(harness: &Harness) -> Option<H5RedDot> {
        harness.world.get::<H5RedDot>(harness.player).copied()
    }

    #[test]
    fn a_set_red_dot_timestamp_is_kept_across_a_relog() {
        let mut harness = Harness::new();

        set_red_dot(&mut harness, 1_700_000_000);
        harness.relog();

        assert_eq!(red_dot(&harness), Some(H5RedDot(1_700_000_000)));
    }

    #[test]
    fn a_later_red_dot_timestamp_replaces_the_kept_one_even_when_older() {
        let mut harness = Harness::new();

        set_red_dot(&mut harness, 1_700_000_000);
        set_red_dot(&mut harness, 1_600_000_000);

        assert_eq!(red_dot(&harness), Some(H5RedDot(1_600_000_000)));
    }

    #[test]
    fn h5_activities_part_matches_the_golden_bytes() {
        let mut bytes = Vec::new();
        to_bin(H5RedDot(1234)).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(H5ActivitiesCompBin::decode(GOLDEN).unwrap());
        assert_eq!(decoded, H5RedDot(1234));
    }
}
