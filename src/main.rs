use std::path::PathBuf;
use std::process::ExitCode;

use clap::{ArgAction, Args, Parser, Subcommand};

use rattle_anything::commands::{self, Answer, Page};
use rattle_anything::gate::{GateOptions, HELD_OUT_CASES};
use rattle_anything::inputs::Range;
use rattle_anything::unit::Clause;
use rattle_anything::{experiments, inspect, mcp, recording, scaffold};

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
    /// Profile a real workload and rank what can move, what is safe, and what is worth it
    Profile {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Stop the workload after this many seconds
        #[arg(long, default_value_t = 60)]
        seconds: u64,
        /// Minimum share of the measured run for `migrate-first` (0 to 1)
        #[arg(long, default_value_t = 0.05)]
        min_share: f64,
        /// The workload command, after `--`
        #[arg(last = true, required = true, value_name = "COMMAND")]
        workload: Vec<String>,
    },
    /// Run the whole workflow: analyze, plan, generate, record, then compile, compare, prove, gate
    Go {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Do not ask for proofs. The result then claims none
        #[arg(long = "no-proof", action = ArgAction::SetFalse)]
        proof: bool,
        /// Also test mutations in copies of the port
        #[arg(long)]
        mutate: bool,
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
    /// Show a unit's functions beside their originals, its files, and the port
    Inspect {
        #[command(flatten)]
        unit: UnitDir,
        /// Show this file of the unit instead of the port (repeatable)
        #[arg(long = "file", value_name = "PATH")]
        files: Vec<String>,
    },
    /// Show what the contracts claim, and what is missing on their face
    Contracts {
        #[command(flatten)]
        unit: UnitDir,
        #[arg(long = "fn", value_name = "NAME")]
        function: Option<String>,
    },
    /// Replace the contract of one function
    Contract {
        unit: PathBuf,
        function: String,
        /// One clause (repeatable)
        #[arg(long, value_name = "NAME=CLAUSE", value_parser = clause, required = true)]
        ensures: Vec<Clause>,
    },
    /// Show what the recorded cases cover
    Cases {
        #[command(flatten)]
        unit: UnitDir,
        /// Keep this many examples of each function in the JSON
        #[arg(long, default_value_t = 3)]
        examples: usize,
    },
    /// Capture the inputs that a workload passes to a unit's original functions
    Capture {
        #[command(flatten)]
        unit: UnitDir,
        /// Keep at most this many new inputs
        #[arg(long, default_value_t = 500)]
        limit: usize,
        /// Stop the workload after this many seconds
        #[arg(long, default_value_t = 60)]
        seconds: u64,
        /// The workload command, after `--`
        #[arg(last = true, required = true, value_name = "COMMAND")]
        workload: Vec<String>,
    },
    /// Ask the original more, and add its answers to the recording
    AddCases {
        unit: PathBuf,
        /// One input (repeatable)
        #[arg(long = "case", value_name = r#"{"fn": "name", "args": [...]}"#, value_parser = case, required = true)]
        cases: Vec<serde_json::Value>,
    },
    /// Ask the original again what was recorded, and say what changed
    CheckOriginal(UnitDir),
    /// Try new inputs until the port differs, and make the one that does small
    Search {
        #[command(flatten)]
        unit: UnitDir,
        #[arg(long, default_value_t = 30)]
        seconds: u64,
        /// New inputs per function in each round
        #[arg(long, default_value_t = 200, value_parser = clap::value_parser!(u32).range(1..))]
        inputs: u32,
        #[arg(long)]
        seed: Option<u64>,
        /// Add the inputs that differ to the recording
        #[arg(long)]
        keep: bool,
    },
    /// Put small faults in copies of the port, and see whether the cases or the contracts notice
    Mutate {
        #[command(flatten)]
        unit: UnitDir,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..))]
        limit: u32,
        /// Also try to prove each faulty port
        #[arg(long)]
        prove: bool,
    },
    /// Hold the saved evidence against the files as they are now
    Evidence(UnitDir),
    /// List the unit's earlier gates
    History {
        #[command(flatten)]
        unit: UnitDir,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Write up every unit of a folder as Markdown
    Report {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Write to this file instead of standard output
        #[arg(long, value_name = "FILE.md")]
        out: Option<PathBuf>,
    },
    /// Check that known faults are refused, in a unit of this tool's own
    Selftest {
        /// Also test the proofs and the gate
        #[arg(long)]
        prove: bool,
    },
    /// Serve these commands to an agent, over MCP on standard input and output
    Mcp {
        /// A folder that tools may use (repeatable) [default: the current folder]
        #[arg(long = "root", value_name = "DIR")]
        roots: Vec<PathBuf>,
        /// Offer only the tools that write nothing and run none of the project's code
        #[arg(long)]
        read_only: bool,
    },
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

fn clause(text: &str) -> Result<Clause, String> {
    let (name, clause) = text.split_once('=').ok_or("write NAME=CLAUSE")?;
    Ok(Clause {
        name: name.trim().to_string(),
        clause: clause.trim().to_string(),
    })
}

fn case(text: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn run(command: Command) -> anyhow::Result<Option<Answer>> {
    Ok(Some(match command {
        Command::Doctor => commands::doctor()?,
        Command::Analyze { path } => commands::analyze(&path, Page::ALL)?,
        Command::Plan { path } => commands::plan(&path, Page::ALL)?,
        Command::Profile {
            path,
            seconds,
            min_share,
            workload,
        } => commands::profile_workload(&path, &workload, seconds, min_share)?,
        Command::Go {
            path,
            proof,
            mutate,
        } => commands::go(
            &path,
            &commands::GoOptions {
                require_proof: proof,
                mutate,
            },
        )?,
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
        Command::Inspect { unit, files } => inspect::unit(&unit.unit, &files)?,
        Command::Contracts { unit, function } => {
            inspect::contracts(&unit.unit, function.as_deref())?
        }
        Command::Contract {
            unit,
            function,
            ensures,
        } => inspect::set_contract(&unit, &function, ensures)?,
        Command::Cases { unit, examples } => inspect::recorded(&unit.unit, examples)?,
        Command::Capture {
            unit,
            limit,
            seconds,
            workload,
        } => commands::capture_cases(&unit.unit, &workload, limit, seconds)?,
        Command::AddCases { unit, cases } => experiments::add_cases(&unit, &cases)?,
        Command::CheckOriginal(u) => experiments::check_original(&u.unit)?,
        Command::Search {
            unit,
            seconds,
            inputs,
            seed,
            keep,
        } => experiments::search(
            &unit.unit,
            &experiments::Search {
                seconds,
                inputs: inputs as usize,
                seed,
                keep,
            },
        )?,
        Command::Mutate { unit, limit, prove } => {
            experiments::mutate(&unit.unit, limit as usize, prove)?
        }
        Command::Evidence(u) => inspect::evidence(&u.unit)?,
        Command::History { unit, limit } => inspect::history(&unit.unit, limit)?,
        Command::Report { path, out } => inspect::report(&path, out.as_deref())?,
        Command::Selftest { prove } => experiments::selftest(prove)?,
        Command::Mcp { roots, read_only } => {
            mcp::serve(&mcp::Options { roots, read_only })?;
            return Ok(None);
        }
    }))
}

/// 0: good (SUCCESS or PARTIAL). 1: FAILED, BLOCKED, or UNSUPPORTED. 2: fatal command error.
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
