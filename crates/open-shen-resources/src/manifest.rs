use serde::Deserialize;

use crate::error::PackError;

/// Pack format major this reader understands; bump together with the pack format spec.
pub const PACK_FORMAT: u32 = 2;

pub(crate) const MANIFEST_PATH: &str = "pack.toml";

#[derive(Clone, Debug, Deserialize)]
pub struct PackManifest {
    pub format: u32,
    pub format_minor: u32,
    pub client_version: String,
    pub built_at: String,
    pub builder: String,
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
            return Err(PackError::Format {
                found,
                expected: PACK_FORMAT,
            });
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

/// `toml`'s `Display` adds a multi-line source excerpt; this keeps only the position.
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

    const FIXTURE: &str = include_str!("../tests/fixtures/pack-minimal/pack.toml");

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
}
