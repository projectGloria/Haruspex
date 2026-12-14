use thiserror::Error;

#[derive(Debug, Error)]
pub enum PeError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid or unsupported file format: {0}")]
    InvalidFormat(String),

    #[error("Truncated or out-of-bounds read at offset 0x{offset:X} (needed {needed} bytes, available {available})")]
    OutOfBounds {
        offset: usize,
        needed: usize,
        available: usize,
    },

    #[error("Malformed PE resource directory: {0}")]
    MalformedResourceTree(String),

    #[error("Resource not found: {0}")]
    ResourceNotFound(String),

    #[error("Codec error: {0}")]
    Codec(String),

    #[error("PE rebuild error: {0}")]
    Rebuild(String),
}

pub type Result<T> = std::result::Result<T, PeError>;
