//! The shooting galleries of the musket.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GalleryContext, GalleryContextEntry, GalleryContextNotify};
use open_shen_types::Retcode;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef};
use crate::gallery::{StopReason, recipients};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::MusketChallenge,
    init,
    can_start: None,
    on_start: None,
    on_stop: Some(close_page),
    on_player_enter: None,
    fill_info: None,
    settle_detail: None,
    update_score: None,
    on_avatar_died: None,
};

const CLOSE_PAGE: &str = "ClosePage";

fn init(_: &mut World, _: Entity) -> Result<(), Retcode> {
    Ok(())
}

/// Asks for the close too, since a client's stop leaves the page of a second start open.
///
/// Goes out before the stop, since only a running gallery's client listens.
fn close_page(world: &mut World, gallery: Entity, _: StopReason) {
    let context = GalleryContext {
        title: CLOSE_PAGE.to_owned(),
        // The client drops a context without an entry.
        entry_list: vec![GalleryContextEntry::default()],
        ..GalleryContext::default()
    };
    let notify = GalleryContextNotify {
        data: Some(context),
        ..GalleryContextNotify::default()
    };

    let players = recipients(world, gallery);
    send(world, Recipient::Players(players), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;

    use super::*;
    use crate::gallery::{start, stop};
    use crate::testing::*;

    #[test]
    fn the_page_closes_before_the_gallery_stops_however_it_ends() {
        for reason in [StopReason::LuaSuccess, StopReason::ClientInterrupt] {
            let mut harness = Harness::new();
            harness.load_control_group();
            let scene = harness.scene();
            let gallery = start(&mut harness.world, scene, MUSKET).unwrap();
            harness.settle();
            harness.drain();

            stop(&mut harness.world, gallery, reason, true);
            harness.settle();

            let sent = harness.world.resource_mut::<Outbox>().take();
            let mut sent = sent.into_iter().map(|outbound| outbound.packet);
            let Some(Packet::GalleryContextNotify(notify)) = sent.next() else {
                panic!("the page is told nothing on {reason:?}");
            };
            let context = notify.data.expect("a context");
            assert_eq!((&*context.title, context.entry_list.len()), (CLOSE_PAGE, 1));
            assert!(sent.any(|packet| matches!(packet, Packet::GalleryStopNotify(_))));
        }
    }
}
