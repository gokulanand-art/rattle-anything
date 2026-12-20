//! The MCP server. The protocol is the official Rust SDK's (`rmcp`), over standard input and output. This
//! file holds the list of tools, the types of their arguments, and the one form of every result. What a
//! tool does is in [`crate::commands`], which the command line calls too.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode,
    Implementation, JsonObject, ListToolsResult, PaginatedRequestParams, ProgressNotificationParam,
    ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::commands::{self, Answer, Page};
use crate::gate::{GateOptions, HELD_OUT_CASES};
use crate::job::Job;
use crate::outcome::{Evidence, Next, Verdict, class, stop};
use crate::{recording, scaffold, util};

const INSTRUCTIONS: &str = "Rattle Anything moves Python and TypeScript functions to Rattle, compares each \
port with its original, and has contracts about it proved by Rattle and AnTT. Order of work: \
plan_migration, generate_unit, record_original, write the port (and, for a unit with proofs, its contracts \
in rattle-anything.json, then refresh_unit), run_gate. You write the port and the contracts with your own \
file tools: nothing here translates code. Read `status` in every result. Only SUCCESS from run_gate, with \
`evidence.complete_verified`, means a verified migration. BLOCKED means that something could not run, and \
claims nothing. `evidence.tested` is about inputs that were tried, `evidence.proved` about the contracts. \
Edit only the port, its specs and proofs, and the contracts. A person has to read the contracts: no tool \
can say that they describe the original. Give absolute paths.";

/// How often a call that takes long says that it is still there.
const HEARTBEAT: Duration = Duration::from_secs(5);
/// How long the server waits, at its end, for the programs that it stops.
const FAREWELL: Duration = Duration::from_secs(3);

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
    /// Report on at most this many files (default 50)
    #[schemars(range(min = 1))]
    limit: Option<u32>,
}

impl ProjectArguments {
    fn page(&self) -> Result<Page> {
        if self.limit == Some(0) {
            return Err(invalid("`limit` has to be at least 1"));
        }
        Ok(Page {
            offset: self.offset.unwrap_or(0) as usize,
            limit: self.limit.unwrap_or(50) as usize,
        })
    }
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
    /// Generated inputs per function (default 200)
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
    /// New inputs per function (default 50), and up to as many recorded ones with one argument changed; 0 tries none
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
    /// New inputs per function (default 50), and up to as many recorded ones with one argument changed; 0 tries none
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

fn invalid(message: impl Into<String>) -> anyhow::Error {
    stop(Verdict::Failed, "invalid_arguments", message)
}

type Call = Box<dyn Fn(JsonObject) -> Result<Answer> + Send + Sync>;

struct Entry {
    tool: Tool,
    /// The same operation on the command line.
    command: &'static str,
    call: Call,
}

/// What a tool touches, for clients that ask before some calls.
#[derive(Clone, Copy, PartialEq)]
enum Touches {
    /// Reads files. Runs none of the project's code.
    Nothing,
    /// Writes files that are its own.
    Files,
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
    tool.annotations = Some(ToolAnnotations::from_raw(
        Some(title.to_string()),
        Some(touches == Touches::Nothing),
        Some(false),
        Some(name != "generate_unit"),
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
    let mut schema = match schemars::schema_for!(A).to_value() {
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
fn output_schema() -> Arc<JsonObject> {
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

fn registry() -> &'static [Entry] {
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
                    let options = recording::Options {
                        cases: a.cases.map_or(default.cases, |n| n as usize),
                        seed: a.seed.unwrap_or(default.seed),
                        int_range,
                        inputs: a.inputs,
                    };
                    commands::record(&a.unit, &options)
                },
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
                    let unseen = a.unseen_inputs.map_or(HELD_OUT_CASES, |n| n as usize);
                    commands::replay(&a.unit, unseen, a.unseen_seed)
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
                    let options = GateOptions {
                        require_proof: a.require_proof.unwrap_or(true),
                        held_out: a.unseen_inputs.map_or(default.held_out, |n| n as usize),
                        held_out_seed: a.unseen_seed,
                        ..default
                    };
                    commands::gate(&a.unit, &options, None)
                },
            ),
            entry(
                ("migration_status", "status", "Migration status"),
                Touches::Nothing,
                "How far each unit in a folder is: its stage, blockers, the last gate's result and whether that is still about the current code, and the next tool to call or file to write. Reads files and runs nothing, so it gives no verdict of its own. SUCCESS only when every unit's last gate verified it completely.",
                |a: StatusArguments| commands::status(&a.path),
            ),
        ]
    })
}

const ENVELOPE: &str = "rattle-anything/result@1";

fn next(next: Next) -> Value {
    match next {
        Next::Run {
            command,
            arguments,
            why,
        } => {
            let tool = registry().iter().find(|e| e.command == command);
            json!({"tool": tool.map_or(command, |e| &e.tool.name), "arguments": arguments, "why": why})
        }
        Next::Edit { path, why } => json!({"edit": path, "why": why}),
    }
}

/// The result of a call, in the form that [`output_schema`] describes.
fn envelope(tool: &str, answer: Result<Answer>, started_at: &str, elapsed: Duration) -> Value {
    let execution = json!({
        "server": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION"),
        "started_at": started_at, "elapsed_ms": elapsed.as_millis() as u64,
    });
    match answer {
        Ok(a) => json!({
            "schema": ENVELOPE,
            "tool": tool,
            "status": a.verdict,
            "summary": a.summary,
            "evidence": a.evidence,
            "result": a.json,
            "artifacts": a.artifacts,
            "warnings": a.warnings,
            "next": a.next.into_iter().map(next).collect::<Vec<_>>(),
            "error": a.code.map(|code| json!({"code": code, "message": a.text.trim_end()})),
            "execution": execution,
        }),
        Err(e) => {
            let (verdict, code) = class(&e);
            let message = format!("{e:#}");
            json!({
                "schema": ENVELOPE,
                "tool": tool,
                "status": verdict,
                "summary": message.lines().next().unwrap_or_default(),
                "evidence": Evidence::default(),
                "result": null,
                "artifacts": [],
                "warnings": [],
                "next": [],
                "error": {"code": code, "message": message},
                "execution": execution,
            })
        }
    }
}

fn result(envelope: Value) -> CallToolResult {
    let good = [Verdict::Success, Verdict::Partial]
        .iter()
        .any(|v| json!(v) == envelope["status"]);
    let mut result = CallToolResult::success(vec![ContentBlock::text(envelope.to_string())]);
    result.structured_content = Some(envelope);
    result.is_error = Some(!good);
    result
}

/// The calls that run now, so that the end of the server is the end of them too.
#[derive(Clone, Default)]
struct Running(Arc<Mutex<HashMap<u64, Job>>>);

impl Running {
    fn jobs(&self) -> MutexGuard<'_, HashMap<u64, Job>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The job is in the list until what this returns is dropped.
    fn add(&self, job: Job) -> impl Drop + Send + use<> {
        struct Done(Running, u64);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.jobs().remove(&self.1);
            }
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.jobs().insert(id, job);
        Done(self.clone(), id)
    }

    async fn end(&self) {
        let end = Instant::now() + FAREWELL;
        while Instant::now() < end {
            let left = {
                let jobs = self.jobs();
                jobs.values().for_each(Job::cancel);
                jobs.len()
            };
            if left == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

struct Server {
    running: Running,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
                    .with_title("Rattle Anything"),
            )
            .with_instructions(INSTRUCTIONS)
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        let entry = registry().iter().find(|e| e.tool.name == name)?;
        Some(entry.tool.clone())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = registry().iter().map(|e| e.tool.clone()).collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(entry) = registry().iter().find(|e| e.tool.name == request.name) else {
            let message = format!("there is no tool `{}`", request.name);
            return Err(ErrorData::new(ErrorCode::INVALID_PARAMS, message, None));
        };
        let (begun, started_at) = (Instant::now(), util::now());
        let job = Job::default();
        let listed = self.running.add(job.clone());
        let arguments = request.arguments.unwrap_or_default();
        let mut work = {
            let job = job.clone();
            tokio::task::spawn_blocking(move || {
                let _listed = listed;
                job.run(|| (entry.call)(arguments))
            })
        };
        let token = context.meta.get_progress_token();
        let mut beats = tokio::time::interval(HEARTBEAT);
        let ended = loop {
            tokio::select! {
                ended = &mut work => break ended,
                () = context.ct.cancelled() => {
                    job.cancel();
                    // The SDK drops the answer to a request that was cancelled.
                    break work.await;
                }
                _ = beats.tick(), if token.is_some() => {
                    let Some(token) = token.clone() else { continue };
                    let seconds = begun.elapsed().as_secs();
                    let stage = job.stage();
                    let stage = if stage.is_empty() { "starting" } else { &stage };
                    let progress = ProgressNotificationParam::new(token, begun.elapsed().as_secs_f64())
                        .with_message(format!("{stage} ({seconds} s)"));
                    let _ = context.peer.notify_progress(progress).await;
                }
            }
        };
        let answer = ended.unwrap_or_else(|_| {
            let message =
                "the server met an error of its own; its log on standard error says where";
            Err(stop(Verdict::Failed, "internal_error", message))
        });
        Ok(result(envelope(
            entry.tool.name.as_ref(),
            answer,
            &started_at,
            begun.elapsed(),
        ))
        .into())
    }
}

/// Resolves when the system asks this process to end.
async fn asked_to_end() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            return std::future::pending().await;
        };
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
            _ = hup.recv() => {}
        }
    }
    #[cfg(not(unix))]
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Serves until the input ends or the system asks the process to stop. Nothing but protocol messages goes
/// to standard output: every program that a tool starts writes to a pipe.
pub fn serve() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let running = Running::default();
    let server = Server {
        running: running.clone(),
    };
    let ended = runtime.block_on(async {
        let session = async {
            let session = match server.serve(rmcp::transport::stdio()).await {
                Ok(session) => session,
                // A client that says nothing and leaves is no error.
                Err(rmcp::service::ServerInitializeError::ConnectionClosed(_)) => return Ok(()),
                Err(e) => return Err(anyhow::Error::from(e)),
            };
            session.waiting().await?;
            Ok(())
        };
        let ended = tokio::select! {
            ended = session => ended,
            () = asked_to_end() => Ok(()),
        };
        running.end().await;
        ended
    });
    // A read of standard input cannot be interrupted, so nobody waits for it.
    runtime.shutdown_background();
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> Value {
        let entry = registry().iter().find(|e| e.tool.name == name).unwrap();
        let Value::Object(arguments) = arguments else {
            panic!("arguments are an object");
        };
        envelope(name, (entry.call)(arguments), "", Duration::ZERO)
    }

    #[test]
    fn each_tool_has_a_closed_schema_that_says_what_its_arguments_are() {
        for entry in registry() {
            let tool = serde_json::to_value(&entry.tool).unwrap();
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"], "object");
            assert_eq!(schema["additionalProperties"], false);
            for (name, property) in schema["properties"].as_object().unwrap() {
                assert!(property["type"].is_string(), "{name}: {property}");
                assert!(property["description"].is_string(), "{name}: {property}");
                assert!(property.get("format").is_none(), "{name}: {property}");
            }
            assert!(tool["description"].as_str().unwrap().len() > 80);
            assert_eq!(tool["outputSchema"]["type"], "object");
        }
    }

    #[test]
    fn a_wrong_argument_is_refused_by_name() {
        for (name, arguments, says) in [
            ("run_gate", json!({}), "missing field `unit`"),
            ("run_gate", json!({"unit": 3}), "`unit`"),
            (
                "run_gate",
                json!({"unit": "a", "no_proof": true}),
                "`no_proof`",
            ),
            (
                "run_gate",
                json!({"unit": "a", "unseen_inputs": -1}),
                "`unseen_inputs`",
            ),
            (
                "run_gate",
                json!({"unit": "a", "require_proof": "yes"}),
                "`require_proof`",
            ),
            (
                "generate_unit",
                json!({"source": "a", "functions": ["f", 1]}),
                "`functions[1]`",
            ),
            (
                "record_original",
                json!({"unit": "a", "int_low": 1}),
                "go together",
            ),
            (
                "record_original",
                json!({"unit": "a", "int_low": 1, "int_high": 0}),
                "above",
            ),
            (
                "analyze_project",
                json!({"path": ".", "limit": 0}),
                "at least 1",
            ),
            ("toolchain_status", json!({"x": 1}), "`x`"),
        ] {
            let result = call(name, arguments);
            assert_eq!(result["status"], "FAILED", "{result}");
            assert_eq!(result["error"]["code"], "invalid_arguments", "{result}");
            let message = result["error"]["message"].as_str().unwrap();
            assert!(message.contains(says), "{says}: {message}");
        }
    }

    #[test]
    fn every_next_step_names_a_tool() {
        for command in ["new", "record", "refresh", "gate"] {
            let step = Next::Run {
                command,
                arguments: json!({}),
                why: String::new(),
            };
            let named = next(step)["tool"].clone();
            assert!(registry().iter().any(|e| named == *e.tool.name), "{named}");
        }
    }

    #[test]
    fn only_a_good_status_is_no_error() {
        for verdict in Verdict::ALL {
            let result = result(json!({"status": verdict}));
            assert_eq!(result.is_error, Some(!verdict.good()));
        }
    }
}
