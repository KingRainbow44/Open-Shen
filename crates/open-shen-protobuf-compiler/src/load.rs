use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use protox::Compiler;
use protox::file::{File, FileResolver, GoogleFileResolver};
use protox::prost_reflect::DescriptorPool;

use crate::CompileError;
use crate::diag::{DiagnosticKind, Diagnostics};

pub(crate) const OPTIONS_IMPORT: &str = "open_shen/options.proto";
pub(crate) const COMMON_IMPORT: &str = "open_shen/common.proto";
const OPTIONS_SOURCE: &str = include_str!("options.proto");

#[derive(Clone, Debug)]
pub(crate) struct SourceFile {
    /// Import name, `cmd_scene.proto`.
    pub(crate) name: String,
    pub(crate) text: String,
}

impl SourceFile {
    #[cfg(test)]
    pub(crate) fn new(name: &str, text: &str) -> Self {
        Self {
            name: name.to_owned(),
            text: text.to_owned(),
        }
    }
}

/// Every `*.proto` directly under `dir`, sorted by name, and the paths read.
pub(crate) fn read_proto_dir(dir: &Path) -> Result<(Vec<SourceFile>, Vec<PathBuf>), CompileError> {
    let io = |source| CompileError::Io {
        path: dir.to_owned(),
        source,
    };
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|ext| ext == "proto") && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    let mut files = Vec::with_capacity(paths.len());
    for path in &paths {
        let text = fs::read_to_string(path).map_err(|source| CompileError::Io {
            path: path.clone(),
            source,
        })?;
        let name = path
            .file_name()
            .expect("read_dir entries have names")
            .to_string_lossy()
            .into_owned();
        files.push(SourceFile { name, text });
    }
    Ok((files, paths))
}

struct MemoryResolver {
    files: HashMap<String, String>,
    google: GoogleFileResolver,
}

impl FileResolver for MemoryResolver {
    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        match self.files.get(name) {
            Some(text) => File::from_source(name, text),
            None => self.google.open_file(name),
        }
    }
}

/// Compiles `open` with `available` importable beside it; None once a Parse error is reported.
pub(crate) fn compile(
    open: &[SourceFile],
    available: &[SourceFile],
    diags: &mut Diagnostics,
) -> Option<DescriptorPool> {
    let mut files: HashMap<String, String> = HashMap::new();
    files.insert(OPTIONS_IMPORT.to_owned(), OPTIONS_SOURCE.to_owned());
    for file in available.iter().chain(open) {
        files.insert(file.name.clone(), file.text.clone());
    }
    let mut compiler = Compiler::with_file_resolver(MemoryResolver {
        files,
        google: GoogleFileResolver::new(),
    });
    for file in open {
        if let Err(error) = compiler.open_file(&file.name) {
            let location = error.file().unwrap_or(&file.name).to_owned();
            diags.error(DiagnosticKind::Parse, &location, error.to_string());
            return None;
        }
    }
    if let Err(error) = compiler.open_file(OPTIONS_IMPORT) {
        diags.error(DiagnosticKind::Parse, OPTIONS_IMPORT, error.to_string());
        return None;
    }
    Some(compiler.descriptor_pool())
}

/// The import names of one file, read without resolving them.
fn imports_of(file: &SourceFile, diags: &mut Diagnostics) -> Option<Vec<String>> {
    match File::from_source(&file.name, &file.text) {
        Ok(parsed) => Some(parsed.file_descriptor_proto().dependency.clone()),
        Err(error) => {
            diags.error(DiagnosticKind::Parse, &file.name, error.to_string());
            None
        }
    }
}

/// A version file may import the options, other version files and shared base files only.
pub(crate) fn check_version_imports(
    version_files: &[SourceFile],
    base_files: &[SourceFile],
    shared: &[String],
    diags: &mut Diagnostics,
) -> bool {
    let own: Vec<&str> = version_files
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    let base: Vec<&str> = base_files.iter().map(|file| file.name.as_str()).collect();
    let mut ok = true;
    for file in version_files {
        let Some(imports) = imports_of(file, diags) else {
            ok = false;
            continue;
        };
        for import in imports {
            let allowed = import == OPTIONS_IMPORT
                || own.contains(&import.as_str())
                || shared.contains(&import);
            if !allowed && base.contains(&import.as_str()) {
                let text = format!("imports base file {import}, which is not shared");
                diags.error(DiagnosticKind::ImportOutsideVersion, &file.name, text);
                ok = false;
            }
        }
    }
    ok
}

/// An internal file may import the options, its own directory and the common package only.
pub(crate) fn check_internal_imports(
    files: &[SourceFile],
    has_common: bool,
    diags: &mut Diagnostics,
) -> bool {
    let own: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    let mut ok = true;
    for file in files {
        let Some(imports) = imports_of(file, diags) else {
            ok = false;
            continue;
        };
        for import in imports {
            let allowed = import == OPTIONS_IMPORT
                || own.contains(&import.as_str())
                || (has_common && import == COMMON_IMPORT);
            if !allowed {
                let text =
                    format!("imports {import}, which is outside this crate's proto directory");
                diags.error(DiagnosticKind::ImportOutsideCrate, &file.name, text);
                ok = false;
            }
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Scope;
    use crate::test_support::{HEADER, VERSION_HEADER, files, kinds};

    #[test]
    fn version_file_importing_a_non_shared_base_file_is_an_error() {
        let base = files(&[
            ("cmd.proto", &format!("{HEADER}message A {{}}")),
            ("define.proto", &format!("{HEADER}message V {{}}")),
        ]);
        let shared = vec!["define.proto".to_owned()];
        let mut diags = Diagnostics::new(Scope::Version("v99".to_owned()));
        let version = files(&[(
            "other.proto",
            &format!("{VERSION_HEADER}import \"cmd.proto\";\nmessage B {{}}"),
        )]);
        assert!(!check_version_imports(&version, &base, &shared, &mut diags));
        assert_eq!(kinds(&diags), [DiagnosticKind::ImportOutsideVersion]);

        let mut diags = Diagnostics::new(Scope::Version("v99".to_owned()));
        let version = files(&[
            (
                "cmd.proto",
                &format!("{VERSION_HEADER}import \"define.proto\";\nimport \"b.proto\";"),
            ),
            ("b.proto", VERSION_HEADER),
        ]);
        assert!(check_version_imports(&version, &base, &shared, &mut diags));
        assert_eq!(kinds(&diags), []);
    }

    #[test]
    fn internal_file_importing_outside_its_crate_is_an_error() {
        let header = "syntax = \"proto3\";\npackage open_shen.transport;\n";
        let own = format!("{header}import \"open_shen/options.proto\";\nimport \"b.proto\";");
        let ok = files(&[("a.proto", &own), ("b.proto", header)]);
        let mut diags = Diagnostics::new(Scope::Internal);
        assert!(check_internal_imports(&ok, false, &mut diags));
        let common = files(&[("a.proto", &format!("{header}import \"{COMMON_IMPORT}\";"))]);
        assert!(check_internal_imports(&common, true, &mut diags));
        assert!(!check_internal_imports(&common, false, &mut diags));
        let google = files(&[(
            "a.proto",
            &format!("{header}import \"google/protobuf/any.proto\";"),
        )]);
        assert!(!check_internal_imports(&google, true, &mut diags));
        assert_eq!(kinds(&diags), [DiagnosticKind::ImportOutsideCrate; 2]);
    }
}
