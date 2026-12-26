use std::fmt;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    Query,
    Validation,
    Unique,
    RecordNotFound,
    CollectionNotFound,
    CollectionExists,
    TooLarge,
    Timeout,
    Locked,
    /// A previous disk failure stopped writes. Reads still work.
    WritesStopped,
    Corrupt,
    Io,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "BAD_REQUEST",
            ErrorCode::Query => "QUERY_ERROR",
            ErrorCode::Validation => "VALIDATION_ERROR",
            ErrorCode::Unique => "UNIQUE_VIOLATION",
            ErrorCode::RecordNotFound => "RECORD_NOT_FOUND",
            ErrorCode::CollectionNotFound => "COLLECTION_NOT_FOUND",
            ErrorCode::CollectionExists => "COLLECTION_EXISTS",
            ErrorCode::TooLarge => "TOO_LARGE",
            ErrorCode::Timeout => "TIMEOUT",
            ErrorCode::Locked => "DATABASE_LOCKED",
            ErrorCode::WritesStopped => "WRITES_STOPPED",
            ErrorCode::Corrupt => "CORRUPT",
            ErrorCode::Io => "IO_ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    pub hint: Option<String>,
    /// Character offset and length inside the query text, for query errors.
    pub span: Option<(usize, usize)>,
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Error {
            code,
            message: message.into(),
            hint: None,
            span: None,
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub(crate) fn corrupt(message: impl Into<String>) -> Self {
        Error::new(ErrorCode::Corrupt, message)
    }
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Error::new(ErrorCode::Validation, message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " ({h})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::new(ErrorCode::Io, format!("Disk error: {e}"))
    }
}
