use std::fmt;

/// Why a text has no laid-out version: the reason, and the line it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reason: String,
    /// Counted from 1.
    pub line: usize,
}

impl Refusal {
    pub fn new(reason: impl Into<String>, line: usize) -> Self {
        Refusal {
            reason: reason.into(),
            line,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for Refusal {}
