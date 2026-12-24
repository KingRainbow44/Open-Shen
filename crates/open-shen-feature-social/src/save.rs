//! The `feature-social/showcase` and `feature-social/emoji-collection` save parts.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, ItemId};

use crate::chat::EmojiCollection;
use crate::profile::showcase::{Showcase, Visibility};
use crate::proto::{ChatEmojiCollectionBin, ShowcaseCompBin};

pub const SHOWCASE: PersistEntry = PersistEntry {
    tag: "feature-social/showcase",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Showcase>(cx),
    save: save_showcase,
    load: load_showcase,
};

pub const EMOJI_COLLECTION: PersistEntry = PersistEntry {
    tag: "feature-social/emoji-collection",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<EmojiCollection>(cx),
    save: save_emoji_collection,
    load: load_emoji_collection,
};

fn save_showcase(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let showcase = cx.root().get::<Showcase>().cloned().unwrap_or_default();
    to_bin(&showcase).encode(out);

    Ok(())
}

/// A save without the part decodes as the empty, hidden showcase.
fn load_showcase(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let showcase = from_bin(ShowcaseCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(showcase);

    Ok(())
}

fn save_emoji_collection(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let collection = cx.root().get::<EmojiCollection>().cloned();
    emoji_to_bin(&collection.unwrap_or_default()).encode(out);

    Ok(())
}

fn load_emoji_collection(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let collection = emoji_from_bin(ChatEmojiCollectionBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(collection);

    Ok(())
}

fn emoji_to_bin(collection: &EmojiCollection) -> ChatEmojiCollectionBin {
    ChatEmojiCollectionBin {
        emoji_id_list: collection.emoji_ids.clone(),
        ..ChatEmojiCollectionBin::default()
    }
}

fn emoji_from_bin(bin: ChatEmojiCollectionBin) -> EmojiCollection {
    EmojiCollection { emoji_ids: bin.emoji_id_list }
}

fn to_bin(showcase: &Showcase) -> ShowcaseCompBin {
    ShowcaseCompBin {
        avatars: showcase.avatars.iter().map(|id| id.0).collect(),
        show_avatar_details: showcase.avatar_details == Visibility::Shown,
        name_cards: showcase.name_cards.iter().map(|id| id.0).collect(),
        show_constellations: showcase.constellations == Visibility::Shown,
        ..ShowcaseCompBin::default()
    }
}

fn from_bin(bin: ShowcaseCompBin) -> Showcase {
    Showcase {
        avatars: bin.avatars.into_iter().map(AvatarId).collect(),
        avatar_details: Visibility::from_flag(bin.show_avatar_details),
        name_cards: bin.name_cards.into_iter().map(ItemId).collect(),
        constellations: Visibility::from_flag(bin.show_constellations),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &[u8] =
        b"\x0a\x08\x82\xad\xe2\x04\x87\xad\xe2\x04\x10\x01\x1a\x03\xd1\xe8\x0c\x20\x01";

    fn showcase() -> Showcase {
        Showcase {
            avatars: vec![AvatarId(10_000_002), AvatarId(10_000_007)],
            avatar_details: Visibility::Shown,
            name_cards: vec![ItemId(210_001)],
            constellations: Visibility::Shown,
        }
    }

    #[test]
    fn showcase_round_trips() {
        let mut bytes = Vec::new();
        to_bin(&showcase()).encode(&mut bytes);
        let loaded = from_bin(ShowcaseCompBin::decode(&bytes[..]).unwrap());
        assert_eq!(loaded, showcase());
    }

    #[test]
    fn showcase_matches_golden_bytes() {
        let mut bytes = Vec::new();
        to_bin(&showcase()).encode(&mut bytes);
        assert_eq!(bytes, GOLDEN);
        assert_eq!(
            from_bin(ShowcaseCompBin::decode(GOLDEN).unwrap()),
            showcase()
        );
    }

    #[test]
    fn the_emoji_collection_matches_golden_bytes() {
        let collection = EmojiCollection { emoji_ids: vec![1001, 7, 1001] };
        let golden = b"\x0a\x05\xe9\x07\x07\xe9\x07";

        let mut bytes = Vec::new();
        emoji_to_bin(&collection).encode(&mut bytes);

        assert_eq!(bytes, golden);
        let decoded = ChatEmojiCollectionBin::decode(&golden[..]).unwrap();
        assert_eq!(emoji_from_bin(decoded), collection);
    }

    #[test]
    fn a_save_without_the_emoji_part_loads_no_favourites() {
        let loaded = emoji_from_bin(ChatEmojiCollectionBin::decode(&[][..]).unwrap());
        assert_eq!(loaded, EmojiCollection::default());
    }

    #[test]
    fn a_save_without_the_part_loads_an_empty_hidden_showcase() {
        let loaded = from_bin(ShowcaseCompBin::decode(&[][..]).unwrap());
        assert_eq!(loaded, Showcase::default());
        assert_eq!(loaded.avatar_details, Visibility::Hidden);
    }
}
