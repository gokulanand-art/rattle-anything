//! RATTLE ANYTHING: migrate one function at a time from Python or TypeScript to Rattle.
//!
//! The order of work is the order of the modules: [`analyze`] reads a source file and says which
//! functions can cross, [`scaffold`] writes a unit for them, [`recording`] runs the original and
//! keeps what it answered, [`replay`] asks the port the same questions, [`proof`] binds the proofs to
//! the program that runs, and [`gate`] collects the evidence. The verdict itself is the native Rattle
//! core's (`native/`), never this host's.
//!
//! [`commands`] offers all of this in one form. The command line and [`mcp`] are two ways to it.

pub mod analyze;
pub mod commands;
pub mod driver;
pub mod experiments;
pub mod gate;
pub mod inputs;
pub mod inspect;
pub mod job;
pub mod mcp;
pub mod mutants;
pub mod original;
pub mod outcome;
pub mod plan;
pub mod process;
pub mod progress;
pub mod prompts;
pub mod proof;
pub mod recording;
pub mod replay;
pub mod resources;
pub mod scaffold;
pub mod status;
pub mod toolchain;
pub mod types;
pub mod unit;
pub mod util;
pub mod workload;
