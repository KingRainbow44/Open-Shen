/// Which root a tag is saved under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PersistScope {
    Player,     // every player, owner or guest
    WorldOwner, // decoded only while the player owns the world it is in
    Group,
    Home,
}

/// 015's `<crate>/<component>`: lowercase ASCII words joined by `-` on each side of one `/`.
pub fn check_tag(tag: &str) -> bool {
    tag.split_once('/')
        .is_some_and(|(krate, component)| is_words(krate) && is_words(component))
}

fn is_words(part: &str) -> bool {
    part.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}
