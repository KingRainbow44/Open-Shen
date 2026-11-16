use crate::vm::ChunkKey;

#[derive(Debug, thiserror::Error)]
pub enum LuaError {
    #[error("{path}: script not found")]
    NotFound { path: String },
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path}: syntax: {message}")]
    Syntax { path: String, message: String },
    #[error("{path}: {message}")]
    Runtime { path: String, message: String },
    #[error("{path}: {field}: {message}")]
    Extract {
        path: String,
        field: String,
        message: String,
    },
    #[error("{key:?}: function {function} is not defined")]
    MissingFunction { key: ChunkKey, function: String },
    #[error("{key:?}: {function}: {message}")]
    Call {
        key: ChunkKey,
        function: String,
        message: String,
    },
    #[error("{key:?}: {function}: instruction budget of {budget} exhausted")]
    Budget {
        key: ChunkKey,
        function: String,
        budget: u64,
    },
    #[error("Lua memory limit of {limit} bytes reached")]
    Memory { limit: usize },
    #[error("{0:?} is not loaded in this VM")]
    NotLoaded(ChunkKey),
}

/// Raised by the instruction hook and found again in the error chain on the way out.
#[derive(Debug, thiserror::Error)]
#[error("instruction budget exhausted")]
pub(crate) struct BudgetExhausted;

pub(crate) enum Failure {
    Budget,
    Memory,
    Syntax(String),
    Other(String),
}

/// Walks through callback wrappers, since a `require` turns every inner error into one.
pub(crate) fn classify(error: &mlua::Error) -> Failure {
    if error.downcast_ref::<BudgetExhausted>().is_some() {
        return Failure::Budget;
    }
    let mut current = error;
    loop {
        match current {
            mlua::Error::MemoryError(_) => return Failure::Memory,
            mlua::Error::SyntaxError { message, .. } => return Failure::Syntax(message.clone()),
            mlua::Error::CallbackError { cause, .. }
            | mlua::Error::WithContext { cause, .. }
            | mlua::Error::BadArgument { cause, .. } => current = cause,
            _ => return Failure::Other(flatten(&error.to_string())),
        }
    }
}

/// One log line: the cause chain and the Lua traceback joined with `; `.
fn flatten(message: &str) -> String {
    let lines: Vec<&str> = message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("; ")
}
