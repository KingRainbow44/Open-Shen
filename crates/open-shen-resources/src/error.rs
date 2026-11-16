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
}

/// Every error from every area of one load; never built empty, `Display` reads the first.
#[derive(Debug, thiserror::Error)]
#[error("{} resource errors; first: {}", .0.len(), .0[0])]
pub struct LoadError(pub Vec<PackError>);
