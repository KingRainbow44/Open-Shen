use serde::Deserialize;

use crate::error::PackError;

/// Pack format major this reader understands.
///
/// Bump together with the pack format spec.
pub const PACK_FORMAT: u32 = 2;

pub(crate) const MANIFEST_PATH: &str = "pack.toml";

/// Keep in sync with the `[[version]]` entries of `open-shen-proto/protocol.toml`.
const CLIENT_CODECS: [ClientCodec; 2] = [
    ClientCodec { client: "7.2", name: "v72" },
    ClientCodec { client: "7.3", name: "v73" },
];

#[derive(Clone, Debug, Deserialize)]
pub struct PackManifest {
    pub format: u32,
    pub format_minor: u32,
    pub client_version: String,
    pub built_at: String,
    pub builder: String,
}

/// A client's `major.minor` and the name of its protocol codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientCodec {
    pub client: &'static str,
    pub name: &'static str,
}

impl ClientCodec {
    /// Finds the codec of a pack's `client_version`, `7.2.0` -> `v72`.
    pub fn of(client_version: &str) -> Result<Self, PackError> {
        let matches_version = |codec: &ClientCodec| {
            let rest = client_version.strip_prefix(codec.client);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };

        CLIENT_CODECS
            .into_iter()
            .find(matches_version)
            .ok_or_else(|| PackError::UnknownClientVersion(client_version.to_owned()))
    }
}

#[derive(Deserialize)]
struct ManifestFile<T> {
    pack: T,
}

#[derive(Deserialize)]
struct FormatOnly {
    format: u32,
}

impl PackManifest {
    pub(crate) fn parse(text: &str) -> Result<Self, PackError> {
        // Format first: a future major may drop fields, and "missing field" hides the real cause.
        let found = parse_toml::<FormatOnly>(text)?.format;
        if found != PACK_FORMAT {
            return Err(PackError::Format { found, expected: PACK_FORMAT });
        }

        parse_toml(text)
    }
}

fn parse_toml<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, PackError> {
    let file: ManifestFile<T> = toml::from_str(text).map_err(|error| PackError::Manifest {
        path: MANIFEST_PATH.to_owned(),
        message: toml_message(text, &error),
    })?;
    Ok(file.pack)
}

/// `toml`'s `Display` adds a multi-line source excerpt.
///
/// This keeps only the position.
fn toml_message(text: &str, error: &toml::de::Error) -> String {
    let Some(span) = error.span() else {
        return error.message().to_owned();
    };

    let before = &text[..span.start];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;

    format!("line {line} column {column}: {}", error.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/pack-minimal/pack.toml");

    #[test]
    fn a_manifest_with_another_format_major_is_rejected() {
        for found in [1, 3] {
            let manifest = FIXTURE
                .replace("format = 2", &format!("format = {found}"))
                .replace("builder = \"open-shen-pack 0.1.0\"\n", "");

            let error = PackManifest::parse(&manifest).unwrap_err();

            assert!(
                matches!(
                    error,
                    PackError::Format { found: f, expected: PACK_FORMAT } if f == found
                ),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_manifest_error_reports_the_line_and_column() {
        let manifest = FIXTURE.replace("format_minor = 0", "format_minor = \"zero\"");

        let error = PackManifest::parse(&manifest).unwrap_err();

        assert_eq!(
            error.to_string(),
            "pack.toml: line 3 column 16: invalid type: string \"zero\", expected u32"
        );
    }

    #[test]
    fn a_manifest_with_a_newer_format_minor_is_accepted() {
        let manifest = FIXTURE.replace("format_minor = 0", "format_minor = 7\nadded_later = true");

        let manifest = PackManifest::parse(&manifest).unwrap();

        assert_eq!(manifest.format, PACK_FORMAT);
        assert_eq!(manifest.format_minor, 7);
        assert_eq!(manifest.client_version, "7.2.0");
    }

    #[test]
    fn a_client_version_maps_to_its_protocol_codec() {
        assert_eq!(ClientCodec::of("7.2.0").unwrap().name, "v72");
        assert_eq!(ClientCodec::of("7.2.0").unwrap().client, "7.2");
        assert_eq!(ClientCodec::of("7.3.0").unwrap().name, "v73");
        assert_eq!(ClientCodec::of("7.3.1").unwrap().name, "v73");
    }

    #[test]
    fn an_unknown_client_version_names_itself_in_the_error() {
        for unknown in ["7.20.0", "6.5.0", "9.9.0", "", "v72"] {
            let error = ClientCodec::of(unknown).unwrap_err();

            assert_eq!(
                error.to_string(),
                format!("pack.toml: client_version \"{unknown}\" has no known protocol codec")
            );
        }
    }
}
