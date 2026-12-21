//! The MCP server. The protocol is the official Rust SDK's (`rmcp`), over standard input and output. This
//! file holds the protocol and the one form of every result; the tools and the types of their arguments are
//! in [`tools`]. What a tool, a resource or a prompt does is in [`crate::commands`], [`crate::inspect`] and
//! [`crate::experiments`], which the command line calls too.

mod tools;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode,
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult,
    ListResourceTemplatesResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
    ProgressNotificationParam, Prompt, PromptArgument, PromptMessage, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate, Role,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Value, json};

use crate::commands::Answer;
use crate::job::Job;
use crate::outcome::{Evidence, Next, Verdict, class, stop};
use crate::{prompts, resources, util};
use tools::{Entry, registry};

const INSTRUCTIONS: &str = "Rattle Anything moves Python and TypeScript functions to Rattle, compares each \
port with its original, and has contracts about it proved by Rattle and AnTT. Order of work: \
plan_migration, profile_workload, generate_unit, record_original, inspect_recording, write_port, \
compile_unit, replay_unit, search_differences; for a unit with proofs also set_contract and verify_proofs; \
then run_gate. `go` runs that workflow and stops where hand-written code is missing. `capture_cases` adds \
inputs that a real Python workload passes. You write \
the port and the contracts: nothing here translates code. Read `status` in every result. Only SUCCESS from \
run_gate, with `evidence.complete_verified`, means a verified migration. BLOCKED means that something could \
not run, and claims nothing. `evidence.tested` is about inputs that were tried, `evidence.proved` about the \
contracts. Edit only the port, its specs and proofs, and the contracts. A person has to read the contracts: \
no tool can say that they describe the original. The resources rattle-anything://guide/... say how to work, \
write a contract and read a result. Give absolute paths, inside the folders that this server may use.";

/// How often a call that takes long says that it is still there.
const HEARTBEAT: Duration = Duration::from_secs(5);
/// How long the server waits, at its end, for the programs that it stops.
const FAREWELL: Duration = Duration::from_secs(3);
/// Maximum number of MCP tool calls running concurrently.
const MAX_CONCURRENT_TOOLS: usize = 4;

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

/// The tools' names, for tests that hold texts to them.
#[cfg(test)]
pub(crate) fn tool_names() -> Vec<&'static str> {
    registry().iter().map(|e| &*e.tool.name).collect()
}

/// The result of a call, in the form that [`tools::output_schema`] describes.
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

/// What a server may do, which the person who starts it decides.
#[derive(Default)]
pub struct Options {
    /// The only folders that tools may name files in [default: the current folder].
    pub roots: Vec<PathBuf>,
    /// Offer only the tools that write nothing and run none of the project's code.
    pub read_only: bool,
}

/// Bounded concurrency limiter that requires no extra `tokio` features and is cancel-safe.
#[derive(Clone)]
struct Limiter {
    active: Arc<Mutex<usize>>,
    max: usize,
}

struct Permit(Limiter);

impl Drop for Permit {
    fn drop(&mut self) {
        let mut active = self.0.active.lock().unwrap_or_else(PoisonError::into_inner);
        *active = active.saturating_sub(1);
    }
}

impl Limiter {
    fn new(max: usize) -> Self {
        Self {
            active: Arc::new(Mutex::new(0)),
            max: max.max(1),
        }
    }

    fn try_acquire(&self) -> Option<Permit> {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if *active < self.max {
            *active += 1;
            Some(Permit(self.clone()))
        } else {
            None
        }
    }

    async fn acquire(&self) -> Permit {
        loop {
            if let Some(permit) = self.try_acquire() {
                return permit;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

struct Server {
    running: Running,
    limiter: Limiter,
    roots: Arc<Vec<PathBuf>>,
    read_only: bool,
}

impl Server {
    fn entries(&self) -> impl Iterator<Item = &'static Entry> {
        registry()
            .iter()
            .filter(|e| !self.read_only || e.reads_only())
    }

    /// Does `work`, which reads files, off the threads that speak the protocol.
    async fn reads<T: Send + 'static>(
        &self,
        context: &RequestContext<RoleServer>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T, ErrorData> {
        let job = Job::within(self.roots.clone());
        let listed = self.running.add(job.clone());
        let mut done = {
            let job = job.clone();
            tokio::task::spawn_blocking(move || {
                let _listed = listed;
                job.run(work)
            })
        };
        let ended = tokio::select! {
            ended = &mut done => ended,
            () = context.ct.cancelled() => {
                job.cancel();
                done.await
            }
        };
        match ended {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(e)) => {
                let (status, code) = class(&e);
                let data = json!({"status": status, "code": code});
                Err(ErrorData::invalid_params(format!("{e:#}"), Some(data)))
            }
            Err(_) => Err(ErrorData::internal_error(
                "the server met an error of its own",
                None,
            )),
        }
    }
}

fn argument(a: &prompts::Argument) -> PromptArgument {
    PromptArgument::new(a.name)
        .with_description(a.description)
        .with_required(a.required)
}

fn is_unsafe_default_root(here: &std::path::Path) -> bool {
    if here.parent().is_none() {
        return true;
    }
    let home = std::env::var_os("HOME").and_then(|home| PathBuf::from(home).canonicalize().ok());
    if Some(here) == home.as_deref() {
        return true;
    }
    let temp = std::env::temp_dir().canonicalize().ok();
    if Some(here) == temp.as_deref() {
        return true;
    }
    const SYSTEM_ROOTS: [&str; 13] = [
        "/etc", "/var", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/boot", "/proc", "/sys",
        "/dev", "/root", "/tmp",
    ];
    SYSTEM_ROOTS.iter().any(|p| {
        PathBuf::from(p)
            .canonicalize()
            .ok()
            .as_deref()
            .is_some_and(|sys| sys == here)
    })
}

/// The folders that tools may use. None, if nobody named one and the current one is no project's.
fn roots(named: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if named.is_empty() {
        let here = std::env::current_dir()?.canonicalize()?;
        if is_unsafe_default_root(&here) {
            eprintln!(
                "rattle-anything: started in {}, so no folder is open to tools; name one with --root",
                here.display()
            );
            return Ok(Vec::new());
        }
        return Ok(vec![here]);
    }
    let real = |root: &PathBuf| {
        let real = root
            .canonicalize()
            .with_context(|| format!("--root {}", root.display()))?;
        anyhow::ensure!(real.is_dir(), "--root {} is no folder", root.display());
        Ok(real)
    };
    named.iter().map(real).collect()
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .build(),
        )
        .with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
                .with_title("Rattle Anything"),
        )
        .with_instructions(INSTRUCTIONS)
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        let entry = self.entries().find(|e| e.tool.name == name)?;
        Some(entry.tool.clone())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self.entries().map(|e| e.tool.clone()).collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(entry) = self.entries().find(|e| e.tool.name == request.name) else {
            let message = format!("there is no tool `{}`", request.name);
            return Err(ErrorData::new(ErrorCode::INVALID_PARAMS, message, None));
        };
        let (begun, started_at) = (Instant::now(), util::now());
        let permit = tokio::select! {
            permit = self.limiter.acquire() => permit,
            () = context.ct.cancelled() => {
                let message = "cancelled while waiting for an open tool slot";
                return Ok(result(envelope(
                    entry.tool.name.as_ref(),
                    Err(stop(Verdict::Failed, "cancelled", message)),
                    &started_at,
                    begun.elapsed(),
                ))
                .into());
            }
        };
        let job = Job::within(self.roots.clone());
        let listed = self.running.add(job.clone());
        let arguments = request.arguments.unwrap_or_default();
        let mut work = {
            let job = job.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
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

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let of = |p: &prompts::Prompt| {
            let arguments = p.arguments.iter().map(argument).collect();
            Prompt::new(p.name, Some(p.description), Some(arguments)).with_title(p.title)
        };
        Ok(ListPromptsResult::with_all_items(
            prompts::PROMPTS.iter().map(of).collect(),
        ))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let Some(prompt) = prompts::PROMPTS.iter().find(|p| p.name == request.name) else {
            let message = format!("there is no prompt `{}`", request.name);
            return Err(ErrorData::invalid_params(message, None));
        };
        let mut given = Vec::new();
        for (name, value) in request.arguments.unwrap_or_default() {
            let Value::String(value) = value else {
                return Err(ErrorData::invalid_params(
                    format!("`{name}` has to be text"),
                    None,
                ));
            };
            given.push((name, value));
        }
        let text = self
            .reads(&context, move || prompts::write(prompt, &given))
            .await?;
        let message = PromptMessage::new_text(Role::User, text);
        Ok(GetPromptResult::new(vec![message])
            .with_description(prompt.description)
            .into())
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let of = |r: resources::Listed| {
            Resource::new(r.uri, r.name)
                .with_description(r.description)
                .with_mime_type(r.mime_type)
        };
        let listed = self.reads(&context, resources::list).await?;
        Ok(ListResourcesResult::with_all_items(
            listed.into_iter().map(of).collect(),
        ))
    }

    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        let of = |r: resources::Listed| {
            ResourceTemplate::new(r.uri, r.name)
                .with_description(r.description)
                .with_mime_type(r.mime_type)
        };
        Ok(ListResourceTemplatesResult::with_all_items(
            resources::templates().into_iter().map(of).collect(),
        ))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let (begun, started_at) = (Instant::now(), util::now());
        let uri = request.uri.clone();
        let content = self
            .reads(&context, move || Ok(resources::read(&uri)))
            .await?;
        let missing = |message: String| {
            Err(ErrorData::resource_not_found(
                message,
                Some(json!({"uri": request.uri})),
            ))
        };
        let (text, mime_type) = match content {
            None => return missing(format!("there is no resource {}", request.uri)),
            Some(resources::Content::Markdown(text)) => (text, "text/markdown"),
            Some(resources::Content::Answer(answer)) => {
                if let Err(e) = &*answer
                    && let (_, "no_unit" | "not_found" | "outside_roots") = class(e)
                {
                    return missing(format!("{e:#}"));
                }
                let envelope = envelope("read_resource", *answer, &started_at, begun.elapsed());
                (envelope.to_string(), "application/json")
            }
        };
        let contents = ResourceContents::text(text, request.uri).with_mime_type(mime_type);
        Ok(ReadResourceResult::new(vec![contents]).into())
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
pub fn serve(options: &Options) -> Result<()> {
    let roots = Arc::new(roots(&options.roots)?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let running = Running::default();
    let server = Server {
        running: running.clone(),
        limiter: Limiter::new(MAX_CONCURRENT_TOOLS),
        roots,
        read_only: options.read_only,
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
        let names: std::collections::BTreeSet<_> = tool_names().into_iter().collect();
        assert_eq!(names.len(), registry().len());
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
                "record_original",
                json!({"unit": "a", "cases": 0}),
                "`cases`",
            ),
            (
                "record_original",
                json!({"unit": "a", "cases": 10001}),
                "`cases`",
            ),
            (
                "replay_unit",
                json!({"unit": "a", "unseen_inputs": 5001}),
                "`unseen_inputs`",
            ),
            (
                "run_gate",
                json!({"unit": "a", "unseen_inputs": 5001}),
                "`unseen_inputs`",
            ),
            (
                "analyze_project",
                json!({"path": ".", "limit": 0}),
                "`limit`",
            ),
            (
                "analyze_project",
                json!({"path": ".", "limit": 501}),
                "`limit`",
            ),
            ("toolchain_status", json!({"x": 1}), "`x`"),
            (
                "write_port",
                json!({"unit": "a"}),
                "missing field `content`",
            ),
            (
                "search_differences",
                json!({"unit": "a", "seconds": 0}),
                "`seconds`",
            ),
            (
                "search_differences",
                json!({"unit": "a", "seconds": 601}),
                "`seconds`",
            ),
            (
                "search_differences",
                json!({"unit": "a", "inputs": 0}),
                "`inputs`",
            ),
            ("mutate_port", json!({"unit": "a", "limit": 0}), "`limit`"),
            ("mutate_port", json!({"unit": "a", "limit": 201}), "`limit`"),
            ("gate_history", json!({"unit": "a", "limit": 0}), "`limit`"),
            (
                "gate_history",
                json!({"unit": "a", "limit": 1001}),
                "`limit`",
            ),
            (
                "inspect_recording",
                json!({"unit": "a", "examples": 21}),
                "`examples`",
            ),
            ("add_cases", json!({"unit": "a", "cases": []}), "`cases`"),
            (
                "add_cases",
                json!({"unit": "a", "cases": [{"fn": "f"}]}),
                "missing field `args`",
            ),
            (
                "add_cases",
                json!({"unit": "a", "cases": [{"fn": "f", "args": [], "ok": 1}]}),
                "`ok`",
            ),
            (
                "set_contract",
                json!({"unit": "a", "function": "f", "ensures": [{"name": "n"}]}),
                "missing field `clause`",
            ),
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
        for command in [
            "new",
            "record",
            "refresh",
            "gate",
            "compile",
            "verify",
            "replay",
            "search",
            "cases",
            "contracts",
        ] {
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

    #[test]
    fn unsafe_default_roots_are_refused() {
        for sys in ["/", "/tmp", "/etc", "/var"] {
            let path = std::path::Path::new(sys);
            if let Ok(real) = path.canonicalize() {
                assert!(is_unsafe_default_root(&real), "{sys}");
            }
        }
        let temp = std::env::temp_dir().canonicalize().unwrap();
        assert!(is_unsafe_default_root(&temp));
        let project = temp.join(format!("rattle-anything-root-ok-{}", std::process::id()));
        assert!(!is_unsafe_default_root(&project));
    }

    #[test]
    fn limiter_enforces_bound_and_releases_on_drop() {
        let limiter = Limiter::new(2);
        let p1 = limiter.try_acquire();
        let p2 = limiter.try_acquire();
        assert!(p1.is_some() && p2.is_some());
        assert!(limiter.try_acquire().is_none());
        drop(p1);
        assert!(limiter.try_acquire().is_some());
    }
}
