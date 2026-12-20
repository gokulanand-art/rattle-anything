//! What a command found, in one form for people and for agents, and why one stopped.

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::status::Status;

/// How a command ended. Only `Success` says that all of what was asked for was done and held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    Success,
    /// It ran, and did not hold; or the request was wrong.
    Failed,
    /// It could not run, because something is missing. Nothing is claimed.
    Blocked,
    /// This project cannot do it for this input.
    Unsupported,
    /// Some of it was done. The answer names the rest.
    Partial,
}

impl Verdict {
    pub const ALL: [Verdict; 5] = [
        Verdict::Success,
        Verdict::Failed,
        Verdict::Blocked,
        Verdict::Unsupported,
        Verdict::Partial,
    ];

    /// Whether a caller that reads only one bit may go on.
    pub fn good(self) -> bool {
        matches!(self, Verdict::Success | Verdict::Partial)
    }
}

impl From<Status> for Verdict {
    fn from(status: Status) -> Verdict {
        match status {
            Status::Passed => Verdict::Success,
            Status::Failed => Verdict::Failed,
            Status::Blocked => Verdict::Blocked,
            Status::NotStarted => Verdict::Partial,
        }
    }
}

/// What one command established itself. `None` says that it did not look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Evidence {
    pub compiled: Option<bool>,
    /// The port was compared with the original on inputs. This is no proof.
    pub tested: Option<bool>,
    /// The contracts were proved by Rattle and AnTT. This is no test.
    pub proved: Option<bool>,
    /// The native core's word that all three hold for one executable.
    pub complete_verified: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Artifact {
    pub path: PathBuf,
    pub role: &'static str,
}

/// Something to do next.
#[derive(Clone, Debug)]
pub enum Next {
    /// A command, by its name on the command line.
    Run {
        command: &'static str,
        arguments: Value,
        why: String,
    },
    /// A file that a person or an agent has to write.
    Edit { path: PathBuf, why: String },
}

/// Why a command stopped, given where that was found out.
#[derive(Debug)]
pub struct Stop {
    pub verdict: Verdict,
    /// Stable, for programs.
    pub code: &'static str,
    message: String,
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Stop {}

pub fn stop(verdict: Verdict, code: &'static str, message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Stop {
        verdict,
        code,
        message: message.into(),
    })
}

/// The verdict and the code of an error. One that nobody named is a plain failure.
pub fn class(error: &anyhow::Error) -> (Verdict, &'static str) {
    error
        .downcast_ref::<Stop>()
        .map_or((Verdict::Failed, "failed"), |s| (s.verdict, s.code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_keeps_its_class_under_more_context() {
        let error = stop(Verdict::Blocked, "missing_program", "no python3").context("reading a.py");
        assert_eq!(class(&error), (Verdict::Blocked, "missing_program"));
        assert_eq!(format!("{error:#}"), "reading a.py: no python3");
        let plain = anyhow::anyhow!("a missing_program, blocked");
        assert_eq!(class(&plain), (Verdict::Failed, "failed"));
    }

    #[test]
    fn nothing_but_a_passed_status_is_a_success() {
        for status in [Status::Failed, Status::Blocked, Status::NotStarted] {
            assert_ne!(Verdict::from(status), Verdict::Success);
        }
        let good: Vec<_> = Verdict::ALL.into_iter().filter(|v| v.good()).collect();
        assert_eq!(good, [Verdict::Success, Verdict::Partial]);
    }
}
