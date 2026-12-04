use std::fmt;

/// Errors produced while talking to the operating system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectError {
    /// A Windows API call returned a failure code.
    Api {
        function: &'static str,
        code: u32,
    },
    /// A counter was unavailable for an otherwise healthy subsystem.
    Unavailable(&'static str),
    /// The collector is not implemented on this platform.
    Unsupported(&'static str),
    /// A collection buffer was too small or malformed.
    InvalidData(&'static str),
}

impl CollectError {
    pub fn api(function: &'static str, code: u32) -> Self {
        Self::Api { function, code }
    }
}

impl fmt::Display for CollectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api { function, code } => {
                write!(f, "{function} failed (Windows error {code})")
            }
            Self::Unavailable(what) => write!(f, "{what} is unavailable"),
            Self::Unsupported(what) => write!(f, "{what} is not supported on this platform"),
            Self::InvalidData(what) => write!(f, "invalid data returned for {what}"),
        }
    }
}

impl std::error::Error for CollectError {}

pub type CollectorResult<T> = Result<T, CollectError>;
