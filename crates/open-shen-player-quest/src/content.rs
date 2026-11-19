//! Finish and fail content handlers, keyed by `QuestContentType`.

use open_shen_resources::QuestContentType;

use crate::handler::{Handlers, Needs, Provenance};

pub struct ContentHandler {
    pub kind: QuestContentType,
    pub needs: Needs,
    pub provenance: Provenance,
}

pub(crate) static CONTENTS: &[ContentHandler] = &[];

pub fn content_handler(kind: QuestContentType) -> Option<&'static ContentHandler> {
    Handlers::BUILT.content(kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handler::is_sorted_without_repeats;

    #[test]
    fn the_content_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(CONTENTS, |handler| handler.kind));
    }
}
