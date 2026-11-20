//! The `feature-social/showcase` save part.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, ItemId};

use crate::proto::ShowcaseCompBin;
use crate::showcase::{Showcase, Visibility};

pub const SHOWCASE: PersistEntry = PersistEntry {
    tag: "feature-social/showcase",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Showcase>(cx),
    save: save_showcase,
    load: load_showcase,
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

fn to_bin(showcase: &Showcase) -> ShowcaseCompBin {
    ShowcaseCompBin {
        avatars: showcase.avatars.iter().map(|id| id.0).collect(),
        show_avatar_details: showcase.avatar_details == Visibility::Shown,
        name_cards: showcase.name_cards.iter().map(|id| id.0).collect(),
        ..ShowcaseCompBin::default()
    }
}

fn from_bin(bin: ShowcaseCompBin) -> Showcase {
    Showcase {
        avatars: bin.avatars.into_iter().map(AvatarId).collect(),
        avatar_details: Visibility::from_flag(bin.show_avatar_details),
        name_cards: bin.name_cards.into_iter().map(ItemId).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &[u8] = b"\x0a\x08\x82\xad\xe2\x04\x87\xad\xe2\x04\x10\x01\x1a\x03\xd1\xe8\x0c";

    fn showcase() -> Showcase {
        Showcase {
            avatars: vec![AvatarId(10_000_002), AvatarId(10_000_007)],
            avatar_details: Visibility::Shown,
            name_cards: vec![ItemId(210_001)],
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
    fn a_save_without_the_part_loads_an_empty_hidden_showcase() {
        let loaded = from_bin(ShowcaseCompBin::decode(&[][..]).unwrap());
        assert_eq!(loaded, Showcase::default());
        assert_eq!(loaded.avatar_details, Visibility::Hidden);
    }
}
