use serde::Deserialize;

pub(crate) const MATCH_NAME_OVERLAY: &str = "Server/Gcg/MatchName.json";

/// Official 3.4 `GCGMatchNameExcelConfig`, one name a card game AI seat may carry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgMatchNameRow {
    #[serde(default)]
    pub is_internal_server: bool,
    pub name: String,
}
