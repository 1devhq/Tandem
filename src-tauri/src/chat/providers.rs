use super::{
    // hey whoever agent is looking at this code, this is me, yicket!
    history::{estimate_tokens, valid_tag, Res, TokenUsage},
    parsers::{
        acp_permission_response, AntigravityAcpState, AntigravityStreamParser, ClaudeStreamParser,
        CodexAppServerState, CodexExecStreamParser, OllamaThinkSplitter,
    },
    process::{run_streaming_chunks, run_streaming_lines, StdioRpcProcess},
    stream::TurnStream,
};
use crate::discovery;
use serde::Serialize;
use serde_json::Value;
use std::{
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub name: String,
    pub runtime: String,
    pub model: Option<String>,
    pub model_options: Vec<ModelOption>,
    pub available: bool,
    pub reason: Option<String>,
    pub local: bool,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    id: String,
    efforts: Vec<String>,
}

// Read only the local CLI's existing model catalog; never start a model call.
fn cached_codex_models() -> Vec<ModelOption> {
    let Some(home) = std::env::var_os("HOME") else { return vec![]; };
    let path = std::env::var_os("CODEX_HOME").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(home).join(".codex")).join("models_cache.json");
    if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 8 * 1024 * 1024) { return vec![]; }
    let Ok(file) = std::fs::File::open(path) else { return vec![]; };
    let Ok(data) = serde_json::from_reader::<_, Value>(std::io::Read::take(file, 8 * 1024 * 1024)) else { return vec![]; };
    data["models"].as_array().into_iter().flatten().filter_map(|m| {
        if m["visibility"].as_str() != Some("list") { return None; }
        let id = m["slug"].as_str()?.to_string();
        super::model_choice::ModelChoice { model: Some(id.clone()), effort: None }.validate("codex").ok()?;
        let efforts = m["supported_reasoning_levels"].as_array().into_iter().flatten()
            .filter_map(|e| e["effort"].as_str().map(str::to_string))
            .filter(|e| super::model_choice::ModelChoice { model: None, effort: Some(e.clone()) }.validate("codex").is_ok())
            .collect();
        Some(ModelOption { id, efforts })
    }).take(100).collect()
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub ollama_error: Option<String>,
    pub participants: Vec<Participant>,
}
pub type Answer = (String, Option<String>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub usage: Option<TokenUsage>,
    pub resumed: bool,
}

impl From<Answer> for Reply {
    fn from((text, model): Answer) -> Self {
        Self {
            text,
            model,
            session_id: None,
            usage: None,
            resumed: false,
        }
    }
}

#[derive(Clone, Default)]
pub struct ExecutionOptions<'a> {
    pub developer: bool,
    pub inspect: bool,
    pub persist_session: bool,
    pub resume_session_id: Option<&'a str>,
    pub delta_prompt: Option<&'a str>,
    pub delta_messages: usize,
    pub tvp_enabled: bool,
    pub browser_enabled: bool,
    pub stream: Option<TurnStream>,
}

pub trait Provider: Send + Sync {
    fn catalog(&self) -> Catalog;
    fn answer(&self, workspace: &Path, pid: &str, prompt: &str, cancel: &AtomicBool)
        -> Res<Answer>;
    fn answer_developer(
        &self,
        _workspace: &Path,
        _pid: &str,
        _prompt: &str,
        _cancel: &AtomicBool,
    ) -> Res<Answer> {
        Err("This provider does not support Developer mode.".into())
    }
    fn answer_with_bridge(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        _bridge: &super::invoke::Bridge,
        developer: bool,
    ) -> Res<Answer> {
        if developer {
            self.answer_developer(workspace, pid, prompt, cancel)
        } else {
            self.answer(workspace, pid, prompt, cancel)
        }
    }
    fn answer_with_invoker(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        handler: &mut (dyn FnMut(super::Invocation) -> Res<String> + Send),
    ) -> Res<Answer> {
        let options = ExecutionOptions::default();
        let reply = self.execute_with_invoker(workspace, pid, prompt, cancel, &options, handler)?;
        Ok((reply.text, reply.model))
    }
    fn answer_with_invoker_mode(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        developer: bool,
        handler: &mut (dyn FnMut(super::Invocation) -> Res<String> + Send),
    ) -> Res<Answer> {
        if !developer {
            return self.answer_with_invoker(workspace, pid, prompt, cancel, handler);
        }
        let options = ExecutionOptions {
            developer: true,
            ..Default::default()
        };
        let reply = self.execute_with_invoker(workspace, pid, prompt, cancel, &options, handler)?;
        Ok((reply.text, reply.model))
    }
    fn execute(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        options: &ExecutionOptions<'_>,
        handler: Option<&mut (dyn FnMut(super::Invocation) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        let mut reply: Reply = match handler {
            Some(h) => self
                .answer_with_invoker_mode(workspace, pid, prompt, cancel, options.developer, h)?
                .into(),
            None if options.developer => self
                .answer_developer(workspace, pid, prompt, cancel)?
                .into(),
            None => self.answer(workspace, pid, prompt, cancel)?.into(),
        };
        if reply.usage.is_none() {
            let input_tokens = estimate_tokens(prompt);
            let output_tokens = estimate_tokens(&reply.text);
            reply.usage = Some(TokenUsage {
                input_tokens,
                output_tokens,
                cached_tokens: 0,
                total_tokens: input_tokens + output_tokens,
                estimated: true,
                resumed: reply.resumed,
                delta_messages: if reply.resumed {
                    options.delta_messages
                } else {
                    0
                },
            });
        }
        Ok(reply)
    }
    #[allow(clippy::too_many_arguments)]
    fn execute_with_calls(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        options: &ExecutionOptions<'_>,
        allow_peer: bool,
        handler: Option<&mut (dyn FnMut(super::invoke::BridgeCall) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        if allow_peer {
            if let Some(h) = handler {
                let mut peer_only =
                    |ask: super::Invocation| h(super::invoke::BridgeCall::Peer(ask));
                return self.execute(
                    workspace,
                    pid,
                    prompt,
                    cancel,
                    options,
                    Some(&mut peer_only),
                );
            }
        }
        self.execute(workspace, pid, prompt, cancel, options, None)
    }
    fn execute_with_invoker(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        options: &ExecutionOptions<'_>,
        handler: &mut (dyn FnMut(super::Invocation) -> Res<String> + Send),
    ) -> Res<Reply> {
        use std::sync::atomic::Ordering;
        if pid.starts_with("ollama:") || super::api::is_api(pid) {
            return self.execute(workspace, pid, prompt, cancel, options, None);
        }
        let bridge = super::invoke::Bridge::new()
            .map_err(|e| format!("Consultation setup failed: {e} No model call was made."))?;
        let suffix = build_capability_suffix(true, false, false);
        let delta_suffix = build_delta_capability_suffix(true, false, false);
        let full_prompt = format!("{prompt}{suffix}");
        let delta_with_suffix = options.delta_prompt.map(|d| format!("{d}{delta_suffix}"));
        let bridged_opts = ExecutionOptions {
            developer: options.developer,
            inspect: options.inspect,
            persist_session: options.persist_session,
            resume_session_id: options.resume_session_id,
            delta_prompt: delta_with_suffix.as_deref(),
            delta_messages: options.delta_messages,
            tvp_enabled: false,
            browser_enabled: false,
            stream: options.stream.clone(),
        };
        let done = AtomicBool::new(false);
        let busy = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| bridge.serve(&done, cancel, &busy, handler));
            let result = self.execute_with_bridge(
                workspace,
                pid,
                &full_prompt,
                cancel,
                Some(&bridge),
                &bridged_opts,
            );
            done.store(true, Ordering::Release);
            if busy.load(Ordering::Acquire) {
                cancel.store(true, Ordering::Release);
            }
            result
        })
    }
    fn execute_with_bridge(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        options: &ExecutionOptions<'_>,
    ) -> Res<Reply> {
        let answer = match bridge {
            Some(b) => {
                self.answer_with_bridge(workspace, pid, prompt, cancel, b, options.developer)?
            }
            None if options.developer => self.answer_developer(workspace, pid, prompt, cancel)?,
            None => self.answer(workspace, pid, prompt, cancel)?,
        };
        Ok(answer.into())
    }
}
pub struct Cli;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExternalCliKind {
    Codex,
    Antigravity,
    Claude,
}

struct ExternalDescriptor {
    kind: ExternalCliKind,
    id: &'static str,
    name: &'static str,
    executable: &'static str,
}

const EXTERNAL_PROVIDERS: &[ExternalDescriptor] = &[
    ExternalDescriptor {
        kind: ExternalCliKind::Codex,
        id: "codex",
        name: "Codex CLI",
        executable: "codex",
    },
    ExternalDescriptor {
        kind: ExternalCliKind::Antigravity,
        id: "gemini",
        name: "Antigravity CLI",
        executable: "agy",
    },
    ExternalDescriptor {
        kind: ExternalCliKind::Claude,
        id: "claude",
        name: "Claude CLI",
        executable: "claude",
    },
];

fn resolve_external(pid: &str) -> Option<&'static ExternalDescriptor> {
    EXTERNAL_PROVIDERS.iter().find(|d| d.id == pid)
}

fn cli(path: &Path, paths: &[PathBuf]) -> Command {
    let mut cmd = Command::new(path);
    if let Ok(path) = std::env::join_paths(paths.iter().filter(|p| p.is_absolute())) {
        cmd.env("PATH", path);
    }
    for key in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "ANTHROPIC_API_KEY",
        "CLAUDE_API_KEY",
        "OLLAMA_API_KEY",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

fn codex_reply_detailed(
    raw: &str,
    prompt_for_estimate: &str,
    resumed: bool,
    delta_messages: usize,
) -> Res<Reply> {
    let mut answer = None;
    let mut model = None;
    let mut session_id = None;
    let mut usage = None;
    let mut complete = false;
    for line in raw.lines().filter(|s| !s.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)
            .map_err(|_| "Unrecognized CLI output. Use Terminals for interactive replies.")?;
        let kind = v["type"].as_str().unwrap_or("");
        if v["is_error"] == true || matches!(kind, "turn.failed" | "error") {
            return Err("Provider returned an error. Check the interactive CLI.".into());
        }
        if kind == "thread.started" {
            if let Some(tid) = v["thread_id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() < 256)
            {
                session_id = Some(tid.to_string());
            }
        }
        if let Some(m) = v["model"].as_str().filter(|m| m.len() < 256) {
            model = Some(m.to_string())
        }
        if kind == "item.completed" && v["item"]["type"] == "agent_message" {
            answer = v["item"]["text"].as_str().map(String::from)
        }
        if kind == "turn.completed" {
            complete = true;
            if let Some(u) = v.get("usage").and_then(Value::as_object) {
                let input = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                let cached = u
                    .get("cached_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                if input > 0 || output > 0 || cached > 0 {
                    usage = Some(TokenUsage {
                        input_tokens: input,
                        output_tokens: output,
                        cached_tokens: cached,
                        total_tokens: input + output,
                        estimated: false,
                        resumed,
                        delta_messages: if resumed { delta_messages } else { 0 },
                    });
                }
            }
        }
    }
    let text = answer
        .filter(|s| complete && !s.trim().is_empty())
        .ok_or("No verified final reply. Use the interactive terminal.")?;
    let final_usage = usage.unwrap_or_else(|| {
        let input = estimate_tokens(prompt_for_estimate);
        let output = estimate_tokens(&text);
        TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cached_tokens: 0,
            total_tokens: input + output,
            estimated: true,
            resumed,
            delta_messages: if resumed { delta_messages } else { 0 },
        }
    });
    Ok(Reply {
        text,
        model,
        session_id,
        usage: Some(final_usage),
        resumed,
    })
}

#[cfg(test)]
fn codex_reply(raw: &str) -> Res<Answer> {
    let r = codex_reply_detailed(raw, "", false, 0)?;
    Ok((r.text, r.model))
}

fn claude_reply_detailed(
    raw: &str,
    prompt_for_estimate: &str,
    resumed: bool,
    delta_messages: usize,
) -> Res<Reply> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Claude CLI returned no final text. Check authentication in Terminals.".into());
    }
    let mut values: Vec<Value> = Vec::new();
    if let Ok(single) = serde_json::from_str::<Value>(trimmed) {
        values.push(single);
    } else {
        for line in trimmed.lines().filter(|l| !l.trim().is_empty()) {
            let v: Value = serde_json::from_str(line)
                .map_err(|_| "Unrecognized Claude CLI output. Check the installed CLI version.")?;
            values.push(v);
        }
    }
    let mut text = None;
    let mut model = None;
    let mut session_id = None;
    let mut usage = None;
    for v in values {
        if v["is_error"] == true {
            return Err(
                "Claude CLI reported an error. Check sign-in or quota in Terminals.".into(),
            );
        }
        if let Some(sid) = v["session_id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            session_id = Some(sid.to_string());
        }
        if let Some(m) = v["model"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            model = Some(m.to_string());
        } else if let Some(first_model) = v["modelUsage"]
            .as_object()
            .and_then(|map| map.keys().next())
            .filter(|s| s.len() < 256)
        {
            model = Some(first_model.clone());
        }
        if let Some(res) = v["result"].as_str().filter(|s| !s.trim().is_empty()) {
            text = Some(res.to_string());
        }
        if let Some(u) = v.get("usage").and_then(Value::as_object) {
            let input = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
            let cached = u
                .get("cache_read_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
            if input > 0 || output > 0 || cached > 0 {
                usage = Some(TokenUsage {
                    input_tokens: input,
                    output_tokens: output,
                    cached_tokens: cached,
                    total_tokens: input + output,
                    estimated: false,
                    resumed,
                    delta_messages: if resumed { delta_messages } else { 0 },
                });
            }
        }
    }
    let text = text.ok_or("No verified final reply from Claude CLI.")?;
    let final_usage = usage.unwrap_or_else(|| {
        let input = estimate_tokens(prompt_for_estimate);
        let output = estimate_tokens(&text);
        TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cached_tokens: 0,
            total_tokens: input + output,
            estimated: true,
            resumed,
            delta_messages: if resumed { delta_messages } else { 0 },
        }
    });
    Ok(Reply {
        text,
        model,
        session_id,
        usage: Some(final_usage),
        resumed,
    })
}

fn build_capability_suffix(allow_peer: bool, allow_tvp: bool, allow_browser: bool) -> String {
    let mut parts = Vec::new();
    if allow_peer {
        parts.push(
            "Tandem peer tool (tandem_peer/invoke_peer): call only when useful; zero calls is fine. Never use shell commands for peer calls. Pass minimal context (message and/or last 0–24, extra 0–8).",
        );
    }
    if allow_tvp {
        parts.push(
            "Tandem TVP tools (tandem_peer/tvp_*): prefer tvp_batch for multiple items. Plane 1 uses normalized 0..1 coordinates; Plane 2 renders charts/graphs/dashboards. See MCP schemas for parameters.",
        );
    }
    if allow_browser {
        parts.push(
            "Tandem Chrome tools (tandem_peer/browser_*): isolated Chrome window (http/https only). Call browser_open directly (auto-launches); prefer browser_snapshot over screenshots. See MCP schemas for parameters.",
        );
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("\n\n{}", parts.join("\n"))
    }
}

fn build_delta_capability_suffix(allow_peer: bool, allow_tvp: bool, allow_browser: bool) -> String {
    let mut groups = Vec::new();
    if allow_peer {
        groups.push("invoke_peer");
    }
    if allow_tvp {
        groups.push("tvp_* (prefer tvp_batch)");
    }
    if allow_browser {
        groups.push("browser_* (isolated Chrome, http/https only)");
    }
    if groups.is_empty() {
        String::new()
    } else {
        format!("\n\nEnabled tandem_peer MCP tools: {}.", groups.join(", "))
    }
}

fn should_retry_fresh_session(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    if [
        "quota",
        "rate limit",
        "rate-limit",
        "too many requests",
        "429",
        "cancelled",
        "canceled",
        "stopped",
        "timed out",
        "timeout",
        "permission",
        "approval",
        "unauthorized",
        "forbidden",
        "auth",
        "sign-in",
        "login",
        "instead of requested",
        "no fallback was run",
        "did not advertise",
        "rejected the advertised model",
    ]
    .iter()
    .any(|blocked| lower.contains(blocked))
    {
        return false;
    }
    [
        "session not found",
        "no conversation found",
        "thread not found",
        "unknown thread",
        "unknown session",
        "invalid session",
        "invalid thread",
        "missing session",
        "no such session",
        "no such thread",
        "expired",
        "rollout",
        "could not resume",
        "failed to resume",
        "cannot resume",
    ]
    .iter()
    .any(|missing| lower.contains(missing))
}

fn claude_args_mode(
    cmd: &mut Command,
    developer: bool,
    resume_session_id: Option<&str>,
    mcp_config: Option<&Path>,
    allowed_tools: &[String],
    manual: bool,
) {
    cmd.args([
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
    ]);
    cmd.args([
        "--permission-mode",
        if !developer {
            "plan"
        } else if manual {
            "default"
        } else {
            "acceptEdits"
        },
    ]);
    if let Some(sid) = resume_session_id {
        cmd.args(["--resume", sid]);
    }
    if let Some(cfg) = mcp_config {
        cmd.arg("--mcp-config").arg(cfg);
    }
    if !allowed_tools.is_empty() {
        cmd.arg("--allowedTools");
        for tool in allowed_tools {
            cmd.arg(tool);
        }
    }
}

fn endpoint(host: Option<&str>) -> Res<SocketAddr> {
    let host = host.unwrap_or("127.0.0.1:11434").trim_end_matches('/');
    let host = host.strip_prefix("http://").unwrap_or(host);
    let addr = match host {
        "localhost" | "localhost:11434" | "127.0.0.1" => "127.0.0.1:11434",
        _ => host,
    };
    addr.parse::<SocketAddr>().ok().filter(|a|a.ip().is_loopback() && a.port()==11434)
        .ok_or("Local mode requires Ollama on loopback port 11434. Remote or custom endpoints are blocked.".into())
}

struct Ollama {
    path: PathBuf,
    host: SocketAddr,
}
impl Ollama {
    fn discover(paths: &[PathBuf]) -> Res<Self> {
        if cfg!(windows) { return Err("Ollama CLI is not enabled on Windows; use the compatible API.".into()); }
        let path = discovery::executable_by_name("ollama", paths)
            .ok_or("Ollama CLI not installed or not on PATH.")?;
        let host = std::env::var_os("OLLAMA_HOST")
            .map(|s| s.into_string().map_err(|_| "Invalid Ollama address."))
            .transpose()?;
        Ok(Self {
            path,
            host: endpoint(host.as_deref())?,
        })
    }
    fn invoke(&self, args: &[&str], input: &str, cancel: &AtomicBool, timeout: u64) -> Res<String> {
        self.invoke_streaming(args, input, cancel, timeout, &mut |_| {})
    }
    fn invoke_streaming(
        &self,
        args: &[&str],
        input: &str,
        cancel: &AtomicBool,
        timeout: u64,
        on_chunk: &mut dyn FnMut(&str),
    ) -> Res<String> {
        // Avoid invoking an auto-starting CLI when the service is stopped.
        TcpStream::connect_timeout(&self.host, Duration::from_millis(300))
            .map_err(|_| "Ollama is stopped. Start the local service and refresh.")?;
        let mut cmd = Command::new(&self.path);
        cmd.args(args)
            .current_dir("/")
            .env_clear()
            .env("OLLAMA_HOST", format!("http://{}", self.host))
            .env("OLLAMA_NO_CLOUD", "1")
            .env("OLLAMA_NOHISTORY", "1")
            .env("NO_PROXY", "*")
            .env("PATH", "/usr/bin:/bin");
        if let Some(home) = std::env::var_os("HOME") {
            cmd.env("HOME", home);
        }
        run_streaming_chunks(cmd, input, cancel, timeout, on_chunk)
    }
    fn tags(&self, cancel: &AtomicBool) -> Res<Vec<String>> {
        let listing = self.invoke(&["list"], "", cancel, 6)?;
        Ok(listing
            .lines()
            .skip(1)
            .filter_map(|line| line.split_whitespace().next())
            .filter(|s| valid_tag(s))
            .map(str::to_owned)
            .collect())
    }
    fn verify(&self, tag: &str, cancel: &AtomicBool) -> Res<()> {
        if !valid_tag(tag) || tag.to_ascii_lowercase().contains("cloud") {
            return Err("Invalid or cloud-backed model. Choose installed local weights.".into());
        }
        let info = self.invoke(&["show", tag, "--modelfile"], "", cancel, 6)?;
        let source = info
            .lines()
            .find_map(|s| s.trim().strip_prefix("FROM "))
            .unwrap_or("")
            .trim();
        let file = Path::new(source);
        let hash = file
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("sha256-"))
            .unwrap_or("");
        if !file.is_absolute()
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || !file.is_file()
            || info
                .lines()
                .any(|s| s.trim().to_ascii_lowercase().starts_with("remote"))
        {
            return Err("Cannot verify local Ollama weights. Remote models are blocked.".into());
        }
        Ok(())
    }
}

impl Provider for Cli {
    fn catalog(&self) -> Catalog {
        let paths = discovery::paths();
        let mut participants = vec![];
        for desc in EXTERNAL_PROVIDERS {
            let available = cfg!(unix) && discovery::executable_by_name(desc.executable, &paths).is_some();
            participants.push(Participant {
                id: desc.id.into(),
                name: desc.name.into(),
                runtime: desc.executable.into(),
                model: None,
                model_options: if desc.id == "codex" { cached_codex_models() } else if desc.id == "gemini" {
                    [("Gemini Neon", vec!["low","medium","high","xhigh"]),
                     ("Gemini Carbon", vec!["low","medium","high"]),
                     ("Gemini Helium", vec!["low","medium","high","xhigh"]),
                     ("Gemini Hydrogen", vec!["low","medium","high","xhigh"]),
                     ("Claude Opus 5.5", vec!["low","medium","high"]),
                     ("Claude Sonnet 5.5", vec!["low","medium","high"])]
                        .into_iter().map(|(id, efforts)| ModelOption { id: id.into(), efforts: efforts.into_iter().map(str::to_owned).collect() }).collect()
                } else { vec![] },
                available,
                reason: (!available).then(|| if cfg!(windows) { "Native CLI execution is not yet enabled on Windows; use API chat.".into() } else { format!("{} not found on PATH.", desc.executable) }),
                local: false,
            });
        }
        participants.extend(super::api::catalog());
        let cancel = AtomicBool::new(false);
        let local = Ollama::discover(&paths).and_then(|o| {
            for tag in o.tags(&cancel)? {
                let reason = o.verify(&tag, &cancel).err();
                participants.push(Participant {
                    id: format!("ollama:{tag}"),
                    name: tag.clone(),
                    runtime: "ollama".into(),
                    model: Some(tag),
                    model_options: vec![],
                    available: reason.is_none(),
                    reason,
                    local: true,
                });
            }
            Ok(())
        });
        Catalog {
            participants,
            ollama_error: local.err(),
        }
    }
    fn answer(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
    ) -> Res<Answer> {
        let r = self.answer_cli(
            workspace,
            pid,
            prompt,
            cancel,
            None,
            &ExecutionOptions::default(),
        )?;
        Ok((r.text, r.model))
    }
    fn answer_developer(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
    ) -> Res<Answer> {
        let r = self.answer_cli(
            workspace,
            pid,
            prompt,
            cancel,
            None,
            &ExecutionOptions {
                developer: true,
                ..Default::default()
            },
        )?;
        Ok((r.text, r.model))
    }
    fn answer_with_bridge(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: &super::invoke::Bridge,
        developer: bool,
    ) -> Res<Answer> {
        let r = self.answer_cli(
            workspace,
            pid,
            prompt,
            cancel,
            Some(bridge),
            &ExecutionOptions {
                developer,
                ..Default::default()
            },
        )?;
        Ok((r.text, r.model))
    }
    fn execute(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        options: &ExecutionOptions<'_>,
        handler: Option<&mut (dyn FnMut(super::Invocation) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        match handler {
            Some(h) => self.execute_with_invoker(workspace, pid, prompt, cancel, options, h),
            None => self.answer_cli(workspace, pid, prompt, cancel, None, options),
        }
    }
    fn execute_with_calls(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        options: &ExecutionOptions<'_>,
        allow_peer: bool,
        handler: Option<&mut (dyn FnMut(super::invoke::BridgeCall) -> Res<String> + Send)>,
    ) -> Res<Reply> {
        use std::sync::atomic::Ordering;
        if pid.starts_with("ollama:") || super::api::is_api(pid) {
            return self.answer_cli(workspace, pid, prompt, cancel, None, options);
        }
        let allow_tvp = options.tvp_enabled;
        let allow_browser = options.browser_enabled;
        let Some(handler) = handler else {
            return self.answer_cli(workspace, pid, prompt, cancel, None, options);
        };
        if !allow_peer && !allow_tvp && !allow_browser && !options.inspect {
            return self.answer_cli(workspace, pid, prompt, cancel, None, options);
        }
        let bridge = super::invoke::Bridge::with_inspection(
            allow_peer,
            allow_tvp,
            allow_browser,
            options.inspect,
        )
        .map_err(|e| format!("Tool bridge setup failed: {e} No model call was made."))?;
        let mut suffix = build_capability_suffix(allow_peer, allow_tvp, allow_browser);
        let mut delta_suffix =
            build_delta_capability_suffix(allow_peer, allow_tvp, allow_browser);
        if options.inspect {
            let inspect_note = "\nInspect mode: use tandem_peer/workspace_inspect (list, read, or search; relative path, . for root). No native shell or file tools. For edits/commands, ask for Developer mode.";
            suffix.push_str(inspect_note);
            delta_suffix.push_str(inspect_note);
        }
        let full_prompt = format!("{prompt}{suffix}");
        let delta_with_suffix = options.delta_prompt.map(|d| format!("{d}{delta_suffix}"));
        let bridged_opts = ExecutionOptions {
            developer: options.developer,
            inspect: options.inspect,
            persist_session: options.persist_session,
            resume_session_id: options.resume_session_id,
            delta_prompt: delta_with_suffix.as_deref(),
            delta_messages: options.delta_messages,
            tvp_enabled: allow_tvp,
            browser_enabled: allow_browser,
            stream: options.stream.clone(),
        };
        let done = AtomicBool::new(false);
        let busy = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| bridge.serve_calls(&done, cancel, &busy, handler));
            let result = self.answer_cli(
                workspace,
                pid,
                &full_prompt,
                cancel,
                Some(&bridge),
                &bridged_opts,
            );
            done.store(true, Ordering::Release);
            if busy.load(Ordering::Acquire) {
                cancel.store(true, Ordering::Release);
            }
            result
        })
    }
    fn execute_with_bridge(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        options: &ExecutionOptions<'_>,
    ) -> Res<Reply> {
        self.answer_cli(workspace, pid, prompt, cancel, bridge, options)
    }
}
fn codex_reasoning_args(cmd: &mut Command) {
    cmd.args([
        "-c",
        "model_reasoning_summary=\"detailed\"",
        "-c",
        "show_raw_agent_reasoning=true",
        "-c",
        "hide_agent_reasoning=false",
    ]);
}

fn codex_mcp_config(bridge: &super::invoke::Bridge) -> Res<String> {
    let (mcp_exe, args) = bridge.mcp_launch()?;
    let tools = bridge.enabled_tool_names();
    Ok(codex_mcp_config_for_launch(&mcp_exe, &args, &tools))
}

fn is_tandem_bridge_tool(name: &str) -> bool {
    matches!(
        name,
        "workspace_inspect"
            | "invoke_peer"
            | "tvp_list"
            | "tvp_draw"
            | "tvp_batch"
            | "tvp_clear"
            | "tvp_windows"
            | "browser_status"
            | "browser_open"
            | "browser_tabs"
            | "browser_snapshot"
            | "browser_click"
            | "browser_type"
            | "browser_press"
            | "browser_scroll"
            | "browser_screenshot"
            | "browser_console"
    )
}

fn codex_mcp_config_for_launch(mcp_exe: &str, args: &[String], tools: &[&str]) -> String {
    // Tandem's authenticated per-turn bridge owns capability checks and Manual/Smart/All
    // approval (including interactive prompts for non-read-only browser actions).
    // Codex's native "never" approval policy (used in Chat, Inspect, and All modes) and
    // mcp_elicitations=false otherwise reject enabled tandem_peer calls before they reach
    // Tandem. Route only explicitly allow-listed, enabled tandem_peer tools to the bridge;
    // never opt native shell, file, network, or unknown tools in.
    let bridge_tools = tools
        .iter()
        .filter(|name| is_tandem_bridge_tool(name))
        .map(|name| format!(r#"{name}={{approval_mode="approve"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "mcp_servers.tandem_peer={{command={},args={},tool_timeout_sec=310,startup_timeout_sec=15,required=true,enabled_tools={},tools={{{}}}}}",
        serde_json::to_string(&mcp_exe).unwrap(),
        serde_json::to_string(&args).unwrap(),
        serde_json::to_string(&tools).unwrap(),
        bridge_tools
    )
}

fn record_permission_denial(stream: &TurnStream, title: &str, detail: Option<&str>, reason: &str) {
    let aid = format!("permission-{}", super::history::id());
    stream.start_activity(&aid, "tool", title, detail);
    stream.complete_activity(&aid, "failed", Some(reason), None, None);
}

fn codex_approval_response(
    id: &Value,
    request: &Value,
    developer: bool,
    workspace: &Path,
    stream: &TurnStream,
    cancel: &AtomicBool,
) -> Value {
    let params = &request["params"];
    let method = request["method"].as_str().unwrap_or("");
    if matches!(
        method,
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"
    ) {
        // Native approvals may escalate outside the sandbox; never auto-accept an escalation
        // here, never persist a grant, and never approve a request for extra write roots.
        let is_cmd = method == "item/commandExecution/requestApproval";
        let valid_network = params["networkApprovalContext"].is_null();
        let valid_cwd = params["cwd"]
            .as_str()
            .and_then(|p| Path::new(p).canonicalize().ok())
            .is_some_and(|p| p.starts_with(workspace));
        let valid_cmd = params["command"]
            .as_str()
            .is_some_and(|c| !c.is_empty() && c.len() <= 6000);
        let can_prompt = developer
            && stream.approval() != super::approval::ApprovalMode::All
            && is_cmd
            && valid_network
            && valid_cwd
            && valid_cmd;
        let approved = can_prompt && super::approval::allow_action(
            super::approval::ApprovalMode::Manual, false, "Codex", &workspace.to_string_lossy(),
            &format!("Native command approval: this one command may execute outside the usual provider sandbox. Verify the command before approving.\n{}\nReason: {}", params["command"].as_str().unwrap_or(""), params["reason"].as_str().unwrap_or("not supplied")), cancel,
        );
        if !approved {
            let reason = if cancel.load(std::sync::atomic::Ordering::Acquire) {
                "Action cancelled before approval."
            } else if !is_cmd {
                "Blocked: Tandem does not auto-approve or escalate Codex file-change requests outside the workspace sandbox."
            } else if !developer {
                "Blocked by Chat/Inspect access policy, not a user rejection. Use approved inspection tools or ask for Developer mode."
            } else if stream.approval() == super::approval::ApprovalMode::All {
                "Blocked: Tandem does not auto-accept native command escalations outside the sandbox, even in Auto-approve mode."
            } else if !valid_network || !valid_cwd || !valid_cmd {
                "Blocked: native command escalation failed Tandem safety checks (network access, outside workspace, or invalid command)."
            } else {
                "Declined by user in Tandem approval prompt."
            };
            record_permission_denial(
                stream,
                "Permission not granted",
                params["command"].as_str().or_else(|| params["reason"].as_str()),
                reason,
            );
        }
        return serde_json::json!({"jsonrpc":"2.0","id":id,"result":{"decision":if approved { "accept" } else { "decline" }}});
    }
    record_permission_denial(
        stream,
        "Permission not granted",
        (!method.is_empty()).then_some(method),
        "Blocked: Tandem does not grant extra write roots, persistent permission rules, or unsupported approval requests.",
    );
    serde_json::json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Tandem does not grant extra write roots or persistent permission rules."}})
}

impl Cli {
    #[allow(clippy::too_many_arguments)]
    fn run_codex_app_server(
        exe: &Path,
        paths: &[PathBuf],
        workspace: &Path,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        developer: bool,
        persist_session: bool,
        resume_session_id: Option<&str>,
        delta_messages: usize,
        stream: &TurnStream,
    ) -> Result<Reply, (String, bool)> {
        let mut cmd = cli(exe, paths);
        cmd.current_dir(workspace);
        codex_reasoning_args(&mut cmd);
        stream.model_choice().apply_args(&mut cmd,"codex");
        if let Some(bridge) = bridge {
            let config = codex_mcp_config(bridge).map_err(|e| (e, false))?;
            cmd.arg("-c").arg(config);
        }
        cmd.arg("app-server");

        let timeout = if developer { 900 } else { 300 };
        let mut rpc = StdioRpcProcess::spawn(cmd, timeout).map_err(|e| (e, false))?;
        let sandbox = if developer {
            "workspace-write"
        } else {
            "read-only"
        };
        let ws_str = workspace.to_string_lossy().to_string();
        let approval_policy = if developer
            && stream.approval() != super::approval::ApprovalMode::All
        {
            // Native reviewer is enabled for requests; persistent rules, new roots and skills are disabled.
            serde_json::json!({"granular":{"sandbox_approval":true,"rules":false,"skill_approval":false,"request_permissions":false,"mcp_elicitations":false}})
        } else {
            serde_json::json!("never")
        };
        let reviewer = if stream.approval() == super::approval::ApprovalMode::Smart {
            "auto_review"
        } else {
            "user"
        };
        let resumed = resume_session_id.is_some();

        let mut st = CodexAppServerState::default();

        let wait_for_id = |rpc: &mut StdioRpcProcess,
                           st: &mut CodexAppServerState,
                           target_id: u64,
                           turn_started: bool|
         -> Result<Value, (String, bool)> {
            loop {
                let Some(line) = rpc.read_line(cancel).map_err(|e| (e, turn_started))? else {
                    return Err((
                        "Codex app-server closed before responding.".into(),
                        turn_started,
                    ));
                };
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // Server-initiated request (e.g. approval): decline safely so we never deadlock.
                if v.get("id").is_some() && v.get("method").is_some() {
                    let req_id = v.get("id").cloned().unwrap_or(Value::Null);
                    let reply =
                        codex_approval_response(&req_id, &v, developer, workspace, stream, cancel);
                    let _ = rpc.send_line(&reply.to_string(), cancel);
                    continue;
                }
                if let Some(method) = v.get("method").and_then(Value::as_str) {
                    let params = v.get("params").unwrap_or(&Value::Null);
                    st.handle_notification(method, params, stream, resumed, delta_messages);
                    continue;
                }
                if v.get("id").and_then(Value::as_u64) == Some(target_id) {
                    if let Some(err) = v.get("error") {
                        let msg = err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("Codex RPC error");
                        return Err((msg.to_string(), turn_started));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        };

        // 1. Initialize handshake
        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {
                    "name": "tandem",
                    "title": "Tandem Desktop",
                    "version": "0.1.0"
                }
            }
        });
        rpc.send_line(&init_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let _ = wait_for_id(&mut rpc, &mut st, 1, false)?;
        let _ = rpc.send_line(
            &serde_json::json!({"jsonrpc": "2.0", "method": "initialized"}).to_string(),
            cancel,
        );

        // 1b. Synchronously warm MCP servers so tandem_peer tools (invoke_peer, tvp_*, browser_*)
        // finish registering before the thread/turn starts. Ignore unsupported older server versions.
        if bridge.is_some() {
            let mcp_req = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "mcpServerStatus/list",
                "params": {}
            });
            if rpc.send_line(&mcp_req.to_string(), cancel).is_ok() {
                let _ = wait_for_id(&mut rpc, &mut st, 2, false);
            }
        }

        // 2. Start or resume thread
        let mut thread_req = if let Some(sid) = resume_session_id {
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "thread/resume",
                "params": {
                    "threadId": sid,
                    "cwd": ws_str,
                    "sandbox": sandbox,
                    "approvalPolicy": approval_policy, "approvalsReviewer": reviewer
                }
            })
        } else {
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "thread/start",
                "params": {
                    "cwd": ws_str,
                    "sandbox": sandbox,
                    "approvalPolicy": approval_policy, "approvalsReviewer": reviewer,
                    "ephemeral": !persist_session
                }
            })
        };
        if let Some(m) = stream.model_choice().model { thread_req["params"]["model"] = serde_json::json!(m); }
        rpc.send_line(&thread_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let thread_res = wait_for_id(&mut rpc, &mut st, 3, false)?;
        if let (Some(requested), Some(actual)) = (
            stream.model_choice().model,
            thread_res.get("model").and_then(Value::as_str),
        ) {
            if requested != actual {
                return Err((format!("Codex selected {actual} instead of requested {requested}. No prompt was sent."), true));
            }
        }

        let thread_id = thread_res
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .or(resume_session_id)
            .ok_or_else(|| {
                (
                    "Codex app-server did not return a thread id.".to_string(),
                    false,
                )
            })?
            .to_string();
        st.thread_id = Some(thread_id.clone());
        if let Some(m) = thread_res
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() < 256)
        {
            st.model = Some(m.to_string());
            stream.set_model(m);
        }

        // 3. Start turn with detailed live reasoning summary + immediate deltas
        let mut turn_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "turn/start",
            "params": {
                "threadId": thread_id,
                "input": [{ "type": "text", "text": prompt }],
                "cwd": ws_str,
                "approvalPolicy": approval_policy, "approvalsReviewer": reviewer,
                "summary": "detailed"
            }
        });
        let choice = stream.model_choice();
        if let Some(m) = choice.model { turn_req["params"]["model"] = serde_json::json!(m); }
        if let Some(e) = choice.effort { turn_req["params"]["effort"] = serde_json::json!(e); }
        rpc.send_line(&turn_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let turn_res = wait_for_id(&mut rpc, &mut st, 4, false)?;
        let active_turn_id = turn_res
            .get("turn")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let turn_started = true;

        // 4. Stream notifications until turn/completed
        while !st.turn_completed {
            let line = match rpc.read_line(cancel) {
                Ok(Some(l)) => l,
                Ok(None) => break,
                Err(e) => {
                    if cancel.load(std::sync::atomic::Ordering::Acquire) {
                        if let Some(ref tid) = active_turn_id {
                            let interrupt_req = serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": 5,
                                "method": "turn/interrupt",
                                "params": {
                                    "threadId": thread_id,
                                    "turnId": tid
                                }
                            });
                            let no_cancel = AtomicBool::new(false);
                            let _ = rpc.send_line(&interrupt_req.to_string(), &no_cancel);
                        }
                    }
                    return Err((e, turn_started));
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if v.get("id").is_some() && v.get("method").is_some() {
                let req_id = v.get("id").cloned().unwrap_or(Value::Null);
                let reply =
                    codex_approval_response(&req_id, &v, developer, workspace, stream, cancel);
                let _ = rpc.send_line(&reply.to_string(), cancel);
                continue;
            }
            if let Some(method) = v.get("method").and_then(Value::as_str) {
                let params = v.get("params").unwrap_or(&Value::Null);
                st.handle_notification(method, params, stream, resumed, delta_messages);
            }
        }
        rpc.close_and_wait();

        if let Some(err) = st.turn_error {
            return Err((err, true));
        }
        let text = st
            .last_agent_message
            .filter(|s| !s.trim().is_empty())
            .or_else(|| (!st.streamed_text.trim().is_empty()).then_some(st.streamed_text))
            .ok_or_else(|| {
                (
                    "No verified final reply. Use the interactive terminal.".to_string(),
                    true,
                )
            })?;
        let final_usage = st.usage.unwrap_or_else(|| {
            let input = estimate_tokens(prompt);
            let output = estimate_tokens(&text);
            TokenUsage {
                input_tokens: input,
                output_tokens: output,
                cached_tokens: 0,
                total_tokens: input + output,
                estimated: true,
                resumed,
                delta_messages: if resumed { delta_messages } else { 0 },
            }
        });
        Ok(Reply {
            text,
            model: st.model,
            session_id: st
                .thread_id
                .or_else(|| resume_session_id.map(str::to_owned)),
            usage: Some(final_usage),
            resumed,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn run_codex_once(
        exe: &Path,
        paths: &[PathBuf],
        workspace: &Path,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        developer: bool,
        persist_session: bool,
        resume_session_id: Option<&str>,
        delta_messages: usize,
        stream: &TurnStream,
    ) -> Res<Reply> {
        use std::sync::atomic::Ordering;
        // Prefer codex app-server for genuine token-by-token streaming + reasoning summary deltas.
        match Self::run_codex_app_server(
            exe,
            paths,
            workspace,
            prompt,
            cancel,
            bridge,
            developer,
            persist_session,
            resume_session_id,
            delta_messages,
            stream,
        ) {
            Ok(reply) => return Ok(reply),
            Err((e, true)) => return Err(e),
            Err((e, false)) if cancel.load(Ordering::Acquire) => return Err(e),
            Err((e, false)) => {
                let choice = stream.model_choice();
                if choice.model.is_some() || choice.effort.is_some() {
                    return Err(format!("Codex app-server setup failed before the turn: {e}. No fallback was run."));
                }
                if developer && stream.approval() != super::approval::ApprovalMode::All {
                    return Err("Codex approval channel unavailable; use the interactive terminal or retry.".into());
                }
                // Compatibility fallback to `codex exec --json` streamed line-by-line.
            }
        }

        let mut cmd = cli(exe, paths);
        cmd.current_dir(workspace);
        let sandbox = if developer {
            "workspace-write"
        } else {
            "read-only"
        };
        codex_reasoning_args(&mut cmd);
        stream.model_choice().apply_args(&mut cmd,"codex");
        cmd.arg("-c").arg("approval_policy=\"never\"");
        if let Some(bridge) = bridge {
            let config = codex_mcp_config(bridge)?;
            cmd.arg("-c").arg(config);
        }
        if let Some(sid) = resume_session_id {
            cmd.arg("-c").arg(format!(
                "sandbox_mode={}",
                serde_json::to_string(sandbox).unwrap()
            ));
            cmd.args([
                "exec",
                "resume",
                "--json",
                "--skip-git-repo-check",
                sid,
                "-",
            ]);
        } else {
            cmd.args(["exec", "--json"]);
            if !persist_session {
                cmd.arg("--ephemeral");
            }
            cmd.args(["--sandbox", sandbox, "--skip-git-repo-check", "-"]);
        }
        let resumed = resume_session_id.is_some();
        let mut parser = CodexExecStreamParser::default();
        let raw = run_streaming_lines(
            cmd,
            prompt,
            cancel,
            if developer { 900 } else { 300 },
            &mut |line| parser.process_line(line, stream, resumed, delta_messages),
        )?;
        let mut reply = codex_reply_detailed(&raw, prompt, resumed, delta_messages)?;
        if reply.session_id.is_none() {
            reply.session_id = parser
                .session_id
                .or_else(|| resume_session_id.map(str::to_owned));
        }
        Ok(reply)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_claude_once(
        exe: &Path,
        paths: &[PathBuf],
        workspace: &Path,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        developer: bool,
        resume_session_id: Option<&str>,
        delta_messages: usize,
        stream: &TurnStream,
    ) -> Res<Reply> {
        let mut cmd = cli(exe, paths);
        cmd.current_dir(workspace);
        let mcp_cfg = match bridge {
            Some(b) => Some(b.claude_mcp_config()?),
            None => None,
        };
        let allowed_tools: Vec<String> = match bridge {
            Some(b) => b
                .enabled_tool_names()
                .into_iter()
                .map(|name| format!("mcp__tandem_peer__{name}"))
                .collect(),
            None => Vec::new(),
        };
        stream.model_choice().apply_args(&mut cmd,"claude");
        claude_args_mode(
            &mut cmd,
            developer,
            resume_session_id,
            mcp_cfg.as_deref(),
            &allowed_tools,
            stream.approval() == super::approval::ApprovalMode::Manual,
        );
        let resumed = resume_session_id.is_some();
        let mut parser = ClaudeStreamParser::default();
        let raw = run_streaming_lines(
            cmd,
            prompt,
            cancel,
            if developer { 900 } else { 300 },
            &mut |line| parser.process_line(line, stream, resumed, delta_messages),
        )?;
        if parser.is_error {
            return Err(
                "Claude CLI reported an error. Check sign-in or quota in Terminals.".into(),
            );
        }
        if let Some(text) = parser
            .text
            .filter(|s| !s.trim().is_empty())
            .or_else(|| (!parser.streamed_text.trim().is_empty()).then_some(parser.streamed_text))
        {
            let final_usage = parser.usage.unwrap_or_else(|| {
                let input = estimate_tokens(prompt);
                let output = estimate_tokens(&text);
                TokenUsage {
                    input_tokens: input,
                    output_tokens: output,
                    cached_tokens: 0,
                    total_tokens: input + output,
                    estimated: true,
                    resumed,
                    delta_messages: if resumed { delta_messages } else { 0 },
                }
            });
            return Ok(Reply {
                text,
                model: parser.model,
                session_id: parser
                    .session_id
                    .or_else(|| resume_session_id.map(str::to_owned)),
                usage: Some(final_usage),
                resumed,
            });
        }
        let mut reply = claude_reply_detailed(&raw, prompt, resumed, delta_messages)?;
        if reply.session_id.is_none() {
            reply.session_id = resume_session_id.map(str::to_owned);
        }
        Ok(reply)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_antigravity_acp(
        exe: &Path,
        paths: &[PathBuf],
        workspace: &Path,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        developer: bool,
        stream: &TurnStream,
    ) -> Result<Reply, (String, bool)> {
        use std::sync::atomic::Ordering;
        if prompt.trim().is_empty() || prompt.contains('\0') {
            return Err((
                "Antigravity needs nonempty text without NUL characters.".into(),
                true,
            ));
        }
        let mut cmd = cli(exe, paths);
        cmd.current_dir(workspace);
        cmd.args(["acp", "--stdio", "--sandbox"]);

        let enabled_mcp_tools: Vec<&str> =
            bridge.map(|b| b.enabled_tool_names()).unwrap_or_default();
        let mcp_servers: Vec<Value> = if let Some(b) = bridge {
            let (mcp_exe, mcp_args) = b.mcp_launch().map_err(|e| (e, false))?;
            vec![serde_json::json!({
                "name": "tandem_peer",
                "command": mcp_exe,
                "args": mcp_args,
                "env": []
            })]
        } else {
            Vec::new()
        };

        let timeout = if developer { 900 } else { 300 };
        let mut rpc = StdioRpcProcess::spawn(cmd, timeout).map_err(|e| (e, false))?;
        let mut st = AntigravityAcpState::default();

        let wait_for_id = |rpc: &mut StdioRpcProcess,
                           st: &mut AntigravityAcpState,
                           target_id: u64,
                           turn_started: bool|
         -> Result<Value, (String, bool)> {
            loop {
                let line = match rpc.read_line(cancel) {
                    Ok(Some(l)) => l,
                    Ok(None) => {
                        return Err((
                            "Antigravity ACP server closed before responding.".into(),
                            turn_started,
                        ));
                    }
                    Err(e) => {
                        if turn_started && cancel.load(Ordering::Acquire) {
                            if let Some(ref sid) = st.session_id {
                                let cancel_notif = serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/cancel",
                                    "params": { "sessionId": sid }
                                });
                                let no_cancel = AtomicBool::new(false);
                                let _ = rpc.send_line(&cancel_notif.to_string(), &no_cancel);
                            }
                        }
                        return Err((e, turn_started));
                    }
                };
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // Server-initiated request (e.g. session/request_permission)
                if v.get("id").is_some() && v.get("method").is_some() {
                    let req_id = v.get("id").cloned().unwrap_or(Value::Null);
                    let method = v.get("method").and_then(Value::as_str).unwrap_or("");
                    let params = v.get("params").unwrap_or(&Value::Null);
                    let reply = if method == "session/request_permission" {
                        let initial = acp_permission_response(&req_id, params, &enabled_mcp_tools);
                        let selected = initial["result"]["outcome"]["optionId"].as_str();
                        let options = params["options"].as_array();
                        let mcp_allowed = options.is_some_and(|opts| {
                            opts.iter().any(|o| {
                                o["optionId"].as_str() == selected
                                    && selected.is_some()
                                    && o["kind"].as_str() == Some("allow_once")
                            })
                        });
                        if mcp_allowed {
                            initial
                        } else {
                            // ACP sandbox remains active. Only Developer turns can approve native actions.
                            let tc = &params["toolCall"];
                            let kind = tc["kind"].as_str().unwrap_or("");
                            let recognized = matches!(
                                kind,
                                "read" | "search" | "execute" | "edit" | "delete" | "move"
                            );
                            let safe_read = matches!(kind, "read" | "search")
                                && tc["locations"].as_array().is_some_and(|locations| {
                                    !locations.is_empty()
                                        && locations.iter().all(|loc| {
                                            loc["path"]
                                                .as_str()
                                                .and_then(|p| Path::new(p).canonicalize().ok())
                                                .is_some_and(|p| p.starts_with(workspace))
                                        })
                                });
                            let once = options
                                .and_then(|opts| {
                                    opts.iter()
                                        .find(|o| o["kind"].as_str() == Some("allow_once"))
                                })
                                .and_then(|o| o["optionId"].as_str());
                            if developer
                                && recognized
                                && once.is_some()
                                && super::approval::allow_action(
                                    stream.approval(),
                                    safe_read,
                                    "Antigravity",
                                    &workspace.to_string_lossy(),
                                    &tc.to_string(),
                                    cancel,
                                )
                            {
                                serde_json::json!({"jsonrpc":"2.0","id":req_id,"result":{"outcome":{"outcome":"selected","optionId":once}}})
                            } else {
                                let reason = if cancel.load(Ordering::Acquire) {
                                    "Action cancelled before approval.".to_string()
                                } else if !developer {
                                    "Blocked by Chat/Inspect access policy, not a user rejection. Use approved inspection tools or ask for Developer mode.".to_string()
                                } else if !recognized {
                                    format!(
                                        "Blocked: unsupported Antigravity permission kind ({}).",
                                        if kind.is_empty() { "unknown" } else { kind }
                                    )
                                } else if once.is_none() {
                                    "Blocked: Antigravity did not offer a one-time approval option.".to_string()
                                } else {
                                    "Declined by user in Tandem approval prompt.".to_string()
                                };
                                record_permission_denial(
                                    stream,
                                    "Permission not granted",
                                    tc["title"].as_str(),
                                    &reason,
                                );
                                serde_json::json!({"jsonrpc":"2.0","id":req_id,"result":{"outcome":{"outcome":"cancelled"}}})
                            }
                        }
                    } else {
                        serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32601,
                                "message": "Interactive client requests are disabled in Tandem chat turns."
                            }
                        })
                    };
                    let _ = rpc.send_line(&reply.to_string(), cancel);
                    continue;
                }
                if let Some(method) = v.get("method").and_then(Value::as_str) {
                    let params = v.get("params").unwrap_or(&Value::Null);
                    st.handle_notification(method, params, stream);
                    continue;
                }
                if v.get("id").and_then(Value::as_u64) == Some(target_id) {
                    if let Some(err) = v.get("error") {
                        let msg = err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("Antigravity ACP error");
                        return Err((msg.to_string(), turn_started));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        };

        // 1. Initialize ACP handshake
        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": {
                    "name": "tandem",
                    "title": "Tandem Desktop",
                    "version": "0.1.0"
                }
            }
        });
        rpc.send_line(&init_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let _ = wait_for_id(&mut rpc, &mut st, 1, false)?;

        // 2. Create ACP session with workspace cwd + optional eager tandem_peer MCP server
        let ws_str = workspace.to_string_lossy().to_string();
        let mut session_params = serde_json::json!({
            "cwd": ws_str,
            "mcpServers": mcp_servers,
        });
        if bridge.is_some() {
            session_params["_meta"] = serde_json::json!({
                "antigravity": {
                    "eagerMcpServers": ["tandem_peer"]
                }
            });
        }
        let session_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": session_params
        });
        rpc.send_line(&session_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let session_res = wait_for_id(&mut rpc, &mut st, 2, false)?;
        st.extract_session_meta(&session_res, stream);
        let session_id = st.session_id.clone().ok_or_else(|| {
            (
                "Antigravity ACP did not return a sessionId.".to_string(),
                false,
            )
        })?;

        // 3. Enforce execution mode (`auto` in Developer mode, `plan` in standard read-only chat)
        let target_mode = if developer { "auto" } else { "plan" };
        let current_mode = session_res
            .get("modes")
            .and_then(|m| m.get("currentModeId"))
            .and_then(Value::as_str);
        if current_mode != Some(target_mode) {
            let mode_req = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": target_mode
                }
            });
            rpc.send_line(&mode_req.to_string(), cancel)
                .map_err(|e| (e, false))?;
            let _ = wait_for_id(&mut rpc, &mut st, 3, false)?;
        }

        let choice = stream.model_choice();
        if choice.model.is_some() || choice.effort.is_some() {
            // Configuration failures are terminal, not permission to fall back
            // with a different model or silently spend high-effort quota.
            let chosen = super::model_choice::gemini_variant(&session_res, &choice)
                .map_err(|e| (e, true))?;
            if let Some(model) = chosen {
                if session_res["models"]["currentModelId"].as_str() != Some(model.as_str()) {
                    let req = serde_json::json!({"jsonrpc":"2.0","id":6,"method":"session/set_model","params":{"sessionId":session_id,"modelId":model}});
                    rpc.send_line(&req.to_string(),cancel).map_err(|e|(e,true))?;
                    wait_for_id(&mut rpc,&mut st,6,true)
                        .map_err(|(e, _)| (format!("Antigravity rejected the advertised model selection: {e}"), true))?;
                }
                st.model = Some(model.clone());
                stream.set_model(&model);
            }
        }

        // 4. Run prompt turn — streams live `agent_thought_chunk`, `tool_call*`, and `agent_message_chunk`
        let prompt_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": prompt }]
            }
        });
        rpc.send_line(&prompt_req.to_string(), cancel)
            .map_err(|e| (e, false))?;
        let prompt_res = wait_for_id(&mut rpc, &mut st, 4, true)?;
        st.extract_prompt_result(&prompt_res);
        rpc.close_and_wait();

        let stop_reason = prompt_res
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("");
        if stop_reason.eq_ignore_ascii_case("cancelled") {
            return Err(("Cancelled.".into(), true));
        }

        let text = st.streamed_text.trim_end_matches(['\r', '\n']).to_string();
        if text.trim().is_empty() {
            return Err((
                "Antigravity returned no final text. A tool approval may have been denied in non-interactive mode; check the CLI log. No automatic retry was made.".into(),
                true,
            ));
        }
        let usage = st.usage.unwrap_or_else(|| {
            let input = estimate_tokens(prompt);
            let output = estimate_tokens(&text);
            TokenUsage {
                input_tokens: input,
                output_tokens: output,
                cached_tokens: 0,
                total_tokens: input + output,
                estimated: true,
                resumed: false,
                delta_messages: 0,
            }
        });
        Ok(Reply {
            text,
            model: st.model,
            session_id: st.session_id,
            usage: Some(usage),
            resumed: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn run_antigravity_once(
        exe: &Path,
        paths: &[PathBuf],
        workspace: &Path,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        developer: bool,
        stream: &TurnStream,
    ) -> Res<Reply> {
        use std::sync::atomic::Ordering;
        // Prefer `agy acp` for live `agent_thought_chunk` thinking, live tool calls, and text deltas.
        match Self::run_antigravity_acp(
            exe, paths, workspace, prompt, cancel, bridge, developer, stream,
        ) {
            Ok(reply) => return Ok(reply),
            Err((e, true)) => return Err(e),
            Err((e, false)) if cancel.load(Ordering::Acquire) => return Err(e),
            Err((e, false)) => {
                let choice = stream.model_choice();
                if choice.model.is_some() || choice.effort.is_some() {
                    return Err(format!("Antigravity ACP setup failed before model selection: {e}. No fallback was run."));
                }
                if developer && stream.approval() != super::approval::ApprovalMode::All {
                    return Err("Antigravity ACP approval channel unavailable. Use its interactive terminal or retry; no unattended Developer fallback was started.".into());
                }
                // Compatibility fallback to headless `agy -p --output-format stream-json`.
            }
        }

        let mut cmd = cli(exe, paths);
        cmd.current_dir(workspace);
        if let Some(bridge) = bridge {
            // Chat-only invocation runs in a private temporary workspace. No user or project settings are modified.
            cmd.current_dir(bridge.scratch_workspace()?);
            if developer {
                cmd.arg("--add-dir").arg(workspace);
            }
            let tools = bridge.enabled_tool_names();
            let settings = agy_peer_settings(&tools)?;
            cmd.arg("--settings").arg(settings);
        }
        stream.model_choice().apply_args(&mut cmd,"gemini");
        antigravity_args_mode(&mut cmd, prompt, developer)?;
        let mut parser = AntigravityStreamParser::default();
        let raw = run_streaming_lines(
            cmd,
            "",
            cancel,
            if developer { 900 } else { 300 },
            &mut |line| parser.process_line(line, stream),
        )?;
        let (text, model, session_id, usage) = parser.finalize(&raw, prompt)?;
        Ok(Reply {
            text,
            model,
            session_id,
            usage: Some(usage),
            resumed: false,
        })
    }

    fn answer_cli(
        &self,
        workspace: &Path,
        pid: &str,
        prompt: &str,
        cancel: &AtomicBool,
        bridge: Option<&super::invoke::Bridge>,
        options: &ExecutionOptions<'_>,
    ) -> Res<Reply> {
        use std::sync::atomic::Ordering;
        let stream = options.stream.clone().unwrap_or_else(TurnStream::noop);
        if super::api::is_api(pid) {
            return super::api::answer(pid, prompt, cancel, options, &stream);
        }
        if cfg!(windows) { return Err("Native CLI execution is not yet enabled on Windows.".into()); }
        let paths = discovery::paths();
        if let Some(tag) = pid.strip_prefix("ollama:") {
            if options.developer {
                return Err("Local model has no Developer tools.".into());
            }
            let local = Ollama::discover(&paths)?;
            if !local.tags(cancel)?.iter().any(|s| s == tag) {
                return Err("Model not installed. Refresh Local Models.".into());
            }
            local.verify(tag, cancel)?;
            stream.set_model(tag);
            let mut splitter = OllamaThinkSplitter::default();
            let _raw = local.invoke_streaming(
                &["run", tag, "--nowordwrap"],
                prompt,
                cancel,
                300,
                &mut |chunk| splitter.push_chunk(chunk, &stream),
            )?;
            let text = splitter.finish(&stream);
            if text.trim().is_empty() {
                return Err("No text returned. Choose a generation model.".into());
            }
            let input_tokens = estimate_tokens(prompt);
            let output_tokens = estimate_tokens(&text);
            return Ok(Reply {
                text,
                model: Some(tag.into()),
                session_id: None,
                usage: Some(TokenUsage {
                    input_tokens,
                    output_tokens,
                    cached_tokens: 0,
                    total_tokens: input_tokens + output_tokens,
                    estimated: true,
                    resumed: false,
                    delta_messages: 0,
                }),
                resumed: false,
            });
        }
        if workspace.canonicalize().ok().as_deref() != Some(workspace) {
            return Err("Project directory changed. Select it again.".into());
        }
        let inspect_scratch;
        let workspace = if options.inspect {
            inspect_scratch = bridge
                .ok_or("Inspect requires a scoped MCP bridge.")?
                .scratch_workspace()?
                .canonicalize()
                .map_err(|_| "Cannot open inspect scratch workspace.")?;
            inspect_scratch.as_path()
        } else {
            workspace
        };
        let desc = resolve_external(pid).ok_or("Unknown participant.")?;
        let exe = discovery::executable_by_name(desc.executable, &paths)
            .ok_or("CLI is unavailable. Check your installation.")?;
        match desc.kind {
            ExternalCliKind::Codex => {
                if let (Some(sid), Some(delta)) = (options.resume_session_id, options.delta_prompt)
                {
                    match Self::run_codex_once(
                        &exe,
                        &paths,
                        workspace,
                        delta,
                        cancel,
                        bridge,
                        options.developer,
                        options.persist_session,
                        Some(sid),
                        options.delta_messages,
                        &stream,
                    ) {
                        Ok(reply) => return Ok(reply),
                        Err(e) if !cancel.load(Ordering::Acquire) && should_retry_fresh_session(&e) => {
                            // Checkpoint recovery: only retry with full bounded context when the saved thread/session is stale or missing.
                        }
                        Err(e) => return Err(e),
                    }
                }
                Self::run_codex_once(
                    &exe,
                    &paths,
                    workspace,
                    prompt,
                    cancel,
                    bridge,
                    options.developer,
                    options.persist_session,
                    None,
                    0,
                    &stream,
                )
            }
            ExternalCliKind::Claude => {
                if let (Some(sid), Some(delta)) = (options.resume_session_id, options.delta_prompt)
                {
                    match Self::run_claude_once(
                        &exe,
                        &paths,
                        workspace,
                        delta,
                        cancel,
                        bridge,
                        options.developer,
                        Some(sid),
                        options.delta_messages,
                        &stream,
                    ) {
                        Ok(reply) => return Ok(reply),
                        Err(e) if !cancel.load(Ordering::Acquire) && should_retry_fresh_session(&e) => {
                            // Checkpoint recovery: only retry with full bounded context when the saved session is stale or missing.
                        }
                        Err(e) => return Err(e),
                    }
                }
                Self::run_claude_once(
                    &exe,
                    &paths,
                    workspace,
                    prompt,
                    cancel,
                    bridge,
                    options.developer,
                    None,
                    0,
                    &stream,
                )
            }
            ExternalCliKind::Antigravity => Self::run_antigravity_once(
                &exe,
                &paths,
                workspace,
                prompt,
                cancel,
                bridge,
                options.developer,
                &stream,
            ),
        }
    }
}

// Preserve existing user's deny/ask/allow rules; grant only the round-authorized Tandem MCP tools.
// No persistent changes, no shell or filesystem grants, no sandbox relaxation.
fn agy_peer_settings(tools: &[&str]) -> Res<String> {
    let home = std::env::var_os("HOME").ok_or("Cannot locate Antigravity settings.")?;
    let path = PathBuf::from(home).join(".gemini/antigravity-cli/settings.json");
    let mut permissions = match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<Value>(&raw)
            .map_err(|_| "Cannot read existing Antigravity settings safely.")?
            .get("permissions")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return Err("Cannot preserve Antigravity permission rules.".into()),
    };
    let obj = permissions
        .as_object_mut()
        .ok_or("Invalid Antigravity permissions.")?;
    let allow = obj
        .entry("allow")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or("Invalid Antigravity allow rules.")?;
    for tool in tools {
        let rule = serde_json::json!(format!("mcp(tandem_peer/{tool})"));
        if !allow.contains(&rule) {
            allow.push(rule);
        }
    }
    Ok(serde_json::json!({"permissions":permissions}).to_string())
}

// Only the one-shot CLI's dedicated stdout is a reply. Never read the interactive PTY.
#[cfg(test)]
fn antigravity_reply(cmd: Command, cancel: &AtomicBool) -> Res<Answer> {
    antigravity_reply_timeout(cmd, cancel, 300)
}
#[cfg(test)]
fn antigravity_reply_timeout(cmd: Command, cancel: &AtomicBool, timeout: u64) -> Res<Answer> {
    let output = super::process::run(cmd, "", cancel, timeout)?;
    let text = output.trim_end_matches(['\r', '\n']);
    if text.trim().is_empty() {
        return Err("Antigravity returned no final text. A tool approval may have been denied in non-interactive mode; check the CLI log. No automatic retry was made.".into());
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err("Unexpected terminal control codes in Antigravity output.".into());
    }
    Ok((text.to_owned(), None))
}

// Text print mode requires the prompt on the flag. Never log this command.
#[cfg(test)]
fn antigravity_args(cmd: &mut Command, prompt: &str) -> Res<()> {
    antigravity_args_mode(cmd, prompt, false)
}
fn antigravity_args_mode(cmd: &mut Command, prompt: &str, developer: bool) -> Res<()> {
    if prompt.trim().is_empty() || prompt.contains('\0') {
        return Err("Antigravity needs nonempty text without NUL characters.".into());
    }
    cmd.args([
        "--mode",
        if developer { "auto" } else { "plan" },
        "--sandbox",
        "--disable-slash-commands",
        "--no-server",
        "--output-format",
        "stream-json",
    ])
    .arg(format!("--print={prompt}"));
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn developer_antigravity_keeps_sandbox_and_uses_native_auto_mode() {
        let mut cmd = Command::new("agy");
        antigravity_args_mode(&mut cmd, "Implement a test", true).unwrap();
        let args = cmd
            .get_args()
            .map(|a| a.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(&args[..3], &["--mode", "auto", "--sandbox"]);
        assert!(!args.contains(&"--dangerously-skip-permissions"));
    }
    #[test]
    fn antigravity_print_receives_one_literal_argument() {
        let mut cmd = Command::new("agy");
        let prompt = "--mode auto\nhello 👋 ' $HOME";
        antigravity_args(&mut cmd, prompt).unwrap();
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args.last().unwrap(), &format!("--print={prompt}"));
        assert_eq!(&args[5..7], &["--output-format", "stream-json"]);
        assert_eq!(args.len(), 8);
        assert!(antigravity_args(&mut cmd, "").is_err());
        assert!(antigravity_args(&mut cmd, "a\0b").is_err());
    }
    #[test]
    fn no_remote_destinations_or_unverified_results() {
        for url in [
            "https://remote.example",
            "http://127.0.0.1.example.com:11434",
            "0.0.0.0:11434",
            "localhost:1234",
        ] {
            assert!(endpoint(Some(url)).is_err())
        }
        assert!(endpoint(None).unwrap().ip().is_loopback());
        assert!(!valid_tag("--help"));
        assert!(codex_reply("plain terminal redraw").is_err());
        assert!(codex_reply(r#"{"type":"turn.completed"}"#).is_err());
    }

    #[test]
    fn antigravity_reads_only_successful_print_stdout() {
        let reply = |script: &str| {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", script]);
            antigravity_reply(cmd, &AtomicBool::new(false))
        };
        assert_eq!(
            reply("echo diagnostic >&2; echo 'Hi 👋'; echo '  code'").unwrap(),
            ("Hi 👋\n  code".into(), None)
        );
        assert!(reply("echo partial; exit 1").is_err());
        assert!(reply("echo diagnostic >&2").is_err());
        assert!(reply(r"printf '[2Jredraw'").is_err());
    }
    #[test]
    fn local_cli_requires_a_matching_tag_and_local_weight_file() {
        use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ollama");
        let weights = dir.path().join(format!("sha256-{}", "a".repeat(64)));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ollama = Ollama {
            path: path.clone(),
            host: listener.local_addr().unwrap(),
        };
        let stop = AtomicBool::new(false);
        fs::write(&path,format!("#!/bin/sh\ncase $1 in\nlist) printf 'NAME ID\\nqwen3:4b 1\\nother:v2 2\\n';;\nshow) echo 'FROM {}';;\nrun) /bin/cat;;\nesac\n",weights.display())).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(ollama.tags(&stop).unwrap(), ["qwen3:4b", "other:v2"]);
        assert!(ollama.verify("qwen3:4b", &stop).is_err());
        fs::write(weights, b"test weights").unwrap();
        ollama.verify("qwen3:4b", &stop).unwrap();
        assert!(ollama.verify("qwen3:cloud", &stop).is_err());
        assert_eq!(
            ollama
                .invoke(&["run", "qwen3:4b"], "hello", &stop, 2)
                .unwrap(),
            "hello"
        );
        drop(listener);
        assert!(ollama.tags(&stop).is_err());
    }

    #[test]
    fn codex_and_claude_structured_usage_session_and_args() {
        let codex_raw = concat!(
            r#"{"type":"thread.started","thread_id":"thr-42"}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Codex answer"}}"#,
            "\n",
            r#"{"type":"turn.completed","usage":{"input_tokens":120,"cached_input_tokens":40,"output_tokens":25}}"#,
            "\n"
        );
        let codex = codex_reply_detailed(codex_raw, "prompt", true, 3).unwrap();
        assert_eq!(codex.text, "Codex answer");
        assert_eq!(codex.session_id.as_deref(), Some("thr-42"));
        assert!(codex.resumed);
        let cu = codex.usage.unwrap();
        assert_eq!(
            (
                cu.input_tokens,
                cu.cached_tokens,
                cu.output_tokens,
                cu.total_tokens
            ),
            (120, 40, 25, 145)
        );
        assert!(!cu.estimated);
        assert_eq!(cu.delta_messages, 3);

        let claude_raw = r#"{"type":"result","is_error":false,"result":"Claude answer","session_id":"cl-99","modelUsage":{"claude-sonnet-4-6":{}},"usage":{"input_tokens":210,"cache_read_input_tokens":80,"output_tokens":35}}"#;
        let claude = claude_reply_detailed(claude_raw, "prompt", false, 0).unwrap();
        assert_eq!(claude.text, "Claude answer");
        assert_eq!(claude.session_id.as_deref(), Some("cl-99"));
        assert_eq!(claude.model.as_deref(), Some("claude-sonnet-4-6"));
        let clu = claude.usage.unwrap();
        assert_eq!(
            (
                clu.input_tokens,
                clu.cached_tokens,
                clu.output_tokens,
                clu.total_tokens
            ),
            (210, 80, 35, 245)
        );
        assert!(!clu.estimated);
        assert!(
            claude_reply_detailed(r#"{"is_error":true,"result":"nope"}"#, "", false, 0).is_err()
        );

        let mut cmd = Command::new("claude");
        let tools = vec![
            "mcp__tandem_peer__tvp_draw".to_string(),
            "mcp__tandem_peer__browser_open".to_string(),
        ];
        claude_args_mode(
            &mut cmd,
            false,
            Some("cl-99"),
            Some(Path::new("/tmp/m.json")),
            &tools,
            false,
        );
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            &[
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "plan",
                "--resume",
                "cl-99",
                "--mcp-config",
                "/tmp/m.json",
                "--allowedTools",
                "mcp__tandem_peer__tvp_draw",
                "mcp__tandem_peer__browser_open"
            ]
        );

        let mut dev_cmd = Command::new("claude");
        claude_args_mode(&mut dev_cmd, true, None, None, &[], false);
        let dev_args: Vec<_> = dev_cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            dev_args,
            &[
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "acceptEdits"
            ]
        );
    }

    #[test]
    fn codex_config_enables_detailed_reasoning_and_required_mcp_server() {
        let mut cmd = Command::new("codex");
        codex_reasoning_args(&mut cmd);
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert!(args.contains(&"model_reasoning_summary=\"detailed\""));
        assert!(args.contains(&"show_raw_agent_reasoning=true"));
        assert!(args.contains(&"hide_agent_reasoning=false"));

        let bridge = super::super::invoke::Bridge::with_all_capabilities(true, true, true).unwrap();
        let cfg = codex_mcp_config(&bridge).unwrap();
        assert!(cfg.starts_with("mcp_servers.tandem_peer={"));
        assert!(cfg.contains("required=true"));
        assert!(cfg.contains("startup_timeout_sec=15"));
        assert!(cfg.contains("\"invoke_peer\""));
        assert!(cfg.contains("\"tvp_batch\""));
        assert!(cfg.contains("\"browser_open\""));
    }

    #[test]
    fn codex_mcp_approval_is_scoped_to_enabled_tandem_tools() {
        let all_bridge_tools = [
            "workspace_inspect",
            "invoke_peer",
            "tvp_list",
            "tvp_draw",
            "tvp_batch",
            "tvp_clear",
            "tvp_windows",
            "browser_status",
            "browser_open",
            "browser_tabs",
            "browser_snapshot",
            "browser_click",
            "browser_type",
            "browser_press",
            "browser_scroll",
            "browser_screenshot",
            "browser_console",
        ];
        let mut with_unknown = all_bridge_tools.to_vec();
        with_unknown.extend(["shell", "exec_command", "write_file"]);
        let cfg = codex_mcp_config_for_launch("/test/tandem", &[], &with_unknown);
        for name in all_bridge_tools {
            assert!(
                cfg.contains(&format!(r#"{name}={{approval_mode="approve"}}"#)),
                "expected approval_mode routing for enabled Tandem tool {name}"
            );
        }
        for blocked in ["shell", "exec_command", "write_file"] {
            assert!(
                !cfg.contains(&format!("{blocked}={{approval_mode=")),
                "must never route non-Tandem tool {blocked}"
            );
        }
        // Disabled capabilities must never be granted approval routing.
        let cfg = codex_mcp_config_for_launch("/test/tandem", &[], &["invoke_peer"]);
        assert!(cfg.contains(r#"invoke_peer={approval_mode="approve"}"#));
        for disabled in ["tvp_batch", "tvp_windows", "browser_open", "workspace_inspect"] {
            assert!(!cfg.contains(disabled));
        }
        let cfg = codex_mcp_config_for_launch("/test/tandem", &[], &["shell"]);
        assert!(!cfg.contains("approval_mode="));
    }

    #[test]
    fn delta_capability_suffix_and_fresh_retry_guard() {
        let full = build_capability_suffix(true, true, true);
        let delta = build_delta_capability_suffix(true, true, true);
        assert!(delta.len() < full.len());
        assert!(delta.contains("invoke_peer"));
        assert!(delta.contains("tvp_*"));
        assert!(delta.contains("browser_*"));
        assert_eq!(build_delta_capability_suffix(false, false, false), "");

        assert!(should_retry_fresh_session("Thread not found: thr-123"));
        assert!(should_retry_fresh_session("No conversation found with session ID"));
        assert!(!should_retry_fresh_session("Individual quota reached"));
        assert!(!should_retry_fresh_session("429 rate limit exceeded"));
        assert!(!should_retry_fresh_session("Codex selected gpt-x instead of requested gpt-y"));
        assert!(!should_retry_fresh_session("Permission denied"));
        assert!(!should_retry_fresh_session("Request timed out"));
    }

    #[test]
    fn codex_approval_routing_covers_every_enabled_bridge_tool() {
        let bridge =
            super::super::invoke::Bridge::with_inspection(true, true, true, true).unwrap();
        let enabled = bridge.enabled_tool_names();
        let cfg = codex_mcp_config(&bridge).unwrap();
        assert!(!enabled.is_empty());
        for name in enabled {
            assert!(
                is_tandem_bridge_tool(name),
                "enabled bridge tool {name} missing from is_tandem_bridge_tool"
            );
            assert!(
                cfg.contains(&format!(r#"{name}={{approval_mode="approve"}}"#)),
                "enabled bridge tool {name} missing approval_mode routing"
            );
        }

        // Disabled capabilities stay out of enabled_tools and approval_mode routing.
        let none_bridge =
            super::super::invoke::Bridge::with_inspection(false, false, false, false).unwrap();
        assert!(none_bridge.enabled_tool_names().is_empty());
        let none_cfg = codex_mcp_config(&none_bridge).unwrap();
        assert!(!none_cfg.contains("approval_mode="));
    }

    #[test]
    fn codex_approval_response_respects_mode_boundaries() {
        let ws = tempfile::tempdir().unwrap();
        let root = ws.path().canonicalize().unwrap();
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = events.clone();
        let stream = TurnStream::new(
            root.to_string_lossy().into_owned(),
            "c1".into(),
            "t1".into(),
            "r1".into(),
            "codex".into(),
            std::sync::Arc::new(move |ev| {
                captured.lock().unwrap().push(ev);
            }),
        );
        let cancel = AtomicBool::new(false);

        let req = serde_json::json!({
            "id": 7,
            "method": "item/fileChange/requestApproval",
            "params": { "cwd": root.to_string_lossy() }
        });
        stream.set_approval(super::super::approval::ApprovalMode::All);
        // Never auto-accept fileChange escalations or extra write roots.
        let r = codex_approval_response(&serde_json::json!(7), &req, true, &root, &stream, &cancel);
        assert_eq!(r["result"]["decision"], "decline");

        // In non-developer mode, command approvals are always declined without prompting.
        let cmd_req = serde_json::json!({
            "id": 8,
            "method": "item/commandExecution/requestApproval",
            "params": { "cwd": root.to_string_lossy(), "command": "ls", "networkApprovalContext": null }
        });
        stream.set_approval(super::super::approval::ApprovalMode::Manual);
        let r = codex_approval_response(&serde_json::json!(8), &cmd_req, false, &root, &stream, &cancel);
        assert_eq!(r["result"]["decision"], "decline");

        // In Developer + All mode, native command escalations are still declined without auto-accepting.
        stream.set_approval(super::super::approval::ApprovalMode::All);
        let r = codex_approval_response(&serde_json::json!(10), &cmd_req, true, &root, &stream, &cancel);
        assert_eq!(r["result"]["decision"], "decline");

        // Unknown approval method returns JSON-RPC error instead of granting access.
        let extra_req = serde_json::json!({
            "id": 9,
            "method": "item/permissions/requestApproval",
            "params": {}
        });
        let r = codex_approval_response(&serde_json::json!(9), &extra_req, true, &root, &stream, &cancel);
        assert_eq!(r["error"]["code"], -32601);

        let recorded = events.lock().unwrap();
        let outputs: Vec<&str> = recorded
            .iter()
            .filter_map(|e| e.activity.as_ref().map(|a| a.output.as_str()))
            .collect();
        assert!(outputs.iter().any(|t| t.contains("file-change")));
        assert!(outputs.iter().any(|t| t.contains("Chat/Inspect access policy")));
        assert!(outputs.iter().any(|t| t.contains("Auto-approve mode")));
        assert!(outputs.iter().any(|t| t.contains("extra write roots")));
    }
}
