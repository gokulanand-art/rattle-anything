use std::path::PathBuf;
use std::process::ExitCode;

use clap::{ArgAction, Args, Parser, Subcommand};

use rattle_anything::commands::{self, Answer, Page};
use rattle_anything::gate::{GateOptions, HELD_OUT_CASES};
use rattle_anything::inputs::Range;
use rattle_anything::{recording, scaffold};

/// Moves Python and TypeScript functions to Rattle, one unit at a time, and checks each move: the port
/// compiles, it answers as the original did, and a contract about the program that ran is proved.
#[derive(Parser)]
#[command(name = "rattle-anything", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Print the whole result as JSON
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Args)]
struct UnitDir {
    /// The unit's folder
    #[arg(default_value = ".")]
    unit: PathBuf,
}

#[derive(Subcommand)]
enum Command {
    /// Say which parts of the Rattle toolchain this machine has
    Doctor,
    /// List the functions of a file or folder, and which of them can move
    Analyze {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Say what moving a file or folder would take: units, what has to stay, what is missing
    Plan {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Make a unit for functions of one source file
    New {
        source: PathBuf,
        /// Move only this function (repeatable)
        #[arg(long = "fn", value_name = "NAME")]
        only: Vec<String>,
        /// The unit's folder [default: rattle-anything/<name> beside the source]
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// The Rattle crate's name
        #[arg(long)]
        name: Option<String>,
        /// Lay the unit out for proofs, whatever its functions
        #[arg(long, conflicts_with = "no_prove")]
        prove: bool,
        /// Only compile and replay the unit
        #[arg(long)]
        no_prove: bool,
    },
    /// Run the original and keep its answers
    Record {
        #[command(flatten)]
        unit: UnitDir,
        /// Generated inputs per function
        #[arg(long, default_value_t = 200)]
        cases: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Keep generated integers from LOW to HIGH, here and in a gate
        #[arg(long, value_name = "LOW:HIGH", value_parser = range, allow_hyphen_values = true)]
        ints: Option<Range>,
        /// More inputs, one {"fn": "name", "args": [...]} on each line
        #[arg(long, value_name = "FILE")]
        inputs: Option<PathBuf>,
    },
    /// Write the generated files again, after a change to rattle-anything.json
    Refresh(UnitDir),
    /// Compile the port without proofs
    Compile(UnitDir),
    /// Ask the port what the original was asked, and compare
    Diff {
        #[command(flatten)]
        unit: UnitDir,
        /// The program to ask [default: the unit's own]
        #[arg(long, value_name = "FILE")]
        driver: Option<PathBuf>,
    },
    /// Compile the port, and compare it with the original on recorded and on new inputs
    Replay {
        #[command(flatten)]
        unit: UnitDir,
        /// New inputs per function; 0 for none
        #[arg(long, value_name = "N", default_value_t = HELD_OUT_CASES)]
        held_out_cases: usize,
        /// Use the inputs of an earlier run
        #[arg(long, value_name = "SEED")]
        held_out_seed: Option<u64>,
    },
    /// Prove the unit's contracts
    Verify(UnitDir),
    /// Compile, prove and compare, and let the native core decide
    Gate {
        #[command(flatten)]
        unit: UnitDir,
        /// Do not ask for proofs. The result then claims none
        #[arg(long = "no-proof", action = ArgAction::SetFalse)]
        proof: bool,
        /// Inputs per function beyond the recorded ones; 0 for none
        #[arg(long, value_name = "N", default_value_t = HELD_OUT_CASES)]
        held_out_cases: usize,
        /// Use the inputs of an earlier run
        #[arg(long, value_name = "SEED")]
        held_out_seed: Option<u64>,
        /// Run the cases on this program instead
        #[arg(long, value_name = "FILE")]
        driver: Option<PathBuf>,
    },
    /// Show how far the unit, or each unit in a folder, is
    Status(UnitDir),
    /// Explain what the last gate refused, and what to do
    ExplainError(UnitDir),
    /// Serve these commands to an agent, over MCP on standard input and output
    Mcp,
}

fn range(text: &str) -> Result<Range, String> {
    let parsed = text
        .split_once(':')
        .and_then(|(low, high)| Some((low.parse().ok()?, high.parse().ok()?)));
    match parsed {
        Some((low, high)) if low <= high => Ok((low, high)),
        _ => Err("write two 64-bit integers, the smaller one first, such as -1000:1000".into()),
    }
}

fn run(command: Command) -> anyhow::Result<Option<Answer>> {
    Ok(Some(match command {
        Command::Doctor => commands::doctor()?,
        Command::Analyze { path } => commands::analyze(&path, Page::ALL)?,
        Command::Plan { path } => commands::plan(&path, Page::ALL)?,
        Command::New {
            source,
            only,
            out,
            name,
            prove,
            no_prove,
        } => commands::new(
            &source,
            &scaffold::Options {
                out,
                crate_name: name,
                only,
                prove: (prove || no_prove).then_some(prove),
            },
        )?,
        Command::Record {
            unit,
            cases,
            seed,
            ints,
            inputs,
        } => commands::record(
            &unit.unit,
            &recording::Options {
                cases,
                seed,
                int_range: ints,
                inputs,
            },
        )?,
        Command::Refresh(u) => commands::refresh(&u.unit)?,
        Command::Compile(u) => commands::compile(&u.unit)?,
        Command::Diff { unit, driver } => commands::diff(&unit.unit, driver)?,
        Command::Replay {
            unit,
            held_out_cases,
            held_out_seed,
        } => commands::replay(&unit.unit, held_out_cases, held_out_seed)?,
        Command::Verify(u) => commands::verify(&u.unit)?,
        Command::Gate {
            unit,
            proof,
            held_out_cases,
            held_out_seed,
            driver,
        } => commands::gate(
            &unit.unit,
            &GateOptions {
                require_proof: proof,
                held_out: held_out_cases,
                held_out_seed,
                ..Default::default()
            },
            driver,
        )?,
        Command::Status(u) => commands::status(&u.unit)?,
        Command::ExplainError(u) => commands::explain(&u.unit)?,
        Command::Mcp => {
            rattle_anything::mcp::serve()?;
            return Ok(None);
        }
    }))
}

/// 0: good. 1: it ran, and what it found is not. 2: it could not run.
fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.command) {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(mut answer)) => {
            if cli.json {
                if !answer.shell.is_empty() {
                    answer.json["next"] = serde_json::json!(answer.shell);
                }
                println!("{:#}", answer.json);
            } else {
                print!("{}", answer.text);
            }
            ExitCode::from(u8::from(!answer.verdict.good()))
        }
        Err(e) => {
            if cli.json {
                println!("{:#}", serde_json::json!({"error": format!("{e:#}")}));
            } else {
                eprintln!("error: {e:#}");
            }
            ExitCode::from(2)
        }
    }
}
