//! A short-lived, per-turn command channel. No reply text is interpreted as commands.
use super::history::{id, Res};
use crate::{
    browser::BrowserToolRequest,
    tvp::{TvpDrawArgs, TvpToolRequest},
};
#[cfg(unix)]
use std::os::unix::{fs::DirBuilderExt, net::{UnixListener, UnixStream}};
#[cfg(windows)]
use std::net::{TcpListener as UnixListener, TcpStream as UnixStream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder},
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub target: String,
    #[serde(default)]
    pub last: usize,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub extra: usize,
}
impl Invocation {
    pub fn validate(&self) -> Res<()> {
        if self.target.is_empty()
            || self.target.len() > 264
            || self.last > 24
            || self.extra > 8
            || self.message.len() > 8192
            || self.message.contains('\0')
            || (self.last == 0 && self.message.trim().is_empty())
        {
            return Err(
                "Use a target, --last 1–24 and/or --message (up to 8 KiB), with --extra 0–8."
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum BridgeCall {
    Inspect(super::inspect::InspectRequest),
    Peer(Invocation),
    Tvp(TvpToolRequest),
    Browser(BrowserToolRequest),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    invocation: Option<Invocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tvp: Option<TvpToolRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    browser: Option<BrowserToolRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inspect: Option<super::inspect::InspectRequest>,
}
#[derive(Serialize, Deserialize)]
struct Response {
    result: Res<String>,
}

pub struct Bridge {
    path: PathBuf,
    token: String,
    listener: UnixListener,
    allow_peer: bool,
    allow_tvp: bool,
    allow_browser: bool,
    allow_inspect: bool,
}
impl Bridge {
    pub fn new() -> Res<Self> {
        Self::with_all_capabilities(true, false, false)
    }
    pub fn with_capabilities(allow_peer: bool, allow_tvp: bool) -> Res<Self> {
        Self::with_all_capabilities(allow_peer, allow_tvp, false)
    }
    pub fn with_all_capabilities(
        allow_peer: bool,
        allow_tvp: bool,
        allow_browser: bool,
    ) -> Res<Self> {
        Self::with_inspection(allow_peer, allow_tvp, allow_browser, false)
    }
    #[cfg(unix)]
    pub fn with_inspection(
        allow_peer: bool,
        allow_tvp: bool,
        allow_browser: bool,
        allow_inspect: bool,
    ) -> Res<Self> {
        // macOS sockaddr_un paths are limited to 104 bytes.
        let dir = PathBuf::from("/tmp").join(format!("tandem-{}", id()));
        DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|_| "Cannot create private invocation directory.")?;
        let path = dir.join("peer.sock");
        let listener = match UnixListener::bind(&path) {
            Ok(x) => x,
            Err(_) => {
                let _ = fs::remove_dir(&dir);
                return Err("Local invocation socket unavailable.".into());
            }
        };
        let bridge = Self {
            path,
            token: id(),
            listener,
            allow_peer,
            allow_tvp,
            allow_browser,
            allow_inspect,
        };
        bridge
            .listener
            .set_nonblocking(true)
            .map_err(|_| "Cannot configure invocation socket.")?;
        Ok(bridge)
    }
    #[cfg(windows)]
    pub fn with_inspection(_: bool, _: bool, _: bool, _: bool) -> Res<Self> {
        Err("Native CLI tool bridge is not yet available on Windows.".into())
    }
    pub fn allow_peer(&self) -> bool {
        self.allow_peer
    }
    pub fn allow_tvp(&self) -> bool {
        self.allow_tvp
    }
    pub fn allow_browser(&self) -> bool {
        self.allow_browser
    }
    pub fn enabled_tool_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.allow_inspect {
            names.push("workspace_inspect");
        }
        if self.allow_peer {
            names.push("invoke_peer");
        }
        if self.allow_tvp {
            names.extend_from_slice(&[
                "tvp_list",
                "tvp_draw",
                "tvp_batch",
                "tvp_clear",
                "tvp_windows",
            ]);
        }
        if self.allow_browser {
            names.extend_from_slice(&[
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
            ]);
        }
        names
    }
    pub fn mcp_launch(&self) -> Res<(String, Vec<String>)> {
        let exe = std::env::current_exe().map_err(|_| "Cannot locate Tandem command.")?;
        let mut caps = Vec::new();
        if self.allow_inspect {
            caps.push("inspect");
        }
        if self.allow_peer {
            caps.push("peer");
        }
        if self.allow_tvp {
            caps.push("tvp");
        }
        if self.allow_browser {
            caps.push("browser");
        }
        Ok((
            exe.to_string_lossy().into_owned(),
            vec![
                "peer-mcp".into(),
                self.path.to_string_lossy().into_owned(),
                self.token.clone(),
                caps.join(","),
            ],
        ))
    }
    pub fn scratch_workspace(&self) -> Res<PathBuf> {
        let dir = self
            .path
            .parent()
            .ok_or("Missing invocation directory.")?
            .join("chat");
        fs::create_dir_all(dir.join(".agents"))
            .map_err(|_| "Cannot create isolated chat workspace.")?;
        let (command, args) = self.mcp_launch()?;
        let config = json!({"mcpServers":{"tandem_peer":{"command":command,"args":args,"timeoutSeconds":310}}});
        fs::write(dir.join(".agents/mcp_config.json"), config.to_string())
            .map_err(|_| "Cannot configure consultation tool.")?;
        Ok(dir)
    }
    pub fn claude_mcp_config(&self) -> Res<PathBuf> {
        let dir = self.path.parent().ok_or("Missing invocation directory.")?;
        let file = dir.join("claude-mcp.json");
        let (command, args) = self.mcp_launch()?;
        let config = json!({"mcpServers":{"tandem_peer":{"command":command,"args":args}}});
        fs::write(&file, config.to_string())
            .map_err(|_| "Cannot configure Claude consultation tool.")?;
        Ok(file)
    }
    pub fn serve(
        &self,
        done: &AtomicBool,
        cancelled: &AtomicBool,
        busy: &AtomicBool,
        mut handler: impl FnMut(Invocation) -> Res<String>,
    ) {
        self.serve_calls(done, cancelled, busy, |call| match call {
            BridgeCall::Peer(ask) => handler(ask),
            BridgeCall::Tvp(_) => Err("TVP tool is not enabled for this turn.".into()),
            BridgeCall::Inspect(_) => Err("Inspect disabled.".into()),
            BridgeCall::Browser(_) => Err("Browser tool is not enabled for this turn.".into()),
        });
    }
    pub fn serve_calls(
        &self,
        done: &AtomicBool,
        cancelled: &AtomicBool,
        busy: &AtomicBool,
        mut handler: impl FnMut(BridgeCall) -> Res<String>,
    ) {
        while !done.load(Ordering::Acquire) && !cancelled.load(Ordering::Acquire) {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    busy.store(true, Ordering::Release);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let result = handle_bridge_request(
                        &stream,
                        &self.token,
                        self.allow_peer,
                        self.allow_tvp,
                        self.allow_browser,
                        self.allow_inspect,
                        done,
                        cancelled,
                        &mut handler,
                    );
                    busy.store(false, Ordering::Release);
                    write_response(&mut stream, result);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(15))
                }
                Err(_) => break,
            }
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_file(dir.join("claude-mcp.json"));
            let _ = fs::remove_dir_all(dir.join("chat"));
            let _ = fs::remove_dir(dir);
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn handle_bridge_request(
    stream: &UnixStream,
    token: &str,
    allow_peer: bool,
    allow_tvp: bool,
    allow_browser: bool,
    allow_inspect: bool,
    done: &AtomicBool,
    cancelled: &AtomicBool,
    handler: &mut impl FnMut(BridgeCall) -> Res<String>,
) -> Res<String> {
    let line = read_line(stream)?;
    let r: Request = serde_json::from_str(&line).map_err(|_| "Invalid invocation request.")?;
    if r.token != token || done.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire) {
        return Err("Invocation is not authorized or has expired.".into());
    }
    match (r.invocation, r.tvp, r.browser, r.inspect) {
        (None, None, None, Some(req)) if allow_inspect => handler(BridgeCall::Inspect(req)),
        (Some(inv), None, None, None) => {
            if !allow_peer {
                return Err("Peer consultation is not enabled for this turn.".into());
            }
            inv.validate()?;
            handler(BridgeCall::Peer(inv))
        }
        (None, Some(tvp), None, None) => {
            if !allow_tvp {
                return Err("TVP drawing is not enabled for this turn.".into());
            }
            tvp.validate()?;
            handler(BridgeCall::Tvp(tvp))
        }
        (None, None, Some(browser), None) => {
            if !allow_browser {
                return Err("Chrome browser tools are not enabled for this turn.".into());
            }
            browser.validate()?;
            handler(BridgeCall::Browser(browser))
        }
        _ => Err("Invalid bridge request payload.".into()),
    }
}
#[cfg(test)]
fn handle_request(
    stream: &UnixStream,
    token: &str,
    done: &AtomicBool,
    cancelled: &AtomicBool,
    handler: &mut impl FnMut(Invocation) -> Res<String>,
) -> Res<String> {
    handle_bridge_request(
        stream,
        token,
        true,
        false,
        false,
        false,
        done,
        cancelled,
        &mut |call| match call {
            BridgeCall::Peer(inv) => handler(inv),
            BridgeCall::Tvp(_) => Err("TVP disabled.".into()),
            BridgeCall::Inspect(_) => Err("Inspect disabled.".into()),
            BridgeCall::Browser(_) => Err("Browser disabled.".into()),
        },
    )
}
fn write_response(stream: &mut UnixStream, result: Res<String>) {
    if let Ok(mut bytes) = serde_json::to_vec(&Response { result }) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes);
    }
}
fn read_line(stream: &UnixStream) -> Res<String> {
    use std::io::Read;
    let mut line = String::new();
    BufReader::new(stream)
        .take(131073)
        .read_line(&mut line)
        .map_err(|_| "Cannot read invocation request.")?;
    if line.len() > 131072 || !line.ends_with('\n') {
        return Err("Invocation request too large or incomplete.".into());
    }
    Ok(line)
}
fn parse(args: &[String]) -> Res<(PathBuf, Request)> {
    let mut socket = None;
    let mut token = None;
    let mut target = None;
    let mut last = None;
    let mut message = None;
    let mut extra = None;
    let (pairs, remainder) = args.as_chunks::<2>();
    for [key, value] in pairs {
        match key.as_str() {
            "--socket" if socket.is_none() => socket = Some(PathBuf::from(value)),
            "--token" if token.is_none() => token = Some(value.clone()),
            "--target" if target.is_none() => target = Some(value.clone()),
            "--last" if last.is_none() => {
                last = Some(value.parse::<usize>().map_err(|_| "Invalid --last.")?)
            }
            "--message" if message.is_none() => message = Some(value.clone()),
            "--extra" if extra.is_none() => {
                extra = Some(value.parse::<usize>().map_err(|_| "Invalid --extra.")?)
            }
            _ => return Err("Unknown or repeated invocation option.".into()),
        }
    }
    if !remainder.is_empty() {
        return Err("Every invocation option requires a value.".into());
    }
    let invocation = Invocation {
        target: target.ok_or("Specify --target.")?,
        last: last.unwrap_or(0),
        message: message.unwrap_or_default(),
        extra: extra.unwrap_or(0),
    };
    invocation.validate()?;
    Ok((
        socket.ok_or("Missing per-turn socket.")?,
        Request {
            token: token.ok_or("Missing per-turn token.")?,
            invocation: Some(invocation),
            tvp: None,
            browser: None,
            inspect: None,
        },
    ))
}
pub fn command(args: &[String]) -> Res<String> {
    let (socket, req) = parse(args)?;
    connect(socket, req)
}
#[cfg(unix)]
fn connect(socket: PathBuf, req: Request) -> Res<String> {
    let mut stream = UnixStream::connect(socket).map_err(|_| {
        "Invocation channel unavailable or blocked by CLI permissions. No peer was called."
    })?;
    stream
        .set_read_timeout(Some(Duration::from_secs(305)))
        .map_err(|_| "Cannot configure invocation timeout.")?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|_| "Cannot configure invocation timeout.")?;
    exchange(&mut stream, req)
}
#[cfg(windows)]
fn connect(_: PathBuf, _: Request) -> Res<String> { Err("Native CLI tool bridge is not yet available on Windows.".into()) }
fn exchange(stream: &mut UnixStream, req: Request) -> Res<String> {
    let mut bytes = serde_json::to_vec(&req).map_err(|_| "Cannot encode invocation.")?;
    bytes.push(b'\n');
    stream
        .write_all(&bytes)
        .map_err(|_| "Cannot send invocation.")?;
    use std::io::Read;
    let mut reply = String::new();
    BufReader::new(stream)
        .take(524289)
        .read_line(&mut reply)
        .map_err(|_| "Invocation interrupted or timed out.")?;
    if reply.len() > 524288 || !reply.ends_with('\n') {
        return Err("Incomplete invocation response.".into());
    }
    let response: Response =
        serde_json::from_str(&reply).map_err(|_| "Invalid invocation response.")?;
    response.result
}

fn sanitize_mcp_arguments(mut args: Value) -> Value {
    if let Some(obj) = args.as_object_mut() {
        obj.remove("toolSummary");
        obj.retain(|_, v| !v.is_null());
        if let Some(items) = obj.get_mut("items").and_then(Value::as_array_mut) {
            for item in items {
                if let Some(item_obj) = item.as_object_mut() {
                    item_obj.retain(|_, v| !v.is_null());
                }
            }
        }
    }
    args
}

// A deliberately tiny stdio MCP server. No filesystem, shell, or generic RPC tool.
fn mcp_response(
    request: Value,
    allow_peer: bool,
    allow_tvp: bool,
    allow_browser: bool,
    allow_inspect: bool,
    mut dispatch: impl FnMut(BridgeCall) -> Res<String>,
) -> Option<Value> {
    let id = request.get("id")?.clone();
    let method = request["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => {
            json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"tandem_peer","version":"1.2"}})
        }
        "ping" => json!({}),
        "tools/list" => {
            let mut tools = Vec::new();
            if allow_inspect {
                tools.push(json!({
                "name": "workspace_inspect",
                "description": "Read or search a UTF-8 project file or list a directory. Read-only, relative paths; no shell, hidden files, symlinks, sensitive paths, or large files. Use only for the current user request.",
                "inputSchema": {"type":"object","properties":{"operation":{"enum":["list","read","search"]},"path":{"type":"string"},"query":{"type":"string","maxLength":512}},"required":["operation","path"],"additionalProperties":false}
            }));
            }
            if allow_peer {
                tools.push(json!({
                    "name": "invoke_peer",
                    "description": "Explicitly consult one approved Tandem peer and return their answer. Only call when useful; zero calls is fine. Use message alone, last alone, or both. Extra defaults to zero.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "target": {"type": "string"},
                            "last": {"type": "integer", "minimum": 0, "maximum": 24},
                            "message": {"type": "string", "maxLength": 8192},
                            "extra": {"type": "integer", "minimum": 0, "maximum": 8}
                        },
                        "required": ["target"],
                        "additionalProperties": false
                    }
                }));
            }
            if allow_tvp {
                tools.push(json!({
                    "name": "tvp_list",
                    "description": "Inspect active Tandem Visual Protocol (TVP) cursors, drawings, annotations (Plane 1) and charts/graphs (Plane 2) in the current workspace.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "plane": {"type": "integer", "enum": [1, 2]}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "tvp_draw",
                    "description": "Draw or update one live TVP visual on the workspace canvas & transparent desktop overlay. For multiple shapes/cursor moves/charts, prefer tvp_batch (much faster, 1 round-trip). Plane 1 kinds: cursor ({x,y,path?:[[x1,y1],...]} — smoothly glides your single agent cursor), freehand ({points:[[x,y],...], strokeWidth?, closed?}), rect/highlight ({x,y,w,h}), arrow ({x,y,x2,y2}), label ({x,y}). All Plane 1 coordinates are normalized 0..1. Plane 2 kinds: bar_chart, line_chart, metric_grid, graph, infographic, dashboard (optional x, y, w in payload).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string"},
                            "plane": {"type": "integer", "enum": [1, 2]},
                            "kind": {"type": "string", "enum": ["cursor", "freehand", "rect", "highlight", "arrow", "label", "bar_chart", "line_chart", "metric_grid", "graph", "infographic", "dashboard"]},
                            "title": {"type": "string", "maxLength": 256},
                            "color": {"type": "string", "maxLength": 32},
                            "payload": {"type": "object"},
                            "visible": {"type": "boolean"}
                        },
                        "required": ["kind", "payload"],
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "tvp_batch",
                    "description": "FAST single-call TVP draw: send 1–32 Plane 1 & Plane 2 items (cursor glide path, freehand strokes, arrows, labels, floating charts/graphs) in ONE tool call so the overlay animates smoothly without multiple LLM round-trips. Optional clearOwnPlane (1 or 2) clears your own prior drawings on that plane first.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "clearOwnPlane": {"type": "integer", "enum": [1, 2]},
                            "items": {
                                "type": "array",
                                "minItems": 1,
                                "maxItems": 32,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "id": {"type": "string"},
                                        "plane": {"type": "integer", "enum": [1, 2]},
                                        "kind": {"type": "string", "enum": ["cursor", "freehand", "rect", "highlight", "arrow", "label", "bar_chart", "line_chart", "metric_grid", "graph", "infographic", "dashboard"]},
                                        "title": {"type": "string", "maxLength": 256},
                                        "color": {"type": "string", "maxLength": 32},
                                        "payload": {"type": "object"},
                                        "visible": {"type": "boolean"}
                                    },
                                    "required": ["kind", "payload"],
                                    "additionalProperties": false
                                }
                            }
                        },
                        "required": ["items"],
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "tvp_clear",
                    "description": "Remove only your own TVP drawings from the current workspace (optionally scoped by plane or itemId). Never removes another agent's or user's items.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "plane": {"type": "integer", "enum": [1, 2]},
                            "itemId": {"type": "string"}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "tvp_windows",
                    "description": "List visible desktop window titles and bounds (read-only metadata, no screen pixels) to help align TVP drawings with apps.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }
                }));
            }
            if allow_browser {
                tools.push(json!({
                    "name": "browser_status",
                    "description": "Inspect Tandem's isolated Chrome browser status, running state, active tab URL/title, and tab count.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_open",
                    "description": "Open an http:// or https:// URL in Tandem's isolated Chrome window (launches Chrome automatically if needed). Blocks file://, chrome://, and javascript:.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "url": {"type": "string", "maxLength": 4096},
                            "newTab": {"type": "boolean"}
                        },
                        "required": ["url"],
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_tabs",
                    "description": "List, select, open, or close tabs in Tandem's isolated Chrome window.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "op": {"type": "string", "enum": ["list", "select", "new", "close"]},
                            "tabId": {"type": "string"},
                            "url": {"type": "string", "maxLength": 4096}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_snapshot",
                    "description": "Read the active Chrome tab's visible text and interactive elements with numbered ref IDs (token-efficient; prefer over screenshots).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "maxChars": {"type": "integer", "minimum": 200, "maximum": 16000}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_click",
                    "description": "Click an element in Tandem Chrome using ref (from browser_snapshot), CSS selector, or viewport x/y coordinates.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "ref": {"type": "integer", "minimum": 1},
                            "selector": {"type": "string", "maxLength": 512},
                            "x": {"type": "number"},
                            "y": {"type": "number"}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_type",
                    "description": "Focus an input (by ref or selector) and type text into Tandem Chrome. Optional clear and submit (Enter).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "ref": {"type": "integer", "minimum": 1},
                            "selector": {"type": "string", "maxLength": 512},
                            "text": {"type": "string", "maxLength": 16384},
                            "clear": {"type": "boolean"},
                            "submit": {"type": "boolean"}
                        },
                        "required": ["text"],
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_press",
                    "description": "Press a keyboard key (Enter, Tab, Escape, Backspace, Space, ArrowDown, ArrowUp, etc.) in Tandem Chrome.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "key": {"type": "string", "maxLength": 32}
                        },
                        "required": ["key"],
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_scroll",
                    "description": "Scroll the active Tandem Chrome tab by direction (down, up, top, bottom, left, right) or deltaX/deltaY pixels.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "direction": {"type": "string", "enum": ["down", "up", "top", "bottom", "left", "right"]},
                            "deltaX": {"type": "number"},
                            "deltaY": {"type": "number"}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_screenshot",
                    "description": "Capture a JPEG screenshot of the active Tandem Chrome tab to a temporary file (returns path and byte size; optional includeBase64).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "fullPage": {"type": "boolean"},
                            "includeBase64": {"type": "boolean"}
                        },
                        "additionalProperties": false
                    }
                }));
                tools.push(json!({
                    "name": "browser_console",
                    "description": "Read recent console logs and uncaught JS errors from the active Tandem Chrome tab.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "clear": {"type": "boolean"}
                        },
                        "additionalProperties": false
                    }
                }));
            }
            json!({ "tools": tools })
        }
        "tools/call" => {
            let name = request["params"]["name"].as_str().unwrap_or("");
            let args = sanitize_mcp_arguments(request["params"]["arguments"].clone());
            let response = match name {
                "workspace_inspect" if allow_inspect => {
                    serde_json::from_value::<super::inspect::InspectRequest>(args)
                        .map_err(|_| "Invalid inspect arguments.".to_string())
                        .and_then(|req| dispatch(BridgeCall::Inspect(req)))
                }
                "invoke_peer" => {
                    if !allow_peer {
                        Err("Peer consultation is not enabled for this turn.".into())
                    } else {
                        serde_json::from_value::<Invocation>(args)
                            .map_err(|_| "Invalid consultation arguments.".to_string())
                            .and_then(|ask| {
                                ask.validate()?;
                                dispatch(BridgeCall::Peer(ask))
                            })
                    }
                }
                "tvp_list" => {
                    if !allow_tvp {
                        Err("TVP tools are not enabled for this turn.".into())
                    } else {
                        let plane = args
                            .get("plane")
                            .and_then(Value::as_u64)
                            .and_then(|n| u8::try_from(n).ok());
                        let req = TvpToolRequest::List { plane };
                        req.validate().and_then(|_| dispatch(BridgeCall::Tvp(req)))
                    }
                }
                "tvp_draw" => {
                    if !allow_tvp {
                        Err("TVP tools are not enabled for this turn.".into())
                    } else {
                        serde_json::from_value::<TvpDrawArgs>(args)
                            .map_err(|e| format!("Invalid tvp_draw arguments: {e}"))
                            .and_then(|draw| {
                                let req = TvpToolRequest::Draw(draw);
                                req.validate()?;
                                dispatch(BridgeCall::Tvp(req))
                            })
                    }
                }
                "tvp_batch" => {
                    if !allow_tvp {
                        Err("TVP tools are not enabled for this turn.".into())
                    } else {
                        let clear_own_plane = args
                            .get("clearOwnPlane")
                            .and_then(Value::as_u64)
                            .and_then(|n| u8::try_from(n).ok());
                        let items_val = args.get("items").cloned().unwrap_or(Value::Null);
                        serde_json::from_value::<Vec<TvpDrawArgs>>(items_val)
                            .map_err(|e| format!("Invalid tvp_batch items: {e}"))
                            .and_then(|items| {
                                let req = TvpToolRequest::Batch {
                                    clear_own_plane,
                                    items,
                                };
                                req.validate()?;
                                dispatch(BridgeCall::Tvp(req))
                            })
                    }
                }
                "tvp_clear" => {
                    if !allow_tvp {
                        Err("TVP tools are not enabled for this turn.".into())
                    } else {
                        let plane = args
                            .get("plane")
                            .and_then(Value::as_u64)
                            .and_then(|n| u8::try_from(n).ok());
                        let item_id = args
                            .get("itemId")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let req = TvpToolRequest::Clear { plane, item_id };
                        req.validate().and_then(|_| dispatch(BridgeCall::Tvp(req)))
                    }
                }
                "tvp_windows" => {
                    if !allow_tvp {
                        Err("TVP tools are not enabled for this turn.".into())
                    } else {
                        dispatch(BridgeCall::Tvp(TvpToolRequest::Windows))
                    }
                }
                "browser_status" | "browser_open" | "browser_tabs" | "browser_snapshot"
                | "browser_click" | "browser_type" | "browser_press" | "browser_scroll"
                | "browser_screenshot" | "browser_console" => {
                    if !allow_browser {
                        Err("Chrome browser tools are not enabled for this turn.".into())
                    } else {
                        let action = name.strip_prefix("browser_").unwrap_or("");
                        let mut obj = args.as_object().cloned().unwrap_or_default();
                        obj.insert("action".into(), Value::String(action.into()));
                        serde_json::from_value::<BrowserToolRequest>(Value::Object(obj))
                            .map_err(|e| format!("Invalid {name} arguments: {e}"))
                            .and_then(|req| {
                                req.validate()?;
                                dispatch(BridgeCall::Browser(req))
                            })
                    }
                }
                _ => Err("Unknown tool.".into()),
            };
            match response {
                Ok(text) => json!({"content":[{"type":"text","text":text}]}),
                Err(text) => json!({"content":[{"type":"text","text":text}],"isError":true}),
            }
        }
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            )
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn mcp(args: &[String]) -> Res<()> {
    if args.len() != 2 && args.len() != 3 {
        return Err("Missing per-turn bridge configuration.".into());
    }
    let (allow_peer, allow_tvp, allow_browser, allow_inspect) = match args.get(2) {
        Some(flags) => {
            let parts: Vec<&str> = flags.split(',').collect();
            (
                parts.contains(&"peer"),
                parts.contains(&"tvp"),
                parts.contains(&"browser"),
                parts.contains(&"inspect"),
            )
        }
        None => (true, false, false, false),
    };
    let stdin = std::io::stdin();
    let mut output = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|_| "Unable to read MCP input.")?;
        if line.len() > 131072 {
            return Err("MCP request too large.".into());
        }
        let request: Value = serde_json::from_str(&line).map_err(|_| "Invalid MCP input.")?;
        if let Some(response) = mcp_response(
            request,
            allow_peer,
            allow_tvp,
            allow_browser,
            allow_inspect,
            |call| {
                let req = match call {
                    BridgeCall::Inspect(req) => Request {
                        token: args[1].clone(),
                        invocation: None,
                        tvp: None,
                        browser: None,
                        inspect: Some(req),
                    },
                    BridgeCall::Peer(inv) => Request {
                        token: args[1].clone(),
                        invocation: Some(inv),
                        tvp: None,
                        browser: None,
                        inspect: None,
                    },
                    BridgeCall::Tvp(tvp) => Request {
                        token: args[1].clone(),
                        invocation: None,
                        tvp: Some(tvp),
                        browser: None,
                        inspect: None,
                    },
                    BridgeCall::Browser(browser) => Request {
                        token: args[1].clone(),
                        invocation: None,
                        tvp: None,
                        browser: Some(browser),
                        inspect: None,
                    },
                };
                connect(PathBuf::from(&args[0]), req)
            },
        ) {
            writeln!(output, "{response}")
                .and_then(|_| output.flush())
                .map_err(|_| "Cannot write MCP response.")?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn inspector_requires_explicit_capability() {
        let list = |enabled| {
            mcp_response(
                json!({"id":1,"method":"tools/list"}),
                false,
                false,
                false,
                enabled,
                |_| panic!("unexpected dispatch"),
            )
            .unwrap()
        };
        assert!(list(false)["result"]["tools"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            list(true)["result"]["tools"][0]["name"],
            "workspace_inspect"
        );
        let call = json!({"id":2,"method":"tools/call","params":{"name":"workspace_inspect","arguments":{"operation":"read","path":"src/main.rs"}}});
        let denied = mcp_response(call.clone(), false, false, false, false, |_| {
            panic!("unauthorized dispatch")
        })
        .unwrap();
        assert_eq!(denied["result"]["isError"], true);
        let allowed = mcp_response(call, false, false, false, true, |call| match call {
            BridgeCall::Inspect(req) => {
                assert_eq!(req.path, "src/main.rs");
                Ok("source".into())
            }
            _ => panic!("wrong tool"),
        })
        .unwrap();
        assert_eq!(allowed["result"]["content"][0]["text"], "source");
    }

    #[test]
    fn mcp_exposes_only_explicit_peer_call_and_validates_arguments() {
        let list = mcp_response(
            json!({"id":1,"method":"tools/list"}),
            true,
            false,
            false,
            false,
            |_| panic!("list must not invoke"),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 1);
        let good = mcp_response(
            json!({"id":2,"method":"tools/call","params":{"name":"invoke_peer","arguments":{"target":"gemini","message":"ping"}}}),
            true,
            false,
            false,
            false,
            |call| match call {
                BridgeCall::Peer(ask) => {
                    assert_eq!((ask.last, ask.extra), (0, 0));
                    assert_eq!(ask.target, "gemini");
                    Ok("PONG".into())
                }
                _ => panic!("unexpected non-peer call"),
            },
        )
        .unwrap();
        assert_eq!(good["result"]["content"][0]["text"], "PONG");
        // Optional null fields and client harness toolSummary metadata should not fail deserialization.
        let with_nulls = mcp_response(
            json!({"id":21,"method":"tools/call","params":{"name":"invoke_peer","arguments":{"target":"codex","message":"hi","last":null,"extra":null,"toolSummary":"Consult codex"}}}),
            true,
            false,
            false,
            false,
            |call| match call {
                BridgeCall::Peer(ask) => {
                    assert_eq!((ask.last, ask.extra), (0, 0));
                    assert_eq!(ask.target, "codex");
                    Ok("OK".into())
                }
                _ => panic!("unexpected non-peer call"),
            },
        )
        .unwrap();
        assert_eq!(with_nulls["result"]["content"][0]["text"], "OK");
        let bad = mcp_response(
            json!({"id":3,"method":"tools/call","params":{"name":"invoke_peer","arguments":{"target":"codex","message":"ping","extra":9}}}),
            true,
            false,
            false,
            false,
            |_| panic!("invalid request must not invoke"),
        )
        .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(mcp_response(
            json!({"method":"notifications/initialized"}),
            true,
            false,
            false,
            false,
            |_| panic!("notification must not invoke")
        )
        .is_none());
    }

    #[test]
    fn mcp_exposes_tvp_and_browser_tools_independently_of_peer_calls() {
        let list = mcp_response(
            json!({"id":1,"method":"tools/list"}),
            false,
            true,
            true,
            false,
            |_| panic!("list must not invoke"),
        )
        .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"tvp_draw"));
        assert!(names.contains(&"tvp_batch"));
        assert!(names.contains(&"tvp_windows"));
        assert!(names.contains(&"browser_open"));
        assert!(names.contains(&"browser_snapshot"));
        assert!(!names.contains(&"invoke_peer"));

        let batch_ok = mcp_response(
            json!({"id":11,"method":"tools/call","params":{"name":"tvp_batch","arguments":{"clearOwnPlane":1,"items":[{"kind":"cursor","payload":{"path":[[0.2,0.2],[0.5,0.5]]}},{"kind":"freehand","title":"Arc","payload":{"points":[[0.3,0.4],[0.5,0.5]]}}]}}}),
            false,
            true,
            false,
            false,
            |call| match call {
                BridgeCall::Tvp(TvpToolRequest::Batch {
                    clear_own_plane,
                    items,
                }) => {
                    assert_eq!(clear_own_plane, Some(1));
                    assert_eq!(items.len(), 2);
                    Ok("{\"ok\":true,\"count\":2}".into())
                }
                _ => panic!("expected tvp batch"),
            },
        )
        .unwrap();
        assert_eq!(
            batch_ok["result"]["content"][0]["text"],
            "{\"ok\":true,\"count\":2}"
        );

        let peer_denied = mcp_response(
            json!({"id":2,"method":"tools/call","params":{"name":"invoke_peer","arguments":{"target":"codex","message":"hi"}}}),
            false,
            true,
            true,
            false,
            |_| panic!("peer call must be rejected when allow_peer=false"),
        )
        .unwrap();
        assert_eq!(peer_denied["result"]["isError"], true);

        let draw_ok = mcp_response(
            json!({"id":3,"method":"tools/call","params":{"name":"tvp_draw","arguments":{"kind":"freehand","title":"Wave","payload":{"points":[[0.1,0.5],[0.3,0.4],[0.5,0.5]]}}}}),
            false,
            true,
            false,
            false,
            |call| match call {
                BridgeCall::Tvp(TvpToolRequest::Draw(args)) => {
                    assert_eq!(args.kind, "freehand");
                    assert_eq!(args.resolved_plane(), 1);
                    Ok("{\"ok\":true}".into())
                }
                _ => panic!("expected tvp draw"),
            },
        )
        .unwrap();
        assert_eq!(draw_ok["result"]["content"][0]["text"], "{\"ok\":true}");

        let browser_ok = mcp_response(
            json!({"id":4,"method":"tools/call","params":{"name":"browser_open","arguments":{"url":"https://example.com"}}}),
            false,
            false,
            true,
            false,
            |call| match call {
                BridgeCall::Browser(BrowserToolRequest::Open { url, new_tab }) => {
                    assert_eq!(url, "https://example.com");
                    assert!(!new_tab);
                    Ok("{\"ok\":true}".into())
                }
                _ => panic!("expected browser open"),
            },
        )
        .unwrap();
        assert_eq!(browser_ok["result"]["content"][0]["text"], "{\"ok\":true}");

        let browser_blocked_url = mcp_response(
            json!({"id":5,"method":"tools/call","params":{"name":"browser_open","arguments":{"url":"file:///etc/passwd"}}}),
            false,
            false,
            true,
            false,
            |_| panic!("file:// URL must be rejected before dispatch"),
        )
        .unwrap();
        assert_eq!(browser_blocked_url["result"]["isError"], true);
    }

    #[test]
    fn explicit_command_round_trip_and_invalid_token_rejection() {
        let run = |token: &str| {
            let (mut client, mut server) = UnixStream::pair().unwrap();
            let calls = std::sync::atomic::AtomicUsize::new(0);
            let done = AtomicBool::new(false);
            let cancel = AtomicBool::new(false);
            let result = thread::scope(|s| {
                s.spawn(|| {
                    let result = handle_request(&server, "approved", &done, &cancel, &mut |ask| {
                        calls.fetch_add(1, Ordering::Relaxed);
                        assert_eq!(ask.target, "codex");
                        assert_eq!(ask.last, 2);
                        Ok("Peer reply".into())
                    });
                    write_response(&mut server, result);
                });
                exchange(
                    &mut client,
                    Request {
                        token: token.into(),
                        invocation: Some(Invocation {
                            target: "codex".into(),
                            last: 2,
                            message: "review".into(),
                            extra: 0,
                        }),
                        tvp: None,
                        browser: None,
                        inspect: None,
                    },
                )
            });
            (result, calls.load(Ordering::Relaxed))
        };
        assert_eq!(run("approved"), (Ok("Peer reply".into()), 1));
        let (result, calls) = run("unauthorized");
        assert!(result.is_err());
        assert_eq!(calls, 0);
    }

    #[test]
    fn command_context_options_are_explicit_and_bounded() {
        let args = |extra: &[&str]| {
            let mut a = vec![
                "--socket",
                "/tmp/socket",
                "--token",
                "token",
                "--target",
                "codex",
            ];
            a.extend(extra);
            a.into_iter().map(str::to_owned).collect::<Vec<_>>()
        };
        let (_, r) = parse(&args(&["--message", "hello"])).unwrap();
        let inv = r.invocation.unwrap();
        assert_eq!((inv.last, inv.extra), (0, 0));
        let (_, r) = parse(&args(&["--last", "3", "--message", "why?", "--extra", "1"])).unwrap();
        let inv = r.invocation.unwrap();
        assert_eq!((inv.last, inv.extra), (3, 1));
        assert!(parse(&args(&["--last", "25"])).is_err());
        assert!(parse(&args(&[])).is_err());
        assert!(parse(&args(&["--message", "x", "--extra", "9"])).is_err());
    }
}
