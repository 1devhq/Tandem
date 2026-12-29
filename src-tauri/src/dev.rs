//! Developer experience backend: workspace Git status/diff inspection and live streaming
//! command runner (builds, tests, checks) with process-group cancellation and shutdown cleanup.
use crate::{
    chat::{id, now, Res},
    discovery,
    tasks::normalize_relative_path,
    Terminals,
};
#[cfg(unix)]
use nix::{
    fcntl::{fcntl, FcntlArg, OFlag},
    sys::signal::{killpg, Signal},
    unistd::Pid,
};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    io::{ErrorKind, Read},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Runtime, State};

const MAX_DIFF_BYTES: usize = 256 * 1024;
const MAX_RUN_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_RUN_HISTORY: usize = 20;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitFileChange {
    pub path: String,
    pub index_status: String,
    pub worktree_status: String,
    pub untracked: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusReport {
    pub is_git_repo: bool,
    pub branch: Option<String>,
    pub changes: Vec<GitFileChange>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffReport {
    pub path: Option<String>,
    pub staged: bool,
    pub diff: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevRunSummary {
    pub run_id: String,
    pub workspace: String,
    pub command: String,
    pub label: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub passed: bool,
    pub duration_ms: u64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Default)]
struct RunnerState {
    active: HashMap<String, Arc<AtomicBool>>,
    history: Vec<DevRunSummary>,
    closed: bool,
}

#[derive(Default)]
pub struct DevRunner {
    state: Mutex<RunnerState>,
}

impl DevRunner {
    pub fn cancel_all(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.closed = true;
        for token in st.active.values() {
            token.store(true, Ordering::Release);
        }
    }

    pub fn cancel(&self, run_id: &str) -> Res<()> {
        let st = self.state.lock().map_err(|_| "Dev runner unavailable.")?;
        if let Some(token) = st.active.get(run_id) {
            token.store(true, Ordering::Release);
            Ok(())
        } else {
            Err("Command run is not active.".into())
        }
    }

    pub fn list(&self, workspace: &str) -> Vec<DevRunSummary> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.history
            .iter()
            .filter(|r| r.workspace == workspace)
            .cloned()
            .collect()
    }
}

fn check_ws(project: &State<'_, Arc<Terminals>>, ws: &str) -> Res<()> {
    if project.workspace().as_deref() != Some(ws) {
        return Err("Project changed. Refresh Developer view.".into());
    }
    let path = Path::new(ws);
    if path.canonicalize().ok().as_deref() != Some(path) || !path.is_dir() {
        return Err("Invalid project directory.".into());
    }
    Ok(())
}

fn git_cmd(ws: &Path) -> Command {
    let mut cmd = Command::new("git");
    let paths = discovery::paths();
    if let Ok(joined) = std::env::join_paths(paths.iter().filter(|p| p.is_absolute())) {
        cmd.env("PATH", joined);
    }
    cmd.current_dir(ws)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    cmd
}

pub fn parse_porcelain_status(raw: &str) -> (Option<String>, Vec<GitFileChange>) {
    let mut branch = None;
    let mut changes = Vec::new();
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let b = rest.split("...").next().unwrap_or(rest).trim();
            if !b.is_empty() {
                branch = Some(b.to_string());
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = (bytes[0] as char).to_string();
        let y = (bytes[1] as char).to_string();
        let path_part = line[3..].trim();
        let path = path_part
            .rsplit_once(" -> ")
            .map(|(_, dst)| dst)
            .unwrap_or(path_part)
            .trim_matches('"')
            .to_string();
        let untracked = x == "?" && y == "?";
        changes.push(GitFileChange {
            path,
            index_status: if x == " " { String::new() } else { x },
            worktree_status: if y == " " { String::new() } else { y },
            untracked,
        });
    }
    (branch, changes)
}

pub fn inspect_git_status(ws: &Path) -> GitStatusReport {
    let output = match git_cmd(ws)
        .args(["status", "--porcelain=v1", "-b", "--untracked-files=normal"])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            return GitStatusReport {
                is_git_repo: false,
                branch: None,
                changes: vec![],
                error: Some(format!("Unable to run git: {e}")),
            }
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let not_repo = stderr.to_lowercase().contains("not a git repository");
        return GitStatusReport {
            is_git_repo: !not_repo,
            branch: None,
            changes: vec![],
            error: if not_repo {
                None
            } else {
                Some(if stderr.is_empty() {
                    "git status failed.".into()
                } else {
                    stderr
                })
            },
        };
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (branch, changes) = parse_porcelain_status(&stdout);
    GitStatusReport {
        is_git_repo: true,
        branch,
        changes,
        error: None,
    }
}

pub fn inspect_git_diff(ws: &Path, rel_path: Option<&str>, staged: bool) -> Res<GitDiffReport> {
    let norm = rel_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_relative_path)
        .transpose()?;

    let mut cmd = git_cmd(ws);
    cmd.args(["diff", "--no-color"]);
    if staged {
        cmd.arg("--cached");
    }
    if let Some(p) = &norm {
        cmd.arg("--").arg(p);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Unable to run git diff: {e}"))?;
    if !output.status.success() {
        return Err("git diff failed. Verify this project is a Git repository.".into());
    }
    let mut raw = output.stdout;
    if raw.is_empty() && !staged {
        if let Some(p) = &norm {
            let full = ws.join(p);
            if let Ok(canon) = full.canonicalize() {
                if canon.starts_with(ws) && canon.is_file() {
                    if let Ok(bytes) = std::fs::read(&canon) {
                        let preview_len = bytes.len().min(64 * 1024);
                        let text = String::from_utf8_lossy(&bytes[..preview_len]);
                        let mut synthetic = format!("--- /dev/null\n+++ b/{p} (untracked preview)\n");
                        for line in text.lines() {
                            synthetic.push('+');
                            synthetic.push_str(line);
                            synthetic.push('\n');
                        }
                        raw = synthetic.into_bytes();
                    }
                }
            }
        }
    }
    let truncated = raw.len() > MAX_DIFF_BYTES;
    let slice = if truncated { &raw[..MAX_DIFF_BYTES] } else { &raw[..] };
    Ok(GitDiffReport {
        path: norm,
        staged,
        diff: String::from_utf8_lossy(slice).into_owned(),
        truncated,
    })
}

fn drain_chunk(pipe: &mut (impl Read + ?Sized)) -> Result<Option<Vec<u8>>, ()> {
    let mut buf = [0u8; 4096];
    match pipe.read(&mut buf) {
        Ok(0) => Ok(None),
        Ok(n) => Ok(Some(buf[..n].to_vec())),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(e) if e.kind() == ErrorKind::Interrupted => Ok(None),
        Err(_) => Err(()),
    }
}

fn build_dev_shell_command(ws: &Path, command_str: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-lc", command_str]).current_dir(ws);
    let mut paths = discovery::paths();
    #[cfg(target_os="macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let rustup = Path::new(&home).join(".rustup/toolchains/stable-aarch64-apple-darwin/bin");
        if rustup.is_dir() {
            paths.insert(0, rustup);
        }
    }
    if let Ok(joined) = std::env::join_paths(paths.iter().filter(|p| p.is_absolute())) {
        cmd.env("PATH", joined);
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

#[tauri::command]
pub async fn dev_git_status(
    terminals: State<'_, Arc<Terminals>>,
    workspace: String,
) -> Res<GitStatusReport> {
    check_ws(&terminals, &workspace)?;
    tauri::async_runtime::spawn_blocking(move || inspect_git_status(Path::new(&workspace)))
        .await
        .map_err(|_| "Git status worker failed.".to_string())
}

#[tauri::command]
pub async fn dev_git_diff(
    terminals: State<'_, Arc<Terminals>>,
    workspace: String,
    path: Option<String>,
    staged: Option<bool>,
) -> Res<GitDiffReport> {
    check_ws(&terminals, &workspace)?;
    let staged = staged.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        inspect_git_diff(Path::new(&workspace), path.as_deref(), staged)
    })
    .await
    .map_err(|_| "Git diff worker failed.".to_string())?
}

#[tauri::command]
pub async fn list_dev_runs(
    terminals: State<'_, Arc<Terminals>>,
    runner: State<'_, Arc<DevRunner>>,
    workspace: String,
) -> Res<Vec<DevRunSummary>> {
    check_ws(&terminals, &workspace)?;
    Ok(runner.list(&workspace))
}

#[tauri::command]
pub async fn dev_cancel_command(
    runner: State<'_, Arc<DevRunner>>,
    run_id: String,
) -> Res<()> {
    runner.cancel(&run_id)
}

#[cfg(unix)]
#[tauri::command]
pub async fn dev_run_command<R: Runtime>(
    app: AppHandle<R>,
    terminals: State<'_, Arc<Terminals>>,
    runner: State<'_, Arc<DevRunner>>,
    workspace: String,
    command: String,
    label: Option<String>,
) -> Res<DevRunSummary> {
    check_ws(&terminals, &workspace)?;
    let trimmed = command.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.contains('\0') {
        return Err("Enter a command up to 2048 bytes without NUL characters.".into());
    }
    let run_id = id();
    let cancel = Arc::new(AtomicBool::new(false));
    let summary = DevRunSummary {
        run_id: run_id.clone(),
        workspace: workspace.clone(),
        command: trimmed.clone(),
        label: label
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| trimmed.chars().take(48).collect()),
        status: "running".into(),
        exit_code: None,
        passed: false,
        duration_ms: 0,
        started_at: now(),
        finished_at: None,
        output: String::new(),
        error: None,
    };
    {
        let mut st = runner.state.lock().map_err(|_| "Dev runner unavailable.")?;
        if st.closed {
            return Err("App closing.".into());
        }
        if st.active.len() >= 4 {
            return Err("At most 4 concurrent workspace commands are allowed.".into());
        }
        st.active.insert(run_id.clone(), cancel.clone());
        st.history.insert(0, summary.clone());
        st.history.truncate(MAX_RUN_HISTORY);
    }

    let runner_arc = runner.inner().clone();
    let ws_clone = workspace.clone();
    let run_id_clone = run_id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let mut cmd = build_dev_shell_command(Path::new(&ws_clone), &trimmed);
        let spawned = cmd
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                finish_run(
                    &app,
                    &runner_arc,
                    &run_id_clone,
                    None,
                    false,
                    start.elapsed().as_millis() as u64,
                    String::new(),
                    Some(format!("Failed to spawn command: {e}")),
                    1,
                );
                return;
            }
        };
        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let _ = fcntl(&stdout, FcntlArg::F_SETFL(OFlag::O_NONBLOCK));
        let _ = fcntl(&stderr, FcntlArg::F_SETFL(OFlag::O_NONBLOCK));

        let mut seq: u64 = 0;
        let mut combined = String::new();
        let mut reaped = false;
        let mut exit_code = None;
        let mut error: Option<String> = None;
        let mut truncated = false;

        loop {
            for (stream_name, pipe) in [
                ("stdout", &mut stdout as &mut dyn Read),
                ("stderr", &mut stderr as &mut dyn Read),
            ] {
                while let Ok(Some(bytes)) = drain_chunk(pipe) {
                    let chunk = String::from_utf8_lossy(&bytes).into_owned();
                    seq += 1;
                    if combined.len() + chunk.len() <= MAX_RUN_OUTPUT_BYTES {
                        combined.push_str(&chunk);
                    } else if !truncated {
                        truncated = true;
                        combined.push_str("\n[output truncated at 512 KiB]\n");
                    }
                    let _ = app.emit_to(
                        "main",
                        "dev-command-output",
                        json!({
                            "runId": run_id_clone,
                            "stream": stream_name,
                            "seq": seq,
                            "chunk": chunk
                        }),
                    );
                }
            }
            if cancel.load(Ordering::Acquire) {
                error = Some("Cancelled by user.".into());
                break;
            }
            if start.elapsed() > Duration::from_secs(600) {
                error = Some("Command timed out after 10 minutes.".into());
                break;
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    reaped = true;
                    exit_code = status.code();
                    // Final drain after exit
                    for (stream_name, pipe) in [
                        ("stdout", &mut stdout as &mut dyn Read),
                        ("stderr", &mut stderr as &mut dyn Read),
                    ] {
                        while let Ok(Some(bytes)) = drain_chunk(pipe) {
                            let chunk = String::from_utf8_lossy(&bytes).into_owned();
                            seq += 1;
                            if combined.len() + chunk.len() <= MAX_RUN_OUTPUT_BYTES {
                                combined.push_str(&chunk);
                            }
                            let _ = app.emit_to(
                                "main",
                                "dev-command-output",
                                json!({
                                    "runId": run_id_clone,
                                    "stream": stream_name,
                                    "seq": seq,
                                    "chunk": chunk
                                }),
                            );
                        }
                    }
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    error = Some(format!("Process wait error: {e}"));
                    break;
                }
            }
        }
        if !reaped {
            let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
            let _ = child.kill();
            let _ = child.wait();
        }
        let passed = error.is_none() && exit_code == Some(0);
        finish_run(
            &app,
            &runner_arc,
            &run_id_clone,
            exit_code,
            passed,
            start.elapsed().as_millis() as u64,
            combined,
            error,
            seq + 1,
        );
    });

    Ok(summary)
}

#[cfg(windows)]
#[tauri::command]
pub async fn dev_run_command<R: Runtime>(
    app: AppHandle<R>, terminals: State<'_, Arc<Terminals>>, runner: State<'_, Arc<DevRunner>>,
    workspace: String, command: String, label: Option<String>,
) -> Res<DevRunSummary> {
    let _ = (app, terminals, runner, workspace, command, label);
    Err("Windows command execution is not enabled yet. Linux and macOS support native command runs.".into())
}

#[allow(clippy::too_many_arguments)]
fn finish_run<R: Runtime>(
    app: &AppHandle<R>,
    runner: &Arc<DevRunner>,
    run_id: &str,
    exit_code: Option<i32>,
    passed: bool,
    duration_ms: u64,
    output: String,
    error: Option<String>,
    seq: u64,
) {
    let status = if error.as_deref() == Some("Cancelled by user.") {
        "cancelled"
    } else if passed {
        "passed"
    } else {
        "failed"
    };
    let finished_at = now();
    {
        let mut st = runner.state.lock().unwrap_or_else(|e| e.into_inner());
        st.active.remove(run_id);
        if let Some(entry) = st.history.iter_mut().find(|r| r.run_id == run_id) {
            entry.status = status.into();
            entry.exit_code = exit_code;
            entry.passed = passed;
            entry.duration_ms = duration_ms;
            entry.finished_at = Some(finished_at.clone());
            entry.output = output;
            entry.error = error.clone();
        }
    }
    let _ = app.emit_to(
        "main",
        "dev-command-exit",
        json!({
            "runId": run_id,
            "seq": seq,
            "status": status,
            "exitCode": exit_code,
            "passed": passed,
            "durationMs": duration_ms,
            "finishedAt": finished_at,
            "error": error
        }),
    );
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchInfo {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchesReport {
    pub is_git_repo: bool,
    pub current: Option<String>,
    pub branches: Vec<GitBranchInfo>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitSummary {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchHit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[tauri::command]
pub async fn dev_git_branches(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
) -> Res<GitBranchesReport> {
    check_ws(&project, &workspace)?;
    let ws = Path::new(&workspace).to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let out = git_cmd(&ws)
            .args([
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(HEAD)|%(refname:short)|%(upstream:short)",
                "refs/heads",
            ])
            .output()
            .map_err(|e| format!("Unable to list branches: {e}"))?;
        if !out.status.success() {
            return Ok(GitBranchesReport {
                is_git_repo: false,
                current: None,
                branches: vec![],
            });
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut current = None;
        let mut branches = Vec::new();
        for line in stdout.lines() {
            let mut parts = line.splitn(3, '|');
            let head = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("").trim();
            let upstream = parts.next().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            let is_current = head.trim() == "*";
            if is_current {
                current = Some(name.to_string());
            }
            branches.push(GitBranchInfo {
                name: name.to_string(),
                current: is_current,
                upstream: if upstream.is_empty() {
                    None
                } else {
                    Some(upstream.to_string())
                },
            });
        }
        Ok(GitBranchesReport {
            is_git_repo: true,
            current,
            branches,
        })
    })
    .await
    .map_err(|_| "Git branch task failed.".to_string())?
}

#[tauri::command]
pub async fn dev_git_checkout(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
    branch: String,
    create: bool,
) -> Res<GitStatusReport> {
    check_ws(&project, &workspace)?;
    let trimmed = branch.trim().to_string();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err("Invalid branch name.".into());
    }
    let ws = Path::new(&workspace).to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let valid = git_cmd(&ws)
            .args(["check-ref-format", "--branch", &trimmed])
            .output()
            .map_err(|e| format!("Unable to validate branch name: {e}"))?;
        if !valid.status.success() {
            return Err("Branch name is not a valid Git ref.".into());
        }
        let mut cmd = git_cmd(&ws);
        cmd.arg("checkout");
        if create {
            cmd.arg("-b");
        }
        cmd.arg("--").arg(&trimmed);
        let out = cmd
            .output()
            .map_err(|e| format!("Unable to run git checkout: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "git checkout failed.".into()
            } else {
                stderr
            });
        }
        Ok(inspect_git_status(&ws))
    })
    .await
    .map_err(|_| "Git checkout task failed.".to_string())?
}

#[tauri::command]
pub async fn dev_git_log(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
    limit: Option<usize>,
) -> Res<Vec<GitCommitSummary>> {
    check_ws(&project, &workspace)?;
    let count = limit.unwrap_or(25).clamp(1, 100);
    let ws = Path::new(&workspace).to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let out = git_cmd(&ws)
            .args([
                "log",
                &format!("-n{count}"),
                "--date=relative",
                "--pretty=format:%h\x1f%an\x1f%ad\x1f%s",
            ])
            .output()
            .map_err(|e| format!("Unable to run git log: {e}"))?;
        if !out.status.success() {
            return Ok(vec![]);
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let commits = stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(4, '\x1f');
                Some(GitCommitSummary {
                    hash: parts.next()?.to_string(),
                    author: parts.next()?.to_string(),
                    date: parts.next()?.to_string(),
                    subject: parts.next().unwrap_or("").to_string(),
                })
            })
            .collect();
        Ok(commits)
    })
    .await
    .map_err(|_| "Git log task failed.".to_string())?
}

#[tauri::command]
pub async fn dev_search_files(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
    query: String,
    limit: Option<usize>,
) -> Res<Vec<FileSearchHit>> {
    check_ws(&project, &workspace)?;
    let q = query.trim().to_string();
    if q.is_empty() || q.len() > 200 || q.contains('\0') {
        return Ok(vec![]);
    }
    let max_hits = limit.unwrap_or(60).clamp(1, 200);
    let ws = Path::new(&workspace).to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let out = git_cmd(&ws)
            .args([
                "grep",
                "-n",
                "-I",
                "-i",
                "--fixed-strings",
                "--max-count",
                "10",
                "-e",
                &q,
            ])
            .output()
            .map_err(|e| format!("File search failed: {e}"))?;
        if !out.status.success() && out.status.code() != Some(1) {
            return Err("File search failed. Confirm this workspace is a Git repository.".into());
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut hits = Vec::new();
        for line in stdout.lines() {
            if hits.len() >= max_hits {
                break;
            }
            let mut parts = line.splitn(3, ':');
            let path = parts.next().unwrap_or("");
            let line_no = parts.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
            let text = parts.next().unwrap_or("").trim().chars().take(240).collect();
            if !path.is_empty() {
                hits.push(FileSearchHit {
                    path: path.to_string(),
                    line: line_no,
                    text,
                });
            }
        }
        Ok(hits)
    })
    .await
    .map_err(|_| "File search task failed.".to_string())?
}

fn resolve_workspace_path(ws: &Path, rel_or_abs: &str) -> Res<std::path::PathBuf> {
    let trimmed = rel_or_abs.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Invalid file path.".into());
    }
    let candidate = if Path::new(trimmed).is_absolute() {
        Path::new(trimmed).to_path_buf()
    } else {
        let norm = normalize_relative_path(trimmed)?;
        ws.join(norm)
    };
    let canon = candidate
        .canonicalize()
        .map_err(|_| "File does not exist inside workspace.".to_string())?;
    if !canon.starts_with(ws) {
        return Err("Path escapes the active workspace.".into());
    }
    Ok(canon)
}

#[tauri::command]
pub async fn dev_reveal_in_finder(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
    path: String,
) -> Res<()> {
    check_ws(&project, &workspace)?;
    let ws = Path::new(&workspace).to_path_buf();
    let target = resolve_workspace_path(&ws, &path)?;
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-R")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Could not reveal file in Finder: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let directory = if target.is_dir() { target.as_path() } else { target.parent().ok_or("Missing parent directory.")? };
        Command::new("xdg-open").arg(directory).spawn().map_err(|e| format!("Could not open file manager: {e}"))?;
        Ok(())
    }
    #[cfg(windows)]
    {
        Command::new("explorer.exe").arg(format!("/select,{}", target.display())).spawn().map_err(|e| format!("Could not open Explorer: {e}"))?;
        Ok(())
    }
}

#[tauri::command]
pub async fn dev_open_in_editor(
    project: State<'_, Arc<Terminals>>,
    workspace: String,
    path: String,
    editor: Option<String>,
) -> Res<String> {
    check_ws(&project, &workspace)?;
    let ws = Path::new(&workspace).to_path_buf();
    let target = resolve_workspace_path(&ws, &path)?;
    let chosen = editor
        .as_deref()
        .unwrap_or("code")
        .trim()
        .to_lowercase();
    let bin = match chosen.as_str() {
        "vscode" | "code" => "code",
        "cursor" => "cursor",
        "zed" => "zed",
        "windsurf" => "windsurf",
        "sublime" | "subl" => "subl",
        "open" | "default" => if cfg!(target_os="linux") { "xdg-open" } else if cfg!(windows) { "explorer.exe" } else { "open" },
        _ => return Err("Unsupported editor identifier.".into()),
    };
    Command::new(bin)
        .arg(&target)
        .spawn()
        .map_err(|e| format!("Could not launch {bin}: {e}"))?;
    Ok(bin.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_git_porcelain_status_and_inspects_real_temp_repo() {
        let (branch, items) = parse_porcelain_status(
            "## main...origin/main\n M src/App.svelte\nA  src/new.ts\n?? untrack.md\nR  old.rs -> new.rs\n",
        );
        assert_eq!(branch.as_deref(), Some("main"));
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].path, "src/App.svelte");
        assert_eq!(items[0].worktree_status, "M");
        assert!(items[2].untracked);
        assert_eq!(items[3].path, "new.rs");

        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().canonicalize().unwrap();
        let non_repo = inspect_git_status(&ws);
        assert!(!non_repo.is_git_repo);

        assert!(Command::new("git")
            .args(["init", "-q"])
            .current_dir(&ws)
            .status()
            .unwrap()
            .success());
        fs::write(ws.join("hello.txt"), "line1\n").unwrap();
        let st = inspect_git_status(&ws);
        assert!(st.is_git_repo);
        assert_eq!(st.changes.len(), 1);
        assert!(st.changes[0].untracked);

        let diff = inspect_git_diff(&ws, Some("hello.txt"), false).unwrap();
        assert!(diff.diff.contains("+line1"));
        assert!(inspect_git_diff(&ws, Some("../escape"), false).is_err());
    }
}
