//! Isolated Chrome-only browser automation over Chrome DevTools Protocol (CDP).
//! Zero external crate dependencies: uses localhost-only HTTP + RFC 6455 WebSocket
//! talking exclusively to a Tandem-managed Chrome instance with its own profile.
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use crate::{
    chat::{id, Res},
    tvp::encode_base64,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{Read, Write},
    net::{Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::State;

const CDP_WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_WS_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_HTTP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub available: bool,
    pub chrome_path: Option<String>,
    pub running: bool,
    pub port: Option<u16>,
    pub profile_dir: String,
    pub tabs_count: usize,
    pub active_tab_id: Option<String>,
    pub active_url: Option<String>,
    pub active_title: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserToolRequest {
    Status,
    Open {
        url: String,
        #[serde(default, rename = "newTab")]
        new_tab: bool,
    },
    Tabs {
        #[serde(default = "default_tabs_op")]
        op: String,
        #[serde(default, rename = "tabId")]
        tab_id: Option<String>,
        #[serde(default)]
        url: Option<String>,
    },
    Snapshot {
        #[serde(default, rename = "maxChars")]
        max_chars: Option<usize>,
    },
    Click {
        #[serde(default, rename = "ref")]
        element_ref: Option<u32>,
        #[serde(default)]
        selector: Option<String>,
        #[serde(default)]
        x: Option<f64>,
        #[serde(default)]
        y: Option<f64>,
    },
    Type {
        #[serde(default, rename = "ref")]
        element_ref: Option<u32>,
        #[serde(default)]
        selector: Option<String>,
        text: String,
        #[serde(default)]
        clear: bool,
        #[serde(default)]
        submit: bool,
    },
    Press {
        key: String,
    },
    Scroll {
        #[serde(default)]
        direction: Option<String>,
        #[serde(default, rename = "deltaX")]
        delta_x: Option<f64>,
        #[serde(default, rename = "deltaY")]
        delta_y: Option<f64>,
    },
    Screenshot {
        #[serde(default, rename = "fullPage")]
        full_page: bool,
        #[serde(default, rename = "includeBase64")]
        include_base64: bool,
    },
    Console {
        #[serde(default)]
        clear: bool,
    },
}

fn default_tabs_op() -> String {
    "list".into()
}

impl BrowserToolRequest {
    pub fn validate(&self) -> Res<()> {
        match self {
            Self::Status | Self::Console { .. } | Self::Screenshot { .. } => Ok(()),
            Self::Open { url, .. } => {
                validate_browser_url(url)?;
                Ok(())
            }
            Self::Tabs { op, tab_id, url } => {
                if !matches!(op.as_str(), "list" | "select" | "new" | "close") {
                    return Err("browser_tabs op must be 'list', 'select', 'new', or 'close'.".into());
                }
                if matches!(op.as_str(), "select" | "close")
                    && tab_id.as_deref().map(str::trim).unwrap_or("").is_empty()
                {
                    return Err(format!("browser_tabs op '{op}' requires tabId."));
                }
                if let Some(ref u) = url {
                    validate_browser_url(u)?;
                }
                Ok(())
            }
            Self::Snapshot { max_chars } => {
                if let Some(n) = max_chars {
                    if *n == 0 || *n > 16_000 {
                        return Err("browser_snapshot maxChars must be 1..=16000.".into());
                    }
                }
                Ok(())
            }
            Self::Click {
                element_ref,
                selector,
                x,
                y,
            } => {
                let has_xy = x.is_some() && y.is_some();
                if element_ref.is_none()
                    && selector.as_deref().map(str::trim).unwrap_or("").is_empty()
                    && !has_xy
                {
                    return Err(
                        "browser_click requires ref (from browser_snapshot), selector, or both x and y."
                            .into(),
                    );
                }
                if let (Some(xv), Some(yv)) = (x, y) {
                    if !xv.is_finite() || !yv.is_finite() || *xv < 0.0 || *yv < 0.0 {
                        return Err("browser_click x/y must be finite non-negative numbers.".into());
                    }
                }
                if let Some(ref sel) = selector {
                    if sel.len() > 512 || sel.contains('\0') {
                        return Err("Invalid CSS selector.".into());
                    }
                }
                Ok(())
            }
            Self::Type {
                selector,
                text,
                ..
            } => {
                if text.len() > 16_384 || text.contains('\0') {
                    return Err("browser_type text exceeds 16 KiB or contains NUL.".into());
                }
                if let Some(ref sel) = selector {
                    if sel.len() > 512 || sel.contains('\0') {
                        return Err("Invalid CSS selector.".into());
                    }
                }
                Ok(())
            }
            Self::Press { key } => {
                if key.trim().is_empty() || key.len() > 32 || key.chars().any(char::is_control) {
                    return Err("Invalid key name for browser_press.".into());
                }
                Ok(())
            }
            Self::Scroll {
                direction,
                delta_x,
                delta_y,
            } => {
                if let Some(ref d) = direction {
                    if !matches!(d.as_str(), "down" | "up" | "top" | "bottom" | "left" | "right") {
                        return Err(
                            "browser_scroll direction must be down, up, top, bottom, left, or right."
                                .into(),
                        );
                    }
                }
                if let Some(dx) = delta_x {
                    if !dx.is_finite() {
                        return Err("deltaX must be finite.".into());
                    }
                }
                if let Some(dy) = delta_y {
                    if !dy.is_finite() {
                        return Err("deltaY must be finite.".into());
                    }
                }
                Ok(())
            }
        }
    }
}

pub fn validate_browser_url(raw: &str) -> Res<String> {
    let url = raw.trim();
    if url.is_empty()
        || url.len() > 4096
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Invalid URL: must be non-empty, <= 4096 bytes, with no spaces or control characters.".into());
    }
    let lower = url.to_ascii_lowercase();
    if lower == "about:blank" {
        return Ok("about:blank".into());
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = &url[url.find("://").unwrap() + 3..];
        if rest.is_empty() || rest.starts_with('/') {
            return Err("Invalid URL: missing host.".into());
        }
        return Ok(url.to_string());
    }
    Err("Blocked URL scheme: Tandem Chrome only permits http://, https://, or about:blank (file://, chrome://, javascript:, and data: are blocked).".into())
}

pub fn find_chrome_binary() -> Option<PathBuf> {
    let candidates = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if crate::discovery::is_executable(&p) {
            return Some(p);
        }
    }
    #[cfg(windows)]
    for root in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(root) {
            for relative in ["Google/Chrome/Application/chrome.exe", "Chromium/Application/chrome.exe", "BraveSoftware/Brave-Browser/Application/brave.exe"] {
                let p = PathBuf::from(&base).join(relative);
                if crate::discovery::is_executable(&p) { return Some(p); }
            }
        }
    }
    let paths = crate::discovery::paths();
    for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "brave-browser", "chrome", "brave"] {
        if let Some(p) = crate::discovery::executable_by_name(name, &paths) {
            return Some(p);
        }
    }
    None
}

fn default_profile_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library/Application Support/Tandem/chrome-profile");
    }
    std::env::temp_dir().join("tandem-chrome-profile")
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CdpTarget {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    web_socket_debugger_url: Option<String>,
}

struct ManagedChrome {
    child: Option<Child>,
    port: u16,
    active_tab_id: Option<String>,
}

struct BrowserState {
    profile_dir: PathBuf,
    chrome: Option<ManagedChrome>,
}

pub struct BrowserManager {
    state: Mutex<BrowserState>,
}

impl Default for BrowserManager {
    fn default() -> Self {
        Self {
            state: Mutex::new(BrowserState {
                profile_dir: default_profile_dir(),
                chrome: None,
            }),
        }
    }
}

impl BrowserManager {
    pub fn set_profile_dir(&self, dir: PathBuf) {
        if let Ok(mut s) = self.state.lock() {
            s.profile_dir = dir;
        }
    }

    pub fn shutdown(&self) {
        let _ = self.close();
    }

    pub fn close(&self) -> BrowserStatus {
        let existing = self
            .state
            .lock()
            .ok()
            .and_then(|mut s| s.chrome.take().map(|c| (c, s.profile_dir.clone())));
        if let Some((mut managed, profile_dir)) = existing {
            // Try clean CDP shutdown first (handles both spawned and re-attached instances).
            if let Ok(raw) = cdp_http_get_timeout(managed.port, "/json/version", Duration::from_millis(600)) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(ws) = v["webSocketDebuggerUrl"].as_str() {
                        if let Ok(mut sock) = CdpSocket::connect(ws) {
                            let _ = sock.send_cmd("Browser.close", json!({}));
                        }
                    }
                }
            }
            if let Some(ref mut child) = managed.child {
                let deadline = Instant::now() + Duration::from_millis(600);
                let mut exited = false;
                while Instant::now() < deadline {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        exited = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(40));
                }
                if !exited {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            let _ = fs::remove_file(profile_dir.join("DevToolsActivePort"));
        }
        self.status()
    }

    pub fn status(&self) -> BrowserStatus {
        let chrome_path = find_chrome_binary();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let profile_dir = guard.profile_dir.to_string_lossy().into_owned();
        let alive = Self::check_alive(&mut guard);
        if !alive {
            return BrowserStatus {
                available: chrome_path.is_some(),
                chrome_path: chrome_path.map(|p| p.to_string_lossy().into_owned()),
                running: false,
                port: None,
                profile_dir,
                tabs_count: 0,
                active_tab_id: None,
                active_url: None,
                active_title: None,
            };
        }
        let port = guard.chrome.as_ref().map(|c| c.port).unwrap();
        let active_id = guard.chrome.as_ref().and_then(|c| c.active_tab_id.clone());
        drop(guard);

        let tabs = list_page_targets(port).unwrap_or_default();
        let active = active_id
            .as_deref()
            .and_then(|aid| tabs.iter().find(|t| t.id == aid))
            .or_else(|| tabs.first());
        BrowserStatus {
            available: chrome_path.is_some(),
            chrome_path: chrome_path.map(|p| p.to_string_lossy().into_owned()),
            running: true,
            port: Some(port),
            profile_dir,
            tabs_count: tabs.len(),
            active_tab_id: active.map(|t| t.id.clone()),
            active_url: active.map(|t| t.url.clone()),
            active_title: active.map(|t| t.title.clone()),
        }
    }

    pub fn launch(&self, initial_url: Option<&str>) -> Res<BrowserStatus> {
        let valid_url = match initial_url {
            Some(u) if !u.trim().is_empty() => Some(validate_browser_url(u)?),
            _ => None,
        };
        let port = self.ensure_running()?;
        if let Some(url) = valid_url {
            let _ = self.open_url_on_port(port, &url, false)?;
        }
        Ok(self.status())
    }

    fn check_alive(state: &mut BrowserState) -> bool {
        let Some(ref mut managed) = state.chrome else {
            return false;
        };
        if let Some(ref mut child) = managed.child {
            match child.try_wait() {
                Ok(Some(_)) => {
                    state.chrome = None;
                    return false;
                }
                Err(_) => {
                    state.chrome = None;
                    return false;
                }
                Ok(None) => {}
            }
        }
        if cdp_http_get_timeout(managed.port, "/json/version", Duration::from_millis(900)).is_ok() {
            true
        } else {
            if managed.child.is_none() {
                state.chrome = None;
            }
            false
        }
    }

    fn ensure_running(&self) -> Res<u16> {
        let mut guard = self.state.lock().map_err(|_| "Browser lock poisoned.")?;
        if Self::check_alive(&mut guard) {
            return Ok(guard.chrome.as_ref().unwrap().port);
        }
        let chrome_bin = find_chrome_binary().ok_or(
            "Google Chrome (or Chromium/Brave) was not found in standard installation locations or PATH. Install Chrome to use Tandem Browser.",
        )?;
        let profile_dir = guard.profile_dir.clone();
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(&profile_dir)
            .map_err(|e| format!("Cannot create isolated Tandem Chrome profile directory: {e}"))?;

        // Re-attach to an already-running Tandem Chrome using this isolated profile if reachable.
        let active_port_file = profile_dir.join("DevToolsActivePort");
        if let Some(existing_port) = read_devtools_active_port(&active_port_file) {
            if cdp_http_get_timeout(existing_port, "/json/version", Duration::from_millis(700))
                .is_ok()
            {
                let active_tab_id = list_page_targets(existing_port)
                    .ok()
                    .and_then(|tabs| tabs.into_iter().next().map(|t| t.id));
                guard.chrome = Some(ManagedChrome {
                    child: None,
                    port: existing_port,
                    active_tab_id,
                });
                return Ok(existing_port);
            }
            let _ = fs::remove_file(&active_port_file);
        }

        let port = pick_free_loopback_port()?;
        let stderr_path = profile_dir.join("chrome-stderr.log");
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        options.mode(0o600);
        let stderr_cfg = options.open(&stderr_path)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());

        let mut cmd = Command::new(&chrome_bin);
        cmd.args([
            format!("--remote-debugging-port={port}"),
            format!("--user-data-dir={}", profile_dir.display()),
            "--no-first-run".into(),
            "--no-default-browser-check".into(),
            "--disable-default-apps".into(),
            "--disable-sync".into(),
            "--disable-background-networking".into(),
            "--use-mock-keychain".into(),
            "--password-store=basic".into(),
            "--new-window".into(),
            "about:blank".into(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr_cfg);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to launch Tandem Chrome: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(15);
        let mut ready_port: Option<u16> = None;
        while Instant::now() < deadline {
            let probe_port = read_devtools_active_port(&active_port_file).unwrap_or(port);
            if cdp_http_get_timeout(probe_port, "/json/version", Duration::from_millis(1200))
                .is_ok()
            {
                ready_port = Some(probe_port);
                break;
            }
            if probe_port != port
                && cdp_http_get_timeout(port, "/json/version", Duration::from_millis(1200)).is_ok()
            {
                ready_port = Some(port);
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                // Chrome may have handed off to an already-running instance on this profile.
                if let Some(handoff_port) = read_devtools_active_port(&active_port_file) {
                    if cdp_http_get_timeout(
                        handoff_port,
                        "/json/version",
                        Duration::from_millis(900),
                    )
                    .is_ok()
                    {
                        let active_tab_id = list_page_targets(handoff_port)
                            .ok()
                            .and_then(|tabs| tabs.into_iter().next().map(|t| t.id));
                        guard.chrome = Some(ManagedChrome {
                            child: None,
                            port: handoff_port,
                            active_tab_id,
                        });
                        return Ok(handoff_port);
                    }
                }
                let detail = read_stderr_tail(&stderr_path);
                return Err(format!(
                    "Tandem Chrome exited immediately on startup ({status}).{detail}"
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
        let Some(bound_port) = ready_port else {
            let _ = child.kill();
            let _ = child.wait();
            let detail = read_stderr_tail(&stderr_path);
            return Err(format!(
                "Timed out waiting for Tandem Chrome DevTools Protocol on loopback port {port}.{detail}"
            ));
        };

        let active_tab_id = list_page_targets(bound_port)
            .ok()
            .and_then(|tabs| tabs.into_iter().next().map(|t| t.id));
        guard.chrome = Some(ManagedChrome {
            child: Some(child),
            port: bound_port,
            active_tab_id,
        });
        Ok(bound_port)
    }

    fn resolve_active_target(&self, port: u16) -> Res<CdpTarget> {
        let mut tabs = list_page_targets(port)?;
        if tabs.is_empty() {
            let created = create_new_tab(port, "about:blank")?;
            tabs.push(created);
        }
        let mut guard = self.state.lock().map_err(|_| "Browser lock poisoned.")?;
        let preferred = guard
            .chrome
            .as_ref()
            .and_then(|c| c.active_tab_id.clone());
        let chosen = preferred
            .as_deref()
            .and_then(|id| tabs.iter().find(|t| t.id == id))
            .cloned()
            .unwrap_or_else(|| tabs[0].clone());
        if let Some(ref mut c) = guard.chrome {
            c.active_tab_id = Some(chosen.id.clone());
        }
        Ok(chosen)
    }

    fn set_active_tab_id(&self, tab_id: String) {
        if let Ok(mut guard) = self.state.lock() {
            if let Some(ref mut c) = guard.chrome {
                c.active_tab_id = Some(tab_id);
            }
        }
    }

    fn open_url_on_port(&self, port: u16, url: &str, new_tab: bool) -> Res<Value> {
        let (target, mut sock) = if new_tab {
            let tab = create_new_tab(port, url)?;
            self.set_active_tab_id(tab.id.clone());
            let ws_url = tab
                .web_socket_debugger_url
                .as_deref()
                .ok_or("Created tab has no CDP WebSocket URL.")?;
            let mut s = CdpSocket::connect(ws_url)?;
            let _ = s.send_cmd("Page.enable", json!({}));
            let _ = s.send_cmd(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": CONSOLE_HOOK_JS }),
            );
            (tab, s)
        } else {
            let tab = self.resolve_active_target(port)?;
            let ws_url = tab
                .web_socket_debugger_url
                .as_deref()
                .ok_or("Active tab has no CDP WebSocket URL.")?;
            let mut s = CdpSocket::connect(ws_url)?;
            let _ = s.send_cmd("Page.enable", json!({}));
            let _ = s.send_cmd(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": CONSOLE_HOOK_JS }),
            );
            let _ = s.send_cmd("Page.navigate", json!({ "url": url }))?;
            (tab, s)
        };

        // Fast single-socket readiness wait so immediate snapshots see loaded DOM.
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut final_url = url.to_string();
        let mut final_title = target.title.clone();
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(80));
            if let Ok(state) = sock.eval_js(
                "({ready: document.readyState, url: location.href, title: document.title})",
            ) {
                final_url = state["url"].as_str().unwrap_or(&final_url).to_string();
                final_title = state["title"].as_str().unwrap_or(&final_title).to_string();
                let ready = state["ready"].as_str().unwrap_or("");
                if matches!(ready, "interactive" | "complete")
                    && (url == "about:blank" || final_url != "about:blank")
                {
                    let _ = sock.eval_js(CONSOLE_HOOK_JS);
                    break;
                }
            }
        }
        Ok(json!({
            "ok": true,
            "tabId": target.id,
            "url": final_url,
            "title": final_title,
        }))
    }

    pub fn handle_tool_call(&self, req: &BrowserToolRequest) -> Res<String> {
        req.validate()?;
        match req {
            BrowserToolRequest::Status => {
                let st = self.status();
                Ok(serde_json::to_string(&st).unwrap_or_else(|_| "{}".into()))
            }
            BrowserToolRequest::Open { url, new_tab } => {
                let valid = validate_browser_url(url)?;
                let port = self.ensure_running()?;
                let res = self.open_url_on_port(port, &valid, *new_tab)?;
                Ok(res.to_string())
            }
            BrowserToolRequest::Tabs { op, tab_id, url } => {
                let port = self.ensure_running()?;
                match op.as_str() {
                    "list" => {
                        let tabs = list_page_targets(port)?;
                        let active_id = self
                            .state
                            .lock()
                            .ok()
                            .and_then(|s| s.chrome.as_ref().and_then(|c| c.active_tab_id.clone()));
                        let items: Vec<Value> = tabs
                            .iter()
                            .map(|t| {
                                json!({
                                    "tabId": t.id,
                                    "title": t.title,
                                    "url": t.url,
                                    "active": active_id.as_deref() == Some(t.id.as_str()),
                                })
                            })
                            .collect();
                        Ok(json!({ "count": items.len(), "tabs": items }).to_string())
                    }
                    "select" => {
                        let id_str = tab_id.as_deref().unwrap_or("");
                        let tabs = list_page_targets(port)?;
                        let found = tabs
                            .into_iter()
                            .find(|t| t.id == id_str)
                            .ok_or("Tab ID not found.")?;
                        let _ = cdp_http_get(port, &format!("/json/activate/{}", found.id));
                        self.set_active_tab_id(found.id.clone());
                        Ok(json!({
                            "ok": true,
                            "tabId": found.id,
                            "url": found.url,
                            "title": found.title,
                        })
                        .to_string())
                    }
                    "new" => {
                        let target_url = match url {
                            Some(u) => validate_browser_url(u)?,
                            None => "about:blank".into(),
                        };
                        let res = self.open_url_on_port(port, &target_url, true)?;
                        Ok(res.to_string())
                    }
                    "close" => {
                        let id_str = tab_id.as_deref().unwrap_or("");
                        let _ = cdp_http_get(port, &format!("/json/close/{id_str}"))?;
                        let remaining = list_page_targets(port).unwrap_or_default();
                        if let Some(first) = remaining.first() {
                            self.set_active_tab_id(first.id.clone());
                        }
                        Ok(json!({ "ok": true, "closed": id_str, "remaining": remaining.len() })
                            .to_string())
                    }
                    _ => Err("Unsupported tabs op.".into()),
                }
            }
            BrowserToolRequest::Snapshot { max_chars } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                let _ = sock.eval_js(CONSOLE_HOOK_JS);
                let cap = max_chars.unwrap_or(4000).clamp(200, 16_000);
                let js = format!("({SNAPSHOT_JS})({cap})");
                let snap = sock.eval_js(&js)?;
                Ok(snap.to_string())
            }
            BrowserToolRequest::Click {
                element_ref,
                selector,
                x,
                y,
            } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                let (cx, cy, label) = if let (Some(xv), Some(yv)) = (x, y) {
                    (*xv, *yv, format!("({xv:.0}, {yv:.0})"))
                } else {
                    let target_js = resolve_element_js(*element_ref, selector.as_deref());
                    let expr = format!(
                        "(() => {{ const el = {target_js}; if (!el) return {{ error: 'Element not found. Run browser_snapshot first.' }}; el.scrollIntoView({{block:'center', inline:'center'}}); const r = el.getBoundingClientRect(); if (r.width <= 0 && r.height <= 0) return {{ error: 'Element is not visible.' }}; return {{ x: r.left + r.width / 2, y: r.top + r.height / 2, label: (el.innerText || el.getAttribute('aria-label') || el.tagName || '').trim().slice(0, 60) }}; }})()"
                    );
                    let info = sock.eval_js(&expr)?;
                    if let Some(err) = info["error"].as_str() {
                        return Err(err.to_string());
                    }
                    (
                        info["x"].as_f64().ok_or("Unable to locate element X.")?,
                        info["y"].as_f64().ok_or("Unable to locate element Y.")?,
                        info["label"].as_str().unwrap_or("element").to_string(),
                    )
                };
                sock.send_cmd(
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseMoved","x":cx,"y":cy}),
                )?;
                sock.send_cmd(
                    "Input.dispatchMouseEvent",
                    json!({"type":"mousePressed","x":cx,"y":cy,"button":"left","clickCount":1}),
                )?;
                sock.send_cmd(
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseReleased","x":cx,"y":cy,"button":"left","clickCount":1}),
                )?;
                thread::sleep(Duration::from_millis(120));
                let after = sock
                    .eval_js("({url: location.href, title: document.title})")
                    .unwrap_or_else(|_| json!({}));
                Ok(json!({
                    "ok": true,
                    "clicked": label,
                    "x": cx.round(),
                    "y": cy.round(),
                    "url": after["url"],
                    "title": after["title"],
                })
                .to_string())
            }
            BrowserToolRequest::Type {
                element_ref,
                selector,
                text,
                clear,
                submit,
            } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                if element_ref.is_some() || selector.is_some() {
                    let target_js = resolve_element_js(*element_ref, selector.as_deref());
                    let clear_flag = if *clear { "true" } else { "false" };
                    let expr = format!(
                        "(() => {{ const el = {target_js}; if (!el) return {{ error: 'Element not found.' }}; el.scrollIntoView({{block:'center'}}); el.focus(); if ({clear_flag} && 'value' in el) {{ el.value = ''; el.dispatchEvent(new Event('input', {{bubbles:true}})); }} return {{ ok: true, tag: el.tagName }}; }})()"
                    );
                    let info = sock.eval_js(&expr)?;
                    if let Some(err) = info["error"].as_str() {
                        return Err(err.to_string());
                    }
                }
                if !text.is_empty() {
                    sock.send_cmd("Input.insertText", json!({ "text": text }))?;
                }
                if *submit {
                    dispatch_named_key(&mut sock, "Enter")?;
                }
                Ok(json!({
                    "ok": true,
                    "typedChars": text.chars().count(),
                    "submitted": *submit,
                })
                .to_string())
            }
            BrowserToolRequest::Press { key } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                dispatch_named_key(&mut sock, key.trim())?;
                Ok(json!({ "ok": true, "key": key.trim() }).to_string())
            }
            BrowserToolRequest::Scroll {
                direction,
                delta_x,
                delta_y,
            } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                let expr = match direction.as_deref() {
                    Some("top") => "window.scrollTo(0, 0); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    Some("bottom") => "window.scrollTo(0, document.documentElement.scrollHeight); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    Some("up") => "window.scrollBy(0, -Math.round(window.innerHeight * 0.75)); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    Some("down") => "window.scrollBy(0, Math.round(window.innerHeight * 0.75)); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    Some("left") => "window.scrollBy(-Math.round(window.innerWidth * 0.5), 0); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    Some("right") => "window.scrollBy(Math.round(window.innerWidth * 0.5), 0); ({x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight})".to_string(),
                    _ => {
                        let dx = delta_x.unwrap_or(0.0);
                        let dy = delta_y.unwrap_or(500.0);
                        format!("window.scrollBy({dx}, {dy}); ({{x: window.scrollX, y: window.scrollY, maxY: document.documentElement.scrollHeight}})")
                    }
                };
                let pos = sock.eval_js(&expr)?;
                Ok(json!({ "ok": true, "scroll": pos }).to_string())
            }
            BrowserToolRequest::Screenshot {
                full_page,
                include_base64,
            } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                let resp = sock.send_cmd(
                    "Page.captureScreenshot",
                    json!({
                        "format": "jpeg",
                        "quality": 70,
                        "captureBeyondViewport": *full_page,
                    }),
                )?;
                let b64 = resp["data"]
                    .as_str()
                    .ok_or("Chrome did not return screenshot data.")?;
                let bytes = decode_base64(b64)?;
                let out_path = std::env::temp_dir().join(format!("tandem-browser-{}.jpg", id()));
                fs::write(&out_path, &bytes)
                    .map_err(|e| format!("Unable to save browser screenshot: {e}"))?;
                #[cfg(unix)]
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(0o600));
                let mut payload = json!({
                    "ok": true,
                    "url": tab.url,
                    "title": tab.title,
                    "bytes": bytes.len(),
                    "path": out_path.to_string_lossy(),
                });
                if *include_base64 && b64.len() <= 200_000 {
                    payload["dataUrl"] = json!(format!("data:image/jpeg;base64,{b64}"));
                }
                Ok(payload.to_string())
            }
            BrowserToolRequest::Console { clear } => {
                let port = self.ensure_running()?;
                let tab = self.resolve_active_target(port)?;
                let ws_url = tab
                    .web_socket_debugger_url
                    .as_deref()
                    .ok_or("Active tab has no CDP WebSocket URL.")?;
                let mut sock = CdpSocket::connect(ws_url)?;
                let _ = sock.eval_js(CONSOLE_HOOK_JS);
                let clear_js = if *clear { "true" } else { "false" };
                let logs = sock.eval_js(&format!(
                    "(() => {{ const arr = Array.isArray(window.__tandemConsole) ? window.__tandemConsole.slice(-50) : []; if ({clear_js}) window.__tandemConsole = []; return {{ count: arr.length, entries: arr }}; }})()"
                ))?;
                Ok(logs.to_string())
            }
        }
    }
}

impl Drop for BrowserManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn resolve_element_js(element_ref: Option<u32>, selector: Option<&str>) -> String {
    if let Some(r) = element_ref {
        return format!("document.querySelector('[data-tandem-ref=\"{r}\"]')");
    }
    let sel = serde_json::to_string(selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    format!("document.querySelector({sel})")
}

fn dispatch_named_key(sock: &mut CdpSocket, key: &str) -> Res<()> {
    let (k, code, vk, text) = match key {
        "Enter" => ("Enter", "Enter", 13, Some("\r")),
        "Tab" => ("Tab", "Tab", 9, None),
        "Escape" | "Esc" => ("Escape", "Escape", 27, None),
        "Backspace" => ("Backspace", "Backspace", 8, None),
        "Space" | " " => (" ", "Space", 32, Some(" ")),
        "ArrowDown" => ("ArrowDown", "ArrowDown", 40, None),
        "ArrowUp" => ("ArrowUp", "ArrowUp", 38, None),
        "ArrowLeft" => ("ArrowLeft", "ArrowLeft", 37, None),
        "ArrowRight" => ("ArrowRight", "ArrowRight", 39, None),
        "PageDown" => ("PageDown", "PageDown", 34, None),
        "PageUp" => ("PageUp", "PageUp", 33, None),
        "Home" => ("Home", "Home", 36, None),
        "End" => ("End", "End", 35, None),
        other => (other, other, 0, if other.len() == 1 { Some(other) } else { None }),
    };
    let mut down = json!({
        "type": "keyDown",
        "key": k,
        "code": code,
        "windowsVirtualKeyCode": vk,
    });
    if let Some(t) = text {
        down["text"] = json!(t);
    }
    sock.send_cmd("Input.dispatchKeyEvent", down)?;
    sock.send_cmd(
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "key": k,
            "code": code,
            "windowsVirtualKeyCode": vk,
        }),
    )?;
    Ok(())
}

const CONSOLE_HOOK_JS: &str = r#"(() => {
  if (window.__tandemConsoleHooked) return true;
  window.__tandemConsoleHooked = true;
  window.__tandemConsole = window.__tandemConsole || [];
  const push = (level, args) => {
    try {
      const msg = Array.from(args).map((a) => typeof a === 'string' ? a : JSON.stringify(a)).join(' ').slice(0, 500);
      window.__tandemConsole.push({ level, message: msg, ts: Date.now() });
      if (window.__tandemConsole.length > 100) window.__tandemConsole.shift();
    } catch (_) {}
  };
  for (const level of ['log', 'warn', 'error', 'info']) {
    const orig = console[level];
    if (typeof orig === 'function') {
      console[level] = function(...args) { push(level, args); return orig.apply(this, args); };
    }
  }
  window.addEventListener('error', (ev) => push('uncaught', [ev.message || 'Script error']));
  window.addEventListener('unhandledrejection', (ev) => push('rejection', [String(ev.reason || 'Unhandled rejection')]));
  return true;
})()"#;

const SNAPSHOT_JS: &str = r#"(maxChars) => {
  for (const old of document.querySelectorAll('[data-tandem-ref]')) {
    old.removeAttribute('data-tandem-ref');
  }
  const selector = 'a[href], button, input, textarea, select, [role="button"], [role="link"], [role="textbox"], [contenteditable="true"]';
  const nodes = Array.from(document.querySelectorAll(selector));
  const elements = [];
  let ref = 1;
  for (const el of nodes) {
    if (elements.length >= 60) break;
    const style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    el.setAttribute('data-tandem-ref', String(ref));
    const tag = el.tagName.toLowerCase();
    const text = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('title') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
    const entry = {
      ref,
      tag,
      type: el.getAttribute('type') || undefined,
      role: el.getAttribute('role') || undefined,
      text: text || undefined,
      placeholder: el.getAttribute('placeholder') || undefined,
      value: (tag === 'input' || tag === 'textarea' || tag === 'select') ? String(el.value || '').slice(0, 80) : undefined,
      href: tag === 'a' ? (el.getAttribute('href') || '').slice(0, 140) : undefined,
      rect: { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) }
    };
    elements.push(entry);
    ref += 1;
  }
  const rawText = (document.body ? document.body.innerText : '').replace(/\n{3,}/g, '\n\n').trim();
  const truncated = rawText.length > maxChars;
  return {
    url: location.href,
    title: document.title,
    viewport: { w: window.innerWidth, h: window.innerHeight },
    scroll: { x: Math.round(window.scrollX), y: Math.round(window.scrollY), maxY: document.documentElement.scrollHeight },
    truncated,
    text: rawText.slice(0, maxChars),
    elements
  };
}"#;

fn pick_free_loopback_port() -> Res<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Cannot allocate local debug port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|_| "Cannot inspect local debug port.")?
        .port();
    drop(listener);
    Ok(port)
}

fn list_page_targets(port: u16) -> Res<Vec<CdpTarget>> {
    let raw = cdp_http_get(port, "/json/list")?;
    let targets: Vec<CdpTarget> =
        serde_json::from_str(&raw).map_err(|_| "Invalid CDP /json/list response.")?;
    Ok(targets
        .into_iter()
        .filter(|t| t.kind == "page" && t.web_socket_debugger_url.is_some())
        .collect())
}

fn create_new_tab(port: u16, url: &str) -> Res<CdpTarget> {
    let encoded = percent_encode_query(url);
    let path = format!("/json/new?{encoded}");
    // Chrome 111+ requires PUT for /json/new; fall back to GET for older versions.
    let raw = cdp_http_request(port, "PUT", &path)
        .or_else(|_| cdp_http_request(port, "GET", &path))?;
    serde_json::from_str(&raw).map_err(|_| "Unable to parse created Chrome tab.".into())
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~:/?&=#+@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn read_devtools_active_port(path: &Path) -> Option<u16> {
    let raw = fs::read_to_string(path).ok()?;
    raw.lines().next()?.trim().parse::<u16>().ok().filter(|p| *p > 0)
}

fn read_stderr_tail(path: &Path) -> String {
    let Ok(raw) = fs::read_to_string(path) else {
        return String::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tail: String = trimmed
        .lines()
        .rev()
        .take(5)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    let clipped: String = tail.chars().take(420).collect();
    format!(" Chrome log: {clipped}")
}

fn connect_loopback(port: u16, timeout: Duration) -> Res<TcpStream> {
    let v4 = SocketAddr::from(([127, 0, 0, 1], port));
    if let Ok(stream) = TcpStream::connect_timeout(&v4, timeout) {
        return Ok(stream);
    }
    let v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&v6, timeout)
        .map_err(|_| "Tandem Chrome DevTools endpoint is not reachable.".into())
}

fn cdp_http_get(port: u16, path: &str) -> Res<String> {
    cdp_http_request_timeout(port, "GET", path, Duration::from_secs(5))
}

fn cdp_http_get_timeout(port: u16, path: &str, timeout: Duration) -> Res<String> {
    cdp_http_request_timeout(port, "GET", path, timeout)
}

fn cdp_http_request(port: u16, method: &str, path: &str) -> Res<String> {
    cdp_http_request_timeout(port, method, path, Duration::from_secs(5))
}

fn cdp_http_request_timeout(
    port: u16,
    method: &str,
    path: &str,
    timeout: Duration,
) -> Res<String> {
    let mut stream = connect_loopback(port, timeout.min(Duration::from_secs(2)))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let req = if method.eq_ignore_ascii_case("GET") {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        )
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "Failed to send CDP HTTP request.")?;

    read_http_response(&mut stream)
}

fn read_http_response<R: Read>(stream: &mut R) -> Res<String> {
    // Read headers incrementally so we NEVER hang waiting for EOF on HTTP/1.1 keep-alive
    // connections (Chromium's net::HttpServer keeps sockets open even with Connection: close).
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() >= 65_536 {
            return Err("Chrome CDP HTTP response headers too large.".into());
        }
        let n = stream
            .read(&mut buf)
            .map_err(|_| "Failed to read CDP HTTP headers.")?;
        if n == 0 {
            return Err("Incomplete HTTP response from Chrome.".into());
        }
        raw.extend_from_slice(&buf[..n]);
    };

    let headers = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let status_line = headers.lines().next().unwrap_or("");
    if !status_line.contains(" 200 ") {
        return Err(format!("Chrome CDP HTTP error: {status_line}"));
    }

    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    for line in headers.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().ok();
            } else if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    let body_start = header_end + 4;
    let decoded = if let Some(expected_len) = content_length {
        if expected_len > MAX_HTTP_RESPONSE_BYTES {
            return Err("Chrome CDP HTTP response exceeds size limit.".into());
        }
        let needed_total = body_start + expected_len;
        while raw.len() < needed_total {
            let n = stream
                .read(&mut buf)
                .map_err(|_| "Failed to read CDP HTTP body.")?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        if raw.len() < needed_total {
            return Err("Truncated CDP HTTP response body.".into());
        }
        raw[body_start..needed_total].to_vec()
    } else if is_chunked {
        while !chunked_body_complete(&raw[body_start..]) {
            if raw.len() >= MAX_HTTP_RESPONSE_BYTES {
                return Err("Chrome CDP chunked response exceeds size limit.".into());
            }
            let n = stream
                .read(&mut buf)
                .map_err(|_| "Failed to read CDP chunked response.")?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        decode_chunked_body(&raw[body_start..])?
    } else {
        while raw.len() < MAX_HTTP_RESPONSE_BYTES {
            let n = stream
                .read(&mut buf)
                .map_err(|_| "Failed to read CDP HTTP response.")?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        raw[body_start..].to_vec()
    };

    String::from_utf8(decoded).map_err(|_| "Non-UTF-8 CDP HTTP response.".into())
}

fn chunked_body_complete(mut input: &[u8]) -> bool {
    while let Some(pos) = input.windows(2).position(|w| w == b"\r\n") {
        let Ok(header) = std::str::from_utf8(&input[..pos]) else {
            return false;
        };
        let size_str = header.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_str, 16) else {
            return false;
        };
        input = &input[pos + 2..];
        if size == 0 {
            return input.starts_with(b"\r\n") || input.windows(4).any(|w| w == b"\r\n\r\n");
        }
        if input.len() < size + 2 {
            return false;
        }
        input = &input[size + 2..];
    }
    false
}

fn decode_chunked_body(mut input: &[u8]) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(pos) = input.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&input[..pos])
            .map_err(|_| "Invalid chunk header.")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16).map_err(|_| "Invalid chunk size.")?;
        input = &input[pos + 2..];
        if size == 0 {
            break;
        }
        if input.len() < size {
            return Err("Truncated chunked body.".into());
        }
        out.extend_from_slice(&input[..size]);
        input = &input[size..];
        if input.starts_with(b"\r\n") {
            input = &input[2..];
        }
    }
    Ok(out)
}

fn parse_loopback_ws_url(ws_url: &str) -> Res<(u16, String)> {
    let rest = ws_url
        .strip_prefix("ws://")
        .ok_or("CDP WebSocket URL must use ws:// on loopback.")?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port_str) = host_port
        .rsplit_once(':')
        .ok_or("Missing port in CDP WebSocket URL.")?;
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
        return Err("Refusing non-loopback CDP WebSocket host.".into());
    }
    let port: u16 = port_str.parse().map_err(|_| "Invalid CDP WebSocket port.")?;
    Ok((port, path.to_string()))
}

struct CdpSocket {
    stream: TcpStream,
    next_id: u64,
}

impl CdpSocket {
    fn connect(ws_url: &str) -> Res<Self> {
        let (port, path) = parse_loopback_ws_url(ws_url)?;
        let mut stream = connect_loopback(port, Duration::from_secs(3))
            .map_err(|_| "Unable to connect to Chrome CDP WebSocket.".to_string())?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(12)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

        let key_bytes = *uuid::Uuid::new_v4().as_bytes();
        let ws_key = encode_base64(&key_bytes);
        let expected_accept = websocket_accept_key(&ws_key);

        let handshake = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|_| "Failed to write CDP WebSocket handshake.")?;

        // Read upgrade response byte-by-byte up to \r\n\r\n so no subsequent WebSocket
        // frame bytes are ever consumed and lost in an intermediate BufReader.
        let mut header_bytes = Vec::with_capacity(256);
        let mut byte = [0u8; 1];
        loop {
            stream
                .read_exact(&mut byte)
                .map_err(|_| "Failed to read CDP WebSocket handshake response.")?;
            header_bytes.push(byte[0]);
            if header_bytes.ends_with(b"\r\n\r\n") {
                break;
            }
            if header_bytes.len() > 16_384 {
                return Err("CDP WebSocket handshake headers too large.".into());
            }
        }
        let header_text = String::from_utf8_lossy(&header_bytes);
        let mut lines = header_text.lines();
        let status = lines.next().unwrap_or("");
        if !status.contains(" 101 ") {
            return Err(format!("CDP WebSocket upgrade failed: {}", status.trim()));
        }
        let mut accept_ok = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                    && v.trim() == expected_accept
                {
                    accept_ok = true;
                }
            }
        }
        if !accept_ok {
            return Err("Invalid Sec-WebSocket-Accept header from Chrome CDP.".into());
        }
        Ok(Self { stream, next_id: 1 })
    }

    fn send_cmd(&mut self, method: &str, params: Value) -> Res<Value> {
        let req_id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params,
        })
        .to_string();
        write_ws_frame(&mut self.stream, 0x1, payload.as_bytes())?;

        loop {
            let msg = read_ws_text_message(&mut self.stream)?;
            let v: Value = serde_json::from_str(&msg)
                .map_err(|_| "Malformed JSON from Chrome CDP.")?;
            if v.get("id").and_then(Value::as_u64) == Some(req_id) {
                if let Some(err) = v.get("error") {
                    let message = err["message"].as_str().unwrap_or("Unknown CDP error");
                    return Err(format!("Chrome CDP error ({method}): {message}"));
                }
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    fn eval_js(&mut self, expression: &str) -> Res<Value> {
        let res = self.send_cmd(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if let Some(exc) = res.get("exceptionDetails") {
            let msg = exc["exception"]["description"]
                .as_str()
                .or_else(|| exc["text"].as_str())
                .unwrap_or("JavaScript evaluation failed");
            return Err(format!("Page JS error: {msg}"));
        }
        Ok(res["result"]["value"].clone())
    }
}

fn write_ws_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> Res<()> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0f)); // FIN=1
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8)); // MASK=1
    } else if len <= 65_535 {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask_uuid = *uuid::Uuid::new_v4().as_bytes();
    let mask = [mask_uuid[0], mask_uuid[1], mask_uuid[2], mask_uuid[3]];
    header.extend_from_slice(&mask);

    let mut masked = Vec::with_capacity(len);
    for (i, b) in payload.iter().enumerate() {
        masked.push(b ^ mask[i & 3]);
    }
    stream
        .write_all(&header)
        .and_then(|_| stream.write_all(&masked))
        .map_err(|_| "Failed to write CDP WebSocket frame.".into())
}

fn read_ws_text_message(stream: &mut TcpStream) -> Res<String> {
    let mut message = Vec::new();
    loop {
        let mut head = [0u8; 2];
        stream
            .read_exact(&mut head)
            .map_err(|_| "Chrome CDP WebSocket closed or timed out.")?;
        let fin = (head[0] & 0x80) != 0;
        let opcode = head[0] & 0x0f;
        let masked = (head[1] & 0x80) != 0;
        let mut len = (head[1] & 0x7f) as u64;
        if len == 126 {
            let mut ext = [0u8; 2];
            stream
                .read_exact(&mut ext)
                .map_err(|_| "Failed to read WebSocket frame length.")?;
            len = u16::from_be_bytes(ext) as u64;
        } else if len == 127 {
            let mut ext = [0u8; 8];
            stream
                .read_exact(&mut ext)
                .map_err(|_| "Failed to read WebSocket 64-bit frame length.")?;
            len = u64::from_be_bytes(ext);
        }
        if len as usize > MAX_WS_MESSAGE_BYTES
            || message.len().saturating_add(len as usize) > MAX_WS_MESSAGE_BYTES
        {
            return Err("CDP WebSocket message exceeds 16 MiB safety limit.".into());
        }
        let mask = if masked {
            let mut m = [0u8; 4];
            stream
                .read_exact(&mut m)
                .map_err(|_| "Failed to read WebSocket mask.")?;
            Some(m)
        } else {
            None
        };
        let mut payload = vec![0u8; len as usize];
        stream
            .read_exact(&mut payload)
            .map_err(|_| "Failed to read WebSocket frame payload.")?;
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i & 3];
            }
        }
        match opcode {
            0x8 => return Err("Chrome CDP WebSocket closed by browser.".into()),
            0x9 => {
                // Ping -> Pong
                let _ = write_ws_frame(stream, 0xA, &payload);
                continue;
            }
            0xA => continue, // Pong
            0x1 | 0x0 => {
                message.extend_from_slice(&payload);
                if fin {
                    return String::from_utf8(message)
                        .map_err(|_| "Non-UTF-8 CDP WebSocket text message.".into());
                }
            }
            _ => {}
        }
    }
}

pub fn websocket_accept_key(client_key: &str) -> String {
    let mut combined = String::with_capacity(client_key.len() + CDP_WS_GUID.len());
    combined.push_str(client_key);
    combined.push_str(CDP_WS_GUID);
    let digest = sha1(combined.as_bytes());
    encode_base64(&digest)
}

/// Pure Rust FIPS 180-4 SHA-1 used strictly for RFC 6455 Sec-WebSocket-Accept verification.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, &word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn decode_base64(input: &str) -> Res<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("Invalid base64 character.".into()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn browser_status(
    browser: State<'_, Arc<BrowserManager>>,
) -> Res<BrowserStatus> {
    let mgr = browser.inner().clone();
    tauri::async_runtime::spawn_blocking(move || Ok(mgr.status()))
        .await
        .map_err(|_| "Browser status worker failed.".to_string())?
}

#[tauri::command]
pub async fn browser_launch(
    browser: State<'_, Arc<BrowserManager>>,
    url: Option<String>,
) -> Res<BrowserStatus> {
    let mgr = browser.inner().clone();
    tauri::async_runtime::spawn_blocking(move || mgr.launch(url.as_deref()))
        .await
        .map_err(|_| "Browser launch worker failed.".to_string())?
}

#[tauri::command]
pub async fn browser_close(
    browser: State<'_, Arc<BrowserManager>>,
) -> Res<BrowserStatus> {
    let mgr = browser.inner().clone();
    tauri::async_runtime::spawn_blocking(move || Ok(mgr.close()))
        .await
        .map_err(|_| "Browser close worker failed.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6455_websocket_accept_key_and_base64_roundtrip() {
        // Official RFC 6455 Section 1.3 test vector.
        assert_eq!(
            websocket_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let raw = b"Tandem Chrome CDP!";
        let b64 = encode_base64(raw);
        assert_eq!(decode_base64(&b64).unwrap(), raw);
    }

    #[test]
    fn browser_url_guardrails_block_local_files_and_chrome_internals() {
        assert_eq!(
            validate_browser_url("https://example.com/path?a=1").unwrap(),
            "https://example.com/path?a=1"
        );
        assert_eq!(
            validate_browser_url("http://127.0.0.1:1420").unwrap(),
            "http://127.0.0.1:1420"
        );
        assert_eq!(validate_browser_url("about:blank").unwrap(), "about:blank");

        for bad in [
            "file:///etc/passwd",
            "chrome://settings",
            "chrome-extension://abcdef/index.html",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "devtools://devtools/bundled/inspector.html",
            "https://example.com/has space",
            "",
        ] {
            assert!(validate_browser_url(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn chunked_http_decoder_and_loopback_ws_validation() {
        let body = b"5\r\nHello\r\n7\r\n, world\r\n0\r\n\r\n";
        assert_eq!(decode_chunked_body(body).unwrap(), b"Hello, world");

        assert_eq!(
            parse_loopback_ws_url("ws://127.0.0.1:9222/devtools/page/ABC").unwrap(),
            (9222, "/devtools/page/ABC".into())
        );
        assert!(parse_loopback_ws_url("ws://example.com:9222/devtools/page/ABC").is_err());
        assert!(parse_loopback_ws_url("wss://127.0.0.1:9222/devtools").is_err());
    }

    #[test]
    fn browser_tool_request_validation_enforces_bounds() {
        assert!(BrowserToolRequest::Open {
            url: "https://example.com".into(),
            new_tab: false
        }
        .validate()
        .is_ok());
        assert!(BrowserToolRequest::Open {
            url: "file:///Users/test".into(),
            new_tab: false
        }
        .validate()
        .is_err());
        assert!(BrowserToolRequest::Click {
            element_ref: None,
            selector: None,
            x: None,
            y: None,
        }
        .validate()
        .is_err());
        assert!(BrowserToolRequest::Click {
            element_ref: Some(3),
            selector: None,
            x: None,
            y: None,
        }
        .validate()
        .is_ok());
        assert!(BrowserToolRequest::Scroll {
            direction: Some("sideways".into()),
            delta_x: None,
            delta_y: None,
        }
        .validate()
        .is_err());
        assert!(BrowserToolRequest::Tabs {
            op: "close".into(),
            tab_id: None,
            url: None,
        }
        .validate()
        .is_err());
    }

    #[test]
    #[cfg(unix)]
    fn cdp_http_request_returns_immediately_on_keepalive_connections() {
        use std::os::unix::net::UnixStream;

        // 1) Content-Length response on a keep-alive socket (writer intentionally stays open).
        let (mut client1, mut server1) = UnixStream::pair().unwrap();
        let _ = client1.set_read_timeout(Some(Duration::from_secs(3)));
        let body = r#"{"Browser":"Chrome/159"}"#;
        let resp1 = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        server1.write_all(resp1.as_bytes()).unwrap();
        server1.flush().unwrap();

        let t0 = Instant::now();
        let v = read_http_response(&mut client1).unwrap();
        assert_eq!(v, body);
        assert!(
            t0.elapsed() < Duration::from_millis(300),
            "Content-Length keep-alive hung: {:?}",
            t0.elapsed()
        );
        drop(server1);

        // 2) Chunked response on a keep-alive socket (writer intentionally stays open).
        let (mut client2, mut server2) = UnixStream::pair().unwrap();
        let _ = client2.set_read_timeout(Some(Duration::from_secs(3)));
        let resp2 = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n[]\r\n0\r\n\r\n";
        server2.write_all(resp2.as_bytes()).unwrap();
        server2.flush().unwrap();

        let t1 = Instant::now();
        let list = read_http_response(&mut client2).unwrap();
        assert_eq!(list, "[]");
        assert!(
            t1.elapsed() < Duration::from_millis(300),
            "Chunked keep-alive hung: {:?}",
            t1.elapsed()
        );
        drop(server2);
    }
}
