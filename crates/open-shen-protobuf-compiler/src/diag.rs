use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub kind: DiagnosticKind,
    pub scope: Scope,
    /// `file.proto`, or `Message.field` for a schema rule.
    pub location: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Base,
    Version(String),
    Internal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiagnosticKind {
    Parse,
    Manifest,
    ImportOutsideVersion,
    ImportOutsideCrate,
    NameCollision,
    SharedRedefined,
    FieldShapeMismatch,
    ReferencedMessageMissing,
    DuplicateWireNumber,
    CmdIdOnNonCommand,
    DuplicateCmdId,
    DuplicateCommandId,
    CommandIdRange,
    MaskGrammar,
    MaskOnUnsupported,
    MaskOutsideVersion,
    EntityIdOnUnsupported,
    PayloadInvalid,
    OptionOutsideRole,
    FieldMissing,
    CommandMissing,
    VersionOnlyCommand,
    PayloadTypeMissing,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = match &self.scope {
            Scope::Base => "base",
            Scope::Version(name) => name,
            Scope::Internal => "internal",
        };
        write!(
            f,
            "{scope}: {}: {:?}: {}",
            self.location, self.kind, self.message
        )
    }
}

/// Collects one build's diagnostics under one scope.
pub(crate) struct Diagnostics {
    pub(crate) scope: Scope,
    pub(crate) list: Vec<Diagnostic>,
}

impl Diagnostics {
    pub(crate) fn new(scope: Scope) -> Self {
        Self {
            scope,
            list: Vec::new(),
        }
    }

    pub(crate) fn error(&mut self, kind: DiagnosticKind, location: &str, message: String) {
        self.push(Severity::Error, kind, location, message);
    }

    pub(crate) fn warn(&mut self, kind: DiagnosticKind, location: &str, message: String) {
        self.push(Severity::Warning, kind, location, message);
    }

    pub(crate) fn has_errors(&self) -> bool {
        self.list
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }

    fn push(&mut self, severity: Severity, kind: DiagnosticKind, location: &str, message: String) {
        self.list.push(Diagnostic {
            severity,
            kind,
            scope: self.scope.clone(),
            location: location.to_owned(),
            message,
        });
    }
}
