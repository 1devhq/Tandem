// Non-PTY, pipe-only adapter. Never persist stdout diagnostics or prompt arguments.
use super::history::Res;
use nix::{
    fcntl::{fcntl, FcntlArg, OFlag},
    sys::signal::{killpg, Signal},
    unistd::Pid,
};
use std::{
    io::{ErrorKind, Read, Write},
    os::unix::process::CommandExt,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

fn drain(pipe: &mut impl Read, dest: &mut Vec<u8>, max: usize) -> Res<()> {
    let mut buf = [0; 8192];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if dest.len() + n > max {
                    return Err("Provider output exceeded safety limit.".into());
                }
                dest.extend_from_slice(&buf[..n])
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err("Cannot read provider response.".into()),
        }
    }
    Ok(())
}

fn drain_bounded(pipe: &mut impl Read, dest: &mut Vec<u8>, max: usize) {
    let mut buf = [0; 8192];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                dest.extend_from_slice(&buf[..n]);
                if dest.len() > max {
                    let excess = dest.len() - max;
                    dest.drain(..excess);
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

pub(crate) fn classify_cli_error(err: &[u8], status: ExitStatus) -> String {
    let msg = String::from_utf8_lossy(err).to_lowercase();
    if msg.contains("empty prompt") || msg.contains("prompt is required") {
        "CLI received an empty prompt. Check the print-mode arguments.".into()
    } else if msg.contains("invalid model selection") || msg.contains("not recognized as a known model") {
        "Provider rejected the requested model or reasoning level. Choose an available model and effort.".into()
    } else if msg.contains("unknown flag")
        || msg.contains("flag needs an argument")
        || msg.contains("as its prompt")
    {
        "CLI rejected the command flags. Check the installed CLI version.".into()
    } else if msg.contains("quota") || msg.contains("rate limit") {
        "Provider reported a quota or rate limit.".into()
    } else if msg.contains("not logged in") || msg.contains("not authenticated") {
        "CLI reported an authentication failure. Check sign-in in Terminals.".into()
    } else if msg.contains("memory") || msg.contains("alloc") {
        "Insufficient memory. Choose a smaller model.".into()
    } else if msg.contains("not found") {
        "Model missing. Refresh installed models.".into()
    } else if msg.contains("connect") {
        "Unable to connect. Check the provider service.".into()
    } else {
        format!(
            "CLI failed ({status}). No recognized diagnostic. Check the provider log at this message time."
        )
    }
}

#[cfg(test)]
pub fn run(cmd: Command, prompt: &str, cancel: &AtomicBool, seconds: u64) -> Res<String> {
    run_streaming_chunks(cmd, prompt, cancel, seconds, &mut |_| {})
}

/// Stream UTF-8 text chunks incrementally from stdout while draining stderr concurrently.
pub fn run_streaming_chunks(
    mut cmd: Command,
    prompt: &str,
    cancel: &AtomicBool,
    seconds: u64,
    on_chunk: &mut dyn FnMut(&str),
) -> Res<String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot start provider CLI: {e}"))?;
    let mut reaped = false;
    let result = (|| {
        let mut input = child.stdin.take();
        let mut output = child.stdout.take().unwrap();
        let mut errors = child.stderr.take().unwrap();
        let nonblock = || FcntlArg::F_SETFL(OFlag::O_NONBLOCK);
        fcntl(&output, nonblock())
            .and_then(|_| fcntl(&errors, nonblock()))
            .and_then(|_| fcntl(input.as_ref().unwrap(), nonblock()))
            .map_err(|_| "Cannot configure provider pipes.")?;
        let start = Instant::now();
        let mut bytes = prompt.as_bytes();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut emitted_pos = 0usize;

        let flush_utf8 = |out: &[u8], emitted_pos: &mut usize, cb: &mut dyn FnMut(&str)| {
            if *emitted_pos >= out.len() {
                return;
            }
            let slice = &out[*emitted_pos..];
            match std::str::from_utf8(slice) {
                Ok(valid) => {
                    if !valid.is_empty() {
                        cb(valid);
                    }
                    *emitted_pos = out.len();
                }
                Err(e) => {
                    let valid_up_to = e.valid_up_to();
                    if valid_up_to > 0 {
                        if let Ok(valid) = std::str::from_utf8(&slice[..valid_up_to]) {
                            cb(valid);
                        }
                        *emitted_pos += valid_up_to;
                    }
                    // If error_len() is Some(n), it's invalid UTF-8 (not just an incomplete trailing char);
                    // defer final validation to exit so invalid UTF-8 still fails cleanly.
                }
            }
        };

        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled.".into());
            }
            if start.elapsed() > Duration::from_secs(seconds) {
                return Err("Provider timed out. Check its status and retry.".into());
            }
            if let Some(stdin) = input.as_mut() {
                if !bytes.is_empty() {
                    match stdin.write(bytes) {
                        Ok(n) => bytes = &bytes[n..],
                        Err(e)
                            if matches!(
                                e.kind(),
                                ErrorKind::WouldBlock | ErrorKind::Interrupted
                            ) => {}
                        Err(_) => {
                            return Err(
                                "Provider closed its input. Check CLI compatibility.".into(),
                            )
                        }
                    }
                }
                if bytes.is_empty() {
                    input = None
                }
            }
            drain(&mut output, &mut out, 8 * 1024 * 1024)?;
            drain(&mut errors, &mut err, 1024 * 1024)?;
            flush_utf8(&out, &mut emitted_pos, on_chunk);

            if let Some(status) = child
                .try_wait()
                .map_err(|_| "Cannot check provider process.")?
            {
                reaped = true;
                drain(&mut output, &mut out, 8 * 1024 * 1024)?;
                drain(&mut errors, &mut err, 1024 * 1024)?;
                flush_utf8(&out, &mut emitted_pos, on_chunk);
                if !status.success() || !bytes.is_empty() {
                    return Err(classify_cli_error(&err, status));
                }
                return String::from_utf8(out)
                    .map_err(|_| "Provider returned invalid UTF-8.".into());
            }
            std::thread::sleep(Duration::from_millis(12));
        }
    })();
    if !reaped {
        let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

/// Stream complete NDJSON/text lines from stdout as soon as each newline arrives.
pub fn run_streaming_lines(
    cmd: Command,
    prompt: &str,
    cancel: &AtomicBool,
    seconds: u64,
    on_line: &mut dyn FnMut(&str),
) -> Res<String> {
    let mut pending = String::new();
    let mut handle_chunk = |chunk: &str| {
        pending.push_str(chunk);
        while let Some(idx) = pending.find('\n') {
            let line = pending[..idx].trim_end_matches('\r').to_string();
            pending.drain(..=idx);
            if !line.trim().is_empty() {
                on_line(&line);
            }
        }
    };
    let full = run_streaming_chunks(cmd, prompt, cancel, seconds, &mut handle_chunk)?;
    let trailing = pending.trim_end_matches('\r');
    if !trailing.trim().is_empty() {
        on_line(trailing);
    }
    Ok(full)
}

/// Bidirectional nonblocking line-oriented JSON-RPC child process (used for `codex app-server`).
pub struct StdioRpcProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr: ChildStderr,
    out_buf: Vec<u8>,
    err_buf: Vec<u8>,
    reaped: bool,
    started_at: Instant,
    timeout: Duration,
}

impl StdioRpcProcess {
    pub fn spawn(mut cmd: Command, seconds: u64) -> Res<Self> {
        let mut child = cmd
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start provider RPC server: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let nonblock = || FcntlArg::F_SETFL(OFlag::O_NONBLOCK);
        fcntl(&stdout, nonblock())
            .and_then(|_| fcntl(&stderr, nonblock()))
            .and_then(|_| fcntl(stdin.as_ref().unwrap(), nonblock()))
            .map_err(|_| "Cannot configure provider RPC pipes.")?;
        Ok(Self {
            child,
            stdin,
            stdout,
            stderr,
            out_buf: Vec::new(),
            err_buf: Vec::new(),
            reaped: false,
            started_at: Instant::now(),
            timeout: Duration::from_secs(seconds),
        })
    }

    pub fn send_line(&mut self, line: &str, cancel: &AtomicBool) -> Res<()> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err("Provider RPC input already closed.".into());
        };
        let payload = format!("{line}\n");
        let mut slice = payload.as_bytes();
        while !slice.is_empty() {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled.".into());
            }
            if self.started_at.elapsed() > self.timeout {
                return Err("Provider timed out. Check its status and retry.".into());
            }
            match stdin.write(slice) {
                Ok(n) => slice = &slice[n..],
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    let _ = drain(&mut self.stdout, &mut self.out_buf, 8 * 1024 * 1024);
                    drain_bounded(&mut self.stderr, &mut self.err_buf, 256 * 1024);
                    std::thread::sleep(Duration::from_millis(8));
                }
                Err(_) => return Err("Provider RPC server closed its input.".into()),
            }
        }
        Ok(())
    }

    /// Wait for the next newline-delimited stdout message, or `Ok(None)` on clean EOF.
    pub fn read_line(&mut self, cancel: &AtomicBool) -> Res<Option<String>> {
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled.".into());
            }
            if self.started_at.elapsed() > self.timeout {
                return Err("Provider timed out. Check its status and retry.".into());
            }
            drain(&mut self.stdout, &mut self.out_buf, 8 * 1024 * 1024)?;
            drain_bounded(&mut self.stderr, &mut self.err_buf, 256 * 1024);
            if let Some(pos) = self.out_buf.iter().position(|&b| b == b'\n') {
                let raw = self.out_buf.drain(..=pos).collect::<Vec<u8>>();
                let text = String::from_utf8(raw)
                    .map_err(|_| "Provider returned invalid UTF-8.".to_string())?;
                return Ok(Some(text.trim_end_matches(['\r', '\n']).to_string()));
            }
            if let Some(status) = self
                .child
                .try_wait()
                .map_err(|_| "Cannot check provider RPC process.")?
            {
                self.reaped = true;
                drain(&mut self.stdout, &mut self.out_buf, 8 * 1024 * 1024)?;
                drain_bounded(&mut self.stderr, &mut self.err_buf, 256 * 1024);
                if let Some(pos) = self.out_buf.iter().position(|&b| b == b'\n') {
                    let raw = self.out_buf.drain(..=pos).collect::<Vec<u8>>();
                    let text = String::from_utf8(raw)
                        .map_err(|_| "Provider returned invalid UTF-8.".to_string())?;
                    return Ok(Some(text.trim_end_matches(['\r', '\n']).to_string()));
                }
                if !self.out_buf.is_empty() {
                    let raw = std::mem::take(&mut self.out_buf);
                    let text = String::from_utf8(raw)
                        .map_err(|_| "Provider returned invalid UTF-8.".to_string())?;
                    if !text.trim().is_empty() {
                        return Ok(Some(text.trim_end_matches(['\r', '\n']).to_string()));
                    }
                }
                if !status.success() {
                    return Err(classify_cli_error(&self.err_buf, status));
                }
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn close_and_wait(mut self) {
        self.stdin = None;
        let deadline = Instant::now() + Duration::from_millis(250);
        while !self.reaped && Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                self.reaped = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for StdioRpcProcess {
    fn drop(&mut self) {
        self.stdin = None;
        if !self.reaped {
            let _ = killpg(Pid::from_raw(self.child.id() as i32), Signal::SIGKILL);
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.reaped = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn stalled_cli_can_be_cancelled_without_waiting_for_its_timeout() {
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let now = Instant::now();
        let worker = std::thread::spawn(move || {
            let mut cmd = Command::new("/bin/sleep");
            cmd.arg("10");
            run(cmd, "", &token, 5)
        });
        std::thread::sleep(Duration::from_millis(100));
        cancel.store(true, Ordering::Release);
        assert_eq!(worker.join().unwrap().unwrap_err(), "Cancelled.");
        assert!(now.elapsed() < Duration::from_secs(3));
    }
    #[test]
    fn errors_never_replay_private_input_or_raw_diagnostics() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "/bin/cat >&2; echo 'out of memory' >&2; exit 1"]);
        let error = run(cmd, "sensitive test", &AtomicBool::new(false), 2).unwrap_err();
        assert!(error.contains("memory") && !error.contains("sensitive"));
    }
    #[test]
    fn streaming_lines_delivers_before_process_exit() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "echo first; sleep 0.15; echo second"]);
        let start = Instant::now();
        let mut seen = Vec::new();
        let mut first_elapsed = None;
        let out = run_streaming_lines(cmd, "", &AtomicBool::new(false), 5, &mut |line| {
            if seen.is_empty() {
                first_elapsed = Some(start.elapsed());
            }
            seen.push(line.to_string());
        })
        .unwrap();
        assert_eq!(seen, vec!["first", "second"]);
        assert!(out.contains("first") && out.contains("second"));
        assert!(first_elapsed.unwrap() < Duration::from_millis(130));
    }
}
