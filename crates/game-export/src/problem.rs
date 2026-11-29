//! What the export finds wrong (ISKRA-RUNTIME §3.3), each naming where, to go there.

use iskra_model::ShotId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Exported all the same, near or with something left out.
    Warning,
    /// Stops the export.
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub shot: ShotId,
    /// The node it is of, by its id, if it is of one.
    pub node: Option<u64>,
    pub frame: Option<u32>,
    pub message: String,
}

impl Problem {
    pub fn error(shot: ShotId, node: Option<u64>, message: impl Into<String>) -> Self {
        Problem { severity: Severity::Error, shot, node, frame: None, message: message.into() }
    }

    pub fn warning(shot: ShotId, node: Option<u64>, message: impl Into<String>) -> Self {
        Problem { severity: Severity::Warning, shot, node, frame: None, message: message.into() }
    }

    pub fn on(self, frame: u32) -> Self {
        Problem { frame: Some(frame), ..self }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}
