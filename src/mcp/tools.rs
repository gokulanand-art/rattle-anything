//! The tools: the types of their arguments, what each touches, and the operation that it stands for.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use anyhow::Result;
use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::ENVELOPE;
use crate::commands::GoOptions;
use crate::commands::{self, Answer, Page};
use crate::gate::{GateOptions, HELD_OUT_CASES};
use crate::outcome::{Verdict, stop};
use crate::unit::Clause;
use crate::workload;
use crate::{experiments, inputs, inspect, recording, scaffold};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProjectArguments {
    /// A source file or a folder
    path: PathBuf,
    /// Skip this many files that have functions (default 0)
    offset: Option<u32>,
    /// Report on at most this many files (default 50, at most 500)
    #[schemars(range(min = 1, max = 500))]
    limit: Option<u32>,
}

impl ProjectArguments {
    fn page(&self) -> Result<Page> {
        let limit = within("limit", self.limit, 50, (1, 500))?;
        Ok(Page {
            offset: self.offset.unwrap_or(0) as usize,
            limit,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProfileArguments {
    /// The project folder or source file that holds the functions to rank
    path: PathBuf,
    /// The workload command and its arguments, such as ["python3", "bench.py"]
    workload: Vec<String>,
    /// Stop the workload after this many seconds (default 60, at most 600)
    #[schemars(range(min = 1, max = 600))]
    seconds: Option<u32>,
    /// Minimum share of the measured run for `migrate-first` (default 0.05, from 0 to 1)
    #[schemars(range(min = 0.0, max = 1.0))]
    min_share: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GoArguments {
    /// A project folder or a unit folder
    path: PathBuf,
    /// Require proofs (default true). Without them a pass is PARTIAL and proves nothing
    require_proof: Option<bool>,
    /// Also test mutations in copies of each port (default false)
    mutate: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CaptureArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// The Python workload or test-suite command, such as ["python3", "tests.py"]
    workload: Vec<String>,
    /// Keep at most this many new inputs (default 500, at most 5000)
    #[schemars(range(min = 1, max = 5000))]
    limit: Option<u32>,
    /// Stop the workload after this many seconds (default 60, at most 600)
    #[schemars(range(min = 1, max = 600))]
    seconds: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GenerateArguments {
    /// The Python, TypeScript or JavaScript file that holds the functions
    source: PathBuf,
    /// Only these functions (default: all that can move)
    functions: Option<Vec<String>>,
    /// The unit's folder, which must not exist or be empty (default: rattle-anything/<name> beside the source)
    out: Option<PathBuf>,
    /// The Rattle crate's name
    name: Option<String>,
    /// Lay the unit out for proofs, or only for comparison (default: decided by its functions)
    prove: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UnitArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Generated inputs per function (default 200, at most 10000)
    #[schemars(range(min = 1, max = 10000))]
    cases: Option<u32>,
    /// Seed of the generated inputs (default 1)
    seed: Option<u64>,
    /// Smallest generated integer, here and in later gates; goes with int_high
    int_low: Option<i64>,
    /// Largest generated integer; goes with int_low
    int_high: Option<i64>,
    /// A file with more inputs, one {"fn": "name", "args": [...]} on each line
    inputs: Option<PathBuf>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplayArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// New inputs per function (default 50, at most 5000), and up to as many recorded ones with one argument changed; 0 tries none
    #[schemars(range(min = 0, max = 5000))]
    unseen_inputs: Option<u32>,
    /// Try the unseen inputs of an earlier run again, by the seed that it reported
    unseen_seed: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GateArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Require proofs (default true). Without them a pass is PARTIAL and proves nothing
    require_proof: Option<bool>,
    /// New inputs per function (default 50, at most 5000), and up to as many recorded ones with one argument changed; 0 tries none
    #[schemars(range(min = 0, max = 5000))]
    unseen_inputs: Option<u32>,
    /// Try the unseen inputs of an earlier run again, by the seed that it reported
    unseen_seed: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StatusArguments {
    /// A unit's folder, or a folder with units below it
    path: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InspectArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Return the text of these files instead of the port's, by their paths in the unit
    files: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// The whole text of the file
    content: String,
    /// The file, by its path in the unit (default: the port). A bound unit may hold port/src/*.rt and *.antt in port/specs, port/proofs and port/lemmas
    path: Option<String>,
    /// Write only if the file still has this SHA-256, as inspect_unit gave it
    expected_sha256: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ContractsArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Only this function
    function: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ClauseArgument {
    /// The clause's name, a Rattle identifier
    name: String,
    /// The AnTT proposition over the parameters and `result`, on one line
    clause: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetContractArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// The function whose contract this is
    function: String,
    /// All of the contract's clauses. They replace the ones that are there
    ensures: Vec<ClauseArgument>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordingArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Show this many cases of each function (default 3, at most 20)
    #[schemars(range(max = 20))]
    examples: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CaseArgument {
    /// The function's name
    #[serde(rename = "fn")]
    function: String,
    /// Its arguments, in order
    #[schemars(extend("items" = {}))]
    args: Vec<Value>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCasesArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Inputs for the original, at most 1000
    cases: Vec<CaseArgument>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Look for this long after compiling (default 30, at most 600)
    #[schemars(range(min = 1, max = 600))]
    seconds: Option<u32>,
    /// New inputs per function in each round (default 200, at most 2000)
    #[schemars(range(min = 1, max = 2000))]
    inputs: Option<u32>,
    /// Begin with the inputs of an earlier search, by the seed that it reported
    seed: Option<u64>,
    /// Add the inputs that differ to the recording (default false)
    keep: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MutateArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Try at most this many faults, from all over the port (default 20, at most 200)
    #[schemars(range(min = 1, max = 200))]
    limit: Option<u32>,
    /// Also try to prove each faulty port, which takes much longer (default false)
    prove: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HistoryArguments {
    /// The unit's folder, which holds rattle-anything.json
    unit: PathBuf,
    /// Show at most this many gates, the newest first (default 20, at most 1000)
    #[schemars(range(min = 1, max = 1000))]
    limit: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReportArguments {
    /// A unit's folder, or a folder with units below it
    path: PathBuf,
    /// Also write the report to this .md file, which must not exist or be an earlier report
    out: Option<PathBuf>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SelfTestArguments {
    /// Also test the proofs and the gate, which needs Rattle and takes minutes (default false)
    prove: Option<bool>,
}

fn invalid(message: impl Into<String>) -> anyhow::Error {
    stop(Verdict::Failed, "invalid_arguments", message)
}

/// A number that has to be within limits, or its default.
fn within(name: &str, given: Option<u32>, default: u32, (low, high): (u32, u32)) -> Result<usize> {
    let n = given.unwrap_or(default);
    if !(low..=high).contains(&n) {
        return Err(invalid(format!("`{name}` has to be from {low} to {high}")));
    }
    Ok(n as usize)
}

pub type Call = Box<dyn Fn(JsonObject) -> Result<Answer> + Send + Sync>;

pub struct Entry {
    pub tool: Tool,
    /// The same operation on the command line. An agent without an editor writes a port by a tool; a
    /// person has an editor, and no command for it.
    pub command: &'static str,
    pub call: Call,
    touches: Touches,
}

impl Entry {
    pub fn reads_only(&self) -> bool {
        self.touches == Touches::Nothing
    }
}

/// What a tool touches, for clients that ask before some calls.
#[derive(Clone, Copy, PartialEq)]
enum Touches {
    /// Reads files. Runs none of the project's code.
    Nothing,
    /// Writes files that are its own.
    Files,
    /// Replaces text that somebody wrote.
    Written,
    /// Also runs the project's code, or a compiler on it.
    Code,
}

fn entry<A: DeserializeOwned + JsonSchema + 'static>(
    (name, command, title): (&'static str, &'static str, &'static str),
    touches: Touches,
    description: &'static str,
    run: fn(A) -> Result<Answer>,
) -> Entry {
    let mut tool = Tool::default();
    tool.name = name.into();
    tool.title = Some(title.to_string());
    tool.description = Some(description.into());
    tool.input_schema = Arc::new(input_schema::<A>());
    tool.output_schema = Some(output_schema());
    let destructive = matches!(touches, Touches::Written | Touches::Code)
        || matches!(
            name,
            "record_original" | "refresh_unit" | "project_report" | "add_cases"
        );
    let idempotent = matches!(touches, Touches::Nothing)
        || matches!(
            name,
            "write_port" | "set_contract" | "refresh_unit" | "compile_unit" | "replay_unit"
        );
    tool.annotations = Some(ToolAnnotations::from_raw(
        Some(title.to_string()),
        Some(touches == Touches::Nothing),
        Some(destructive),
        Some(idempotent),
        // The code that it runs can do anything.
        Some(touches == Touches::Code),
    ));
    let call = move |arguments: JsonObject| {
        let arguments = serde_path_to_error::deserialize(Value::Object(arguments));
        run(arguments.map_err(|e| invalid(refusal(&e)))?)
    };
    Entry {
        tool,
        command,
        call: Box::new(call),
        touches,
    }
}

/// The message, with the argument's name in it.
fn refusal(error: &serde_path_to_error::Error<serde_json::Error>) -> String {
    let (at, inner) = (error.path().to_string(), error.inner().to_string());
    if at == "." || inner.contains(&format!("`{at}`")) {
        return inner;
    }
    format!("`{at}`: {inner}")
}

/// What a client gets to see of an argument type: types that it can check, and nothing about Rust's.
fn input_schema<A: JsonSchema>() -> JsonObject {
    let mut settings = schemars::generate::SchemaSettings::draft2020_12();
    // Some clients do not follow references.
    settings.inline_subschemas = true;
    let mut schema = match settings
        .into_generator()
        .into_root_schema_for::<A>()
        .to_value()
    {
        Value::Object(schema) => schema,
        _ => JsonObject::new(),
    };
    schema.remove("$schema");
    schema.remove("title");
    schema.insert("additionalProperties".into(), json!(false));
    let properties = schema
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut();
    for property in properties.into_iter().flat_map(|p| p.values_mut()) {
        let Some(property) = property.as_object_mut() else {
            continue;
        };
        property.remove("format");
        // An argument that may be left out is no argument that may be null.
        if let Some(Value::Array(types)) = property.get("type")
            && let Some(one) = types.iter().find(|t| **t != "null")
        {
            let one = one.clone();
            property.insert("type".into(), one);
        }
    }
    schema
}

/// One form for the result of every tool.
pub fn output_schema() -> Arc<JsonObject> {
    static SCHEMA: OnceLock<Arc<JsonObject>> = OnceLock::new();
    // Branches with one type each, since some clients cannot read a list of types.
    let or_null = |schema: Value| json!([schema, {"type": "null"}]);
    let claim =
        |what: &str| json!({"anyOf": or_null(json!({"type": "boolean"})), "description": what});
    let made = || {
        let schema = json!({
            "type": "object",
            "properties": {
                "schema": {"type": "string", "const": ENVELOPE},
                "tool": {"type": "string"},
                "status": {
                    "type": "string", "enum": Verdict::ALL,
                    "description": "SUCCESS: all that was asked for was done and held. PARTIAL: some of it; the result names the rest. FAILED: it ran and did not hold, or the request was wrong. BLOCKED: it could not run, and nothing is claimed. UNSUPPORTED: this project cannot do it for this input",
                },
                "summary": {"type": "string"},
                "evidence": {
                    "type": "object",
                    "description": "What this call established itself; null where it did not look",
                    "properties": {
                        "compiled": claim("The port compiles"),
                        "tested": claim("The port answered as the original on every input that was tried. No proof"),
                        "proved": claim("Rattle and AnTT proved the contracts. No test"),
                        "complete_verified": {"type": "boolean", "description": "The native core's word that all three hold for one executable"},
                    },
                    "required": ["compiled", "tested", "proved", "complete_verified"],
                    "additionalProperties": false,
                },
                "result": {"anyOf": or_null(json!({"type": "object"})), "description": "The tool's own details"},
                "artifacts": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {"path": {"type": "string"}, "role": {"type": "string"}},
                        "required": ["path", "role"], "additionalProperties": false,
                    },
                },
                "warnings": {"type": "array", "items": {"type": "string"}},
                "next": {
                    "type": "array",
                    "description": "What to do next: a tool with its arguments, or a file to edit",
                    "items": {
                        "type": "object",
                        "properties": {
                            "tool": {"type": "string"}, "arguments": {"type": "object"},
                            "edit": {"type": "string"}, "why": {"type": "string"},
                        },
                        "required": ["why"], "additionalProperties": false,
                    },
                },
                "error": {"anyOf": or_null(json!({
                    "type": "object", "properties": {"code": {"type": "string"}, "message": {"type": "string"}},
                    "required": ["code", "message"], "additionalProperties": false,
                }))},
                "execution": {
                    "type": "object",
                    "properties": {
                        "server": {"type": "string"}, "version": {"type": "string"},
                        "started_at": {"type": "string"}, "elapsed_ms": {"type": "integer", "minimum": 0},
                    },
                    "required": ["server", "version", "started_at", "elapsed_ms"], "additionalProperties": false,
                },
            },
            "required": ["schema", "tool", "status", "summary", "evidence", "result", "artifacts", "warnings", "next", "error", "execution"],
            "additionalProperties": false,
        });
        match schema {
            Value::Object(schema) => Arc::new(schema),
            _ => Arc::default(),
        }
    };
    SCHEMA.get_or_init(made).clone()
}

pub fn registry() -> &'static [Entry] {
    static REGISTRY: OnceLock<Vec<Entry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        vec![
            entry(
                ("toolchain_status", "doctor", "Toolchain status"),
                Touches::Nothing,
                "Which parts of the Rattle toolchain this machine has (compiler, checkout, Bazel, native core), whether the compiler is the pinned one, and which of Python and Node are there. BLOCKED when units cannot be compiled or proved here, with what to install.",
                |_: NoArguments| commands::doctor(),
            ),
            entry(
                ("analyze_project", "analyze", "Analyze a project"),
                Touches::Nothing,
                "Find the functions of a Python, TypeScript or JavaScript file or folder: language, line, signature, and for each function whether it could be proved (`prove`), only compared with the original (`replay`), or has to stay and why (`stay`). Reads the source, and runs none of it.",
                |a: ProjectArguments| commands::analyze(&a.path, a.page()?),
            ),
            entry(
                ("plan_migration", "plan", "Plan a migration"),
                Touches::Nothing,
                "Plan moving a file or folder to Rattle: which units to generate with which arguments, the Rattle signature of each function, which functions are unsupported and why, which units exist already, and what is unresolved (ports and contracts that someone has to write, missing tools). Writes nothing and translates nothing.",
                |a: ProjectArguments| commands::plan(&a.path, a.page()?),
            ),
            entry(
                ("profile_workload", "profile", "Profile a workload"),
                Touches::Code,
                "Run a real Python or Node workload under its language profiler, measure the analyzed functions, and rank them: what can migrate, what is safe to migrate, what is worth migrating first for this workload, and what has to stay. Times measure the original run only; no port is called and no speedup is promised. Runs the workload with your rights.",
                |a: ProfileArguments| {
                    let seconds = within("seconds", a.seconds, 60, (1, 600))? as u64;
                    let min_share = a.min_share.unwrap_or(workload::MIN_SHARE);
                    if !(0.0..=1.0).contains(&min_share) {
                        return Err(invalid("`min_share` has to be from 0 to 1"));
                    }
                    commands::profile_workload(&a.path, &a.workload, seconds, min_share)
                }
            ),
            entry(
                ("generate_unit", "new", "Generate a Rattle unit"),
                Touches::Files,
                "Generate a Rattle unit for functions of one source file, and return its code: manifest, build files, driver, contract wrappers, and a port whose function bodies are empty. Always PARTIAL: `result.incomplete` lists the functions and contracts that you still have to write. UNSUPPORTED when a function cannot move. Replaces no existing folder.",
                |a: GenerateArguments| {
                    let options = scaffold::Options {
                        out: a.out,
                        crate_name: a.name,
                        only: a.functions.unwrap_or_default(),
                        prove: a.prove,
                    };
                    commands::new(&a.source, &options)
                },
            ),
            entry(
                ("inspect_unit", "inspect", "Inspect a unit"),
                Touches::Nothing,
                "Read a unit: each function with its Rattle signature beside the code of the original, every file with its role, digest and whether it is still as generated, and the text of the port or of the files that you name. Runs nothing.",
                |a: InspectArguments| inspect::unit(&a.unit, &a.files.unwrap_or_default()),
            ),
            entry(
                ("write_port", "write-port", "Write a port"),
                Touches::Written,
                "Write one file of a port: the Rattle implementation, or a spec, proof or lemma of it. Refuses every other file, since the rest of a unit is generated or recorded. Give `expected_sha256` so that no other edit is lost. Compiles and checks nothing. PARTIAL while a function body or a contract is still missing.",
                |a: WriteArguments| {
                    inspect::write(&a.unit, a.path.as_deref(), &a.content, a.expected_sha256.as_deref())
                },
            ),
            entry(
                ("inspect_contracts", "contracts", "Inspect contracts"),
                Touches::Nothing,
                "Read what the contracts of a unit claim: each clause, problems that can be seen without a proof, parameters that no clause mentions, the trivial bodies that will be tried, and whether the last proof was about these clauses. PARTIAL while a contract is missing or wrong. Proves nothing.",
                |a: ContractsArguments| inspect::contracts(&a.unit, a.function.as_deref()),
            ),
            entry(
                ("set_contract", "contract", "Write a contract"),
                Touches::Written,
                "Replace the contract of one function by named `ensures` clauses, check them, and write the generated files that state them. Reports which earlier clauses are gone. A refused contract changes nothing. Proves nothing. rattle-anything://guide/contracts says how to write one.",
                |a: SetContractArguments| {
                    let ensures = a.ensures.into_iter().map(|c| Clause { name: c.name, clause: c.clause });
                    inspect::set_contract(&a.unit, &a.function, ensures.collect())
                },
            ),
            entry(
                ("refresh_unit", "refresh", "Regenerate a unit's files"),
                Touches::Files,
                "Write a unit's generated files again after a change to its rattle-anything.json, such as a new contract, and return the code. Never changes the port. PARTIAL while a port or contract is missing.",
                |a: UnitArguments| commands::refresh(&a.unit),
            ),
            entry(
                ("record_original", "record", "Record the original"),
                Touches::Code,
                "Run the original Python or TypeScript functions on generated inputs, and keep their answers in the unit as the cases that a port has to match. Replaces the unit's recording. Runs the project's code with your rights.",
                |a: RecordArguments| {
                    let int_range = match (a.int_low, a.int_high) {
                        (None, None) => None,
                        (Some(low), Some(high)) if low <= high => Some((low, high)),
                        (Some(_), Some(_)) => return Err(invalid("`int_low` is above `int_high`")),
                        _ => return Err(invalid("`int_low` and `int_high` go together")),
                    };
                    let default = recording::Options::default();
                    let cases = within("cases", a.cases, default.cases as u32, (1, 10_000))?;
                    let options = recording::Options {
                        cases,
                        seed: a.seed.unwrap_or(default.seed),
                        int_range,
                        inputs: a.inputs,
                    };
                    commands::record(&a.unit, &options)
                },
            ),
            entry(
                ("inspect_recording", "cases", "Inspect a recording"),
                Touches::Nothing,
                "Read what the recorded cases of a unit cover: per function the number of cases and of different answers, the errors by type, the range of each parameter, examples, and gaps such as a parameter that is never negative. FAILED when the recording was edited or is about another original. Runs nothing.",
                |a: RecordingArguments| {
                    let examples = within("examples", a.examples, 3, (0, 20))?;
                    inspect::recorded(&a.unit, examples)
                },
            ),
            entry(
                ("add_cases", "add-cases", "Add cases to a recording"),
                Touches::Code,
                "Ask the original about inputs of your choice, and add its answers to the recording, such as boundaries that inspect_recording names as gaps. You give inputs, never answers. record_original replaces them later. Runs the project's code with your rights.",
                |a: AddCasesArguments| {
                    if a.cases.is_empty() || a.cases.len() > 1000 {
                        return Err(invalid("`cases` has to hold 1 to 1000 inputs"));
                    }
                    let cases = a.cases.into_iter().map(|c| inputs::case(&c.function, c.args));
                    experiments::add_cases(&a.unit, &cases.collect::<Vec<_>>())
                },
            ),
            entry(
                ("capture_cases", "capture", "Capture workload calls"),
                Touches::Code,
                "Run a Python workload or test suite, capture the inputs that it passes to a unit's original functions, deduplicate and sort them, and add the original's answers to the recording. Only inputs come from the workload; the original is asked again, so source fingerprints and stale-recording checks stay intact. Runs the workload and the original with your rights.",
                |a: CaptureArguments| {
                    let limit = within("limit", a.limit, 500, (1, 5000))?;
                    let seconds = within("seconds", a.seconds, 60, (1, 600))? as u64;
                    commands::capture_cases(&a.unit, &a.workload, limit, seconds)
                }
            ),
            entry(
                ("go", "go", "Run the migration workflow"),
                Touches::Code,
                "Coordinate the migration of a project or one unit, reusing the same application functions as the other tools: analyze, plan, generate missing units, record originals, then for units whose port and contracts are written compile, compare, optionally mutate, verify, gate and report. Stops and names edits where hand-written code is missing. Starts no agent. SUCCESS only when every unit is completely verified; runs project code and the toolchain with your rights.",
                |a: GoArguments| {
                    commands::go(
                        &a.path,
                        &GoOptions {
                            require_proof: a.require_proof.unwrap_or(true),
                            mutate: a.mutate.unwrap_or(false),
                        },
                    )
                }
            ),
            entry(
                ("check_original", "check-original", "Check the original again"),
                Touches::Code,
                "Ask the original every recorded input again, and compare with what it answered when it was recorded. FAILED lists the answers that changed, so the port has to follow or the function is not steady. PARTIAL when only its files changed. Changes nothing. Runs the project's code with your rights.",
                |a: UnitArguments| experiments::check_original(&a.unit),
            ),
            entry(
                ("compile_unit", "compile", "Compile a port"),
                Touches::Code,
                "Compile a unit's port with the Rattle compiler, without proofs. SUCCESS says only that it compiles. BLOCKED when the toolchain is missing; FAILED carries the compiler's output.",
                |a: UnitArguments| commands::compile(&a.unit),
            ),
            entry(
                ("replay_unit", "replay", "Compare a port with its original"),
                Touches::Code,
                "Compile the port as it is now, and compare its answers with the original's on every recorded input and on unseen ones. Counts passed, failed and skipped separately, and lists the differences. This is testing, not proof. Runs the project's code with your rights.",
                |a: ReplayArguments| {
                    let unseen = within("unseen_inputs", a.unseen_inputs, HELD_OUT_CASES as u32, (0, 5_000))?;
                    commands::replay(&a.unit, unseen, a.unseen_seed)
                },
            ),
            entry(
                ("search_differences", "search", "Search for differences"),
                Touches::Code,
                "Compile the port, and try new inputs round after round until it differs from the original or the time is up, then make the input that differs as small as it can. FAILED holds that input with both answers; SUCCESS says how many inputs were tried, and is no proof. Runs the project's code with your rights.",
                |a: SearchArguments| {
                    let options = experiments::Search {
                        seconds: within("seconds", a.seconds, 30, (1, 600))? as u64,
                        inputs: within("inputs", a.inputs, 200, (1, 2000))?,
                        seed: a.seed,
                        keep: a.keep.unwrap_or(false),
                    };
                    experiments::search(&a.unit, &options)
                },
            ),
            entry(
                ("mutate_port", "mutate", "Put faults in a port"),
                Touches::Code,
                "Put one small fault at a time in a copy of a port that matches its original, and see whether the recorded cases notice it and, with `prove`, whether the contracts refuse it. A fault that gets through shows a missing case or a weak contract, or changes nothing. PARTIAL when any did. The unit is not touched.",
                |a: MutateArguments| {
                    let limit = within("limit", a.limit, 20, (1, 200))?;
                    experiments::mutate(&a.unit, limit, a.prove.unwrap_or(false))
                },
            ),
            entry(
                ("verify_proofs", "verify", "Verify a unit's proofs"),
                Touches::Code,
                "Prove a unit's contracts with the pinned Rattle and AnTT, and check that trivial bodies fail them. SUCCESS returns the proof evidence: contracts, digests of the sources, the proved executable and the toolchain. FAILED shows the open goal. Can take many minutes the first time. Compares nothing with the original.",
                |a: UnitArguments| commands::verify(&a.unit),
            ),
            entry(
                ("run_gate", "gate", "Gate a migration"),
                Touches::Code,
                "The verdict on a unit: compile, prove, and compare the proved executable with the original on recorded and unseen inputs. The native core, itself proved in Rattle, decides. SUCCESS only for a complete verified migration; PARTIAL for a pass that did not include proofs. Runs the project's code with your rights. Can take many minutes the first time.",
                |a: GateArguments| {
                    let default = GateOptions::default();
                    let held_out = within("unseen_inputs", a.unseen_inputs, default.held_out as u32, (0, 5_000))?;
                    let options = GateOptions {
                        require_proof: a.require_proof.unwrap_or(true),
                        held_out,
                        held_out_seed: a.unseen_seed,
                        ..default
                    };
                    commands::gate(&a.unit, &options, None)
                },
            ),
            entry(
                ("explain_gate", "explain-error", "Explain a gate"),
                Touches::Nothing,
                "Read why the last gate of a unit did not pass: each open check with the words of the compiler, the prover or the comparison, whether that is still about the current code, and which tool to call next. Runs nothing.",
                |a: UnitArguments| commands::explain(&a.unit),
            ),
            entry(
                ("gate_history", "history", "Gate history"),
                Touches::Nothing,
                "Read the results of a unit's earlier gates, the newest first: what was compiled, tested and proved, which checks were open, and the digests of what each was about. A plain file that anyone can edit, so it is a log and no verdict.",
                |a: HistoryArguments| {
                    let limit = within("limit", a.limit, 20, (1, 1_000))?;
                    inspect::history(&a.unit, limit)
                },
            ),
            entry(
                ("inspect_evidence", "evidence", "Inspect evidence"),
                Touches::Nothing,
                "Hold the saved proof evidence and the last gate of a unit against the files as they are now: recording, sources, contracts, proved executable, toolchain, trivial bodies. SUCCESS when every check still holds, PARTIAL with the ones that do not, BLOCKED when there is no evidence. Runs nothing; only run_gate gives a verdict.",
                |a: UnitArguments| inspect::evidence(&a.unit),
            ),
            entry(
                ("migration_status", "status", "Migration status"),
                Touches::Nothing,
                "How far each unit in a folder is: its stage, blockers, the last gate's result and whether that is still about the current code, and the next tool to call or file to write. Reads files and runs nothing, so it gives no verdict of its own. SUCCESS only when every unit's last gate verified it completely.",
                |a: StatusArguments| commands::status(&a.path),
            ),
            entry(
                ("project_report", "report", "Report on a project"),
                Touches::Files,
                "Write up every unit of a folder as Markdown for a reviewer: what is compiled, tested and proved, the contracts, what is open, and what the proofs do not establish. Returns the text, and writes it to `out` if you ask. Replaces only an earlier report. Runs nothing.",
                |a: ReportArguments| inspect::report(&a.path, a.out.as_deref()),
            ),
            entry(
                ("self_test", "selftest", "Test the checks"),
                Touches::Code,
                "Make a small unit of this tool's own in a temporary folder, plant known faults (edited recordings, wrong ports, and with `prove` a weak contract and an edited generated file), and check that each is refused for the right reason. PARTIAL without `prove`, BLOCKED without Rattle. Touches no project.",
                |a: SelfTestArguments| experiments::selftest(a.prove.unwrap_or(false)),
            ),
        ]
    })
}
