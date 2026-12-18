use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// The bytes end before a field that must be there.
    #[error("file ends early: {what} needs {need} bytes at offset {at}, {have} left")]
    Truncated {
        what: &'static str,
        at: usize,
        need: usize,
        have: usize,
    },
    /// The bytes are not the format they claim to be.
    #[error("not a valid {format}: {reason}")]
    Invalid { format: Format, reason: String },
    /// A valid file this crate does not read.
    #[error("unsupported {format}: {reason}")]
    Unsupported { format: Format, reason: String },
    /// A compressed block that does not inflate to its stated size.
    #[error("block {block} does not decompress: {reason}")]
    Decompress { block: usize, reason: String },
    /// A read or patch outside the bundle's data.
    #[error("range {start}..{end} is outside the bundle's {len} bytes of data")]
    OutOfRange { start: u64, end: u64, len: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bundle,
    SerializedFile,
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Format::Bundle => "UnityFS bundle",
            Format::SerializedFile => "serialized file",
        })
    }
}

pub(crate) fn invalid(format: Format, reason: impl Into<String>) -> Error {
    Error::Invalid {
        format,
        reason: reason.into(),
    }
}

pub(crate) fn unsupported(format: Format, reason: impl Into<String>) -> Error {
    Error::Unsupported {
        format,
        reason: reason.into(),
    }
}
