//! Cards, faces, backs and fields from `useOnGain` items.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::claim_use_op;
use open_shen_proto::game::{
    GCGDSCardBackUnlockNotify, GCGDSCardFaceUnlockNotify, GCGDSCardNumChangeNotify,
    GCGDSFieldUnlockNotify,
};
use open_shen_resources::{GcgTables, ItemUseOp};
use open_shen_types::{ItemId, Uid};
use tracing::warn;

use crate::model::{GcgCardId, GcgDeckSystem};
use crate::watchers;

pub const OPS: [ItemUseOp; 4] = [
    ItemUseOp::GainGcgCard,
    ItemUseOp::GainGcgCardFace,
    ItemUseOp::GainGcgCardBack,
    ItemUseOp::GainGcgCardField,
];

pub(crate) fn claim(world: &mut World, _: &WorldInit) {
    for op in OPS {
        claim_use_op(world, op);
    }
}

/// What one gain changed, for the notify.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gained {
    /// The card and its new total.
    Card(GcgCardId, u32),
    /// The card and the face type it now shows.
    Face(GcgCardId, u32),
    Back(u32),
    Field(u32),
}

/// One `itemUse` line of a used item; `None` when it unlocks nothing.
pub fn gain(
    sys: &mut GcgDeckSystem,
    tables: &GcgTables,
    item: ItemId,
    op: ItemUseOp,
    param: Option<u32>,
    count: u32,
) -> Option<Gained> {
    match op {
        ItemUseOp::GainGcgCard => {
            let card = GcgCardId(param?);
            let owned = sys.cards.entry(card).or_default();
            owned.count = owned.count.saturating_add(count);
            Some(Gained::Card(card, owned.count))
        }
        ItemUseOp::GainGcgCardFace => {
            let row = tables.card_faces.iter().find(|row| row.item_id == item.0)?;
            let face = face_type(&row.card_face_type)?;
            let card = GcgCardId(row.card_id);
            let owned = sys.cards.entry(card).or_default();
            if !owned.faces.insert(face) {
                return None;
            }
            owned.face = face;
            Some(Gained::Face(card, face))
        }
        ItemUseOp::GainGcgCardBack => {
            let row = tables.card_backs.iter().find(|row| row.item_id == item.0)?;
            sys.card_backs
                .insert(row.id)
                .then_some(Gained::Back(row.id))
        }
        ItemUseOp::GainGcgCardField => {
            let row = tables.fields.iter().find(|row| row.item_id == item.0)?;
            sys.fields.insert(row.id).then_some(Gained::Field(row.id))
        }
        _ => None,
    }
}

/// `GCG_CARD_FACE_GOLD`, the face the gold face watchers count.
pub const GOLD_FACE: u32 = 1;

/// `GCGCardFaceType` as the 7.2 client numbers it.
pub fn face_type(name: &str) -> Option<u32> {
    match name {
        "GCG_CARD_FACE_GOLD" => Some(GOLD_FACE),
        "GCG_CARD_FACE_PLATINUM" => Some(2),
        _ => None,
    }
}

pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };
    let uses = row
        .item_use
        .iter()
        .filter(|line| OPS.contains(&line.use_op));
    let mut gains = Vec::new();
    {
        let mut entity = world.entity_mut(event.player);
        let mut sys = entity.entry::<GcgDeckSystem>().or_default().into_mut();
        for line in uses {
            let param = line.use_param.first().and_then(|id| id.parse().ok());
            match gain(&mut sys, data.gcg(), item, line.use_op, param, count) {
                Some(gained) => gains.push(gained),
                None => warn!("item {item} unlocked nothing for {}", event.uid),
            }
        }
    }

    for gained in &gains {
        send_gained(world, event.uid, *gained);
    }
    if gains
        .iter()
        .any(|gained| matches!(gained, Gained::Card(..)))
    {
        watchers::report_cards_added(world, event.player);
    }
    if gains
        .iter()
        .any(|gained| matches!(gained, Gained::Face(..)))
    {
        watchers::report_face_unlocked(world, event.player);
    }
}

fn send_gained(world: &mut World, uid: Uid, gained: Gained) {
    let to = Recipient::Player(uid);
    match gained {
        Gained::Card(card, num) => {
            let notify = GCGDSCardNumChangeNotify {
                num,
                card_id: card.0,
                ..GCGDSCardNumChangeNotify::default()
            };
            send(world, to, notify);
        }
        Gained::Face(card, face_type) => {
            let notify = GCGDSCardFaceUnlockNotify {
                card_id: card.0,
                face_type,
                ..GCGDSCardFaceUnlockNotify::default()
            };
            send(world, to, notify);
        }
        Gained::Back(card_back_id) => {
            let notify = GCGDSCardBackUnlockNotify {
                card_back_id,
                ..GCGDSCardBackUnlockNotify::default()
            };
            send(world, to, notify);
        }
        Gained::Field(field_id) => {
            let notify = GCGDSFieldUnlockNotify {
                field_id,
                ..GCGDSFieldUnlockNotify::default()
            };
            send(world, to, notify);
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgCardFaceRow, GcgDeckCosmeticRow, Table};

    use super::*;
    use crate::model::OwnedCard;
    use crate::testing::{BACK_ITEM, CARD_ITEM, FACE_ITEM, FIELD_ITEM, Harness};

    fn tables() -> GcgTables {
        let face = GcgCardFaceRow {
            id: 130101,
            card_id: 1301,
            card_face_type: "GCG_CARD_FACE_GOLD".into(),
            item_id: 334001,
        };
        let cosmetic = |id, item_id| GcgDeckCosmeticRow {
            id,
            item_id,
            ..GcgDeckCosmeticRow::default()
        };

        GcgTables {
            card_faces: Table::from_rows("faces", vec![face]).unwrap(),
            card_backs: Table::from_rows("backs", vec![cosmetic(2, 339001)]).unwrap(),
            fields: Table::from_rows("fields", vec![cosmetic(3, 339501)]).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn gain_card_ops_add_counts_and_unlock_faces_backs_and_fields() {
        let mut sys = GcgDeckSystem::default();
        sys.cards.insert(GcgCardId(1301), OwnedCard::default());
        let t = tables();

        let card = gain(
            &mut sys,
            &t,
            ItemId(330000),
            ItemUseOp::GainGcgCard,
            Some(1301),
            2,
        );
        let face = gain(
            &mut sys,
            &t,
            ItemId(334001),
            ItemUseOp::GainGcgCardFace,
            Some(1301),
            1,
        );
        let back = gain(
            &mut sys,
            &t,
            ItemId(339001),
            ItemUseOp::GainGcgCardBack,
            Some(0),
            1,
        );
        let field = gain(
            &mut sys,
            &t,
            ItemId(339501),
            ItemUseOp::GainGcgCardField,
            Some(0),
            1,
        );
        let again = gain(
            &mut sys,
            &t,
            ItemId(339001),
            ItemUseOp::GainGcgCardBack,
            Some(0),
            1,
        );

        assert_eq!(card, Some(Gained::Card(GcgCardId(1301), 2)));
        assert_eq!(face, Some(Gained::Face(GcgCardId(1301), 1)));
        assert_eq!(back, Some(Gained::Back(2)));
        assert_eq!(field, Some(Gained::Field(3)));
        assert_eq!(again, None);
        assert!(sys.cards[&GcgCardId(1301)].faces.contains(&1));
    }

    #[test]
    fn face_types_follow_the_7_2_client_gold_1_and_platinum_2() {
        assert_eq!(face_type("GCG_CARD_FACE_GOLD"), Some(1));
        assert_eq!(face_type("GCG_CARD_FACE_PLATINUM"), Some(2));
    }

    #[test]
    fn a_face_item_creates_the_card_and_wears_the_face_once() {
        let mut sys = GcgDeckSystem::default();
        let face = |sys: &mut GcgDeckSystem| {
            let op = ItemUseOp::GainGcgCardFace;
            gain(sys, &tables(), ItemId(334001), op, Some(1301), 1)
        };

        let first = face(&mut sys);
        let again = face(&mut sys);

        assert_eq!(first, Some(Gained::Face(GcgCardId(1301), 1)));
        assert_eq!(again, None);
        let owned = &sys.cards[&GcgCardId(1301)];
        assert_eq!((owned.count, owned.face), (0, 1));
    }

    fn deck_system(harness: &Harness) -> &GcgDeckSystem {
        harness.world.get::<GcgDeckSystem>(harness.player).unwrap()
    }

    #[test]
    fn a_granted_card_item_adds_the_card_and_notifies_its_count() {
        let mut harness = Harness::new();

        harness.give(CARD_ITEM, 2);

        let notifies = harness.sent_of::<GCGDSCardNumChangeNotify>();
        let expected = GCGDSCardNumChangeNotify {
            num: 2,
            card_id: 101,
            ..GCGDSCardNumChangeNotify::default()
        };
        assert_eq!(notifies, [expected]);
        assert_eq!(deck_system(&harness).owned(GcgCardId(101)), 2);
    }

    #[test]
    fn a_granted_face_item_unlocks_and_wears_the_face_with_its_unlock_notify() {
        let mut harness = Harness::new();

        harness.give(FACE_ITEM, 1);

        let notifies = harness.sent_of::<GCGDSCardFaceUnlockNotify>();
        let expected = GCGDSCardFaceUnlockNotify {
            card_id: 101,
            face_type: GOLD_FACE,
            ..GCGDSCardFaceUnlockNotify::default()
        };
        assert_eq!(notifies, [expected]);
        let owned = &deck_system(&harness).cards[&GcgCardId(101)];
        assert!(owned.faces.contains(&GOLD_FACE));
        assert_eq!(owned.face, GOLD_FACE);
    }

    #[test]
    fn granted_back_and_field_items_unlock_them_with_their_unlock_notifies() {
        let mut harness = Harness::new();

        harness.give(BACK_ITEM, 1);
        let backs = harness.sent_of::<GCGDSCardBackUnlockNotify>();
        harness.give(FIELD_ITEM, 1);
        let fields = harness.sent_of::<GCGDSFieldUnlockNotify>();

        let back = GCGDSCardBackUnlockNotify {
            card_back_id: 2,
            ..GCGDSCardBackUnlockNotify::default()
        };
        let field = GCGDSFieldUnlockNotify {
            field_id: 3,
            ..GCGDSFieldUnlockNotify::default()
        };
        assert_eq!(backs, [back]);
        assert_eq!(fields, [field]);
        let sys = deck_system(&harness);
        assert!(sys.card_backs.contains(&2));
        assert!(sys.fields.contains(&3));
    }
}
