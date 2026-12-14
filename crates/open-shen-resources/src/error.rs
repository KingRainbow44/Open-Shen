use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("resource pack not found at {0} (resources.path)")]
    Missing(PathBuf),
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("{path}: {message}")]
    Manifest { path: String, message: String },
    #[error("pack.toml: client_version \"{0}\" has no known protocol codec")]
    UnknownClientVersion(String),
    #[error("pack format {found}, this server reads format {expected}")]
    Format { found: u32, expected: u32 },
    #[error("{path}:{line}:{column}: {message}")]
    Json {
        path: String,
        line: usize,
        column: usize,
        message: String,
    },
    #[error("{path}: row {row}: duplicate key {key}")]
    DuplicateKey {
        path: String,
        row: usize,
        key: String,
    },
    #[error("{path}: row {row}: {message}")]
    Invalid {
        path: String,
        row: usize,
        message: String,
    },
    #[error("{path}: {message}")]
    Zip { path: String, message: String },
    #[error("{path}: {key}: {message}")]
    Entry {
        path: String,
        key: String,
        message: String,
    },
}

/// Every error from every area of one load.
///
/// Meant to be built non-empty.
#[derive(Debug, thiserror::Error)]
pub struct LoadError(pub Vec<PackError>);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} resource errors", self.0.len())?;
        match self.0.first() {
            Some(first) => write!(f, "; first: {first}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_error_names_the_count_and_the_first_error() {
        let error = LoadError(vec![
            PackError::Missing(PathBuf::from("a")),
            PackError::Missing(PathBuf::from("b")),
        ]);

        assert_eq!(
            error.to_string(),
            "2 resource errors; first: resource pack not found at a (resources.path)"
        );
    }

    #[test]
    fn an_empty_load_error_displays_without_panicking() {
        assert_eq!(LoadError(Vec::new()).to_string(), "0 resource errors");
    }
}
