use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use open_shen_protobuf::entity_id::NEUTRAL_SHIFT;
use serde::Deserialize;

use crate::CompileError;
use crate::diag::{DiagnosticKind, Diagnostics};

pub(crate) const FORMAT: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(crate) format: u32,
    pub(crate) crate_prefix: String,
    pub(crate) base: BaseSection,
    #[serde(default, rename = "version")]
    pub(crate) versions: Vec<VersionSection>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BaseSection {
    pub(crate) dir: PathBuf,
    #[serde(default)]
    pub(crate) shared: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionSection {
    pub(crate) name: String,
    pub(crate) client: String,
    #[serde(default)]
    pub(crate) first_packets: Vec<String>,
    pub(crate) entity_id_shift: u32,
    pub(crate) entity_index_bits: u32,
    pub(crate) client_entity_mark: u32,
}

/// One `[[code]]` of a version's `client_codes.toml`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClientCode {
    pub(crate) family: String,
    pub(crate) name: String,
    pub(crate) code: u32,
    pub(crate) read: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientCodesFile {
    #[serde(default)]
    code: Vec<ClientCode>,
}

impl VersionSection {
    /// The digits of `v72`, which tag `Raw` payloads decoded under it.
    pub(crate) fn origin(&self) -> u16 {
        self.name[1..].parse().unwrap_or(0)
    }

    pub(crate) fn proto_dir(&self, root: &Path) -> PathBuf {
        root.join(&self.name).join("proto")
    }
}

pub(crate) fn parse_manifest(text: &str, path: &Path) -> Result<Manifest, CompileError> {
    toml::from_str(text).map_err(|source| CompileError::Manifest {
        path: path.to_owned(),
        source,
    })
}

/// Everything checkable without the schema or the file system.
pub(crate) fn validate(manifest: &Manifest, diags: &mut Diagnostics) {
    let mut error =
        |message: String| diags.error(DiagnosticKind::Manifest, "protocol.toml", message);
    if manifest.format != FORMAT {
        error(format!("format {} is not {FORMAT}", manifest.format));
    }
    if !is_snake_identifier(&manifest.crate_prefix) {
        error(format!(
            "crate_prefix `{}` is not a snake case identifier",
            manifest.crate_prefix
        ));
    }
    let mut names = HashSet::new();
    let mut clients = HashSet::new();
    let mut marks = HashSet::new();
    for version in &manifest.versions {
        let name = &version.name;
        let digits = name.strip_prefix('v').unwrap_or("");
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || digits.parse::<u16>().is_err()
        {
            error(format!("version name `{name}` is not `v` plus digits"));
        } else if digits.starts_with('0') {
            // Origin 0 is the server's, and `v072` would share `v72`'s origin.
            error(format!("version name `{name}` starts its digits with 0"));
        }
        if !names.insert(name) {
            error(format!("version `{name}` is listed twice"));
        }
        if !is_major_minor(&version.client) {
            error(format!(
                "{name}: client `{}` is not major.minor",
                version.client
            ));
        }
        if !clients.insert(&version.client) {
            error(format!("{name}: client {} is listed twice", version.client));
        }
        let shift = version.entity_id_shift;
        if !(1..=NEUTRAL_SHIFT).contains(&shift) {
            error(format!(
                "{name}: entity_id_shift {shift} is outside 1..={NEUTRAL_SHIFT}"
            ));
        }
        let bits = version.entity_index_bits;
        if !(1..=shift).contains(&bits) {
            error(format!(
                "{name}: entity_index_bits {bits} is outside 1..=entity_id_shift"
            ));
        }
        let mark = version.client_entity_mark;
        if bits < u32::BITS && mark >> bits != 0 {
            error(format!(
                "{name}: client_entity_mark {mark:#x} is not below 1 << {bits}"
            ));
        }
        if mark != 0 {
            marks.insert(mark);
        }
    }
    if marks.len() > 1 {
        error("every non-zero client_entity_mark must be equal".to_owned());
    }
}

pub(crate) fn check_dirs(manifest: &Manifest, root: &Path, diags: &mut Diagnostics) {
    let mut dirs = vec![root.join(&manifest.base.dir)];
    dirs.extend(
        manifest
            .versions
            .iter()
            .map(|version| version.proto_dir(root)),
    );
    for dir in dirs {
        if !dir.is_dir() {
            let message = format!("{} is not a directory", dir.display());
            diags.error(DiagnosticKind::Manifest, "protocol.toml", message);
        }
    }
}

/// `(ENTITY_MAX_INDEX, ENTITY_CLIENT_MARK)` over every manifest version.
pub(crate) fn entity_limits(versions: &[VersionSection]) -> (u32, u32) {
    let mut max_index = (1u32 << NEUTRAL_SHIFT) - 1;
    let mut mark = 0;
    for version in versions {
        let bits = version.entity_index_bits.min(NEUTRAL_SHIFT);
        max_index = max_index.min((1u32 << bits) - 1);
        if version.client_entity_mark != 0 {
            mark = version.client_entity_mark;
        }
    }
    if mark != 0 {
        let lowest_mark_bit = mark.isolate_lowest_one();
        max_index = max_index.min(lowest_mark_bit - 1);
    }
    (max_index, mark)
}

pub(crate) fn parse_client_codes(
    text: &str,
    path: &Path,
    diags: &mut Diagnostics,
) -> Result<Vec<ClientCode>, CompileError> {
    let file: ClientCodesFile = toml::from_str(text).map_err(|source| CompileError::Manifest {
        path: path.to_owned(),
        source,
    })?;
    let location = path.display().to_string();
    let mut seen: BTreeMap<(&str, u32), &str> = BTreeMap::new();
    for code in &file.code {
        if code.read.as_deref().is_none_or(str::is_empty) {
            let message = format!("{} {} has no `read` note", code.family, code.name);
            diags.error(DiagnosticKind::Manifest, &location, message);
        }
        if let Some(first) = seen.insert((&code.family, code.code), &code.name) {
            let message = format!(
                "{} code {} is given to both {first} and {}",
                code.family, code.code, code.name
            );
            diags.error(DiagnosticKind::Manifest, &location, message);
        }
    }
    Ok(file.code)
}

fn is_snake_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_major_minor(text: &str) -> bool {
    let Some((major, minor)) = text.split_once('.') else {
        return false;
    };
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    is_number(major) && is_number(minor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Scope;

    const V72: &str = r#"
        [[version]]
        name = "v72"
        client = "7.2"
        first_packets = ["GetPlayerTokenReq"]
        entity_id_shift = 27
        entity_index_bits = 27
        client_entity_mark = 0
    "#;

    fn manifest(versions: &str) -> String {
        format!(
            "format = 1\ncrate_prefix = \"open_shen_proto\"\n[base]\ndir = \"base/proto\"\n{versions}"
        )
    }

    fn version(name: &str, client: &str, shift: u32, bits: u32, mark: u32) -> String {
        format!(
            "[[version]]\nname = \"{name}\"\nclient = \"{client}\"\nentity_id_shift = {shift}\n\
             entity_index_bits = {bits}\nclient_entity_mark = {mark}\n"
        )
    }

    fn errors(text: &str) -> Vec<String> {
        let parsed = parse_manifest(text, Path::new("protocol.toml")).expect("parses");
        let mut diags = Diagnostics::new(Scope::Base);
        validate(&parsed, &mut diags);
        diags
            .list
            .into_iter()
            .inspect(|d| assert_eq!(d.kind, DiagnosticKind::Manifest))
            .map(|d| d.message)
            .collect()
    }

    #[test]
    fn a_valid_manifest_has_no_errors() {
        assert_eq!(errors(&manifest(V72)), Vec::<String>::new());
        let parsed = parse_manifest(&manifest(V72), Path::new("p")).unwrap();
        assert_eq!(parsed.versions[0].origin(), 72);
        assert_eq!(parsed.versions[0].first_packets, ["GetPlayerTokenReq"]);
    }

    #[test]
    fn manifest_rejects_duplicate_version_names() {
        let text = manifest(&format!(
            "{}{}",
            version("v72", "7.2", 27, 27, 0),
            version("v72", "7.1", 27, 27, 0)
        ));
        assert_eq!(errors(&text).len(), 1);
        let text = manifest(&version("72", "7.2", 27, 27, 0));
        assert_eq!(errors(&text).len(), 1);
        let text = manifest(&format!(
            "{}{}",
            version("v72", "7.2", 27, 27, 0),
            version("v71", "7.2", 27, 27, 0)
        ));
        assert_eq!(errors(&text).len(), 1);
    }

    #[test]
    fn version_names_that_give_the_server_origin_or_repeat_one_are_rejected() {
        let text = manifest(&version("v0", "7.2", 27, 27, 0));
        assert_eq!(errors(&text).len(), 1);
        let text = manifest(&format!(
            "{}{}",
            version("v72", "7.2", 27, 27, 0),
            version("v072", "7.1", 27, 27, 0)
        ));
        assert_eq!(errors(&text).len(), 1);
    }

    #[test]
    fn entity_id_shift_above_the_neutral_shift_is_a_manifest_error() {
        assert_eq!(errors(&manifest(&version("v1", "1.0", 28, 27, 0))).len(), 1);
        assert_eq!(errors(&manifest(&version("v1", "1.0", 0, 0, 0))).len(), 2);
    }

    #[test]
    fn version_without_an_entity_layout_key_is_a_manifest_error() {
        let text = manifest(&V72.replace("entity_index_bits = 27", ""));
        let result = parse_manifest(&text, Path::new("protocol.toml"));
        assert!(matches!(result, Err(CompileError::Manifest { .. })));
    }

    #[test]
    fn index_bits_wider_than_the_shift_are_a_manifest_error() {
        assert_eq!(errors(&manifest(&version("v1", "1.0", 21, 22, 0))).len(), 1);
        assert_eq!(
            errors(&manifest(&version("v1", "1.0", 21, 21, 1 << 21))).len(),
            1
        );
    }

    #[test]
    fn two_different_non_zero_client_marks_are_a_manifest_error() {
        let text = manifest(&format!(
            "{}{}{}",
            version("v1", "1.0", 21, 21, 1 << 20),
            version("v2", "2.0", 27, 27, 1 << 19),
            version("v3", "3.0", 27, 27, 0)
        ));
        assert_eq!(errors(&text).len(), 1);
    }

    #[test]
    fn entity_max_index_is_the_smallest_index_range_in_the_manifest() {
        let parsed = parse_manifest(
            &manifest(&format!(
                "{}{}",
                version("v1", "1.0", 27, 27, 0),
                version("v2", "2.0", 21, 21, 0)
            )),
            Path::new("p"),
        )
        .unwrap();
        assert_eq!(entity_limits(&parsed.versions), ((1 << 21) - 1, 0));
        assert_eq!(entity_limits(&[]), ((1 << NEUTRAL_SHIFT) - 1, 0));
    }

    #[test]
    fn entity_max_index_stays_below_the_client_mark() {
        let parsed = parse_manifest(
            &manifest(&format!(
                "{}{}",
                version("v1", "1.0", 27, 27, 0b1100 << 16),
                version("v2", "2.0", 21, 21, 0)
            )),
            Path::new("p"),
        )
        .unwrap();
        assert_eq!(
            entity_limits(&parsed.versions),
            ((1 << 18) - 1, 0b1100 << 16)
        );
    }

    fn code_errors(text: &str) -> usize {
        let mut diags = Diagnostics::new(Scope::Base);
        parse_client_codes(text, Path::new("v72/client_codes.toml"), &mut diags).unwrap();
        assert!(
            diags
                .list
                .iter()
                .all(|d| d.kind == DiagnosticKind::Manifest)
        );
        diags.list.len()
    }

    #[test]
    fn client_code_without_a_read_note_is_a_manifest_error() {
        let ok = "[[code]]\nfamily = \"gacha_type\"\nname = \"A\"\ncode = 1\nread = \"static\"\n";
        assert_eq!(code_errors(ok), 0);
        assert_eq!(
            code_errors("[[code]]\nfamily = \"gacha_type\"\nname = \"A\"\ncode = 1\n"),
            1
        );
    }

    #[test]
    fn client_code_repeated_in_its_family_is_a_manifest_error() {
        let entry = |family: &str, name: &str, code: u32| {
            format!(
                "[[code]]\nfamily = \"{family}\"\nname = \"{name}\"\ncode = {code}\nread = \"r\"\n"
            )
        };
        let same_family = entry("gacha_type", "A", 1) + &entry("gacha_type", "B", 1);
        assert_eq!(code_errors(&same_family), 1);
        let other_family = entry("gacha_type", "A", 1) + &entry("activity_type", "B", 1);
        assert_eq!(code_errors(&other_family), 0);
    }
}
