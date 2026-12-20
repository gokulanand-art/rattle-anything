//! The words for how far a unit is, and for what one step found.

use serde::{Deserialize, Serialize};

/// What a step or a gate came to, in the words that the native core uses too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    #[default]
    NotStarted,
    Passed,
    Failed,
    /// Something that was needed could not run, so there is nothing to say.
    Blocked,
}

impl Status {
    pub const ALL: [Status; 4] = [
        Status::NotStarted,
        Status::Passed,
        Status::Failed,
        Status::Blocked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::NotStarted => "NOT_STARTED",
            Status::Passed => "PASSED",
            Status::Failed => "FAILED",
            Status::Blocked => "BLOCKED",
        }
    }
}

/// The outcome of one external step (compile or proof), with the evidence
/// kept separate: a step that never ran is `Blocked`, not passed.
#[derive(Clone, Debug, Serialize)]
pub struct StepOutcome {
    pub status: Status,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

impl StepOutcome {
    pub(crate) fn blocked(detail: String, missing: Vec<String>) -> Self {
        StepOutcome {
            status: Status::Blocked,
            detail,
            missing,
        }
    }
    pub(crate) fn failed(detail: String) -> Self {
        StepOutcome {
            status: Status::Failed,
            detail,
            missing: Vec::new(),
        }
    }
    pub(crate) fn passed(detail: String) -> Self {
        StepOutcome {
            status: Status::Passed,
            detail,
            missing: Vec::new(),
        }
    }
    pub fn passed_evidence(&self) -> Option<bool> {
        match self.status {
            Status::Passed => Some(true),
            Status::Failed => Some(false),
            _ => None,
        }
    }
}

/// The last `max` characters of a program's output, where its error is.
pub(crate) fn tail(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let skip = text.chars().count() - max;
    text.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One table for the native core, which `bazel test` checks in native/, and for this copy.
    #[test]
    fn the_words_are_the_native_cores() {
        let table = include_str!("../native/decision-vectors.tsv");
        let rows: Vec<Vec<&str>> = table
            .lines()
            .filter(|l| l.starts_with("status\t"))
            .map(|l| l.split('\t').collect())
            .collect();
        assert_eq!(rows.len(), Status::ALL.len());
        for (row, status) in rows.iter().zip(Status::ALL) {
            assert_eq!(row[1], format!("{status:?}"));
            assert_eq!(row[2], status.as_str());
            assert_eq!(serde_json::to_value(status).unwrap(), row[2]);
        }
    }
}
