use std::fmt;

/// Error category, useful for bindings that need a stable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The source contains no diagram.
    Empty,
    /// The header keyword is not a known Mermaid diagram type.
    UnknownDiagram,
    /// A known diagram type unavailable in the renderer.
    UnsupportedDiagram,
    /// Syntax error in a supported diagram.
    Syntax,
    /// The diagram exceeds [`RenderOptions::max_text_size`] or
    /// [`RenderOptions::max_edges`](crate::RenderOptions::max_edges).
    ///
    /// [`RenderOptions::max_text_size`]: crate::RenderOptions::max_text_size
    LimitExceeded,
}

/// Parse error with a position (line and column start at 1, 0 means unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    line: usize,
    column: usize,
    message: String,
}

impl Error {
    pub(crate) fn new(
        kind: ErrorKind,
        line: usize,
        column: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            line,
            column,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn line(&self) -> usize {
        self.line
    }

    pub fn column(&self) -> usize {
        self.column
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(
                f,
                "line {}, column {}: {}",
                self.line, self.column, self.message
            )
        } else {
            f.write_str(&self.message)
        }
    }
}

impl std::error::Error for Error {}
